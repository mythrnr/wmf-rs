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
    /// accepts 1, 4, 8 and 24 bits, because [Windows allows no others]. A
    /// header that is made from a Bitmap16 Object can also have 0, 16 or 32
    /// bits.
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
        use crate::parser::records::{read_field, read_with};

        let mut consumed_bytes: usize = 0;
        let width = read_field(buf, &mut consumed_bytes)?;
        let height = read_field(buf, &mut consumed_bytes)?;
        let planes = read_field(buf, &mut consumed_bytes)?;
        let bit_count = read_with(
            buf,
            &mut consumed_bytes,
            crate::parser::BitCount::parse,
        )?;

        if planes != 0x0001 {
            return Err(crate::parser::ParseError::UnexpectedPattern {
                cause: "The planes field must be 0x01".into(),
            });
        }

        // `Colors::parse` relies on this check: it calls
        // `BitmapInfoHeader::color_used`, which overflows for 32 bits.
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
