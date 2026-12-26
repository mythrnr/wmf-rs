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
        use crate::parser::records::read_field;

        let mut consumed_bytes: usize = 0;
        let header_size = read_field(buf, &mut consumed_bytes)?;

        match header_size {
            0x0000000C => {
                let (header, c) =
                    BitmapInfoHeaderCore::parse(buf, header_size)?;
                consumed_bytes += c;

                Ok((Self::Core(header), consumed_bytes))
            }
            13..=40 => {
                let (header, c) =
                    BitmapInfoHeaderInfo::parse(buf, header_size)?;
                consumed_bytes += c;

                Ok((Self::Info(header), consumed_bytes))
            }
            41..=108 => {
                let (header, c) = BitmapInfoHeaderV4::parse(buf, header_size)?;
                consumed_bytes += c;

                Ok((Self::V4(header), consumed_bytes))
            }
            109..=124 => {
                let (header, c) = BitmapInfoHeaderV5::parse(buf, header_size)?;
                consumed_bytes += c;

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

    pub fn header_size(&self) -> u32 {
        match self {
            Self::Core(BitmapInfoHeaderCore { header_size, .. })
            | Self::Info(BitmapInfoHeaderInfo { header_size, .. })
            | Self::V4(BitmapInfoHeaderV4 { header_size, .. })
            | Self::V5(BitmapInfoHeaderV5 { header_size, .. }) => *header_size,
        }
    }

    pub fn bit_count(&self) -> crate::parser::BitCount {
        match self {
            Self::Core(BitmapInfoHeaderCore { bit_count, .. })
            | Self::Info(BitmapInfoHeaderInfo { bit_count, .. })
            | Self::V4(BitmapInfoHeaderV4 { bit_count, .. })
            | Self::V5(BitmapInfoHeaderV5 { bit_count, .. }) => *bit_count,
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
            }) => {
                // Widen to u32 to prevent overflow
                let bits_per_row = u32::from(*width)
                    .saturating_mul(u32::from(*planes))
                    .saturating_mul(*bit_count as u32);
                let row_bytes = ((bits_per_row.saturating_add(31)) & !31) / 8;

                row_bytes.saturating_mul(u32::from(*height))
            }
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
                    let bits_per_row = (*width as u32)
                        .saturating_mul(u32::from(*planes))
                        .saturating_mul(*bit_count as u32);
                    let row_bytes = (bits_per_row.saturating_add(31) & !31) / 8;

                    row_bytes.saturating_mul(height.unsigned_abs())
                }
                _ => *image_size,
            },
        };

        size as usize
    }

    /// Whether the pixel data is stored in a compressed format, which means
    /// that its length does not follow from the dimensions.
    pub(crate) fn is_compressed(&self) -> bool {
        match self {
            Self::Core(_) => false,
            Self::Info(BitmapInfoHeaderInfo { compression, .. })
            | Self::V4(BitmapInfoHeaderV4 { compression, .. })
            | Self::V5(BitmapInfoHeaderV5 { compression, .. }) => !matches!(
                compression,
                crate::parser::Compression::BI_RGB
                    | crate::parser::Compression::BI_BITFIELDS
                    | crate::parser::Compression::BI_CMYK
            ),
        }
    }

    /// Returns the number of entries in the color table.
    ///
    /// For indexed colors, a ColorUsed value of zero or above the maximum for
    /// the BitCount value stands for that maximum.
    pub fn color_used(&self) -> u32 {
        match self {
            Self::Core(BitmapInfoHeaderCore { bit_count, .. }) => {
                2u32.pow(*bit_count as u32)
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

                let max = 2u32.pow(*bit_count as u32);
                if *color_used == 0 { max } else { max.min(*color_used) }
            }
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

    pub fn width(&self) -> usize {
        match self {
            Self::Core(BitmapInfoHeaderCore { width, .. }) => {
                usize::from(*width)
            }
            // Use absolute value for negative width
            Self::Info(BitmapInfoHeaderInfo { width, .. })
            | Self::V4(BitmapInfoHeaderV4 { width, .. })
            | Self::V5(BitmapInfoHeaderV5 { width, .. }) => {
                width.unsigned_abs() as usize
            }
        }
    }
}
