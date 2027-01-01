/// The BitmapCoreHeader Object contains information about the dimensions
/// and color format of a device-independent bitmap (DIB). (Although
/// Windows processes BitmapCoreHeader objects in DIBs, it does not
/// write them to WMF metafiles)
///
/// A DIB is specified by a DeviceIndependentBitmap Object.
#[derive(Clone, Debug)]
pub struct BitmapInfoHeaderCore {
    /// HeaderSize (4 bytes): A 32-bit unsigned integer that defines the
    /// size of this object, in bytes.
    pub header_size: u32,
    /// Width (2 bytes): A 16-bit unsigned integer that defines the width
    /// of the DIB, in pixels.
    pub width: u16,
    /// Height (2 bytes): A 16-bit unsigned integer that defines the height
    /// of the DIB, in pixels.
    pub height: u16,
    /// Planes (2 bytes): A 16-bit unsigned integer that defines the number
    /// of planes for the target device. This value MUST be 0x0001.
    pub planes: u16,
    /// BitCount (2 bytes): A 16-bit unsigned integer that defines the
    /// format of each pixel, and the maximum number of colors in the DIB.
    /// This value MUST be in the BitCount Enumeration.
    ///
    /// MS-WMF allows every value of the enumeration, but the parser only
    /// accepts 1, 4, 8 and 24 bits, because [Windows allows no others].
    ///
    /// [Windows allows no others]: https://learn.microsoft.com/en-us/windows/win32/api/wingdi/ns-wingdi-bitmapcoreheader
    pub bit_count: crate::parser::BitCount,
}

impl BitmapInfoHeaderCore {
    /// The size of the header in bytes, which tells it from the others.
    pub(crate) const HEADER_SIZE: u32 = 0x0000000C;

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip_all,
        err(level = tracing::Level::ERROR, Display),
    ))]
    pub(crate) fn parse<R: crate::Read>(
        buf: &mut R,
        header_size: u32,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        use crate::parser::records::read_field;

        let mut consumed_bytes: usize = 0;
        let width = read_field(buf, &mut consumed_bytes)?;
        let height = read_field(buf, &mut consumed_bytes)?;
        let planes = read_field(buf, &mut consumed_bytes)?;
        let bit_count = crate::parser::records::read_with(
            buf,
            &mut consumed_bytes,
            crate::parser::BitCount::parse,
        )?;

        crate::parser::ParseError::expect_eq("planes", planes, 0x0001)?;

        if !matches!(
            bit_count,
            crate::parser::BitCount::BI_BITCOUNT_1
                | crate::parser::BitCount::BI_BITCOUNT_2
                | crate::parser::BitCount::BI_BITCOUNT_3
                | crate::parser::BitCount::BI_BITCOUNT_5
        ) {
            return Err(crate::parser::ParseError::UnexpectedEnumValue {
                cause: format!(
                    "Invalid BitCount `{}` as Core type.",
                    u16::from(bit_count)
                )
                .into(),
            });
        }

        Ok((
            Self { header_size, width, height, planes, bit_count },
            consumed_bytes,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(
        planes: u16,
        bit_count: u16,
    ) -> Result<(BitmapInfoHeaderCore, usize), crate::parser::ParseError> {
        // Width, Height, Planes, BitCount
        let fields = [2, 3, planes, bit_count].map(u16::to_le_bytes);

        BitmapInfoHeaderCore::parse(&mut &fields.concat()[..], 12)
    }

    #[test]
    fn parse_accepts_the_bit_counts_of_windows() {
        for (bit_count, is_valid) in [
            (0, false),
            (1, true),
            (2, false),
            (4, true),
            (8, true),
            (16, false),
            (24, true),
            (32, false),
        ] {
            let result = parse(1, bit_count);

            assert_eq!(result.is_ok(), is_valid, "{bit_count} bits");

            if let Ok((header, consumed)) = result {
                assert_eq!(u16::from(header.bit_count), bit_count);
                assert_eq!((header.width, header.height), (2, 3));
                assert_eq!(consumed, 8);
            }
        }
    }

    #[test]
    fn parse_rejects_other_numbers_of_planes() {
        // A BitCount of 16 is invalid, too, but checked later.
        for (planes, bit_count) in [(0, 1), (2, 1), (u16::MAX, 1), (0, 16)] {
            let err = parse(planes, bit_count).unwrap_err();

            assert!(
                matches!(err, crate::parser::ParseError::MismatchedField {
                    field: "planes",
                    ..
                }),
                "{planes} planes, {bit_count} bits: {err:?}",
            );
        }
    }
}
