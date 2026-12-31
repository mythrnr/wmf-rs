use crate::{
    converter::svg::{
        document::Document,
        node::Node,
        placement::{Destination, SourcePart},
        util::url_string,
    },
    imports::*,
    parser::{DeviceIndependentBitmap, TernaryRasterOperation},
};

enum Source {
    Bitmap16(crate::parser::Bitmap16),
    DeviceIndependentBitmap(DeviceIndependentBitmap),
}

impl Source {
    /// Convert the source bitmap into a converter::Bitmap
    fn into_bitmap(self) -> crate::converter::Bitmap {
        match self {
            Source::Bitmap16(data) => {
                let bitmap = DeviceIndependentBitmap::from(data);
                crate::converter::Bitmap::from(bitmap)
            }
            Source::DeviceIndependentBitmap(data) => {
                crate::converter::Bitmap::from(data)
            }
        }
    }

    /// Returns the width and the height in pixels
    fn size(&self) -> (i32, i32) {
        match self {
            Source::Bitmap16(data) => {
                (i32::from(data.width), i32::from(data.height))
            }
            Source::DeviceIndependentBitmap(data) => {
                let header = &data.dib_header_info;

                (
                    i32::try_from(header.width()).unwrap_or(i32::MAX),
                    i32::try_from(header.height()).unwrap_or(i32::MAX),
                )
            }
        }
    }
}

pub struct TernaryRasterOperator {
    operation: TernaryRasterOperation,
    destination: Destination,
    brush: Arc<crate::parser::Brush>,
    source: Option<Source>,
    source_part: Option<SourcePart>,
}

impl TernaryRasterOperator {
    pub fn new(
        operation: TernaryRasterOperation,
        destination: Destination,
        brush: Arc<crate::parser::Brush>,
    ) -> Self {
        Self { operation, destination, brush, source: None, source_part: None }
    }
}

impl TernaryRasterOperator {
    /// The blend modes that come closest to the bitwise operations
    const BLEND_AND: &str = "multiply";
    const BLEND_OR: &str = "screen";
    const BLEND_XOR: &str = "difference";

    /// Generate a black-filled rectangle
    fn black_rect(&self) -> Node {
        self.rect("black").set_string("stroke", "none")
    }

    /// Blend a node with what is drawn below it
    fn blended(node: Node, blend_mode: &str) -> Node {
        node.set_string("style", format!("mix-blend-mode: {blend_mode};"))
    }

    /// Returns the rectangle that is drawn to, in SVG units
    pub fn bounds(&self) -> crate::parser::Rect {
        self.destination.bounds().clone()
    }

    /// Add a color-inversion SVG filter to definitions and return the
    /// reference to it
    fn create_invert_filter(document: &mut Document) -> String {
        let transfer = ["feFuncR", "feFuncG", "feFuncB"].into_iter().fold(
            Node::new("feComponentTransfer"),
            |transfer, channel| {
                transfer.add(
                    Node::new(channel)
                        .set_string("type", "table")
                        .set_string("tableValues", "1 0"),
                )
            },
        );
        let filter = Node::new("filter").add(transfer);

        url_string(&document.define_with_id("rop_inv", filter))
    }

    /// Render inverted source composited with pattern, both
    /// blended onto the destination. Used for operations like
    /// PATPAINT (P | ~S | D).
    fn inverted_source_with_pattern(
        mut self,
        document: &mut Document,
        blend_mode: &str,
    ) -> Node {
        let source =
            Self::blended(self.source_image_inverted(document), blend_mode);
        let pattern = Self::blended(self.pattern_rect(document), blend_mode);

        Node::new("g").add(source).add(pattern)
    }

    /// Generate a rectangle filled with the pattern brush
    fn pattern_rect(&self, document: &mut Document) -> Node {
        let fill = document.fill(&self.brush);

        self.rect(fill)
    }

    fn rect(&self, fill: impl Into<Cow<'static, str>>) -> Node {
        self.destination.rect().set_string("fill", fill)
    }

