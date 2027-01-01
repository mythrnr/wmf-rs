mod core;
mod info;
mod v4;
mod v5;

pub use self::{core::*, info::*, v4::*, v5::*};

/// The header of a device-independent bitmap (DIB).
///
/// Its HeaderSize tells which one it is. A size between those of two headers
/// stands for the larger one. It is read as if the fields that it lacks were 0.
#[derive(Clone, Debug)]
pub enum BitmapInfoHeader {
    Core(BitmapInfoHeaderCore),
    Info(BitmapInfoHeaderInfo),
    V4(BitmapInfoHeaderV4),
    V5(BitmapInfoHeaderV5),
}

impl BitmapInfoHeader {
    pub fn parse<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        const INFO_MIN_SIZE: u32 = BitmapInfoHeaderCore::HEADER_SIZE + 1;
        const V4_MIN_SIZE: u32 = BitmapInfoHeaderInfo::HEADER_SIZE + 1;
        const V5_MIN_SIZE: u32 = BitmapInfoHeaderV4::HEADER_SIZE + 1;
        const MAX_SIZE: u32 = BitmapInfoHeaderV5::HEADER_SIZE;
        /// The bytes of ColorSpaceType in a header that has this field. No
        /// value of it is valid if it is cut off, apart from 0.
        const COLOR_SPACE_TYPE: ::core::ops::Range<usize> = 56..60;

        let mut consumed_bytes: usize = 0;
        let header_size: u32 =
            crate::parser::records::read_field(buf, &mut consumed_bytes)?;

        if !(BitmapInfoHeaderCore::HEADER_SIZE..=MAX_SIZE)
            .contains(&header_size)
        {
            return Err(crate::parser::ParseError::UnexpectedPattern {
                cause: format!(
                    "The header_size `{header_size:#10X}` field is not match \
                     as any BitmapInfoHeader format"
                )
                .into(),
            });
        }

        // The fields that the header lacks stay 0.
        let mut bytes = [0; MAX_SIZE as usize];
        let fields_start = consumed_bytes;
        crate::parser::records::read_with(buf, &mut consumed_bytes, |b| {
            let fields = &mut bytes[fields_start..header_size as usize];
            crate::parser::read_exact(b, fields)?;
            Ok(((), fields.len()))
        })?;

        // The other fields are valid with the bytes that they have.
        if COLOR_SPACE_TYPE.contains(&(header_size as usize)) {
            bytes[COLOR_SPACE_TYPE].fill(0);
        }

        let buf = &mut &bytes[fields_start..];
        let header = match header_size {
            ..INFO_MIN_SIZE => {
                Self::Core(BitmapInfoHeaderCore::parse(buf, header_size)?.0)
            }
            INFO_MIN_SIZE..V4_MIN_SIZE => {
                Self::Info(BitmapInfoHeaderInfo::parse(buf, header_size)?.0)
            }
            V4_MIN_SIZE..V5_MIN_SIZE => {
                Self::V4(BitmapInfoHeaderV4::parse(buf, header_size)?.0)
            }
            V5_MIN_SIZE.. => {
                Self::V5(BitmapInfoHeaderV5::parse(buf, header_size)?.0)
            }
        };

        Ok((header, consumed_bytes))
    }
}

impl BitmapInfoHeader {
    pub fn bit_count(&self) -> crate::parser::BitCount {
        match self {
            Self::Core(BitmapInfoHeaderCore { bit_count, .. })
            | Self::Info(BitmapInfoHeaderInfo { bit_count, .. })
            | Self::V4(BitmapInfoHeaderV4 { bit_count, .. })
            | Self::V5(BitmapInfoHeaderV5 { bit_count, .. }) => *bit_count,
        }
    }

    /// Returns the number of entries in the color table.
    ///
    /// For indexed colors, a ColorUsed value of zero or above the maximum for
    /// the BitCount value stands for that maximum. A BitmapCoreHeader, which
    /// has no ColorUsed, only has a color table for indexed colors.
    pub fn color_used(&self) -> u32 {
        let color_used = match self {
            Self::Core(_) => 0,
            Self::Info(BitmapInfoHeaderInfo { color_used, .. })
            | Self::V4(BitmapInfoHeaderV4 { color_used, .. })
            | Self::V5(BitmapInfoHeaderV5 { color_used, .. }) => *color_used,
        };
        let max = match self.bit_count() {
            crate::parser::BitCount::BI_BITCOUNT_1 => 2,
            crate::parser::BitCount::BI_BITCOUNT_2 => 16,
            crate::parser::BitCount::BI_BITCOUNT_3 => 256,
            _ => return color_used,
        };

        if color_used == 0 { max } else { max.min(color_used) }
    }

