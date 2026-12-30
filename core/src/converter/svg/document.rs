use crate::{
    converter::{
        PlayError,
        svg::{
            device_context::Window,
            node::{Data, Node},
            util::{css_color_from_color_ref, url_string},
        },
    },
    imports::*,
    parser::Brush,
};

/// The SVG document while it is being drawn.
///
/// Nodes are written out as soon as they are added. A tree takes many times
/// the memory of its markup, about 1 KB for each character of spaced text.
pub struct Document {
    definitions: String,
    definition_count: usize,
    elements: String,
    /// The fills of the brushes that have a pattern, by address of the brush.
    /// The weak reference keeps the address from being used again for another
    /// brush, without keeping the bitmap.
    fills: BTreeMap<usize, (Weak<Brush>, String)>,
    max_bytes: usize,
    max_repeated_scans: usize,
    /// The outlines of the regions, by address like `fills`. An outline has
    /// converted coordinates, so it belongs to the mapping it was made with.
    outlines: BTreeMap<usize, (Weak<crate::parser::Region>, Window, String)>,
    /// The scans and scanlines of all outlines that were made anew.
    repeated_scans: usize,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            definitions: String::new(),
            definition_count: 0,
            elements: String::new(),
            fills: BTreeMap::new(),
            max_bytes: Self::MAX_BYTES,
            max_repeated_scans: Self::MAX_REPEATED_SCANS,
            outlines: BTreeMap::new(),
            repeated_scans: 0,
        }
    }
}

impl Document {
    /// Records of a few bytes can repeat large output, so without a limit a
    /// small file could use up all memory.
    const MAX_BYTES: usize = 256 * 1024 * 1024;
    /// The size of the document does not bound the work for outlines, because
    /// a scan without scanlines writes nothing. A scanline writes up to 66
    /// bytes, so this allows up to 66 MB of repeated outlines.
    const MAX_REPEATED_SCANS: usize = 1_000_000;

    fn append(markup: &mut String, node: &Node) {
        use core::fmt::Write;

        // Writing to a String cannot fail.
        let _ = write!(markup, "{node}");
    }

    /// Fails if the document has become larger than allowed.
    pub fn check_size(&self) -> Result<(), PlayError> {
        self.check_size_with(0)
    }

    /// Fails if the document would become larger than allowed with
    /// `additional` bytes.
    pub fn check_size_with(&self, additional: usize) -> Result<(), PlayError> {
        let bytes = self.definitions.len() + self.elements.len();
        if bytes.saturating_add(additional) <= self.max_bytes {
            return Ok(());
        }

        Err(PlayError::FailedGenerate {
            cause: format!(
                "the SVG exceeds the limit of {} bytes",
                self.max_bytes
            ),
        })
    }

    /// Fails if outlines have been made anew for too many scans, counting the
    /// one of `region` that is about to be made.
    ///
    /// The first outline of a region is free: its size is bounded by the bytes
    /// that the region takes in the file.
    pub fn count_outline(
        &mut self,
        region: &Arc<crate::parser::Region>,
    ) -> Result<(), PlayError> {
        if !self.outlines.contains_key(&Self::outline_key(region)) {
            return Ok(());
        }

        let scans: usize =
            region.a_scans.iter().map(|scan| 1 + scan.scan_lines.len()).sum();
        self.repeated_scans = self.repeated_scans.saturating_add(scans);

        if self.repeated_scans <= self.max_repeated_scans {
            return Ok(());
        }

        Err(PlayError::FailedGenerate {
            cause: format!(
                "the outlines of regions were repeated for more than {} scans",
                self.max_repeated_scans
            ),
        })
    }

    /// Adds `node` to the definitions. Whoever adds the element that uses it
    /// checks the size.
    pub fn define(&mut self, node: &Node) {
        Self::append(&mut self.definitions, node);
        self.definition_count += 1;
    }

    /// Defines the outline of `region` for `mapping` and returns a reference
    /// to it.
    pub fn define_outline(
        &mut self,
        region: &Arc<crate::parser::Region>,
        mapping: Window,
        outline: Data,
    ) -> String {
        let path = Node::new("path").set_string("d", String::from(outline));
        let reference = format!("#{}", self.define_with_id("region", path));
        self.outlines.insert(
            Self::outline_key(region),
            (Arc::downgrade(region), mapping, reference.clone()),
        );
        reference
    }

    /// Adds `node` to the definitions with an id of its own, which begins with
    /// `prefix`, and returns the id.
    pub fn define_with_id(&mut self, prefix: &str, node: Node) -> String {
        let id = format!("{prefix}{}", self.definition_count);
        self.define(&node.set("id", &id));
        id
    }

    /// Returns the value of the `fill` attribute that paints with `brush`.
    ///
    /// A pattern can embed a large bitmap, so it is defined once per brush,
    /// no matter how often the brush is used.
    pub fn fill(&mut self, brush: &Arc<Brush>) -> String {
        let address = Arc::as_ptr(brush).addr();
        if let Some((_, fill)) = self.fills.get(&address) {
            return fill.clone();
        }

        match Fill::from(brush.as_ref()) {
            Fill::Pattern { pattern } => {
                let fill = url_string(&self.define_with_id("defs", pattern));
                self.fills
                    .insert(address, (Arc::downgrade(brush), fill.clone()));
                fill
            }
            Fill::Value { value } => value,
        }
    }

