use crate::{converter::LogLimit, imports::*, parser::*};

/// Brushes and regions can hold megabytes of data, so they are shared by
/// everything that uses them.
#[derive(Clone, Debug)]
pub enum GraphicsObject {
    Brush(Arc<Brush>),
    Font(Font),
    /// Without its colors, because nothing is drawn with a palette.
    Palette,
    Pen(Pen),
    Region(Arc<Region>),
    Null,
}

/// The object table of a metafile.
#[derive(Clone, Debug, Default)]
pub struct GraphicsObjects {
    capacity: usize,
    /// Slots whose object was deleted. Keeping them apart makes it possible to
    /// find the lowest free slot without scanning the table.
    freed: BTreeSet<usize>,
    log_limit: LogLimit,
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

        if let Some(slot) = self.slots.get_mut(i)
            && !matches!(slot, GraphicsObject::Null)
        {
            *slot = GraphicsObject::Null;
            self.freed.insert(i);
        }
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
    pub brush: Arc<Brush>,
    pub font: Font,
    pub pen: Pen,
}

impl Default for SelectedGraphicsObject {
    fn default() -> Self {
        SelectedGraphicsObject {
            brush: Arc::new(Brush::Null),
            font: Font {
                height: 12,
                width: 12,
                escapement: 0,
                orientation: 0,
                weight: 0,
                italic: false,
                underline: false,
                strike_out: false,
                charset: CharacterSet::ANSI_CHARSET,
                out_precision: OutPrecision::OUT_DEFAULT_PRECIS,
                clip_precision: ClipPrecision::CLIP_DEFAULT_PRECIS,
                quality: FontQuality::DEFAULT_QUALITY,
                pitch_and_family: PitchAndFamily {
                    family: FamilyFont::FF_DONTCARE,
                    pitch: PitchFont::DEFAULT_PITCH,
                },
                facename: "System".to_owned(),
                fallback_facename: vec!["System".to_owned()],
            },
            pen: Pen {
                style: PenStyleSubsection {
                    style: PenStyle::PS_SOLID,
                    end_cap: PenStyle::PS_ENDCAP_FLAT,
                    line_join: PenStyle::PS_JOIN_MITER,
                    typ: PenStyle::PS_SOLID,
                },
                width: PointS { x: 1, y: 0 },
                color_ref: ColorRef::black(),
            },
        }
    }
}

impl SelectedGraphicsObject {
    pub fn set_brush(&mut self, brush: Arc<Brush>) {
        self.brush = brush;
    }

    pub fn set_font(&mut self, font: Font) {
        self.font = font;
    }

    pub fn set_pen(&mut self, pen: Pen) {
        self.pen = pen;
    }
}
