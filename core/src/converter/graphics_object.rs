use crate::imports::*;

/// Brushes, palettes and regions can hold much data, and fonts own strings, so
/// they are shared by everything that uses them.
#[derive(Clone, Debug)]
pub enum GraphicsObject {
    Brush(Arc<crate::parser::Brush>),
    Font(Arc<crate::parser::Font>),
    Null,
    Palette(Arc<crate::converter::SharedPalette>),
    Pen(crate::parser::Pen),
    Region(Arc<crate::parser::Region>),
}

/// The object table of a metafile.
#[derive(Clone, Debug, Default)]
pub struct GraphicsObjects {
    capacity: usize,
    /// Slots whose object was deleted. Keeping them apart makes it possible to
    /// find the lowest free slot without scanning the table.
    freed: BTreeSet<usize>,
    log_limit: crate::converter::log_limit::LogLimit,
    /// The slots used so far. The others are not stored, because the header
    /// can ask for 65535 of them without defining a single object.
    slots: Vec<GraphicsObject>,
}

impl GraphicsObjects {
    pub fn new(capacity: usize) -> Self {
        Self { capacity, ..Self::default() }
    }
}

impl GraphicsObjects {
    pub fn delete(&mut self, i: usize) {
        if i >= self.capacity {
            if self.log_limit.allow() {
                warn!(
                    index = i,
                    capacity = self.capacity,
                    "object table index out of bounds on delete",
                );
            }

            return;
        }

        let Some(slot) = self
            .slots
            .get_mut(i)
            .filter(|slot| !matches!(slot, GraphicsObject::Null))
        else {
            return;
        };

        *slot = GraphicsObject::Null;
        self.freed.insert(i);
    }

    pub fn get(&mut self, i: usize) -> &GraphicsObject {
        if i >= self.capacity && self.log_limit.allow() {
            warn!(
                index = i,
                capacity = self.capacity,
                "object table index out of bounds on get",
            );
        }

        self.slots.get(i).unwrap_or(&GraphicsObject::Null)
    }

    pub fn push(&mut self, g: GraphicsObject) {
        if let Some(i) = self.freed.pop_first() {
            self.slots[i] = g;
        } else if self.slots.len() < self.capacity {
            self.slots.push(g);
        } else if self.log_limit.allow() {
            warn!(
                capacity = self.capacity,
                "object table is full, ignoring push",
            );
        }
    }
}

#[derive(Clone, Debug)]
pub struct SelectedGraphicsObject {
    pub brush: Arc<crate::parser::Brush>,
    pub font: Arc<crate::parser::Font>,
    pub palette: Option<Arc<crate::converter::SharedPalette>>,
    pub pen: crate::parser::Pen,
}

impl Default for SelectedGraphicsObject {
    fn default() -> Self {
        SelectedGraphicsObject {
            brush: Arc::new(crate::parser::Brush::Null),
            font: Arc::new(crate::parser::Font {
                height: 12,
                width: 12,
                escapement: 0,
                orientation: 0,
                weight: 0,
                italic: false,
                underline: false,
                strike_out: false,
                charset: crate::parser::CharacterSet::ANSI_CHARSET,
                out_precision: crate::parser::OutPrecision::OUT_DEFAULT_PRECIS,
                clip_precision: BTreeSet::from([
                    crate::parser::ClipPrecision::CLIP_DEFAULT_PRECIS,
                ]),
                quality: crate::parser::FontQuality::DEFAULT_QUALITY,
                pitch_and_family: crate::parser::PitchAndFamily {
                    family: crate::parser::FamilyFont::FF_DONTCARE,
                    pitch: crate::parser::PitchFont::DEFAULT_PITCH,
                },
                facename: "System".to_owned(),
                fallback_facename: vec![],
            }),
            palette: None,
            pen: crate::parser::Pen {
                style: crate::parser::PenStyleSubsection {
                    style: crate::parser::PenStyle::PS_SOLID,
                    end_cap: crate::parser::PenStyle::PS_ENDCAP_FLAT,
                    line_join: crate::parser::PenStyle::PS_JOIN_MITER,
                    typ: crate::parser::PenStyle::PS_SOLID,
                },
                // Like the stock pen of GDI, which is one pixel wide at any
                // scale
                width: crate::parser::PointS { x: 0, y: 0 },
                color_ref: crate::parser::ColorRef::black(),
            },
        }
    }
}

impl SelectedGraphicsObject {
    pub fn set_brush(&mut self, brush: Arc<crate::parser::Brush>) {
        self.brush = brush;
    }

    pub fn set_font(&mut self, font: Arc<crate::parser::Font>) {
        self.font = font;
    }

    pub fn set_palette(
        &mut self,
        palette: Arc<crate::converter::SharedPalette>,
    ) {
        self.palette = palette.into();
    }

    pub fn set_pen(&mut self, pen: crate::parser::Pen) {
        self.pen = pen;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn default_font_has_a_single_name() {
        let font = super::SelectedGraphicsObject::default().font;

        assert_eq!(font.facename, "System");
        assert!(font.fallback_facename.is_empty());
    }

    /// Like a font from a file that has no flag set.
    #[test]
    fn default_font_has_the_default_clip_precision() {
        let font = super::SelectedGraphicsObject::default().font;

        assert_eq!(
            font.clip_precision,
            crate::imports::BTreeSet::from([
                crate::parser::ClipPrecision::CLIP_DEFAULT_PRECIS,
            ]),
        );
    }
}
