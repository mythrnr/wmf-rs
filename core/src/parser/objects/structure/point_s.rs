/// The PointS Object defines the x- and y-coordinates of a point.
#[derive(Clone, Debug)]
pub struct PointS {
    /// x (2 bytes): A 16-bit signed integer that defines the horizontal (x)
    /// coordinate of the point.
    pub x: i16,
    /// y (2 bytes): A 16-bit signed integer that defines the vertical (y)
    /// coordinate of the point.
    pub y: i16,
}

impl PointS {
    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip_all,
        err(level = tracing::Level::ERROR, Display),
    ))]
    pub fn parse<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        let mut consumed_bytes: usize = 0;
        let x = crate::parser::records::read_field(buf, &mut consumed_bytes)?;
        let y = crate::parser::records::read_field(buf, &mut consumed_bytes)?;

        Ok((Self { x, y }, consumed_bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_reads_both_coordinates() {
        for (x, y) in [(100_i16, 200_i16), (-50, -100), (0, 0)] {
            let data = [x.to_le_bytes(), y.to_le_bytes()].concat();
            let (point, consumed) = PointS::parse(&mut &data[..]).unwrap();

            assert_eq!((point.x, point.y, consumed), (x, y, 4));
        }
    }

    #[test]
    fn parse_truncated() {
        let data = 100_i16.to_le_bytes();
        let mut reader = &data[..];
        assert!(PointS::parse(&mut reader).is_err());
    }
}
