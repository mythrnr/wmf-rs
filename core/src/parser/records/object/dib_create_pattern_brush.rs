/// The META_DIBCREATEPATTERNBRUSH Record creates a Brush Object with a pattern
/// specified by a DeviceIndependentBitmap (DIB) Object.
#[derive(Clone, Debug)]
pub struct META_DIBCREATEPATTERNBRUSH {
    /// RecordSize (4 bytes): A 32-bit unsigned integer that defines the number
    /// of WORD structures, defined in [MS-DTYP] section 2.2.61, in the WMF
    /// record.
    pub record_size: crate::parser::RecordSize,
    /// RecordFunction (2 bytes): A 16-bit unsigned integer that defines this
    /// record type. The lower byte MUST match the lower byte of the RecordType
    /// Enumeration table value META_DIBCREATEPATTERNBRUSH.
    pub record_function: u16,
    /// Style (2 bytes): A 16-bit unsigned integer that defines the brush
    /// style. The legal values for this field are defined as follows: if the
    /// value is not BS_PATTERN, BS_DIBPATTERNPT MUST be assumed.
    /// These values are specified in the BrushStyle Enumeration.
    pub style: crate::parser::BrushStyle,
    /// ColorUsage (2 bytes): A 16-bit unsigned integer that defines whether
    /// the Colors field of a DIB Object contains explicit RGB values, or
    /// indexes into a palette.
    ///
    /// If the Style field specifies BS_PATTERN, a ColorUsage value of
    /// DIB_RGB_COLORS MUST be used regardless of the contents of this field.
    ///
    /// If the Style field specified anything but BS_PATTERN, this field MUST
    /// be one of the values in the ColorUsage Enumeration.
    pub color_usage: crate::parser::ColorUsage,
    /// Target (variable): Variable-bit DIB Object data that defines the
    /// pattern to use in the brush.
    pub target: crate::parser::DeviceIndependentBitmap,
}

impl META_DIBCREATEPATTERNBRUSH {
    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip_all,
        fields(
            %record_size,
            record_function = %crate::parser::HexU16(record_function),
        ),
        err(level = tracing::Level::ERROR, Display),
    ))]
    pub fn parse<R: crate::Read>(
        buf: &mut R,
        mut record_size: crate::parser::RecordSize,
        record_function: u16,
    ) -> Result<Self, crate::parser::ParseError> {
        use crate::parser::records::{read_field, read_with};

        crate::parser::records::check_lower_byte_matches(
            record_function,
            crate::parser::RecordType::META_DIBCREATEPATTERNBRUSH,
        )?;

        let style: u16 = read_field(buf, &mut record_size)?;
        let style = match crate::parser::BrushStyle::from_repr(style) {
            Some(v @ crate::parser::BrushStyle::BS_PATTERN) => v,
            _ => crate::parser::BrushStyle::BS_DIBPATTERNPT,
        };
        let color_usage = match Self::implied_color_usage(style) {
            Some(v) => {
                crate::parser::records::discard_bytes(
                    buf,
                    &mut record_size,
                    size_of::<crate::parser::ColorUsage>(),
                )?;

                v
            }
            None => read_with(
                buf,
                &mut record_size,
                crate::parser::ColorUsage::parse,
            )?,
        };
        let target = read_with(buf, &mut record_size, |b| {
            crate::parser::DeviceIndependentBitmap::parse_with_color_usage(
                b,
                color_usage,
            )
        })?;

        crate::parser::records::consume_remaining_bytes(buf, record_size)?;

        Ok(Self { record_size, record_function, style, color_usage, target })
    }
}

impl META_DIBCREATEPATTERNBRUSH {
    /// Returns the brush that this record defines.
    ///
    /// It is a `DIBPatternPT` for BS_PATTERN, too. `Pattern` holds a Bitmap16,
    /// but the Target field of this record is a DIB for every style.
    pub fn create_brush(&self) -> crate::parser::Brush {
        crate::parser::Brush::DIBPatternPT {
            color_usage: Self::implied_color_usage(self.style)
                .unwrap_or(self.color_usage),
            brush_hatch: self.target.clone(),
        }
    }

