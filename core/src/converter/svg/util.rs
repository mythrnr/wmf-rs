use crate::{converter::svg::node::Node, imports::*, parser::PointS};

pub fn css_color_from_color_ref(c: &crate::parser::ColorRef) -> String {
    format!("#{:02X}{:02X}{:02X}", c.red, c.green, c.blue)
}

/// Returns the width and the height of a DIB in pixels. The absolute value of
/// `i32::MIN` does not fit into an `i32`, so it becomes `i32::MAX`.
pub fn dib_size(header: &crate::parser::BitmapInfoHeader) -> (i32, i32) {
    (
        i32::try_from(header.width()).unwrap_or(i32::MAX),
        i32::try_from(header.height()).unwrap_or(i32::MAX),
    )
}

/// Rounds to hundredths, to keep the SVG small.
pub fn round_to_hundredths(value: f32) -> f32 {
    // Adding zero turns -0 into 0.
    (value * 100.0).round() / 100.0 + 0.0
}

/// Refers to the definition with the given id.
pub fn url_string(id: &str) -> String {
    format!("url(#{id})")
}

impl crate::converter::Bitmap {
    pub fn as_data_url(&self) -> String {
        use base64::{Engine, engine::general_purpose::STANDARD};

        const PREFIX: &str = "data:image/bmp;base64,";

        let encoded_len =
            base64::encoded_len(self.as_slice().len(), true).unwrap_or(0);
        let mut url = String::with_capacity(PREFIX.len() + encoded_len);
        url.push_str(PREFIX);
        STANDARD.encode_string(self.as_slice(), &mut url);
        url
    }
}

/// Displays a point in the format of the `points` attribute.
pub struct DisplayPoint<'a>(pub &'a PointS);

impl core::fmt::Display for DisplayPoint<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{},{}", self.0.x, self.0.y)
    }
}

impl crate::parser::Font {
    /// The unit of the escapement.
    const TENTHS_PER_DEGREE: f32 = 10.0;

    /// Sets the attributes for the font. `font_size` is given in SVG units,
    /// and the text turns around `point`.
    pub(crate) fn set_props(
        &self,
        elem: Node,
        point: &PointS,
        font_size: f32,
    ) -> Node {
        // The orientation is left out. GDI plays metafiles in the compatible
        // graphics mode, where the escapement also turns the characters.
        let elem = self
            .set_rotation(elem, point)
            .set("font-size", font_size)
            .set_string("font-weight", Self::svg_font_weight(self.weight));

        match self.svg_font_family() {
            Some(font_family) => elem.set_string("font-family", font_family),
            None => elem,
        }
    }

    /// Turns `elem` around `point` into the direction of the text.
    pub(crate) fn set_rotation(&self, elem: Node, point: &PointS) -> Node {
        if self.escapement == 0 {
            return elem;
        }

        let degrees = f32::from(self.escapement) / Self::TENTHS_PER_DEGREE;

        elem.set_string(
            "transform",
            format!("rotate({}, {} {})", -degrees, point.x, point.y),
        )
    }

    /// Returns the CSS declarations for what has no attribute.
    pub(crate) fn styles(&self) -> Vec<String> {
        let mut styles = Vec::with_capacity(2);

        if self.italic {
            styles.push("font-style: italic;".to_owned());
        }

        let decoration = match (self.underline, self.strike_out) {
            (true, true) => Some("underline line-through"),
            (true, false) => Some("underline"),
            (false, true) => Some("line-through"),
            (false, false) => None,
        };

        if let Some(decoration) = decoration {
            styles.push(format!("text-decoration: {decoration};"));
        }

        styles
    }

    /// Returns the direction in which the text runs. The y-axis points down.
    pub(crate) fn svg_direction(&self) -> (f32, f32) {
        let (sin, cos) = (f32::from(self.escapement) / Self::TENTHS_PER_DEGREE)
            .to_radians()
            .sin_cos();

        (cos, -sin)
    }

    /// Returns the names of the font and its fallbacks as a CSS list, or
    /// `None` if all of them are empty. The viewer chooses a font then.
    fn svg_font_family(&self) -> Option<String> {
        const ESCAPE: char = '\\';
        const QUOTE: char = '\'';

        let mut font_family = String::new();
        // `Node` leaves out most control characters, which could make a name
        // empty, and a line break would end the CSS string.
        let names = core::iter::once(&self.facename)
            .chain(&self.fallback_facename)
            .map(|name| name.replace(|c: char| c.is_ascii_control(), ""))
            .filter(|name| !name.is_empty());

        for name in names {
            if !font_family.is_empty() {
                font_family.push(',');
            }

            font_family.push(QUOTE);

            for c in name.chars() {
                if matches!(c, ESCAPE | QUOTE) {
                    font_family.push(ESCAPE);
                }

                font_family.push(c);
            }

            font_family.push(QUOTE);
        }

        (!font_family.is_empty()).then_some(font_family)
    }

