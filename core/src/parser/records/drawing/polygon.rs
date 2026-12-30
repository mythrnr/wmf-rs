/// The META_POLYGON Record paints a polygon consisting of two or more vertices
/// connected by straight lines. The polygon is outlined by using the pen and
/// filled by using the brush and polygon fill mode that are defined in the
/// playback device context.
#[derive(Clone, Debug)]
pub struct META_POLYGON {
    /// RecordSize (4 bytes): A 32-bit unsigned integer that defines the number
    /// of WORD structures, defined in [MS-DTYP] section 2.2.61, in the WMF
    /// record.
    pub record_size: crate::parser::RecordSize,
    /// RecordFunction (2 bytes): A 16-bit unsigned integer that defines this
    /// WMF record type. The lower byte MUST match the lower byte of the
    /// RecordType Enumeration table value META_POLYGON.
    pub record_function: u16,
    /// NumberOfPoints (2 bytes): A 16-bit signed integer that defines the
    /// number of points in the array. This value must be greater than or equal
    /// to 2.
    pub number_of_points: i16,
    /// aPoints (variable): A NumberOfPoints array of 32-bit PointS Objects, in
    /// logical units.
    pub a_points: crate::imports::Vec<crate::parser::PointS>,
}

impl META_POLYGON {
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
        crate::parser::records::check_lower_byte_matches(
            record_function,
            crate::parser::RecordType::META_POLYGON,
        )?;

        // The spec requires number_of_points >= 2, but real-world
        // WMF files may contain degenerate polygons (0 or 1 points).
        // Treat these as a no-op; only reject negative values.
        let (number_of_points, a_points) =
            super::read_points(buf, &mut record_size)?;

        crate::parser::records::consume_remaining_bytes(buf, record_size)?;

        Ok(Self { record_size, record_function, number_of_points, a_points })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::records::test_helpers::*;

    #[test]
    fn parse_reads_all_points() {
        for points in
            [&[][..], &[(10_i16, 20_i16)], &[(0, 0), (100, 0), (50, 100)]]
        {
            let number_of_points = i16::try_from(points.len()).unwrap();
            let mut payload = number_of_points.to_le_bytes().to_vec();
            for (x, y) in points {
                payload.extend_from_slice(&x.to_le_bytes());
                payload.extend_from_slice(&y.to_le_bytes());
            }
            let data = build_record(
                4 + 2 * points.len() as u32,
                crate::parser::RecordType::META_POLYGON as u16,
                &payload,
            );
            let (rs, rf, mut reader) = parse_record_header(&data);
            let record = META_POLYGON::parse(&mut reader, rs, rf).unwrap();
            let actual: crate::imports::Vec<_> =
                record.a_points.iter().map(|p| (p.x, p.y)).collect();

            assert_eq!(record.number_of_points, number_of_points);
            assert_eq!(actual, points);
        }
    }

    #[test]
    fn parse_rejects_invalid_number_of_points() {
        for (desc, word_count, payload) in [
            ("negative", 4, &[-1_i16][..]),
            ("more than the record has", 10, &[3, 10, 20]),
        ] {
            let payload: crate::imports::Vec<u8> =
                payload.iter().flat_map(|v| v.to_le_bytes()).collect();
            let data = build_record(
                word_count,
                crate::parser::RecordType::META_POLYGON as u16,
                &payload,
            );
            let (rs, rf, mut reader) = parse_record_header(&data);

            assert!(
                META_POLYGON::parse(&mut reader, rs, rf).is_err(),
                "{desc}",
            );
        }
    }
}
