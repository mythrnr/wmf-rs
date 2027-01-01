/// The Brush Object defines the style, color, and pattern of a brush. Brush
/// Objects are created by the META_CREATEBRUSHINDIRECT, META_CREATEPATTERNBRUSH
/// and META_DIBCREATEPATTERNBRUSH records.
#[derive(Clone, Debug)]
pub enum Brush {
    DIBPatternPT {
        color_usage: crate::parser::ColorUsage,
        brush_hatch: crate::parser::DeviceIndependentBitmap,
    },
    Hatched {
        color_ref: crate::parser::ColorRef,
        brush_hatch: crate::parser::HatchStyle,
    },
    Null,
    Pattern {
        brush_hatch: crate::parser::Bitmap16,
    },
    Solid {
        color_ref: crate::parser::ColorRef,
    },
}

impl Brush {
    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip_all,
        err(level = tracing::Level::ERROR, Display),
    ))]
    pub fn parse<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        use crate::parser::records::{discard_bytes, read_with};

        /// The size of the ColorRef field, which SHOULD be ignored if the
        /// brush has no color.
        const COLOR_REF_SIZE: usize = size_of::<crate::parser::ColorRef>();
        /// The size of the high-order word of the ColorRef field. If the brush
        /// has a DIB, only the low-order word has a meaning: the ColorUsage.
        const HIGH_ORDER_WORD_SIZE: usize =
            COLOR_REF_SIZE - size_of::<crate::parser::ColorUsage>();

        let mut consumed_bytes: usize = 0;
        let style = read_with(
            buf,
            &mut consumed_bytes,
            crate::parser::BrushStyle::parse,
        )?;
        let v = match style {
            crate::parser::BrushStyle::BS_DIBPATTERNPT => {
                use crate::parser::DeviceIndependentBitmap;

                let color_usage = read_with(
                    buf,
                    &mut consumed_bytes,
                    crate::parser::ColorUsage::parse,
                )?;
                discard_bytes(buf, &mut consumed_bytes, HIGH_ORDER_WORD_SIZE)?;

                let brush_hatch = read_with(buf, &mut consumed_bytes, |b| {
                    DeviceIndependentBitmap::parse_with_color_usage(
                        b,
                        color_usage,
                    )
                })?;

                Self::DIBPatternPT { color_usage, brush_hatch }
            }
            crate::parser::BrushStyle::BS_HATCHED => {
                let color_ref = read_with(
                    buf,
                    &mut consumed_bytes,
                    crate::parser::ColorRef::parse,
                )?;
                let brush_hatch = read_with(
                    buf,
                    &mut consumed_bytes,
                    crate::parser::HatchStyle::parse,
                )?;

                Self::Hatched { color_ref, brush_hatch }
            }
            crate::parser::BrushStyle::BS_PATTERN => {
                discard_bytes(buf, &mut consumed_bytes, COLOR_REF_SIZE)?;

                let brush_hatch = read_with(
                    buf,
                    &mut consumed_bytes,
                    crate::parser::Bitmap16::parse,
                )?;

                Self::Pattern { brush_hatch }
            }
            crate::parser::BrushStyle::BS_SOLID => {
                let color_ref = read_with(
                    buf,
                    &mut consumed_bytes,
                    crate::parser::ColorRef::parse,
                )?;

                Self::Solid { color_ref }
            }
            crate::parser::BrushStyle::BS_NULL => {
                discard_bytes(buf, &mut consumed_bytes, COLOR_REF_SIZE)?;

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
    fn parse_solid_brush() {
        // BS_SOLID = 0x0000 (u16) + ColorRef (4 bytes).
        let mut data = Vec::new();
        data.extend_from_slice(&0x0000_u16.to_le_bytes());
        data.extend_from_slice(&[0x12, 0x34, 0x56, 0x00]);
        let mut reader = &data[..];
        let (b, consumed) = Brush::parse(&mut reader).unwrap();
        let Brush::Solid { color_ref } = b else {
            panic!("expected Solid, got {b:?}");
        };
        assert_eq!(color_ref.red, 0x12);
        assert_eq!(consumed, 6);
    }

    #[test]
    fn parse_null_brush() {
        // BS_NULL = 0x0001 + 4 bytes filler.
        let mut data = Vec::new();
        data.extend_from_slice(&0x0001_u16.to_le_bytes());
        data.extend_from_slice(&[0u8; 4]);
        let mut reader = &data[..];
        let (b, _) = Brush::parse(&mut reader).unwrap();
        assert!(matches!(b, Brush::Null));
    }

    #[test]
    fn parse_hatched_brush() {
        // BS_HATCHED = 0x0002 + ColorRef (4 bytes) + HatchStyle (u16,
        // HS_CROSS = 0x0004).
        let mut data = Vec::new();
        data.extend_from_slice(&0x0002_u16.to_le_bytes());
        data.extend_from_slice(&[0x10, 0x20, 0x30, 0x00]);
        data.extend_from_slice(&0x0004_u16.to_le_bytes());
        let mut reader = &data[..];
        let (b, consumed) = Brush::parse(&mut reader).unwrap();
        let Brush::Hatched { color_ref, brush_hatch } = b else {
            panic!("expected Hatched, got {b:?}");
        };
        let color = [color_ref.red, color_ref.green, color_ref.blue];

        assert_eq!(color, [0x10, 0x20, 0x30]);
        assert_eq!(brush_hatch, crate::parser::HatchStyle::HS_CROSS);
        assert_eq!(consumed, 8);
    }

    #[test]
    fn parse_dib_pattern_brush() {
        for (field, expected) in [
            (0x0000_0000_u32, crate::parser::ColorUsage::DIB_RGB_COLORS),
            (0x0000_0001, crate::parser::ColorUsage::DIB_PAL_COLORS),
            (0x0000_0002, crate::parser::ColorUsage::DIB_PAL_INDICES),
            // The high-order word has no meaning.
            (0x0001_0000, crate::parser::ColorUsage::DIB_RGB_COLORS),
            (0xFFFF_0001, crate::parser::ColorUsage::DIB_PAL_COLORS),
        ] {
            let mut data = Vec::new();
            // BS_DIBPATTERNPT
            data.extend_from_slice(&0x0006_u16.to_le_bytes());
            data.extend_from_slice(&field.to_le_bytes());
            // BitmapCoreHeader of 1 x 1 pixels with 24 bits
            for value in [12_u16, 0, 1, 1, 1, 24] {
                data.extend_from_slice(&value.to_le_bytes());
            }
            data.extend_from_slice(&[0x10, 0x20, 0x30, 0x00]);
            let mut reader = &data[..];
            let (b, consumed) = Brush::parse(&mut reader).unwrap();
            let Brush::DIBPatternPT { color_usage, brush_hatch } = b else {
                panic!("{field:#010X}: expected DIBPatternPT, got {b:?}");
            };
            assert_eq!(color_usage, expected, "{field:#010X}");
            assert_eq!(
                brush_hatch.bitmap_buffer.a_data,
                [0x10, 0x20, 0x30, 0x00],
                "{field:#010X}",
            );
            assert_eq!(consumed, 22, "{field:#010X}");
        }
    }

    #[test]
    fn parse_dib_pattern_brush_with_color_table() {
        // The 2 entries of the table have 3 bytes for DIB_RGB_COLORS and 2
        // bytes for DIB_PAL_COLORS. DIB_PAL_INDICES has no table.
        for (color_usage, expected, expected_size) in [
            (0x0000_u32, [6, 7, 8, 9], 28),
            (0x0001, [4, 5, 6, 7], 26),
            (0x0002, [0, 1, 2, 3], 22),
        ] {
            let mut data = Vec::new();
            // BS_DIBPATTERNPT
            data.extend_from_slice(&0x0006_u16.to_le_bytes());
            data.extend_from_slice(&color_usage.to_le_bytes());
            // BitmapCoreHeader of 1 x 1 pixels with 1 bit
            for value in [12_u16, 0, 1, 1, 1, 1] {
                data.extend_from_slice(&value.to_le_bytes());
            }
            data.extend(0..10_u8);
            let mut reader = &data[..];
            let (b, consumed) = Brush::parse(&mut reader).unwrap();
            let Brush::DIBPatternPT { brush_hatch, .. } = b else {
                panic!("{color_usage}: expected DIBPatternPT, got {b:?}");
            };
            assert_eq!(
                brush_hatch.bitmap_buffer.a_data, expected,
                "{color_usage}",
            );
            assert_eq!(consumed, expected_size, "{color_usage}");
        }
    }

    #[test]
    fn parse_pattern_brush() {
        let mut data = Vec::new();
        data.extend_from_slice(&0x0003_u16.to_le_bytes()); // BS_PATTERN
        data.extend_from_slice(&[0xFF; 4]); // ignored ColorRef
        // Bitmap16 of 1 x 1 pixels with 24 bits: Type, Width, Height,
        // WidthBytes, Planes and BitsPixel
        for value in [0_u16, 1, 1, 4, 0x1801] {
            data.extend_from_slice(&value.to_le_bytes());
        }
        data.extend_from_slice(&[0x10, 0x20, 0x30, 0x00]);
        let mut reader = &data[..];
        let (b, consumed) = Brush::parse(&mut reader).unwrap();
        let Brush::Pattern { brush_hatch } = b else {
            panic!("expected Pattern, got {b:?}");
        };
        assert_eq!((brush_hatch.width, brush_hatch.height), (1, 1));
        assert_eq!(brush_hatch.bits, [0x10, 0x20, 0x30, 0x00]);
        assert_eq!(consumed, 20);
    }

    #[test]
    fn parse_rejects_brushes_that_are_cut_off() {
        // A bitmap of 1 x 1 pixels with 24 bits, as a DIB and as a Bitmap16
        const DIB: [u8; 16] =
            [12, 0, 0, 0, 1, 0, 1, 0, 1, 0, 24, 0, 0x10, 0x20, 0x30, 0];
        const BITMAP16: [u8; 14] =
            [0, 0, 1, 0, 1, 0, 4, 0, 1, 24, 0x10, 0x20, 0x30, 0];

        for (style, content) in [
            (crate::parser::BrushStyle::BS_SOLID, &[][..]),
            (crate::parser::BrushStyle::BS_NULL, &[]),
            (crate::parser::BrushStyle::BS_HATCHED, &[0, 0]),
            (crate::parser::BrushStyle::BS_PATTERN, &BITMAP16),
            (crate::parser::BrushStyle::BS_DIBPATTERNPT, &DIB),
        ] {
            let style_bytes = (style as u16).to_le_bytes();
            let data = [&style_bytes[..], &[0; 4], content].concat();

            let (_, consumed) = Brush::parse(&mut &data[..]).unwrap();
            assert_eq!(consumed, data.len(), "{style:?}");

            for len in 0..data.len() {
                assert!(
                    matches!(
                        Brush::parse(&mut &data[..len]),
                        Err(crate::parser::ParseError::FailedReadBuffer { .. }),
                    ),
                    "{style:?} with {len} bytes",
                );
            }
        }
    }

    #[test]
    fn parse_rejects_unusable_values() {
        for (style, color_usage, expected) in [
            (0x0004_u16, 0x0000_u16, "not supported: BrushStyle BS_INDEXED"),
            (0x0005, 0x0000, "not supported: BrushStyle BS_DIBPATTERN"),
            (0x0007, 0x0000, "not supported: BrushStyle BS_PATTERN8X8"),
            (0x0008, 0x0000, "not supported: BrushStyle BS_DIBPATTERN8X8"),
            (0x0009, 0x0000, "not supported: BrushStyle BS_MONOPATTERN"),
            (0x000A, 0x0000, "unexpected enum value: "),
            (0x0006, 0x0003, "unexpected enum value: "),
        ] {
            let mut data = [style, color_usage].map(u16::to_le_bytes).concat();
            // The high-order word of ColorRef, and a DIB of 1 x 1 pixels with
            // 24 bits
            for value in [0_u16, 12, 0, 1, 1, 1, 24, 0, 0] {
                data.extend_from_slice(&value.to_le_bytes());
            }

            let message = Brush::parse(&mut &data[..]).unwrap_err().to_string();

            assert!(
                message.starts_with(expected),
                "{style:#06X} {color_usage:#06X}: {message}",
            );
        }
    }
}