    /// Convert a WMF `Font.weight` (0..=1000, where 0 is FW_DONTCARE) into a
    /// value accepted by SVG 1.1. SVG 1.1 only allows numeric weights at
    /// multiples of 100 in 100..=900 or keywords such as `normal`, so map
    /// FW_DONTCARE to `normal` and snap any other value to the nearest
    /// hundred, clamped into 100..=900.
    fn svg_font_weight(weight: i16) -> String {
        if weight == 0 {
            return "normal".to_owned();
        }

        let snapped = (i32::from(weight) + 50) / 100 * 100;
        format!("{}", snapped.clamp(100, 900))
    }
}

#[derive(Clone, Debug)]
pub struct Stroke {
    /// set true if stroke should not be rendered
    none: bool,
    /// sets the color of the line around an element
    color: crate::parser::ColorRef,
    /// sets the width of the line around an element
    width: f32,
    /// sets the opacity of the line around an element
    opacity: f32,
    /// sets the shape of the end-lines for a line or open path
    line_cap: &'static str,
    /// sets the line to show as a dashed line
    dash_array: Cow<'static, str>,
    /// sets the shape of the corners where two lines meet
    line_join: &'static str,
}

impl Default for Stroke {
    fn default() -> Self {
        Self {
            none: false,
            color: crate::parser::ColorRef::black(),
            width: 1.0,
            opacity: 1_f32,
            line_cap: "butt",
            dash_array: "none".into(),
            line_join: "miter",
        }
    }
}

impl Stroke {
    /// Creates the stroke of a pen, whose width is given in logical units.
    /// `scale` is the size of a logical unit in SVG units.
    pub fn new(v: &crate::parser::Pen, scale: f32) -> Self {
        if v.style.style == crate::parser::PenStyle::PS_NULL {
            return Self { none: true, ..Default::default() };
        }

        let mut stroke = Self::default();

        match v.style.end_cap {
            crate::parser::PenStyle::PS_SOLID => {
                stroke.line_cap = "round";
            }
            crate::parser::PenStyle::PS_ENDCAP_SQUARE => {
                stroke.line_cap = "square";
            }
            _ => {}
        }

        match v.style.line_join {
            crate::parser::PenStyle::PS_SOLID => {
                stroke.line_join = "round";
            }
            crate::parser::PenStyle::PS_JOIN_BEVEL => {
                stroke.line_join = "bevel";
            }
            _ => {}
        }

        // A pen is at least one pixel wide, and one of width 0 is
        // so at any scale.
        let width = (f32::from(v.width.x).abs() * scale).max(1.0);

        // Dash pattern ratios relative to pen width, based on
        // typical Windows GDI behavior:
        //   dash = 4w, dot = w, gap = 2w
        let dash = round_to_hundredths(width * 4.0);
        let dot = round_to_hundredths(width);
        let gap = round_to_hundredths(width * 2.0);

        match v.style.style {
            crate::parser::PenStyle::PS_DASH => {
                stroke.dash_array = format!("{dash} {gap}").into();
            }
            crate::parser::PenStyle::PS_DOT => {
                stroke.dash_array = format!("{dot} {gap}").into();
            }
            crate::parser::PenStyle::PS_ALTERNATE => {
                stroke.dash_array = "1 1".into();
            }
            crate::parser::PenStyle::PS_DASHDOT => {
                stroke.dash_array = format!("{dash} {gap} {dot} {gap}").into();
            }
            crate::parser::PenStyle::PS_DASHDOTDOT => {
                stroke.dash_array =
                    format!("{dash} {gap} {dot} {gap} {dot} {gap}").into();
            }
            _ => {}
        }

        stroke.color = v.color_ref.clone();
        stroke.width = dot;
        stroke
    }
}

