use crate::imports::*;

#[derive(Clone, Debug)]
pub struct Node {
    typ: NodeType,
    inner: Vec<Node>,
    attrs: BTreeMap<String, String>,
}

#[derive(Clone, Debug)]
enum NodeType {
    Node(String),
    Text(String),
}

#[allow(clippy::needless_pass_by_value)]
impl Node {
    pub fn new(name: impl ToString) -> Self {
        Self {
            typ: NodeType::Node(name.to_string()),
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

    pub fn add(mut self, node: Node) -> Self {
        if matches!(self.typ, NodeType::Node(_)) {
            self.inner.push(node);
        }

        self
    }

    pub fn set(mut self, name: impl ToString, value: impl ToString) -> Self {
        if matches!(self.typ, NodeType::Node(_)) {
            self.attrs.insert(name.to_string(), value.to_string());
        }

        self
    }

    /// Writes `value` with everything escaped that has a meaning in XML, or
    /// left out if XML does not allow it.
    fn write_escaped(
        f: &mut core::fmt::Formatter<'_>,
        value: &str,
        is_attribute: bool,
    ) -> core::fmt::Result {
        use core::fmt::Write;

        for c in value.chars() {
            match c {
                '&' => f.write_str("&amp;")?,
                '<' => f.write_str("&lt;")?,
                '>' => f.write_str("&gt;")?,
                '"' if is_attribute => f.write_str("&quot;")?,
                '\'' if is_attribute => f.write_str("&apos;")?,
                // XML 1.0 valid chars: #x9 | #xA | #xD |
                // [#x20-#xD7FF] | [#xE000-#xFFFD] |
                // [#x10000-#x10FFFF].
                // Strip control characters that are invalid
                // in XML to prevent malformed SVG output.
                '\x00'..='\x08' | '\x0B' | '\x0C' | '\x0E'..='\x1F' => {}
                _ => {
                    // Strip Unicode noncharacters that are
                    // invalid in XML 1.0: U+FDD0-U+FDEF and
                    // U+xFFFE/U+xFFFF in each plane.
                    let code = c as u32;
                    let is_nonchar = (0xFDD0..=0xFDEF).contains(&code)
                        || (code & 0xFFFE) == 0xFFFE;

                    if !is_nonchar {
                        f.write_char(c)?;
                    }
                }
            }
        }

        Ok(())
    }
}

impl core::fmt::Display for Node {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match &self.typ {
            NodeType::Node(name) => {
                write!(f, "<{name}")?;

                for (k, v) in &self.attrs {
                    write!(f, " {k}=\"")?;
                    Self::write_escaped(f, v, true)?;
                    f.write_str("\"")?;
                }

                write!(f, ">")?;

                for child in &self.inner {
                    write!(f, "{child}")?;
                }

                write!(f, "</{name}>")
            }
            NodeType::Text(value) => Self::write_escaped(f, value, false),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Data(String);

impl Data {
    pub fn new() -> Self {
        Self::default()
    }

    fn push_command(&mut self, cmd: &str, param: impl core::fmt::Display) {
        use core::fmt::Write;

        if !self.0.is_empty() {
            self.0.push(' ');
        }

        self.0.push_str(cmd);
        self.0.push(' ');
        let _ = write!(self.0, "{param}");
    }

    /// <https://www.w3.org/TR/SVG/paths.html#PathDataClosePathCommand>
    pub fn close(mut self) -> Self {
        if !self.0.is_empty() {
            self.0.push(' ');
        }

        self.0.push('Z');
        self
    }

    /// <https://www.w3.org/TR/SVG/paths.html#PathDataEllipticalArcCommands>
    pub fn elliptical_arc_to(mut self, param: impl core::fmt::Display) -> Self {
        self.push_command("A", param);
        self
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

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

impl core::fmt::Display for Data {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}
