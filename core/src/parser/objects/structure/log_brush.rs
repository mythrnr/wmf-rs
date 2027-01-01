/// The LogBrush Object defines the style, color, and pattern of a brush. This
/// object is used only in the META_CREATEBRUSHINDIRECT Record to create a Brush
/// Object.
#[derive(Clone, Debug)]
pub enum LogBrush {
    DIBPattern,
    DIBPatternPT,
    Hatched {
        color_ref: crate::parser::ColorRef,
        brush_hatch: crate::parser::HatchStyle,
    },
    Null,
    Pattern,
    Solid {
        color_ref: crate::parser::ColorRef,
    },
}

impl LogBrush {
    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip_all,
        err(level = tracing::Level::ERROR, Display),
    ))]
    pub fn parse<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        use crate::parser::records::discard_bytes;

        const BRUSH_HATCH_SIZE: usize = 2;
        const COLOR_REF_SIZE: usize = size_of::<crate::parser::ColorRef>();
        /// The size of the fields that a brush without a color ignores.
        const IGNORED_FIELDS_SIZE: usize = COLOR_REF_SIZE + BRUSH_HATCH_SIZE;

        let mut consumed_bytes: usize = 0;
        let style = crate::parser::records::read_with(
            buf,
            &mut consumed_bytes,
            crate::parser::BrushStyle::parse,
        )?;
        let v = match style {
            crate::parser::BrushStyle::BS_DIBPATTERN => {
                discard_bytes(buf, &mut consumed_bytes, IGNORED_FIELDS_SIZE)?;

                Self::DIBPattern
            }
            crate::parser::BrushStyle::BS_DIBPATTERNPT => {
                discard_bytes(buf, &mut consumed_bytes, IGNORED_FIELDS_SIZE)?;

                Self::DIBPatternPT
            }
            crate::parser::BrushStyle::BS_HATCHED => {
                let color_ref = crate::parser::records::read_with(
                    buf,
                    &mut consumed_bytes,
                    crate::parser::ColorRef::parse,
                )?;
                let brush_hatch = crate::parser::records::read_with(
                    buf,
                    &mut consumed_bytes,
                    crate::parser::HatchStyle::parse,
                )?;

                Self::Hatched { color_ref, brush_hatch }
            }
            crate::parser::BrushStyle::BS_PATTERN => {
                discard_bytes(buf, &mut consumed_bytes, IGNORED_FIELDS_SIZE)?;

                Self::Pattern
            }
            crate::parser::BrushStyle::BS_SOLID => {
                let color_ref = crate::parser::records::read_with(
                    buf,
                    &mut consumed_bytes,
                    crate::parser::ColorRef::parse,
                )?;
                discard_bytes(buf, &mut consumed_bytes, BRUSH_HATCH_SIZE)?;

                Self::Solid { color_ref }
            }
            crate::parser::BrushStyle::BS_NULL => {
                discard_bytes(buf, &mut consumed_bytes, IGNORED_FIELDS_SIZE)?;

                Self::Null
            }
            v => {
                return Err(crate::parser::ParseError::NotSupported {
                    cause: format!("BrushStyle {v:?}").into(),
                });
            }
        };

        Ok((v, consumed_bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imports::*;

    #[test]
    fn parse_solid() {
        // BrushStyle: BS_SOLID = 0x0000 (u16)
        // ColorRef: 4 bytes (RGB + reserved)
        // Plus 2 trailing bytes consumed by the BS_SOLID branch.
        let mut data = Vec::new();
        data.extend_from_slice(&0x0000_u16.to_le_bytes()); // BS_SOLID
        data.extend_from_slice(&[0x10, 0x20, 0x30, 0x00]); // ColorRef
        data.extend_from_slice(&[0x00, 0x00]); // brush_hatch placeholder
        let mut reader = &data[..];
        let (b, consumed) = LogBrush::parse(&mut reader).unwrap();
        let LogBrush::Solid { color_ref } = b else {
            panic!("expected Solid variant, got {b:?}");
        };
        assert_eq!(color_ref.red, 0x10);
        assert_eq!(color_ref.green, 0x20);
        assert_eq!(color_ref.blue, 0x30);
        assert_eq!(consumed, 8);
    }

    #[test]
    fn parse_null() {
        // BS_NULL = 0x0001 + 6 bytes filler.
        let mut data = Vec::new();
        data.extend_from_slice(&0x0001_u16.to_le_bytes());
        data.extend_from_slice(&[0u8; 6]);
        let mut reader = &data[..];
        let (b, consumed) = LogBrush::parse(&mut reader).unwrap();
        assert!(matches!(b, LogBrush::Null));
        assert_eq!(consumed, 8);
    }

    #[test]
    fn parse_truncated() {
        // Style only, no payload bytes following.
        let data = 0x0000_u16.to_le_bytes();
        let mut reader = &data[..];
        assert!(LogBrush::parse(&mut reader).is_err());
    }

    #[test]
    fn parse_rejects_hatched_brushes_that_are_cut_off() {
        // BrushStyle, ColorRef and BrushHatch
        let data = [2, 0, 0x10, 0x20, 0x30, 0, 5, 0];

        let (_, consumed) = LogBrush::parse(&mut &data[..]).unwrap();
        assert_eq!(consumed, data.len());

        for len in 0..data.len() {
            assert!(
                matches!(
                    LogBrush::parse(&mut &data[..len]),
                    Err(crate::parser::ParseError::FailedReadBuffer { .. }),
                ),
                "{len} bytes",
            );
        }
    }

    #[test]
    fn parse_rejects_undefined_values() {
        for (style, hatch) in [(0x000A_u16, 0x0000_u16), (0x0002, 0x0006)] {
            let data = [style, 0, 0, hatch].map(u16::to_le_bytes).concat();
            let err = LogBrush::parse(&mut &data[..]).unwrap_err();

            assert!(
                matches!(
                    err,
                    crate::parser::ParseError::UnexpectedEnumValue { .. }
                ),
                "style {style}, hatch {hatch}: {err:?}",
            );
        }
    }
}