    pub fn header_size(&self) -> u32 {
        match self {
            Self::Core(BitmapInfoHeaderCore { header_size, .. })
            | Self::Info(BitmapInfoHeaderInfo { header_size, .. })
            | Self::V4(BitmapInfoHeaderV4 { header_size, .. })
            | Self::V5(BitmapInfoHeaderV5 { header_size, .. }) => *header_size,
        }
    }

    pub fn height(&self) -> usize {
        match self {
            Self::Core(BitmapInfoHeaderCore { height, .. }) => {
                usize::from(*height)
            }
            // Use absolute value for negative height (top-down DIB)
            Self::Info(BitmapInfoHeaderInfo { height, .. })
            | Self::V4(BitmapInfoHeaderV4 { height, .. })
            | Self::V5(BitmapInfoHeaderV5 { height, .. }) => {
                height.unsigned_abs() as usize
            }
        }
    }

    /// Returns whether the rows are stored from the top down.
    #[cfg(feature = "svg")]
    pub(crate) fn is_top_down(&self) -> bool {
        match self {
            Self::Core(_) => false,
            Self::Info(BitmapInfoHeaderInfo { height, .. })
            | Self::V4(BitmapInfoHeaderV4 { height, .. })
            | Self::V5(BitmapInfoHeaderV5 { height, .. }) => *height < 0,
        }
    }

    pub fn size(&self) -> usize {
        let size = match self {
            Self::Core(BitmapInfoHeaderCore {
                width,
                height,
                planes,
                bit_count,
                ..
            }) => Self::uncompressed_size(
                u32::from(*width),
                u32::from(*height),
                *planes,
                *bit_count,
            ),
            Self::Info(BitmapInfoHeaderInfo {
                width,
                height,
                planes,
                bit_count,
                image_size,
                compression,
                ..
            })
            | Self::V4(BitmapInfoHeaderV4 {
                width,
                height,
                planes,
                bit_count,
                image_size,
                compression,
                ..
            })
            | Self::V5(BitmapInfoHeaderV5 {
                width,
                height,
                planes,
                bit_count,
                image_size,
                compression,
                ..
            }) => match compression {
                crate::parser::Compression::BI_RGB
                | crate::parser::Compression::BI_BITFIELDS
                | crate::parser::Compression::BI_CMYK => {
                    Self::uncompressed_size(
                        *width as u32,
                        height.unsigned_abs(),
                        *planes,
                        *bit_count,
                    )
                }
                _ => *image_size,
            },
        };

        size as usize
    }

    /// Returns the size of the pixel data in bytes. Each row is padded to a
    /// multiple of 32 bits.
    fn uncompressed_size(
        width: u32,
        height: u32,
        planes: u16,
        bit_count: crate::parser::BitCount,
    ) -> u32 {
        const ROW_ALIGNMENT_BITS: u32 = 32;

        let bits_per_row = width
            .saturating_mul(u32::from(planes))
            .saturating_mul(bit_count as u32);
        let padded_bits_per_row = bits_per_row
            .saturating_add(ROW_ALIGNMENT_BITS - 1)
            & !(ROW_ALIGNMENT_BITS - 1);

        (padded_bits_per_row / u8::BITS).saturating_mul(height)
    }

