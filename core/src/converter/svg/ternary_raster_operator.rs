use crate::{
    converter::{
        Bitmap, BitmapColors,
        log_limit::LogLimit,
        svg::{
            document::Document, node::Node, placement::SourcePart,
            util::url_string,
        },
    },
    imports::*,
    parser::{DeviceIndependentBitmap, TernaryRasterOperation},
};

enum Source {
    Bitmap16(crate::parser::Bitmap16),
    DeviceIndependentBitmap(DeviceIndependentBitmap),
}

impl Source {
    /// Convert the source bitmap into a converter::Bitmap, with the colors
    /// that it takes from `context_colors`
    fn into_bitmap(
        self,
        context_colors: &crate::converter::ContextColors,
        log_limit: &mut LogLimit,
    ) -> Result<Bitmap, crate::parser::ParseError> {
        let (bitmap, colors) = match self {
            Source::Bitmap16(data) => {
                let colors = BitmapColors::from_bitmap16(&data, context_colors);

                (Bitmap::from_bitmap16(&data, colors.as_ref())?, colors)
            }
            Source::DeviceIndependentBitmap(data) => {
                let palette = context_colors.palette.as_deref();
                let colors = BitmapColors::from_dib(&data, palette);

                (Bitmap::from_dib(&data, colors.as_ref()), colors)
            }
        };

        if let Some(colors) = colors {
            colors.warn_if_incomplete(log_limit);
        }

        Ok(bitmap)
    }

    /// Returns the width and the height in pixels
    fn size(&self) -> (i32, i32) {
        match self {
            Source::Bitmap16(data) => {
                (i32::from(data.width), i32::from(data.height))
            }
            Source::DeviceIndependentBitmap(data) => {
                crate::converter::svg::util::dib_size(&data.dib_header_info)
            }
        }
    }
}

pub struct TernaryRasterOperator {
    operation: TernaryRasterOperation,
    destination: crate::converter::svg::placement::Destination,
    brush: Arc<crate::parser::Brush>,
    context_colors: crate::converter::ContextColors,
    source: Option<Source>,
    source_part: Option<SourcePart>,
}

impl TernaryRasterOperator {
    /// Create an operator whose bitmaps, including the one of the brush, refer
    /// to `context_colors`
    pub fn new(
        operation: TernaryRasterOperation,
        destination: crate::converter::svg::placement::Destination,
        brush: Arc<crate::parser::Brush>,
        context_colors: crate::converter::ContextColors,
    ) -> Self {
        Self {
            operation,
            destination,
            brush,
            context_colors,
            source: None,
            source_part: None,
        }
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
        // `SVGPlayer::push_element` does not put a clip on a node with a
        // transform, but on a group around it. That would keep the node from
        // blending with what is below the group.
        let node = if node.has_attribute("transform") {
            Node::new("g").add(node)
        } else {
            node
        };

        node.set_string("style", format!("mix-blend-mode: {blend_mode};"))
    }

    /// Returns the rectangle that is drawn to, in SVG units
    pub fn bounds(&self) -> crate::parser::Rect {
        self.destination.bounds().clone()
    }

    /// Draws only `part` of the source bitmap, which has to be set before. If
    /// the part reaches beyond the bitmap, the whole bitmap is drawn, and the
    /// direction of the part does not count.
    pub fn copied_part(self, part: SourcePart) -> Self {
        let is_within = self.source.as_ref().is_some_and(|source| {
            let (width, height) = source.size();
            part.is_within(width, height)
        });

        if is_within { self.source_part(part) } else { self }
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
        // The default, linearRGB, would invert the amount of light instead of
        // the values of the colors.
        let filter = Node::new("filter")
            .set_string("color-interpolation-filters", "sRGB")
            .add(transfer);

        url_string(&document.define_with_id("rop_inv", filter))
    }

    /// Add an SVG filter that turns all colors white and keeps the
    /// transparency to definitions and return the reference to it
    fn create_white_filter(document: &mut Document) -> String {
        let matrix = Node::new("feColorMatrix")
            .set_string("values", "0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0 0 0 1 0");
        let filter = Node::new("filter").add(matrix);

        url_string(&document.define_with_id("rop_white", filter))
    }

