use crate::imports::*;

/// The PolyPolygon Object defines a series of closed polygons.
#[derive(Clone, Debug)]
pub struct PolyPolygon {
    /// NumberOfPolygons (2 bytes): A 16-bit unsigned integer that defines the
    /// number of polygons in the object.
    pub number_of_polygons: u16,
    /// aPointsPerPolygon (variable): A NumberOfPolygons array of 16-bit
    /// unsigned integers that define the number of points for each polygon in
    /// the object.
    pub a_points_per_polygon: Vec<u16>,
    /// aPoints (variable): An array of PointS values that define the
    /// coordinates of the polygons. The length of the array is equal to the
    /// sum of all 16-bit integers in the aPointsPerPolygon array.
    pub a_points: Vec<crate::parser::PointS>,
}

impl PolyPolygon {
    /// Upper bound for the total number of points a single PolyPolygon may
    /// contain, which is what fits into the largest record.
    const MAX_TOTAL_POINTS: u32 = crate::parser::RecordSize::MAX_RECORD_WORDS
        * size_of::<u16>() as u32
        / size_of::<crate::parser::PointS>() as u32;

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip_all,
        err(level = tracing::Level::ERROR, Display),
    ))]
    pub fn parse<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        use crate::parser::records::read_field;

        // The number of points comes from the file and can claim megabytes
        // that never follow, so only this many are reserved before reading.
        const MAX_INITIAL_CAPACITY: usize = 16 * 1024;

        let mut consumed_bytes: usize = 0;
        let number_of_polygons = read_field(buf, &mut consumed_bytes)?;
        let mut number_of_points: u32 = 0;
        let mut a_points_per_polygon =
            Vec::with_capacity(number_of_polygons as usize);

        for _ in 0..number_of_polygons {
            let v = read_field(buf, &mut consumed_bytes)?;

            // Cannot overflow, because u16::MAX * u16::MAX fits in u32.
            number_of_points += u32::from(v);
            a_points_per_polygon.push(v);
        }

        crate::parser::ParseError::expect_le(
            "number_of_points",
            number_of_points,
            Self::MAX_TOTAL_POINTS,
        )?;

        let mut a_points = Vec::with_capacity(
            (number_of_points as usize).min(MAX_INITIAL_CAPACITY),
        );

        for _ in 0..number_of_points {
            let v = crate::parser::records::read_with(
                buf,
                &mut consumed_bytes,
                crate::parser::PointS::parse,
            )?;
            a_points.push(v);
        }

        Ok((
            Self { number_of_polygons, a_points_per_polygon, a_points },
            consumed_bytes,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_two_triangles() {
        let mut data = Vec::new();
        data.extend_from_slice(&2_u16.to_le_bytes());
        data.extend_from_slice(&3_u16.to_le_bytes());
        data.extend_from_slice(&3_u16.to_le_bytes());
        for i in 0..6_i16 {
            data.extend_from_slice(&i.to_le_bytes());
            data.extend_from_slice(&(i * 10).to_le_bytes());
        }
        let mut reader = &data[..];
        let (poly, _) = PolyPolygon::parse(&mut reader).unwrap();
        assert_eq!(poly.number_of_polygons, 2);
        assert_eq!(poly.a_points_per_polygon, vec![3, 3]);
        assert_eq!(poly.a_points.len(), 6);
    }

    #[test]
    fn parse_total_point_count_exceeds_max_is_rejected_before_alloc() {
        // Construct a polygon set whose total point count exceeds
        // PolyPolygon::MAX_TOTAL_POINTS, and verify the parser rejects it
        // on the bound check rather than attempting the `a_points` alloc.
        let polygon_count: u16 =
            (PolyPolygon::MAX_TOTAL_POINTS / u32::from(u16::MAX) + 1) as u16;
        let mut data = Vec::new();
        data.extend_from_slice(&polygon_count.to_le_bytes());
        for _ in 0..polygon_count {
            data.extend_from_slice(&u16::MAX.to_le_bytes());
        }
        let mut reader = &data[..];
        let err = PolyPolygon::parse(&mut reader).expect_err(
            "total point count above MAX_TOTAL_POINTS must be rejected",
        );
        assert!(matches!(err, crate::parser::ParseError::FieldOutOfRange {
            field: "number_of_points",
            ..
        }));
    }

    #[test]
    fn parse_fails_if_data_is_missing() {
        for (desc, data) in [
            // The sum exceeds a u16.
            ("no points", &[3_u16, 30000, 30000, 30000][..]),
            ("2 polygons without a number of points", &[3, 3]),
            ("2 of 5 points", &[1, 5, 0, 0, 10, 10]),
        ] {
            let data: Vec<u8> =
                data.iter().flat_map(|v| v.to_le_bytes()).collect();

            assert!(PolyPolygon::parse(&mut &data[..]).is_err(), "{desc}");
        }
    }
}
