use crate::{
    converter::svg::{document::Document, node::Node, util::url_string},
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
}

#[derive(Clone, Debug, snafu::prelude::Snafu)]
pub enum TernaryRasterOperationError {
    #[snafu(display("no source bitmap specified: {cause}"))]
    NoSource { cause: String },
}

pub struct TernaryRasterOperator {
    operation: TernaryRasterOperation,
    x: i16,
    y: i16,
    height: i16,
    width: i16,
    brush: Arc<crate::parser::Brush>,
    source: Option<Source>,
}

impl TernaryRasterOperator {
    pub fn new(
        operation: TernaryRasterOperation,
        x: i16,
        y: i16,
        height: i16,
        width: i16,
        brush: Arc<crate::parser::Brush>,
    ) -> Self {
        Self { operation, x, y, height, width, brush, source: None }
    }
}

impl TernaryRasterOperator {
    /// Generate a black-filled rectangle
    fn black_rect(&self) -> Node {
        self.rect("black").set_string("stroke", "none")
    }

    /// Blend a node with what is drawn below it
    fn blended(node: Node, blend_mode: &str) -> Node {
        node.set_string("style", format!("mix-blend-mode: {blend_mode};"))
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

    /// Generate an element that covers the destination
    fn destination(&self, name: &'static str) -> Node {
        Node::new(name)
            .set("x", self.x)
            .set("y", self.y)
            .set("width", self.width)
            .set("height", self.height)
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
        self.destination("rect").set_string("fill", fill)
    }

    pub fn run(
        mut self,
        document: &mut Document,
        log_limit: &mut crate::converter::log_limit::LogLimit,
    ) -> Result<Option<Node>, TernaryRasterOperationError> {
        if self.operation.use_source() && self.source.is_none() {
            return Err(TernaryRasterOperationError::NoSource {
                cause: format!(
                    "TernaryRasterOperation {:?} cannot access source bitmap.",
                    self.operation,
                ),
            });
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
                self.source_image_blended("screen")
            }
            TernaryRasterOperation::SRCAND => {
                self.source_image_blended("multiply")
            }
            TernaryRasterOperation::SRCINVERT => {
                self.source_image_blended("difference")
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
                Self::blended(self.white_rect(), "difference")
            }
            TernaryRasterOperation::PATINVERT => {
                // P ^ D: pattern + difference blend
                Self::blended(self.pattern_rect(document), "difference")
            }
            TernaryRasterOperation::MERGECOPY => {
                // P & S: overlay pattern on source with
                // multiply blend (P * S approximates P & S)
                self.source_with_pattern(document, "multiply")
            }
            TernaryRasterOperation::MERGEPAINT => {
                // ~S | D: inverted source + screen blend
                Self::blended(self.source_image_inverted(document), "screen")
            }
            TernaryRasterOperation::PATPAINT => {
                // P | ~S | D: combine inverted source and
                // pattern, both screened onto destination
                self.inverted_source_with_pattern(document, "screen")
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

                return Ok(None);
            }
        };

        Ok(Some(result))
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
        let bitmap = self.source.take().unwrap().into_bitmap();

        self.destination("image").set_string("href", bitmap.as_data_url())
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