    /// Make a node invert what is drawn below it where the node paints, with a
    /// reference to the filter of `create_white_filter`
    fn inversion(node: Node, white_filter: String) -> Node {
        Self::blended(node.set_string("filter", white_filter), Self::BLEND_XOR)
    }

    /// Generate a rectangle that inverts what is drawn below it where the brush
    /// paints
    fn pattern_inversion(&self, document: &mut Document) -> Node {
        let filter = Self::create_white_filter(document);
        Self::inversion(self.pattern_rect(document), filter)
    }

    /// Generate a rectangle filled with the pattern brush
    fn pattern_rect(&self, document: &mut Document) -> Node {
        self.rect(document.fill(&self.brush, &self.context_colors))
    }

    /// Like `pattern_rect`, but with inverted colors
    fn pattern_rect_inverted(&self, document: &mut Document) -> Node {
        let filter = Self::create_invert_filter(document);
        self.pattern_rect(document).set_string("filter", filter)
    }

    fn rect(&self, fill: impl Into<Cow<'static, str>>) -> Node {
        self.destination.rect().set_string("fill", fill)
    }

    /// Returns the elements that draw the result, from bottom to top. They are
    /// not grouped, because a clip of the group would keep them from blending
    /// with what is drawn below it.
    pub fn run(
        mut self,
        document: &mut Document,
        log_limit: &mut LogLimit,
    ) -> Option<Vec<Node>> {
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
            TernaryRasterOperation::SRCCOPY => self.source_image(log_limit)?,
            TernaryRasterOperation::PATCOPY => self.pattern_rect(document),
            TernaryRasterOperation::NOTSRCCOPY => {
                self.source_image_inverted(document, log_limit)?
            }
            TernaryRasterOperation::SRCPAINT => {
                Self::blended(self.source_image(log_limit)?, Self::BLEND_OR)
            }
            TernaryRasterOperation::SRCAND => {
                Self::blended(self.source_image(log_limit)?, Self::BLEND_AND)
            }
            TernaryRasterOperation::SRCINVERT => {
                Self::blended(self.source_image(log_limit)?, Self::BLEND_XOR)
            }
            TernaryRasterOperation::SRCERASE => {
                // S & ~D
                let source = self.source_use(document, log_limit)?;
                let filter = Self::create_white_filter(document);

                return Some(vec![
                    Self::inversion(source.clone(), filter),
                    Self::blended(source, Self::BLEND_AND),
                ]);
            }
            TernaryRasterOperation::NOTSRCERASE => {
                // ~(S | D)
                let source = self.source_use(document, log_limit)?;
                let filter = Self::create_white_filter(document);

                return Some(vec![
                    Self::blended(source.clone(), Self::BLEND_OR),
                    Self::inversion(source, filter),
                ]);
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
                // P & S: source over pattern with multiply
                // blend (P * S approximates P & S)
                self.source_with_pattern(document, Self::BLEND_AND, log_limit)?
            }
            TernaryRasterOperation::MERGEPAINT => {
                // ~S | D: inverted source + screen blend
                Self::blended(
                    self.source_image_inverted(document, log_limit)?,
                    Self::BLEND_OR,
                )
            }
            TernaryRasterOperation::PATPAINT => {
                // P | ~S | D
                let source = self.source_image_inverted(document, log_limit)?;

                return Some(vec![
                    Self::blended(source, Self::BLEND_OR),
                    Self::blended(self.pattern_rect(document), Self::BLEND_OR),
                ]);
            }
            TernaryRasterOperation::PN => self.pattern_rect_inverted(document),
            TernaryRasterOperation::DPA => {
                // D & P
                Self::blended(self.pattern_rect(document), Self::BLEND_AND)
            }
            TernaryRasterOperation::DPO => {
                // D | P
                Self::blended(self.pattern_rect(document), Self::BLEND_OR)
            }
            TernaryRasterOperation::DPNA => {
                // D & ~P
                Self::blended(
                    self.pattern_rect_inverted(document),
                    Self::BLEND_AND,
                )
            }
            TernaryRasterOperation::DPNO => {
                // D | ~P
                Self::blended(
                    self.pattern_rect_inverted(document),
                    Self::BLEND_OR,
                )
            }
            TernaryRasterOperation::PDXN => {
                // ~(P ^ D) is ~P ^ D
                Self::blended(
                    self.pattern_rect_inverted(document),
                    Self::BLEND_XOR,
                )
            }
            TernaryRasterOperation::PDNA => {
                // P & ~D
                return Some(vec![
                    self.pattern_inversion(document),
                    Self::blended(self.pattern_rect(document), Self::BLEND_AND),
                ]);
            }
            TernaryRasterOperation::PDNO => {
                // P | ~D
                return Some(vec![
                    self.pattern_inversion(document),
                    Self::blended(self.pattern_rect(document), Self::BLEND_OR),
                ]);
            }
            TernaryRasterOperation::DPAN => {
                // ~(D & P)
                return Some(vec![
                    Self::blended(self.pattern_rect(document), Self::BLEND_AND),
                    self.pattern_inversion(document),
                ]);
            }
            TernaryRasterOperation::DPON => {
                // ~(D | P)
                return Some(vec![
                    Self::blended(self.pattern_rect(document), Self::BLEND_OR),
                    self.pattern_inversion(document),
                ]);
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

        Some(vec![result])
    }

    pub fn source_bitmap(mut self, source: DeviceIndependentBitmap) -> Self {
        self.source = Source::DeviceIndependentBitmap(source).into();
        self
    }

    pub fn source_bitmap16(mut self, source: crate::parser::Bitmap16) -> Self {
        self.source = Source::Bitmap16(source).into();
        self
    }

    /// Render the source bitmap as an image, or log a warning if it cannot be
    /// drawn
    fn source_image(&mut self, log_limit: &mut LogLimit) -> Option<Node> {
        let source = self.source.take()?;
        let size = source.size();

        match source.into_bitmap(&self.context_colors, log_limit) {
            Ok(bitmap) => Some(self.destination.image(
                bitmap.as_data_url(),
                size,
                self.source_part.as_ref(),
            )),
            Err(err) => {
                if log_limit.allow() {
                    warn!(
                        %err,
                        operation = ?self.operation,
                        "TernaryRasterOperation is skipped because its source \
                         bitmap cannot be drawn",
                    );
                }

                None
            }
        }
    }

    /// Render the source bitmap with color inversion
    fn source_image_inverted(
        &mut self,
        document: &mut Document,
        log_limit: &mut LogLimit,
    ) -> Option<Node> {
        let image = self.source_image(log_limit)?;

        Some(image.set_string("filter", Self::create_invert_filter(document)))
    }

    /// Draws only `part` of the source bitmap
    pub fn source_part(mut self, part: SourcePart) -> Self {
        self.source_part = part.into();
        self
    }

    /// Define the source bitmap as an image and return an element that shows
    /// it, so that an operation can draw the bitmap twice
    fn source_use(
        &mut self,
        document: &mut Document,
        log_limit: &mut LogLimit,
    ) -> Option<Node> {
        let image = self.source_image(log_limit)?;
        let id = document.define_with_id("rop_src", image);

        Some(Node::new("use").set_string("href", format!("#{id}")))
    }

    /// Render source image composited with pattern using the
    /// given blend mode. Used for operations like MERGECOPY
    /// (P & S) where both source and pattern interact.
    fn source_with_pattern(
        mut self,
        document: &mut Document,
        blend_mode: &str,
        log_limit: &mut LogLimit,
    ) -> Option<Node> {
        let source = Self::blended(self.source_image(log_limit)?, blend_mode);
        let pattern = self.pattern_rect(document);

        // Isolate the group so the blend mode only applies
        // between the source and the pattern, not the
        // destination underneath.
        Some(
            Node::new("g")
                .set_string("style", "isolation: isolate;")
                .add(pattern)
                .add(source),
        )
    }

    /// Generate a white-filled rectangle
    fn white_rect(&self) -> Node {
        self.rect("white").set_string("stroke", "none")
    }
}
