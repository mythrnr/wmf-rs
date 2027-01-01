use crate::{
    converter::{
        BitmapColors, PlayError,
        svg::{
            device_context::Window,
            node::{Data, Node},
            region::FrameSize,
            util::{css_color_from_color_ref, url_string},
        },
    },
    imports::*,
    parser::{Brush, ColorRef},
};

/// The SVG document while it is being drawn.
///
/// Nodes are written out as soon as they are added. A tree takes many times
/// the memory of its markup, about 1 KB for each character of spaced text.
pub struct Document {
    definitions: String,
    definition_count: usize,
    elements: String,
    /// The fills of the brushes that have a pattern. The weak reference keeps
    /// the address in the key from being used again for another brush, without
    /// keeping the bitmap.
    fills: BTreeMap<FillKey, (Weak<Brush>, String)>,
    /// The frames of the regions, by the reference to their outline and by
    /// their size.
    frames: BTreeMap<String, BTreeMap<FrameSize, String>>,
    log_limit: crate::converter::log_limit::LogLimit,
    max_bytes: usize,
    max_repeated_scans: usize,
    /// The outlines of the regions, by address like `fills`. An outline has
    /// converted coordinates, so it belongs to the mapping it was made with.
    outlines: BTreeMap<usize, (Weak<crate::parser::Region>, Window, String)>,
    /// The scans and scanlines of all outlines and frames that were made anew.
    repeated_scans: usize,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            definitions: String::new(),
            definition_count: 0,
            elements: String::new(),
            fills: BTreeMap::new(),
            frames: BTreeMap::new(),
            log_limit: crate::converter::log_limit::LogLimit::default(),
            max_bytes: Self::MAX_BYTES,
            max_repeated_scans: Self::MAX_REPEATED_SCANS,
            outlines: BTreeMap::new(),
            repeated_scans: 0,
        }
    }
}

#[cfg(test)]
impl Document {
    /// Returns a document that is limited to `max_bytes`.
    pub fn with_max_bytes(max_bytes: usize) -> Self {
        Self { max_bytes, ..Self::default() }
    }
}

impl Document {
    /// Records of a few bytes can repeat large output, so without a limit a
    /// small file could use up all memory.
    const MAX_BYTES: usize = 256 * 1024 * 1024;
    /// The size of the document does not bound the work for outlines, because
    /// a scan without scanlines writes nothing. A scanline writes up to 66
    /// bytes, so this allows up to 66 MB of repeated outlines. Frames write
    /// more, but the size of the document bounds what they write.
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

    /// Fails if outlines and frames have been made anew for too many scans,
    /// counting the frame of `region` that is about to be made.
    ///
    /// The first frame of an outline is free: there are not more of them than
    /// of the outlines, which are limited themselves.
    pub fn count_frame(
        &mut self,
        region: &crate::parser::Region,
        outline_reference: &str,
    ) -> Result<(), PlayError> {
        if !self.frames.contains_key(outline_reference) {
            return Ok(());
        }

        self.count_repeated_scans(region)
    }

    /// Fails if outlines and frames have been made anew for too many scans,
    /// counting the outline of `region` that is about to be made.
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