impl Stroke {
    pub fn set_props(self, elem: Node) -> Node {
        if self.none {
            return elem.set_string("stroke", "none");
        }

        elem.set_string("stroke", css_color_from_color_ref(&self.color))
            .set_string("stroke-dasharray", self.dash_array)
            .set_string("stroke-linecap", self.line_cap)
            .set_string("stroke-linejoin", self.line_join)
            .set_string("stroke-opacity", format!("{:.02}", self.opacity))
            .set("stroke-width", self.width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{BitmapInfoHeader, BitmapInfoHeaderInfo};

    #[test]
    fn dib_sizes_fit_into_an_i32() {
        for (width, height, expected) in [
            (3, 2, (3, 2)),
            (-3, -2, (3, 2)),
            (i32::MAX, -i32::MAX, (i32::MAX, i32::MAX)),
            (i32::MIN, i32::MIN, (i32::MAX, i32::MAX)),
        ] {
            let header = BitmapInfoHeader::Info(BitmapInfoHeaderInfo {
                header_size: BitmapInfoHeaderInfo::HEADER_SIZE,
                width,
                height,
                planes: 1,
                bit_count: crate::parser::BitCount::BI_BITCOUNT_5,
                compression: crate::parser::Compression::BI_RGB,
                image_size: 0,
                x_pels_per_meter: 0,
                y_pels_per_meter: 0,
                color_used: 0,
                color_important: 0,
            });

            assert_eq!(dib_size(&header), expected, "{width}x{height}");
        }
    }

    #[test]
    fn font_names_and_decorations_are_joined() {
        let font = crate::converter::SelectedGraphicsObject::default().font;

        for (fallback, underline, strike_out, family, styles) in [
            (vec![], false, false, "&apos;A&apos;", vec![]),
            (vec!["B"], true, false, "&apos;A&apos;,&apos;B&apos;", vec![
                "text-decoration: underline;",
            ]),
            (
                vec!["B", "C"],
                false,
                true,
                "&apos;A&apos;,&apos;B&apos;,&apos;C&apos;",
                vec!["text-decoration: line-through;"],
            ),
            (vec![], true, true, "&apos;A&apos;", vec![
                "text-decoration: underline line-through;",
            ]),
        ] {
            let font = crate::parser::Font {
                facename: "A".to_owned(),
                fallback_facename: fallback
                    .into_iter()
                    .map(ToOwned::to_owned)
                    .collect(),
                underline,
                strike_out,
                ..(*font).clone()
            };
            let markup = font
                .set_props(Node::new("text"), &PointS { x: 0, y: 0 }, 1.0)
                .to_string();

            assert!(
                markup.contains(&format!("font-family=\"{family}\"")),
                "{markup}",
            );
            assert_eq!(font.styles(), styles);
        }
    }

    #[test]
    fn font_names_are_css_strings() {
        let font = crate::converter::SelectedGraphicsObject::default().font;

        for (facename, fallback, family) in [
            ("Arial", "", Some("'Arial'")),
            ("", "Arial", Some("'Arial'")),
            ("", "", None),
            ("Dave's", "", Some(r"'Dave\'s'")),
            (r"C:\Fonts\", "Arial", Some(r"'C:\\Fonts\\','Arial'")),
            (r"\'", "", Some(r"'\\\''")),
            ("a\"b,c", "", Some("'a\"b,c'")),
            ("a\r\nb\u{1}", "Symbol", Some("'ab','Symbol'")),
            ("\u{1}", "Arial", Some("'Arial'")),
            ("\u{1F}", "\n", None),
        ] {
            let font = crate::parser::Font {
                facename: facename.to_owned(),
                fallback_facename: vec![fallback.to_owned()],
                ..(*font).clone()
            };
            let actual =
                font.set_props(Node::new("text"), &PointS { x: 0, y: 0 }, 1.0);
            let expected = Node::new("text")
                .set("font-size", 1)
                .set_string("font-weight", "normal");
            let expected = match family {
                Some(family) => expected.set_string("font-family", family),
                None => expected,
            };

            assert_eq!(actual.to_string(), expected.to_string());
        }
    }

    #[test]
    fn svg_font_weight_is_valid_in_svg() {
        for (weight, expected) in [
            // FW_DONTCARE
            (0, "normal"),
            // Multiples of 100
            (400, "400"),
            (700, "700"),
            // Snapped to the nearest hundred
            (349, "300"),
            (350, "400"),
            // Clamped
            (-1, "100"),
            (50, "100"),
            (950, "900"),
            (1000, "900"),
        ] {
            assert_eq!(
                crate::parser::Font::svg_font_weight(weight),
                expected,
                "{weight}"
            );
        }
    }
}
