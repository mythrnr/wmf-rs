/// The META_CREATEBRUSHINDIRECT Record creates a Brush Object from a LogBrush
/// Object.
#[derive(Clone, Debug)]
pub struct META_CREATEBRUSHINDIRECT {
    /// RecordSize (4 bytes): A 32-bit unsigned integer that defines the number
    /// of WORD structures, defined in [MS-DTYP] section 2.2.61, in the WMF
    /// record.
    pub record_size: crate::parser::RecordSize,
    /// RecordFunction (2 bytes): A 16-bit unsigned integer that defines this
    /// WMF record type. The lower byte MUST match the lower byte of the
    /// RecordType Enumeration table value META_CREATEBRUSHINDIRECT.
    pub record_function: u16,
    /// LogBrush (8 bytes): LogBrush Object data that defines the brush to
    /// create. The BrushStyle field specified in the LogBrush Object SHOULD be
    /// BS_SOLID, BS_NULL, or BS_HATCHED; otherwise, a default Brush Object MAY
    /// be created. See the following table for details.
    pub log_brush: crate::parser::LogBrush,
}

impl META_CREATEBRUSHINDIRECT {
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
            crate::parser::RecordType::META_CREATEBRUSHINDIRECT,
        )?;

        let log_brush =
            read_with(buf, &mut record_size, crate::parser::LogBrush::parse)?;

        crate::parser::records::consume_remaining_bytes(buf, record_size)?;

        Ok(Self { record_size, record_function, log_brush })
    }
}

impl META_CREATEBRUSHINDIRECT {
    pub fn create_brush(&self) -> crate::parser::Brush {
        match self.log_brush.clone() {
            crate::parser::LogBrush::Hatched { color_ref, brush_hatch } => {
                crate::parser::Brush::Hatched { color_ref, brush_hatch }
            }
            crate::parser::LogBrush::Solid { color_ref } => {
                crate::parser::Brush::Solid { color_ref }
            }
            crate::parser::LogBrush::Null => crate::parser::Brush::Null,
            _ => crate::parser::Brush::Solid {
                color_ref: crate::parser::ColorRef::black(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::{Brush, ColorRef, LogBrush};

    #[test]
    fn create_brush_falls_back_to_black() {
        let color_ref = || ColorRef { red: 1, green: 2, blue: 3, reserved: 0 };
        let create = |log_brush| {
            META_CREATEBRUSHINDIRECT {
                record_size: crate::parser::RecordSize::from_raw(0),
                record_function: 0,
                log_brush,
            }
            .create_brush()
        };
        let is_solid = |brush, rgb| match brush {
            Brush::Solid { color_ref: c } => (c.red, c.green, c.blue) == rgb,
            _ => false,
        };

        for (log_brush, rgb) in [
            (LogBrush::DIBPattern, (0, 0, 0)),
            (LogBrush::DIBPatternPT, (0, 0, 0)),
            (LogBrush::Pattern, (0, 0, 0)),
            (LogBrush::Solid { color_ref: color_ref() }, (1, 2, 3)),
        ] {
            assert!(is_solid(create(log_brush), rgb));
        }

        assert!(matches!(create(LogBrush::Null), Brush::Null));
        assert!(matches!(
            create(LogBrush::Hatched {
                color_ref: color_ref(),
                brush_hatch: crate::parser::HatchStyle::HS_CROSS,
            }),
            Brush::Hatched {
                color_ref: ColorRef { red: 1, green: 2, blue: 3, .. },
                brush_hatch: crate::parser::HatchStyle::HS_CROSS,
            },
        ));
    }
}