        self.count_repeated_scans(region)
    }

    fn count_repeated_scans(
        &mut self,
        region: &crate::parser::Region,
    ) -> Result<(), PlayError> {
        let scans: usize =
            region.a_scans.iter().map(|scan| 1 + scan.scan_lines.len()).sum();
        self.repeated_scans = self.repeated_scans.saturating_add(scans);

        if self.repeated_scans <= self.max_repeated_scans {
            return Ok(());
        }

        Err(PlayError::FailedGenerate {
            cause: format!(
                "the outlines of regions and their frames were repeated for \
                 more than {} scans",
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

    /// Defines the frame of the region with the outline that
    /// `outline_reference` refers to, and returns a reference to it. `strips`
    /// covers the frame, and also places outside of the outline.
    pub fn define_frame(
        &mut self,
        outline_reference: String,
        size: FrameSize,
        strips: Data,
    ) -> String {
        let shape =
            Node::new("use").set_string("href", outline_reference.clone());
        let id = self
            .define_with_id("clip_region", Node::new("clipPath").add(shape));
        let path = Node::new("path")
            .set_string("clip-path", url_string(&id))
            .set_string("d", String::from(strips));
        let reference = format!("#{}", self.define_with_id("frame", path));
        self.frames
            .entry(outline_reference)
            .or_default()
            .insert(size, reference.clone());
        reference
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
    /// A pattern can embed a large bitmap, so it is only defined again if the
    /// brush takes other colors from `context_colors`, no matter how often it
    /// is used. A brush whose bitmap cannot be drawn paints nothing.
    ///
    /// Only call this for an element that is added to the document, because
    /// adding it checks the size.
    pub fn fill(
        &mut self,
        brush: &Arc<Brush>,
        context_colors: &crate::converter::ContextColors,
    ) -> String {
        let colors = match brush.as_ref() {
            Brush::DIBPatternPT { brush_hatch, .. } => BitmapColors::from_dib(
                brush_hatch,
                context_colors.palette.as_deref(),
            ),
            Brush::Pattern { brush_hatch } => {
                BitmapColors::from_bitmap16(brush_hatch, context_colors)
            }
            _ => None,
        };
        let hatch_background = match brush.as_ref() {
            Brush::Hatched { .. } => context_colors.hatch_background.as_ref(),
            _ => None,
        };
        let key = FillKey {
            brush: Arc::as_ptr(brush).addr(),
            colors,
            hatch_background: hatch_background
                .map(|color| [color.red, color.green, color.blue]),
        };
        if let Some((_, fill)) = self.fills.get(&key) {
            return fill.clone();
        }

        let colors = key.colors.as_ref();
        let fill = match Fill::try_from((
            brush.as_ref(),
            colors,
            hatch_background,
        )) {
            Ok(Fill::Pattern { pattern }) => {
                if let Some(colors) = colors {
                    colors.warn_if_incomplete(&mut self.log_limit);
                }

                url_string(&self.define_with_id("defs", pattern))
            }
            Ok(Fill::Value { value }) => return value,
            Err(err) => {
                if self.log_limit.allow() {
                    warn!(
                        %err,
                        "pattern brush is skipped because its bitmap cannot \
                         be drawn",
                    );
                }

                Fill::NONE.to_owned()
            }
        };
        self.fills.insert(key, (Arc::downgrade(brush), fill.clone()));

        fill
    }

    /// Returns the reference to the frame of the region with the outline that
    /// `outline_reference` refers to if it was defined for `size`.
    pub fn frame(
        &self,
        outline_reference: &str,
        size: FrameSize,
    ) -> Option<String> {
        self.frames.get(outline_reference)?.get(&size).cloned()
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
pub enum Fill {
    Pattern { pattern: Node },
    Value { value: String },
}

impl Fill {
    pub const NONE: &str = "none";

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

impl TryFrom<(&Brush, Option<&BitmapColors>, Option<&ColorRef>)> for Fill {
    type Error = crate::parser::ParseError;

    fn try_from(
        (brush, colors, hatch_background): (
            &Brush,
            Option<&BitmapColors>,
            Option<&ColorRef>,
        ),
    ) -> Result<Self, Self::Error> {
        let fill = match brush {
            Brush::DIBPatternPT { brush_hatch, .. } => {
                let header = &brush_hatch.dib_header_info;

                Fill::Pattern {
                    pattern: Self::image_pattern(
                        &crate::converter::Bitmap::from_dib(
                            brush_hatch,
                            colors,
                        ),
                        header.width().to_string(),
                        header.height().to_string(),
                    ),
                }
            }
            Brush::Hatched { color_ref, brush_hatch } => {
                const SIZE: &str = "10";
                // The pattern cuts off what is outside of its tile. Lines
                // along an edge are half a unit away from it, and diagonal
                // ones reach beyond the corners, also from the tiles beside.
                macro_rules! falling {
                    () => {
                        "M -1 -1 L 11 11 M -1 9 L 1 11 M 9 -1 L 11 1"
                    };
                }
                macro_rules! horizontal {
                    () => {
                        "M 0 0.5 L 10 0.5"
                    };
                }
                macro_rules! rising {
                    () => {
                        "M -1 11 L 11 -1 M -1 1 L 1 -1 M 9 11 L 11 9"
                    };
                }
                macro_rules! vertical {
                    () => {
                        "M 0.5 0 L 0.5 10"
                    };
                }

                let data = match brush_hatch {
                    crate::parser::HatchStyle::HS_HORIZONTAL => horizontal!(),
                    crate::parser::HatchStyle::HS_VERTICAL => vertical!(),
                    crate::parser::HatchStyle::HS_FDIAGONAL => falling!(),
                    crate::parser::HatchStyle::HS_BDIAGONAL => rising!(),
                    crate::parser::HatchStyle::HS_CROSS => {
                        concat!(horizontal!(), " ", vertical!())
                    }
                    crate::parser::HatchStyle::HS_DIAGCROSS => {
                        concat!(falling!(), " ", rising!())
                    }
                };

                let path = Node::new("path")
                    .set_string("stroke", css_color_from_color_ref(color_ref))
                    .set_string("d", data);
                let content = match hatch_background {
                    Some(color) => {
                        let background = Node::new("rect")
                            .set_string("width", SIZE)
                            .set_string("height", SIZE)
                            .set_string(
                                "fill",
                                css_color_from_color_ref(color),
                            );

                        Node::new("g").add(background).add(path)
                    }
                    None => path,
                };

                Fill::Pattern { pattern: Self::pattern(SIZE, SIZE, content) }
            }
            Brush::Pattern { brush_hatch } => Fill::Pattern {
                pattern: Self::image_pattern(
                    &crate::converter::Bitmap::from_bitmap16(
                        brush_hatch,
                        colors,
                    )?,
                    brush_hatch.width.to_string(),
                    brush_hatch.height.to_string(),
                ),
            },
            Brush::Solid { color_ref } => {
                Fill::Value { value: css_color_from_color_ref(color_ref) }
            }
            Brush::Null => Fill::Value { value: Self::NONE.to_owned() },
        };

        Ok(fill)
    }
}

/// What the pattern of a brush depends on
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct FillKey {
    /// The address of the brush
    brush: usize,
    /// The colors that the bitmap of the brush takes from the device context
    colors: Option<BitmapColors>,
    /// The color that fills the gaps of a hatched brush, as red, green and
    /// blue
    hatch_background: Option<[u8; 3]>,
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
    fn repeated_outlines_and_frames_are_limited() {
        struct TestCase {
            desc: &'static str,
            /// The scans of each region.
            regions: Vec<Vec<usize>>,
            /// How often the outline of each region is made.
            outlines: usize,
            /// How many frames of the last outline of each region are made.
            frames: u16,
            fits: bool,
        }

        const MAX_REPEATED_SCANS: usize = 10;

        let cases = [
            TestCase {
                desc: "First outline of a large region",
                regions: vec![vec![100]],
                outlines: 1,
                frames: 0,
                fits: true,
            },
            TestCase {
                desc: "First outlines of many regions",
                regions: vec![vec![4]; 100],
                outlines: 1,
                frames: 0,
                fits: true,
            },
            TestCase {
                desc: "Exactly at the limit",
                regions: vec![vec![4]],
                outlines: 3,
                frames: 0,
                fits: true,
            },
            TestCase {
                desc: "Too many scanlines",
                regions: vec![vec![10]],
                outlines: 2,
                frames: 0,
                fits: false,
            },
            TestCase {
                desc: "Too many scans without scanlines",
                regions: vec![vec![0; 11]],
                outlines: 2,
                frames: 0,
                fits: false,
            },
            TestCase {
                desc: "Too many scans in several regions together",
                regions: vec![vec![4]; 3],
                outlines: 2,
                frames: 0,
                fits: false,
            },
            TestCase {
                desc: "First outlines and frames of large regions",
                regions: vec![vec![100]; 2],
                outlines: 1,
                frames: 1,
                fits: true,
            },
            TestCase {
                desc: "Outlines and frames exactly at the limit",
                regions: vec![vec![4]],
                outlines: 2,
                frames: 2,
                fits: true,
            },
            TestCase {
                desc: "Too many frames",
                regions: vec![vec![4]],
                outlines: 1,
                frames: 4,
                fits: false,
            },
            TestCase {
                desc: "Region without scans",
                regions: vec![vec![]],
                outlines: 100,
                frames: 100,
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

            for region in &regions {
                let mut outline = String::new();

                for _ in 0..case.outlines {
                    result = result.and(document.count_outline(region));
                    outline = document.define_outline(
                        region,
                        Window::new(),
                        Data::new(),
                    );
                }

                for height in 0..case.frames {
                    result = result.and(document.count_frame(region, &outline));
                    document.define_frame(
                        outline.clone(),
                        FrameSize { height, width: 0 },
                        Data::new(),
                    );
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
            let mut document = Document::with_max_bytes(MAX_BYTES);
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