    /// Returns how the colors are used if `style` decides it, regardless of
    /// the contents of the ColorUsage field.
    fn implied_color_usage(
        style: crate::parser::BrushStyle,
    ) -> Option<crate::parser::ColorUsage> {
        match style {
            crate::parser::BrushStyle::BS_PATTERN => {
                Some(crate::parser::ColorUsage::DIB_RGB_COLORS)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{Brush, records::test_helpers::parse_record_header};

    #[test]
    fn color_usage_depends_on_style() {
        use crate::parser::{
            BrushStyle::{BS_DIBPATTERNPT, BS_HATCHED, BS_PATTERN},
            ColorUsage::{DIB_PAL_COLORS, DIB_RGB_COLORS},
        };

        for (style, usage, expected_style, expected_usage) in [
            (BS_PATTERN, DIB_PAL_COLORS, BS_PATTERN, DIB_RGB_COLORS),
            (BS_PATTERN, DIB_RGB_COLORS, BS_PATTERN, DIB_RGB_COLORS),
            (BS_DIBPATTERNPT, DIB_PAL_COLORS, BS_DIBPATTERNPT, DIB_PAL_COLORS),
            (BS_HATCHED, DIB_RGB_COLORS, BS_DIBPATTERNPT, DIB_RGB_COLORS),
        ] {
            let mut payload = crate::imports::Vec::new();
            payload.extend((style as u16).to_le_bytes());
            payload.extend((usage as u16).to_le_bytes());
            // A bitmap of 1 x 1 pixels with 24 bits
            for value in [12_u16, 0, 1, 1, 1, 24, 0, 0] {
                payload.extend(value.to_le_bytes());
            }

            let data = crate::parser::records::test_helpers::build_record(
                3 + payload.len() as u32 / 2,
                crate::parser::RecordType::META_DIBCREATEPATTERNBRUSH as u16,
                &payload,
            );
            let (rs, rf, mut reader) = parse_record_header(&data);
            let mut record =
                META_DIBCREATEPATTERNBRUSH::parse(&mut reader, rs, rf).unwrap();

            assert_eq!(record.style as u16, expected_style as u16);
            assert_eq!(record.color_usage as u16, expected_usage as u16);

            // The fields are public, so they can disagree.
            record.color_usage = usage;
            let Brush::DIBPatternPT { color_usage, .. } = record.create_brush()
            else {
                panic!("unexpected brush");
            };

            assert_eq!(color_usage as u16, expected_usage as u16);
        }
    }

    #[test]
    fn color_usage_decides_how_the_color_table_is_read() {
        // The 2 entries of the table have 3 bytes for DIB_RGB_COLORS and 2
        // bytes for DIB_PAL_COLORS. DIB_PAL_INDICES has no table.
        for (style, usage, expected) in [
            (0x0003_u16, 0x0000_u16, [6, 7, 8, 9]),
            (0x0003, 0x0001, [6, 7, 8, 9]),
            (0x0003, 0x0003, [6, 7, 8, 9]),
            (0x0006, 0x0000, [6, 7, 8, 9]),
            (0x0006, 0x0001, [4, 5, 6, 7]),
            (0x0006, 0x0002, [0, 1, 2, 3]),
            (0x000A, 0x0000, [6, 7, 8, 9]),
            (0x000A, 0x0001, [4, 5, 6, 7]),
        ] {
            let mut payload = crate::imports::Vec::new();
            payload.extend(style.to_le_bytes());
            payload.extend(usage.to_le_bytes());
            // A bitmap of 1 x 1 pixels with 1 bit
            for value in [12_u16, 0, 1, 1, 1, 1] {
                payload.extend(value.to_le_bytes());
            }
            payload.extend(0..10_u8);

            let data = crate::parser::records::test_helpers::build_record(
                3 + payload.len() as u32 / 2,
                crate::parser::RecordType::META_DIBCREATEPATTERNBRUSH as u16,
                &payload,
            );
            let (rs, rf, mut reader) = parse_record_header(&data);
            let record =
                META_DIBCREATEPATTERNBRUSH::parse(&mut reader, rs, rf).unwrap();

            assert_eq!(
                record.target.bitmap_buffer.a_data, expected,
                "Style {style:#06X}, ColorUsage {usage:#06X}",
            );
        }
    }

    #[test]
    fn parse_truncated() {
        // Ends before and in Style, and before and in ColorUsage.
        for payload in [&[][..], &[0x03], &[0x03, 0x00], &[0x03, 0x00, 0x01]] {
            let data = crate::parser::records::test_helpers::build_record(
                3 + 10,
                crate::parser::RecordType::META_DIBCREATEPATTERNBRUSH as u16,
                payload,
            );
            let (rs, rf, mut reader) = parse_record_header(&data);
            let err = META_DIBCREATEPATTERNBRUSH::parse(&mut reader, rs, rf)
                .unwrap_err();

            assert!(
                matches!(
                    err,
                    crate::parser::ParseError::FailedReadBuffer { .. }
                ),
                "{payload:?}: {err:?}",
            );
        }
    }

    #[test]
    fn undefined_values_are_replaced_or_rejected() {
        use crate::parser::{
            BrushStyle::{BS_DIBPATTERNPT, BS_PATTERN},
            ColorUsage::{DIB_PAL_COLORS, DIB_RGB_COLORS},
        };

        // The smallest and the largest undefined values
        const STYLES: [u16; 2] = [0x000A, 0xFFFF];
        const USAGES: [u16; 2] = [0x0003, 0xFFFF];

        for (style, usage, expected) in [
            (0x0003, USAGES[0], Some((BS_PATTERN, DIB_RGB_COLORS))),
            (0x0003, USAGES[1], Some((BS_PATTERN, DIB_RGB_COLORS))),
            (STYLES[0], 0x0000, Some((BS_DIBPATTERNPT, DIB_RGB_COLORS))),
            (STYLES[1], 0x0001, Some((BS_DIBPATTERNPT, DIB_PAL_COLORS))),
            (0x0000, USAGES[0], None),
            (0x0006, USAGES[0], None),
            (0x0006, USAGES[1], None),
            (STYLES[0], USAGES[0], None),
        ] {
            let mut payload = crate::imports::Vec::new();
            payload.extend(style.to_le_bytes());
            payload.extend(usage.to_le_bytes());
            // A bitmap of 1 x 1 pixels with 24 bits
            for value in [12_u16, 0, 1, 1, 1, 24, 0, 0] {
                payload.extend(value.to_le_bytes());
            }

            let data = crate::parser::records::test_helpers::build_record(
                3 + payload.len() as u32 / 2,
                crate::parser::RecordType::META_DIBCREATEPATTERNBRUSH as u16,
                &payload,
            );
            let (rs, rf, mut reader) = parse_record_header(&data);
            let actual = META_DIBCREATEPATTERNBRUSH::parse(&mut reader, rs, rf)
                .ok()
                .map(|record| (record.style, record.color_usage));

            assert_eq!(
                actual, expected,
                "Style {style:#06X}, ColorUsage {usage:#06X}",
            );
        }
    }
}
