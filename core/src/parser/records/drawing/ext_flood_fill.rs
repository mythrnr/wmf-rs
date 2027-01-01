/// The META_EXTFLOODFILL Record fills an area with the brush that is defined in
/// the playback device context.
#[derive(Clone, Debug)]
pub struct META_EXTFLOODFILL {
    /// RecordSize (4 bytes): A 32-bit unsigned integer that defines the number
    /// of WORD structures, defined in [MS-DTYP] section 2.2.61, in the WMF
    /// record.
    pub record_size: crate::parser::RecordSize,
    /// RecordFunction (2 bytes): A 16-bit unsigned integer that defines this
    /// WMF record type. The lower byte MUST match the lower byte of the
    /// RecordType Enumeration table value META_EXTFLOODFILL.
    pub record_function: u16,
    /// Mode (2 bytes): A 16-bit unsigned integer that defines the fill
    /// operation to be performed. This member MUST be one of the values in the
    /// FloodFill Enumeration table.
    pub mode: crate::parser::FloodFill,
    /// ColorRef (4 bytes): A 32-bit ColorRef Object that defines the color
    /// value.
    pub color_ref: crate::parser::ColorRef,
    /// Y (2 bytes): A 16-bit signed integer that defines the y-coordinate, in
    /// logical units, of the point to be set.
    pub y: i16,
    /// X (2 bytes): A 16-bit signed integer that defines the x-coordinate, in
    /// logical units, of the point to be set.
    pub x: i16,
}

impl META_EXTFLOODFILL {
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
            crate::parser::RecordType::META_EXTFLOODFILL,
        )?;

        let mode =
            read_with(buf, &mut record_size, crate::parser::FloodFill::parse)?;
        let color_ref =
            read_with(buf, &mut record_size, crate::parser::ColorRef::parse)?;
        let y = crate::parser::records::read_field(buf, &mut record_size)?;
        let x = crate::parser::records::read_field(buf, &mut record_size)?;

        crate::parser::records::consume_remaining_bytes(buf, record_size)?;

        Ok(Self { record_size, record_function, mode, color_ref, y, x })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::records::test_helpers::*;

    #[test]
    fn parse_ok() {
        for (mode, [red, green, blue], y, x) in [
            (
                crate::parser::FloodFill::FLOODFILLBORDER,
                [0x11, 0x22, 0x33],
                50_i16,
                100_i16,
            ),
            (
                crate::parser::FloodFill::FLOODFILLSURFACE,
                [0xFF, 0x00, 0x80],
                -1,
                i16::MIN,
            ),
        ] {
            let mut payload = crate::imports::Vec::new();
            payload.extend_from_slice(&(mode as u16).to_le_bytes());
            payload.extend_from_slice(&[red, green, blue, 0]);
            payload.extend_from_slice(&y.to_le_bytes());
            payload.extend_from_slice(&x.to_le_bytes());
            let data = build_record(
                8,
                crate::parser::RecordType::META_EXTFLOODFILL as u16,
                &payload,
            );
            let (rs, rf, mut reader) = parse_record_header(&data);
            let record = META_EXTFLOODFILL::parse(&mut reader, rs, rf).unwrap();

            assert_eq!(record.mode, mode);
            assert_eq!(record.color_ref.red, red);
            assert_eq!(record.color_ref.green, green);
            assert_eq!(record.color_ref.blue, blue);
            assert_eq!(record.y, y);
            assert_eq!(record.x, x);
            assert!(reader.is_empty());
        }
    }

    #[test]
    fn parse_without_x() {
        let data = build_record(
            7,
            crate::parser::RecordType::META_EXTFLOODFILL as u16,
            &[0; 8],
        );
        let (rs, rf, mut reader) = parse_record_header(&data);
        assert!(META_EXTFLOODFILL::parse(&mut reader, rs, rf).is_err());
    }
}
