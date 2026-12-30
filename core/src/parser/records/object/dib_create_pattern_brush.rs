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
        use crate::parser::records::read_with;

        crate::parser::records::check_lower_byte_matches(
            record_function,
            crate::parser::RecordType::META_DIBCREATEPATTERNBRUSH,
        )?;

        let mut style =
            read_with(buf, &mut record_size, crate::parser::BrushStyle::parse)?;
        let color_usage = Self::effective_color_usage(
            style,
            read_with(buf, &mut record_size, crate::parser::ColorUsage::parse)?,
        );

        if !matches!(style, crate::parser::BrushStyle::BS_PATTERN) {
            style = crate::parser::BrushStyle::BS_DIBPATTERNPT;
        }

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
    pub fn create_brush(&self) -> crate::parser::Brush {
        crate::parser::Brush::DIBPatternPT {
            color_usage: Self::effective_color_usage(
                self.style,
                self.color_usage,
            ),
            brush_hatch: self.target.clone(),
        }
    }

    /// Returns how the colors are used, which the ColorUsage field does not
    /// decide for BS_PATTERN.
    fn effective_color_usage(
        style: crate::parser::BrushStyle,
        color_usage: crate::parser::ColorUsage,
    ) -> crate::parser::ColorUsage {
        match style {
            crate::parser::BrushStyle::BS_PATTERN => {
                crate::parser::ColorUsage::DIB_RGB_COLORS
            }
            _ => color_usage,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{
        Brush, BrushStyle, ColorUsage, RecordType,
        records::test_helpers::{build_record, parse_record_header},
    };

    #[test]
    fn color_usage_depends_on_style() {
        use BrushStyle::{BS_DIBPATTERNPT, BS_HATCHED, BS_PATTERN};
        use ColorUsage::{DIB_PAL_COLORS, DIB_RGB_COLORS};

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

            let data = build_record(
                3 + payload.len() as u32 / 2,
                RecordType::META_DIBCREATEPATTERNBRUSH as u16,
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
}