    /// Returns the reference to the outline of `region` if it was defined for
    /// `mapping`.
    pub fn outline(
        &self,
        region: &Arc<crate::parser::Region>,
        mapping: &Window,
    ) -> Option<String> {
        self.outlines
            .get(&Self::outline_key(region))
            .filter(|(_, defined_for, _)| defined_for == mapping)
            .map(|(_, _, reference)| reference.clone())
    }

    fn outline_key(region: &Arc<crate::parser::Region>) -> usize {
        Arc::as_ptr(region).addr()
    }

    /// Adds `node` to the elements that are drawn.
    pub fn push(&mut self, node: &Node) -> Result<(), PlayError> {
        Self::append(&mut self.elements, node);
        self.check_size()
    }

    /// Returns the finished document.
    pub fn render(self, view_box: (i32, i32, i32, i32)) -> Vec<u8> {
        let (x, y, width, height) = view_box;
        let start = format!(
            r#"<svg viewBox="{x} {y} {width} {height}" xmlns="http://www.w3.org/2000/svg">"#
        );
        let (defs_start, defs_end) = if self.definitions.is_empty() {
            ("", "")
        } else {
            ("<defs>", "</defs>")
        };

        [
            start.as_str(),
            defs_start,
            &self.definitions,
            defs_end,
            &self.elements,
            "</svg>",
        ]
        .concat()
        .into_bytes()
    }
}

#[derive(Clone, Debug)]
enum Fill {
    Pattern { pattern: Node },
    Value { value: String },
}

impl Fill {
    fn image_pattern(
        bitmap: &crate::converter::Bitmap,
        width: String,
        height: String,
    ) -> Node {
        let image = Node::new("image")
            .set_string("x", "0")
            .set_string("y", "0")
            .set("width", &width)
            .set("height", &height)
            .set_string("href", bitmap.as_data_url());

        Self::pattern(width, height, image)
    }

    fn pattern(
        width: impl Into<Cow<'static, str>>,
        height: impl Into<Cow<'static, str>>,
        content: Node,
    ) -> Node {
        Node::new("pattern")
            .set_string("patternUnits", "userSpaceOnUse")
            .set_string("patternContentUnits", "userSpaceOnUse")
            .set_string("x", "0")
            .set_string("y", "0")
            .set_string("width", width)
            .set_string("height", height)
            .add(content)
    }
}

