mod core;
mod info;
mod v4;
mod v5;

pub use self::{core::*, info::*, v4::*, v5::*};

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
        use crate::parser::records::{read_field, read_with};

        const INFO_MIN_SIZE: u32 = BitmapInfoHeaderCore::HEADER_SIZE + 1;
        const V4_MIN_SIZE: u32 = BitmapInfoHeaderInfo::HEADER_SIZE + 1;
        const V5_MIN_SIZE: u32 = BitmapInfoHeaderV4::HEADER_SIZE + 1;

        let mut consumed_bytes: usize = 0;
        let header_size = read_field(buf, &mut consumed_bytes)?;

        match header_size {
            BitmapInfoHeaderCore::HEADER_SIZE => {
                let header = read_with(buf, &mut consumed_bytes, |b| {
                    BitmapInfoHeaderCore::parse(b, header_size)
                })?;

                Ok((Self::Core(header), consumed_bytes))
            }
            INFO_MIN_SIZE..=BitmapInfoHeaderInfo::HEADER_SIZE => {
                let header = read_with(buf, &mut consumed_bytes, |b| {
                    BitmapInfoHeaderInfo::parse(b, header_size)
                })?;

                Ok((Self::Info(header), consumed_bytes))
            }
            V4_MIN_SIZE..=BitmapInfoHeaderV4::HEADER_SIZE => {
                let header = read_with(buf, &mut consumed_bytes, |b| {
                    BitmapInfoHeaderV4::parse(b, header_size)
                })?;

                Ok((Self::V4(header), consumed_bytes))
            }
            V5_MIN_SIZE..=BitmapInfoHeaderV5::HEADER_SIZE => {
                let header = read_with(buf, &mut consumed_bytes, |b| {
                    BitmapInfoHeaderV5::parse(b, header_size)
                })?;

                Ok((Self::V5(header), consumed_bytes))
            }
            _ => Err(crate::parser::ParseError::UnexpectedPattern {
                cause: format!(
                    "The header_size `{header_size:#10X}` field is not match \
                     as any BitmapInfoHeader format"
                )
                .into(),
            }),
        }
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
    /// the BitCount value stands for that maximum.
    pub fn color_used(&self) -> u32 {
        match self {
            Self::Core(BitmapInfoHeaderCore { bit_count, .. }) => {
                Self::max_colors(*bit_count)
            }
            Self::Info(BitmapInfoHeaderInfo {
                bit_count, color_used, ..
            })
            | Self::V4(BitmapInfoHeaderV4 { bit_count, color_used, .. })
            | Self::V5(BitmapInfoHeaderV5 { bit_count, color_used, .. }) => {
                if !matches!(
                    bit_count,
                    crate::parser::BitCount::BI_BITCOUNT_1
                        | crate::parser::BitCount::BI_BITCOUNT_2
                        | crate::parser::BitCount::BI_BITCOUNT_3
                ) {
                    return *color_used;
                }

                let max = Self::max_colors(*bit_count);
                if *color_used == 0 { max } else { max.min(*color_used) }
            }
        }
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

    /// Returns the number of colors that `bit_count` bits can tell apart.
    ///
    /// It does not fit if a pixel has 32 bits.
    fn max_colors(bit_count: crate::parser::BitCount) -> u32 {
        2u32.pow(bit_count as u32)
    }

    /// Returns whether the rows are stored from the top down.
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

        if header_size > 108 {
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
            let mut data = header_size.to_le_bytes().to_vec();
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