    pub fn run(
        mut self,
        document: &mut Document,
        log_limit: &mut crate::converter::log_limit::LogLimit,
    ) -> Option<Node> {
        if self.operation.use_source() && self.source.is_none() {
            if log_limit.allow() {
                info!(
                    operation = ?self.operation,
                    "TernaryRasterOperation is skipped because there is no \
                     source bitmap",
                );
            }

            return None;
        }

        let result: Node = match self.operation {
            TernaryRasterOperation::BLACKNESS => self.black_rect(),
            TernaryRasterOperation::WHITENESS => self.white_rect(),
            TernaryRasterOperation::SRCCOPY => self.source_image(),
            TernaryRasterOperation::PATCOPY => self.pattern_rect(document),
            TernaryRasterOperation::NOTSRCCOPY => {
                self.source_image_inverted(document)
            }
            TernaryRasterOperation::SRCPAINT => {
                self.source_image_blended(Self::BLEND_OR)
            }
            TernaryRasterOperation::SRCAND => {
                self.source_image_blended(Self::BLEND_AND)
            }
            TernaryRasterOperation::SRCINVERT => {
                self.source_image_blended(Self::BLEND_XOR)
            }
            TernaryRasterOperation::SRCERASE => {
                // S & ~D: no exact SVG equivalent; render
                // source as approximation
                if log_limit.allow() {
                    info!(
                        "SRCERASE (S & ~D): approximated as source copy \
                         (destination masking not available)",
                    );
                }

                self.source_image()
            }
            TernaryRasterOperation::NOTSRCERASE => {
                // ~(S | D): no exact SVG equivalent; render
                // inverted source as approximation
                if log_limit.allow() {
                    info!(
                        "NOTSRCERASE ~(S | D): approximated as inverted \
                         source (destination not available)",
                    );
                }

                self.source_image_inverted(document)
            }
            TernaryRasterOperation::DSTINVERT => {
                // ~D: white rect + difference blend to
                // invert the background
                Self::blended(self.white_rect(), Self::BLEND_XOR)
            }
            TernaryRasterOperation::PATINVERT => {
                // P ^ D: pattern + difference blend
                Self::blended(self.pattern_rect(document), Self::BLEND_XOR)
            }
            TernaryRasterOperation::MERGECOPY => {
                // P & S: overlay pattern on source with
                // multiply blend (P * S approximates P & S)
                self.source_with_pattern(document, Self::BLEND_AND)
            }
            TernaryRasterOperation::MERGEPAINT => {
                // ~S | D: inverted source + screen blend
                Self::blended(
                    self.source_image_inverted(document),
                    Self::BLEND_OR,
                )
            }
            TernaryRasterOperation::PATPAINT => {
                // P | ~S | D: combine inverted source and
                // pattern, both screened onto destination
                self.inverted_source_with_pattern(document, Self::BLEND_OR)
            }
            TernaryRasterOperation::PN => {
                // ~P: inverted pattern
                let filter = Self::create_invert_filter(document);
                self.pattern_rect(document).set_string("filter", filter)
            }
            operation => {
                if log_limit.allow() {
                    info!(
                        ?operation,
                        "TernaryRasterOperation is not implemented",
                    );
                }

                return None;
            }
        };

        Some(result)
    }

    pub fn source_bitmap(mut self, source: DeviceIndependentBitmap) -> Self {
        self.source = Source::DeviceIndependentBitmap(source).into();
        self
    }

    pub fn source_bitmap16(mut self, source: crate::parser::Bitmap16) -> Self {
        self.source = Source::Bitmap16(source).into();
        self
    }

    /// Render the source bitmap as an image
    fn source_image(&mut self) -> Node {
        let source = self.source.take().unwrap();
        let size = source.size();

        self.destination.image(
            source.into_bitmap().as_data_url(),
            size,
            self.source_part.as_ref(),
        )
    }

    /// Render the source bitmap with a blend mode
    fn source_image_blended(mut self, blend_mode: &str) -> Node {
        Self::blended(self.source_image(), blend_mode)
    }

    /// Render the source bitmap with color inversion
    fn source_image_inverted(&mut self, document: &mut Document) -> Node {
        let filter = Self::create_invert_filter(document);

        self.source_image().set_string("filter", filter)
    }

    /// Draws only `part` of the source bitmap
    pub fn source_part(mut self, part: SourcePart) -> Self {
        self.source_part = part.into();
        self
    }

    /// Render source image composited with pattern using the
    /// given blend mode. Used for operations like MERGECOPY
    /// (P & S) where both source and pattern interact.
    fn source_with_pattern(
        self,
        document: &mut Document,
        blend_mode: &str,
    ) -> Node {
        let pattern = self.pattern_rect(document);
        let source = self.source_image_blended(blend_mode);

        // Isolate the group so the blend mode only applies
        // between the source and the pattern, not the
        // destination underneath.
        Node::new("g")
            .set_string("style", "isolation: isolate;")
            .add(pattern)
            .add(source)
    }

    /// Generate a white-filled rectangle
    fn white_rect(&self) -> Node {
        self.rect("white").set_string("stroke", "none")
    }
}