impl From<&Brush> for Fill {
    fn from(v: &Brush) -> Self {
        match v {
            Brush::DIBPatternPT { brush_hatch, .. } => {
                let header = &brush_hatch.dib_header_info;

                Fill::Pattern {
                    pattern: Self::image_pattern(
                        &brush_hatch.into(),
                        header.width().to_string(),
                        header.height().to_string(),
                    ),
                }
            }
            Brush::Hatched { color_ref, brush_hatch } => {
                const SIZE: &str = "10";

                let data = match brush_hatch {
                    crate::parser::HatchStyle::HS_HORIZONTAL => Data::new()
                        .move_to("0 0")
                        .line_to(format_args!("{SIZE} 0")),
                    crate::parser::HatchStyle::HS_VERTICAL => Data::new()
                        .move_to("0 0")
                        .line_to(format_args!("0 {SIZE}")),
                    crate::parser::HatchStyle::HS_FDIAGONAL => Data::new()
                        .move_to("0 0")
                        .line_to(format_args!("{SIZE} {SIZE}")),
                    crate::parser::HatchStyle::HS_BDIAGONAL => Data::new()
                        .move_to(format_args!("0 {SIZE}"))
                        .line_to(format_args!("{SIZE} 0")),
                    crate::parser::HatchStyle::HS_CROSS => Data::new()
                        .move_to("0 0")
                        .line_to(format_args!("{SIZE} 0"))
                        .move_to("0 0")
                        .line_to(format_args!("0 {SIZE}")),
                    crate::parser::HatchStyle::HS_DIAGCROSS => Data::new()
                        .move_to("0 0")
                        .line_to(format_args!("{SIZE} {SIZE}"))
                        .move_to(format_args!("{SIZE} 0"))
                        .line_to(format_args!("0 {SIZE}")),
                };

                let path = Node::new("path")
                    .set_string("stroke", css_color_from_color_ref(color_ref))
                    .set_string("d", String::from(data));

                Fill::Pattern { pattern: Self::pattern(SIZE, SIZE, path) }
            }
            Brush::Pattern { brush_hatch } => Fill::Pattern {
                pattern: Self::image_pattern(
                    &brush_hatch.into(),
                    brush_hatch.width.to_string(),
                    brush_hatch.height.to_string(),
                ),
            },
            Brush::Solid { color_ref } => {
                Fill::Value { value: css_color_from_color_ref(color_ref) }
            }
            Brush::Null => Fill::Value { value: "none".to_owned() },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{Rect, ScanLine};

    /// A region with one scan for each item, which is its number of scanlines.
    fn region(scans: &[usize]) -> Arc<crate::parser::Region> {
        let a_scans = scans
            .iter()
            .map(|&lines| crate::parser::Scan {
                count: 0,
                top: 0,
                bottom: 0,
                scan_lines: vec![ScanLine { left: 0, right: 0 }; lines],
                count2: 0,
            })
            .collect();

        Arc::new(crate::parser::Region {
            next_in_chain: 0,
            object_type: 6,
            object_count: 0,
            size: 0,
            scan_count: 0,
            max_scan: 0,
            bounding_rectangle: Rect { left: 0, top: 0, right: 0, bottom: 0 },
            a_scans,
        })
    }

    #[test]
    fn repeated_outlines_are_limited() {
        struct TestCase {
            desc: &'static str,
            /// The scans of each region.
            regions: Vec<Vec<usize>>,
            /// How often the outline of each region is made.
            outlines: usize,
            fits: bool,
        }

        const MAX_REPEATED_SCANS: usize = 10;

        let cases = [
            TestCase {
                desc: "First outline of a large region",
                regions: vec![vec![100]],
                outlines: 1,
                fits: true,
            },
            TestCase {
                desc: "First outlines of many regions",
                regions: vec![vec![4]; 100],
                outlines: 1,
                fits: true,
            },
            TestCase {
                desc: "Exactly at the limit",
                regions: vec![vec![4]],
                outlines: 3,
                fits: true,
            },
            TestCase {
                desc: "Too many scanlines",
                regions: vec![vec![10]],
                outlines: 2,
                fits: false,
            },
            TestCase {
                desc: "Too many scans without scanlines",
                regions: vec![vec![0; 11]],
                outlines: 2,
                fits: false,
            },
            TestCase {
                desc: "Too many scans in several regions together",
                regions: vec![vec![4]; 3],
                outlines: 2,
                fits: false,
            },
            TestCase {
                desc: "Region without scans",
                regions: vec![vec![]],
                outlines: 100,
                fits: true,
            },
        ];

        for (i, case) in cases.iter().enumerate() {
            let mut document = Document {
                max_repeated_scans: MAX_REPEATED_SCANS,
                ..Document::default()
            };
            let regions: Vec<_> =
                case.regions.iter().map(|scans| region(scans)).collect();
            let mut result = Ok(());

            for _ in 0..case.outlines {
                for region in &regions {
                    result = result.and(document.count_outline(region));
                    document.define_outline(region, Window::new(), Data::new());
                }
            }

            assert_eq!(result.is_ok(), case.fits, "case {i}: {}", case.desc);
        }
    }

    #[test]
    fn size_is_limited() {
        struct TestCase {
            desc: &'static str,
            definitions: usize,
            elements: usize,
            additional: usize,
            fits: bool,
        }

        // `<a></a>` takes 7 bytes, so exactly 10 nodes fit.
        const MAX_BYTES: usize = 70;

        let cases = [
            TestCase {
                desc: "Empty",
                definitions: 0,
                elements: 0,
                additional: 0,
                fits: true,
            },
            TestCase {
                desc: "Exactly at the limit",
                definitions: 4,
                elements: 6,
                additional: 0,
                fits: true,
            },
            TestCase {
                desc: "Too many elements",
                definitions: 0,
                elements: 11,
                additional: 0,
                fits: false,
            },
            TestCase {
                desc: "Too many definitions",
                definitions: 11,
                elements: 0,
                additional: 0,
                fits: false,
            },
            TestCase {
                desc: "Too many of both together",
                definitions: 5,
                elements: 6,
                additional: 0,
                fits: false,
            },
            TestCase {
                desc: "Announced bytes fit",
                definitions: 4,
                elements: 5,
                additional: 7,
                fits: true,
            },
            TestCase {
                desc: "Announced bytes do not fit",
                definitions: 4,
                elements: 5,
                additional: 8,
                fits: false,
            },
            TestCase {
                desc: "Announced bytes overflow",
                definitions: 1,
                elements: 0,
                additional: usize::MAX,
                fits: false,
            },
        ];

        for (i, case) in cases.iter().enumerate() {
            let mut document =
                Document { max_bytes: MAX_BYTES, ..Document::default() };
            let node = Node::new("a");
            let mut last_push = Ok(());

            for _ in 0..case.definitions {
                document.define(&node);
            }
            for _ in 0..case.elements {
                last_push = document.push(&node);
            }

            assert_eq!(
                document.check_size_with(case.additional).is_ok(),
                case.fits,
                "case {i}: {}",
                case.desc,
            );
            if case.elements > 0 && case.additional == 0 {
                assert_eq!(
                    last_push.is_ok(),
                    case.fits,
                    "case {i}: {}: result of the last push",
                    case.desc,
                );
            }
        }
    }
}