    pub fn width(&self) -> usize {
        match self {
            Self::Core(BitmapInfoHeaderCore { width, .. }) => {
                usize::from(*width)
            }
            Self::Info(BitmapInfoHeaderInfo { width, .. })
            | Self::V4(BitmapInfoHeaderV4 { width, .. })
            | Self::V5(BitmapInfoHeaderV5 { width, .. }) => {
                width.unsigned_abs() as usize
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        imports::*,
        parser::{BitCount, Compression},
    };

    fn core(width: u16, height: u16, bit_count: BitCount) -> BitmapInfoHeader {
        BitmapInfoHeader::Core(BitmapInfoHeaderCore {
            header_size: 12,
            width,
            height,
            planes: 1,
            bit_count,
        })
    }

    /// The fields that every header after BitmapCoreHeader begins with,
    /// followed by zeros.
    fn payload(
        header_size: u32,
        [width, height]: [i32; 2],
        bit_count: BitCount,
        compression: Compression,
        [image_size, color_used]: [u32; 2],
    ) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(&header_size.to_le_bytes());
        data.extend_from_slice(&width.to_le_bytes());
        data.extend_from_slice(&height.to_le_bytes());
        data.extend_from_slice(&1_u16.to_le_bytes()); // Planes
        data.extend_from_slice(&u16::from(bit_count).to_le_bytes());
        data.extend_from_slice(&(compression as u32).to_le_bytes());
        data.extend_from_slice(&image_size.to_le_bytes());
        data.extend_from_slice(&[0; 8]); // XPelsPerMeter, YPelsPerMeter
        data.extend_from_slice(&color_used.to_le_bytes());
        data.resize(header_size as usize, 0);

        if header_size > 111 {
            data[108] = 1; // Intent
        }

        data
    }

    fn parse(data: &[u8]) -> BitmapInfoHeader {
        let mut reader = data;
        let (header, consumed) = BitmapInfoHeader::parse(&mut reader).unwrap();

        assert_eq!(consumed, data.len());
        assert!(reader.is_empty());
        header
    }

    #[test]
    fn parse_rejects_unknown_sizes() {
        for header_size in [0_u32, 11, 125, u32::MAX] {
            // The fields themselves are valid.
            let mut data = payload(
                40,
                [1, 1],
                BitCount::BI_BITCOUNT_1,
                Compression::BI_RGB,
                [0, 0],
            );
            data[..4].copy_from_slice(&header_size.to_le_bytes());
            data.resize(200, 0);

            assert!(
                matches!(
                    BitmapInfoHeader::parse(&mut &data[..]),
                    Err(crate::parser::ParseError::UnexpectedPattern { .. }),
                ),
                "{header_size}",
            );
        }
    }

    #[test]
    fn parse_rejects_invalid_fields() {
        // The size of the header, and the position and a wrong value of a field
        for (header_size, position, value, expected) in [
            (12_u8, 8, 2, "field `planes` mismatched"),
            (40, 12, 2, "field `planes` mismatched"),
            (108, 56, 99, "unexpected enum value: "),
            (124, 12, 2, "field `planes` mismatched"),
        ] {
            let mut data = vec![0; header_size.into()];
            data[0] = header_size;
            data[4] = 1; // Width
            if header_size == 12 {
                data[6] = 1; // Height
                data[8] = 1; // Planes
                data[10] = 1; // BitCount
            } else {
                data[8] = 1; // Height
                data[12] = 1; // Planes
            }
            assert!(BitmapInfoHeader::parse(&mut &data[..]).is_ok());

            data[position] = value;
            let message = BitmapInfoHeader::parse(&mut &data[..])
                .unwrap_err()
                .to_string();

            assert!(message.starts_with(expected), "{header_size}: {message}");
        }
    }

    /// What follows the header stays in the reader, whatever size it has.
    #[test]
    fn parse_reads_no_more_than_the_header() {
        for (header_size, expected) in [
            (12_u8, "Core"),
            (13, "Info"),
            (16, "Info"),
            (39, "Info"),
            (40, "Info"),
            (41, "V4"),
            (52, "V4"),
            (56, "V4"),
            (107, "V4"),
            (108, "V4"),
            (109, "V5"),
            (123, "V5"),
            (124, "V5"),
        ] {
            let mut data = vec![0; header_size.into()];
            data[0] = header_size;
            data[4] = 1; // Width
            if header_size == 12 {
                data[6] = 1; // Height
                data[8] = 1; // Planes
                data[10] = 1; // BitCount
            } else {
                data[8] = 1; // Height
                data[12] = 1; // Planes
            }
            data.extend([0xEE; 124]);

            let mut reader = &data[..];
            let (header, consumed) =
                BitmapInfoHeader::parse(&mut reader).unwrap();
            let debug = format!("{header:?}");

            assert!(debug.starts_with(expected), "{header_size}: {debug}");
            assert_eq!(header.header_size(), header_size.into());
            assert_eq!(consumed, header_size.into(), "{header_size}");
            assert_eq!(reader, [0xEE; 124], "{header_size}");

            for len in 0..header_size.into() {
                assert!(
                    matches!(
                        BitmapInfoHeader::parse(&mut &data[..len]),
                        Err(crate::parser::ParseError::FailedReadBuffer { .. }),
                    ),
                    "{len} of {header_size} bytes",
                );
            }
        }
    }

    /// A header can end within a field, which keeps the bytes that it has.
    #[test]
    fn fields_that_a_v4_header_lacks_are_zero() {
        let masks = |header_size| {
            let mut data = payload(
                header_size,
                [1, 1],
                BitCount::BI_BITCOUNT_5,
                Compression::BI_RGB,
                [7, 9],
            );
            for byte in data.iter_mut().skip(40).take(16) {
                *byte = 1;
            }

            match parse(&data) {
                BitmapInfoHeader::V4(v) => {
                    assert_eq!((v.image_size, v.color_used), (7, 9));
                    [v.red_mask, v.green_mask, v.blue_mask, v.alpha_mask]
                }
                header => panic!("unexpected header: {header:?}"),
            }
        };

        for (header_size, expected) in [
            (41, [0x01, 0, 0, 0]),
            (46, [0x0101_0101, 0x0101, 0, 0]),
            (52, [0x0101_0101, 0x0101_0101, 0x0101_0101, 0]),
            (56, [0x0101_0101; 4]),
        ] {
            assert_eq!(masks(header_size), expected, "{header_size}");
        }
    }

    /// A header can end within a field, which keeps the bytes that it has.
    #[test]
    fn fields_that_an_info_header_lacks_are_zero() {
        let info = |header_size: usize| {
            let mut data = payload(
                40,
                [1, 1],
                BitCount::BI_BITCOUNT_3,
                Compression::BI_RLE8,
                [7, 0x0201_0201],
            );
            data[0] = header_size as u8;

            match parse(&data[..header_size]) {
                BitmapInfoHeader::Info(v) => {
                    (v.bit_count, v.compression, v.image_size, v.color_used)
                }
                header => panic!("unexpected header: {header:?}"),
            }
        };

        for (header_size, expected) in [
            (13, (BitCount::BI_BITCOUNT_0, Compression::BI_RGB, 0, 0)),
            (16, (BitCount::BI_BITCOUNT_3, Compression::BI_RGB, 0, 0)),
            (20, (BitCount::BI_BITCOUNT_3, Compression::BI_RLE8, 0, 0)),
            (24, (BitCount::BI_BITCOUNT_3, Compression::BI_RLE8, 7, 0)),
            (34, (BitCount::BI_BITCOUNT_3, Compression::BI_RLE8, 7, 0x0201)),
        ] {
            assert_eq!(info(header_size), expected, "{header_size}");
        }
    }

    #[test]
    fn color_space_that_is_cut_off_is_zero() {
        use crate::parser::LogicalColorSpace::LCS_sRGB;

        for (header_size, expected) in [
            (56, crate::parser::LogicalColorSpace::LCS_CALIBRATED_RGB),
            (57, crate::parser::LogicalColorSpace::LCS_CALIBRATED_RGB),
            (59, crate::parser::LogicalColorSpace::LCS_CALIBRATED_RGB),
            (60, LCS_sRGB),
        ] {
            let mut data = payload(
                108,
                [1, 1],
                BitCount::BI_BITCOUNT_5,
                Compression::BI_RGB,
                [0, 0],
            );
            data[0] = header_size;
            data[56..60].copy_from_slice(&(LCS_sRGB as u32).to_le_bytes());

            match parse(&data[..header_size.into()]) {
                BitmapInfoHeader::V4(v) => {
                    assert_eq!(v.color_space_type, expected, "{header_size}");
                }
                header => panic!("unexpected header: {header:?}"),
            }
        }
    }

    #[test]
    fn size_is_padded_to_32_bits_per_row() {
        for (width, height, bit_count, expected) in [
            (1, 1, BitCount::BI_BITCOUNT_1, 4),
            (32, 1, BitCount::BI_BITCOUNT_1, 4),
            (33, 2, BitCount::BI_BITCOUNT_1, 16),
            (3, 2, BitCount::BI_BITCOUNT_5, 24),
        ] {
            let desc = format!("{width}x{height} {bit_count:?}");

            assert_eq!(
                core(width, height, bit_count).size(),
                expected,
                "{desc}"
            );

            for header_size in [40, 108, 124] {
                for height in [i32::from(height), -i32::from(height)] {
                    let header = parse(&payload(
                        header_size,
                        [i32::from(width), height],
                        bit_count,
                        Compression::BI_RGB,
                        [77, 0],
                    ));

                    assert_eq!(header.size(), expected, "{desc} {header_size}");
                }
            }
        }
    }

    #[test]
    fn size_of_compressed_bitmaps_is_stored() {
        let size = |compression, width| {
            parse(&payload(
                40,
                [width, 1],
                BitCount::BI_BITCOUNT_3,
                compression,
                [77, 0],
            ))
            .size()
        };

        assert_eq!(size(Compression::BI_RLE8, 8), 77);
        assert_eq!(size(Compression::BI_CMYK, 8), 8);
        assert_eq!(size(Compression::BI_BITFIELDS, 8), 8);
        // Saturates instead of overflowing.
        assert_eq!(
            size(Compression::BI_RGB, i32::MAX),
            (u32::MAX & !31) as usize / 8
        );
    }

    #[test]
    fn color_used_is_0_for_core_headers_without_indexed_colors() {
        for bit_count in [
            BitCount::BI_BITCOUNT_0,
            BitCount::BI_BITCOUNT_4,
            BitCount::BI_BITCOUNT_5,
            BitCount::BI_BITCOUNT_6,
        ] {
            let color_used = core(1, 1, bit_count).color_used();

            assert_eq!(color_used, 0, "{bit_count:?}");
        }
    }

    #[test]
    fn color_used_is_limited_for_indexed_colors() {
        for (bit_count, max) in [
            (BitCount::BI_BITCOUNT_1, 2),
            (BitCount::BI_BITCOUNT_2, 16),
            (BitCount::BI_BITCOUNT_3, 256),
        ] {
            assert_eq!(core(1, 1, bit_count).color_used(), max);

            for header_size in [40, 108, 124] {
                for (color_used, expected) in
                    [(0, max), (1, 1), (max, max), (max + 1, max)]
                {
                    let header = parse(&payload(
                        header_size,
                        [1, 1],
                        bit_count,
                        Compression::BI_RGB,
                        [0, color_used],
                    ));

                    assert_eq!(header.color_used(), expected);
                }
            }
        }

        for color_used in [0, 300] {
            let header = parse(&payload(
                40,
                [1, 1],
                BitCount::BI_BITCOUNT_5,
                Compression::BI_RGB,
                [0, color_used],
            ));

            assert_eq!(header.color_used(), color_used);
        }
    }

    /// Without `BI_BITFIELDS`, the masks in the file are replaced.
    #[test]
    fn masks_have_defaults() {
        const IN_FILE: [u32; 3] = [1, 2, 3];

        for (bit_count, compression, expected) in [
            (BitCount::BI_BITCOUNT_4, Compression::BI_RGB, [
                0x7C00, 0x03E0, 0x001F,
            ]),
            (BitCount::BI_BITCOUNT_6, Compression::BI_RGB, [
                0x00FF_0000,
                0xFF00,
                0x00FF,
            ]),
            (BitCount::BI_BITCOUNT_5, Compression::BI_RGB, IN_FILE),
            (BitCount::BI_BITCOUNT_4, Compression::BI_BITFIELDS, IN_FILE),
            (BitCount::BI_BITCOUNT_6, Compression::BI_BITFIELDS, IN_FILE),
        ] {
            for header_size in [108, 124] {
                let mut data =
                    payload(header_size, [1, 1], bit_count, compression, [
                        0, 0,
                    ]);
                for (i, mask) in IN_FILE.iter().enumerate() {
                    data[40 + 4 * i..][..4]
                        .copy_from_slice(&mask.to_le_bytes());
                }

                let actual = match parse(&data) {
                    BitmapInfoHeader::V4(v) => {
                        [v.red_mask, v.green_mask, v.blue_mask]
                    }
                    BitmapInfoHeader::V5(v) => {
                        [v.red_mask, v.green_mask, v.blue_mask]
                    }
                    header => panic!("unexpected header: {header:?}"),
                };

                assert_eq!(
                    actual, expected,
                    "{bit_count:?} {compression:?} {header_size}",
                );
            }
        }
    }
}
