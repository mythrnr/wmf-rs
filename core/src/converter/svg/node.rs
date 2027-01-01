use crate::imports::*;

#[derive(Clone, Debug, Default)]
pub struct Data(String);

impl Data {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Data {
    /// <https://www.w3.org/TR/SVG/paths.html#PathDataClosePathCommand>
    pub fn close(mut self) -> Self {
        self.start_command("Z");
        self
    }

    /// <https://www.w3.org/TR/SVG/paths.html#PathDataEllipticalArcCommands>
    pub fn elliptical_arc_to(mut self, param: impl core::fmt::Display) -> Self {
        self.push_command("A", param);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// <https://www.w3.org/TR/SVG/paths.html#PathDataLinetoCommands>
    pub fn line_to(mut self, param: impl core::fmt::Display) -> Self {
        self.push_command("L", param);
        self
    }

    /// <https://www.w3.org/TR/SVG/paths.html#PathDataMovetoCommands>
    pub fn move_to(mut self, param: impl core::fmt::Display) -> Self {
        self.push_command("M", param);
        self
    }

    fn push_command(&mut self, cmd: &str, param: impl core::fmt::Display) {
        use core::fmt::Write;

        self.start_command(cmd);
        self.0.push(' ');
        let _ = write!(self.0, "{param}");
    }

    fn start_command(&mut self, cmd: &str) {
        if !self.0.is_empty() {
            self.0.push(' ');
        }

        self.0.push_str(cmd);
    }
}

impl From<Data> for String {
    fn from(v: Data) -> Self {
        v.0
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    typ: NodeType,
    inner: Vec<Node>,
    attrs: BTreeMap<&'static str, Cow<'static, str>>,
}

#[allow(clippy::needless_pass_by_value)]
impl Node {
    pub fn new(name: &'static str) -> Self {
        Self {
            typ: NodeType::Node(name),
            inner: vec![],
            attrs: BTreeMap::new(),
        }
    }

    pub fn new_text(value: impl ToString) -> Self {
        Self {
            typ: NodeType::Text(value.to_string()),
            inner: vec![],
            attrs: BTreeMap::new(),
        }
    }
}

#[allow(clippy::needless_pass_by_value)]
impl Node {
    pub fn add(mut self, node: Node) -> Self {
        self.inner.push(node);
        self
    }

    pub fn has_attribute(&self, name: &str) -> bool {
        self.attrs.contains_key(name)
    }

    pub fn set(self, name: &'static str, value: impl ToString) -> Self {
        self.set_string(name, value.to_string())
    }

    /// Sets the position and the size to those of `rect`.
    pub fn set_rect(self, rect: &crate::parser::Rect) -> Self {
        let crate::parser::Rect { left, top, right, bottom } = rect;

        self.set("x", left)
            .set("y", top)
            .set("width", i32::from(*right) - i32::from(*left))
            .set("height", i32::from(*bottom) - i32::from(*top))
    }

    /// Like `set`, but takes over an owned value or a fixed one instead of
    /// copying it.
    pub fn set_string(
        mut self,
        name: &'static str,
        value: impl Into<Cow<'static, str>>,
    ) -> Self {
        self.attrs.insert(name, value.into());
        self
    }

    /// Writes `value` as the value of an attribute.
    fn write_attribute_value(
        f: &mut core::fmt::Formatter<'_>,
        value: &str,
    ) -> core::fmt::Result {
        for c in value.chars() {
            match c {
                '"' => f.write_str("&quot;")?,
                '\'' => f.write_str("&apos;")?,
                _ => Self::write_escaped(f, c)?,
            }
        }

        Ok(())
    }

    /// Writes `c`, escaped if it has a meaning in XML everywhere. Leaves it out
    /// if XML does not allow it.
    fn write_escaped(
        f: &mut core::fmt::Formatter<'_>,
        c: char,
    ) -> core::fmt::Result {
        use core::fmt::Write;

        match c {
            '&' => f.write_str("&amp;"),
            '<' => f.write_str("&lt;"),
            '>' => f.write_str("&gt;"),
            // XML 1.0 valid chars: #x9 | #xA | #xD |
            // [#x20-#xD7FF] | [#xE000-#xFFFD] |
            // [#x10000-#x10FFFF].
            // Strip control characters that are invalid
            // in XML to prevent malformed SVG output.
            '\x00'..='\x08' | '\x0B' | '\x0C' | '\x0E'..='\x1F' => Ok(()),
            _ => {
                // Strip Unicode noncharacters that are
                // invalid in XML 1.0: U+FDD0-U+FDEF and
                // U+xFFFE/U+xFFFF in each plane.
                let code = c as u32;
                let is_nonchar = (0xFDD0..=0xFDEF).contains(&code)
                    || (code & 0xFFFE) == 0xFFFE;

                if is_nonchar { Ok(()) } else { f.write_char(c) }
            }
        }
    }
}

impl core::fmt::Display for Node {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match &self.typ {
            NodeType::Node(name) => {
                write!(f, "<{name}")?;

                for (k, v) in &self.attrs {
                    write!(f, " {k}=\"")?;
                    Self::write_attribute_value(f, v)?;
                    f.write_str("\"")?;
                }

                write!(f, ">")?;

                for child in &self.inner {
                    write!(f, "{child}")?;
                }

                write!(f, "</{name}>")
            }
            NodeType::Text(value) => {
                value.chars().try_for_each(|c| Self::write_escaped(f, c))
            }
        }
    }
}

#[derive(Clone, Debug)]
enum NodeType {
    Node(&'static str),
    Text(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    // cspell:ignore FDCF FDEF
    #[test]
    fn values_are_escaped() {
        for (value, attribute, text) in [
            ("a&b<c>d", "a&amp;b&lt;c&gt;d", "a&amp;b&lt;c&gt;d"),
            ("\"'", "&quot;&apos;", "\"'"),
            // Allowed control characters, and those around them
            ("\0\x08\t\n\x0B\x0C\r\x0E\x1F ", "\t\n\r ", "\t\n\r "),
            (
                "\u{FDCF}\u{FDD0}\u{FDEF}\u{FDF0}",
                "\u{FDCF}\u{FDF0}",
                "\u{FDCF}\u{FDF0}",
            ),
            (
                "\u{FFFD}\u{FFFE}\u{FFFF}\u{1FFFE}\u{20000}",
                "\u{FFFD}\u{20000}",
                "\u{FFFD}\u{20000}",
            ),
            ("", "", ""),
        ] {
            let node =
                Node::new("a").set("b", value).add(Node::new_text(value));

            assert_eq!(
                node.to_string(),
                format!("<a b=\"{attribute}\">{text}</a>"),
                "{value:?}",
            );
        }
    }
}
