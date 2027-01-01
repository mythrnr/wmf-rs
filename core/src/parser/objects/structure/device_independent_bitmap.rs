use crate::imports::*;

/// The MS-WMF spec describes an optional `UndefinedSpace` slice between the
/// color table and `aData`. Its length cannot be derived from the record,
/// so this implementation never reads or stores those bytes; the field is
/// intentionally absent here. If they ever need to surface for debugging,
/// reintroduce them as `Option<Vec<u8>>` to make the "not parsed" state
/// explicit instead of conflating it with an empty buffer.
#[derive(Clone)]
pub struct BitmapBuffer {
    /// aData (variable): An array of bytes that define the image.
    ///
    /// The size and format of this data is determined by information in the
    /// DIBHeaderInfo field. If it is a BitmapCoreHeader, the size in bytes
    /// MUST be calculated as follows:
    ///
    /// ```text
    /// (((Width * Planes * BitCount + 31) & ~31) / 8) * abs(Height)
    /// ```
    ///
    /// This formula SHOULD also be used to calculate the size of aData when
    /// DIBHeaderInfo is a BitmapInfoHeader Object, using values from that
    /// object, but only if its Compression value is BI_RGB, BI_BITFIELDS, or
    /// BI_CMYK.
    ///
    /// Otherwise, the size of aData MUST be the BitmapInfoHeader Object value
    /// ImageSize.
    pub a_data: Vec<u8>,
}

impl core::fmt::Debug for BitmapBuffer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("BitmapBuffer")
            .field("a_data", &crate::parser::DebugSize(self.a_data.len()))
            .finish()
    }
}

#[derive(Clone, Debug)]
pub enum Colors {
    Null,
    PaletteIndices(Vec<u16>),
    /// The color table, or the masks for red, green and blue if a
    /// [`BitmapInfoHeaderInfo`](crate::parser::BitmapInfoHeaderInfo) specifies
    /// `BI_BITFIELDS`. The fields of a mask are its bytes in file order.
    RGBQuad(Vec<crate::parser::RGBQuad>),
    RGBTriple(Vec<crate::parser::RGBTriple>),
}

impl Colors {
    /// The number of colors has no upper limit when a pixel has 16 bits or
    /// more, so it must not decide how much is reserved before reading.
    const MAX_INITIAL_CAPACITY: usize = 256;

    pub fn parse<R: crate::Read>(
        buf: &mut R,
        color_usage: crate::parser::ColorUsage,
        dib_header_info: &crate::parser::BitmapInfoHeader,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        if Self::begins_with_masks(dib_header_info) {
            return Self::parse_color_masks(buf, color_usage, dib_header_info);
        }

        if matches!(
            dib_header_info.bit_count(),
            crate::parser::BitCount::BI_BITCOUNT_0
        ) {
            return Ok((Colors::Null, 0));
        }

        match dib_header_info {
            crate::parser::BitmapInfoHeader::Core(_) => {
                Self::parse_with_core_header(buf, color_usage, dib_header_info)
            }
            crate::parser::BitmapInfoHeader::Info(
                crate::parser::BitmapInfoHeaderInfo { compression, .. },
            )
            | crate::parser::BitmapInfoHeader::V4(
                crate::parser::BitmapInfoHeaderV4 { compression, .. },
            )
            | crate::parser::BitmapInfoHeader::V5(
                crate::parser::BitmapInfoHeaderV5 { compression, .. },
            ) => Self::parse_with_info_header(
                buf,
                color_usage,
                dib_header_info,
                *compression,
            ),
        }
    }

    /// Reads the masks for red, green and blue, and discards the color table
    /// behind them, which only optimizes the colors of palette-based devices.
    fn parse_color_masks<R: crate::Read>(
        buf: &mut R,
        color_usage: crate::parser::ColorUsage,
        dib_header_info: &crate::parser::BitmapInfoHeader,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        use crate::parser::records::read_field;

        const MASK_COUNT: usize = 3;

        let mut consumed_bytes: usize = 0;
        let mut masks = Vec::with_capacity(MASK_COUNT);

        for _ in 0..MASK_COUNT {
            let mask: u32 = read_field(buf, &mut consumed_bytes)?;
            // `RGBQuad::parse` would reject a mask that uses the highest byte.
            let [blue, green, red, reserved] = mask.to_le_bytes();
            masks.push(crate::parser::RGBQuad { blue, green, red, reserved });
        }

        consumed_bytes +=
            Self::skip_color_table(buf, color_usage, dib_header_info)?;

        Ok((Colors::RGBQuad(masks), consumed_bytes))
    }

    fn parse_with_core_header<R: crate::Read>(
        buf: &mut R,
        color_usage: crate::parser::ColorUsage,
        dib_header_info: &crate::parser::BitmapInfoHeader,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        let colors_length = dib_header_info.color_used() as usize;

        if colors_length == 0 {
            return Ok((Colors::Null, 0));
        }

        if matches!(color_usage, crate::parser::ColorUsage::DIB_RGB_COLORS) {
            return Self::parse_rgb_triples(buf, colors_length);
        }

        Self::parse_from_color_usage(buf, color_usage, dib_header_info)
    }

    fn parse_with_info_header<R: crate::Read>(
        buf: &mut R,
        color_usage: crate::parser::ColorUsage,
        dib_header_info: &crate::parser::BitmapInfoHeader,
        compression: crate::parser::Compression,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        match (dib_header_info.bit_count(), compression) {
            // `Colors::parse` short-circuits to `Colors::Null` for
            // `BI_BITCOUNT_0`, so reaching here is an internal invariant
            // violation rather than malformed input.
            (crate::parser::BitCount::BI_BITCOUNT_0, _) => unreachable!(
                "BI_BITCOUNT_0 must be handled by Colors::parse before \
                 dispatching to parse_with_info_header"
            ),
            (
                crate::parser::BitCount::BI_BITCOUNT_1
                | crate::parser::BitCount::BI_BITCOUNT_2
                | crate::parser::BitCount::BI_BITCOUNT_3,
                _,
            )
            | (
                crate::parser::BitCount::BI_BITCOUNT_4
                | crate::parser::BitCount::BI_BITCOUNT_6,
                crate::parser::Compression::BI_BITFIELDS,
            ) => {
                Self::parse_from_color_usage(buf, color_usage, dib_header_info)
            }
            (crate::parser::BitCount::BI_BITCOUNT_5, _)
            | (
                crate::parser::BitCount::BI_BITCOUNT_4
                | crate::parser::BitCount::BI_BITCOUNT_6,
                crate::parser::Compression::BI_RGB,
            ) => {
                let consumed_bytes =
                    Self::skip_color_table(buf, color_usage, dib_header_info)?;

                Ok((Colors::Null, consumed_bytes))
            }
            (
                crate::parser::BitCount::BI_BITCOUNT_4
                | crate::parser::BitCount::BI_BITCOUNT_6,
                _,
            ) => Ok((Colors::Null, 0)),
        }
    }

    /// Reads the color table of a BitmapCoreHeader.
    fn parse_rgb_triples<R: crate::Read>(
        buf: &mut R,
        colors_length: usize,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        let mut consumed_bytes: usize = 0;
        let mut table =
            Vec::with_capacity(colors_length.min(Self::MAX_INITIAL_CAPACITY));

        for _ in 0..colors_length {
            let v = crate::parser::records::read_with(
                buf,
                &mut consumed_bytes,
                crate::parser::RGBTriple::parse,
            )?;
            table.push(v);
        }

        Ok((Colors::RGBTriple(table), consumed_bytes))
    }

    fn parse_from_color_usage<R: crate::Read>(
        buf: &mut R,
        color_usage: crate::parser::ColorUsage,
        dib_header_info: &crate::parser::BitmapInfoHeader,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        use crate::parser::records::read_field;

        let mut consumed_bytes: usize = 0;

        match color_usage {
            crate::parser::ColorUsage::DIB_RGB_COLORS => {
                let colors_length = dib_header_info.color_used() as usize;
                let mut table = Vec::with_capacity(
                    colors_length.min(Self::MAX_INITIAL_CAPACITY),
                );

                for _ in 0..colors_length {
                    let v = crate::parser::records::read_with(
                        buf,
                        &mut consumed_bytes,
                        crate::parser::RGBQuad::parse,
                    )?;
                    table.push(v);
                }

                Ok((Colors::RGBQuad(table), consumed_bytes))
            }
            crate::parser::ColorUsage::DIB_PAL_COLORS => {
                let colors_length = dib_header_info.color_used() as usize;
                let mut table = Vec::with_capacity(
                    colors_length.min(Self::MAX_INITIAL_CAPACITY),
                );

                for _ in 0..colors_length {
                    let v = read_field(buf, &mut consumed_bytes)?;
                    table.push(v);
                }

                Ok((Colors::PaletteIndices(table), consumed_bytes))
            }
            crate::parser::ColorUsage::DIB_PAL_INDICES => Ok((Colors::Null, 0)),
        }
    }
}

impl Colors {
    /// Returns whether the masks for red, green and blue are stored between
    /// the header and the color table.
    ///
    /// ColorUsed does not include them. The larger headers have fields for the
    /// masks instead.
    fn begins_with_masks(
        dib_header_info: &crate::parser::BitmapInfoHeader,
    ) -> bool {
        matches!(
            dib_header_info,
            crate::parser::BitmapInfoHeader::Info(
                crate::parser::BitmapInfoHeaderInfo {
                    bit_count: crate::parser::BitCount::BI_BITCOUNT_4
                        | crate::parser::BitCount::BI_BITCOUNT_6,
                    compression: crate::parser::Compression::BI_BITFIELDS,
                    ..
                }
            )
        )
    }

    /// Reads the entries of the color table and discards the parsed
    /// values, returning only the byte count. Used when the header asks
    /// the parser to walk past a color table that the caller has no use
    /// for (`BI_BITCOUNT_5`, `BI_RGB` and color mask paths).
    fn skip_color_table<R: crate::Read>(
        buf: &mut R,
        color_usage: crate::parser::ColorUsage,
        dib_header_info: &crate::parser::BitmapInfoHeader,
    ) -> Result<usize, crate::parser::ParseError> {
        let (_, consumed_bytes) =
            Self::parse_from_color_usage(buf, color_usage, dib_header_info)?;
        Ok(consumed_bytes)
    }
}

/// The DeviceIndependentBitmap (DIB) Object defines an image in
/// device-independent bitmap (DIB) format.
#[derive(Clone, Debug)]
pub struct DeviceIndependentBitmap {
    /// DIBHeaderInfo (variable): Either a BitmapCoreHeader Object or a
    /// BitmapInfoHeader Object that specifies information about the image.
    ///
    /// The first 32 bits of this field is the HeaderSize value. If it is
    /// 0x0000000C, then this is a BitmapCoreHeader; otherwise, this is a
    /// BitmapInfoHeader.
    pub dib_header_info: crate::parser::BitmapInfoHeader,
    /// Colors (variable): An optional array of either RGBQuad Objects or
    /// 16-bit unsigned integers that define a color table.
    ///
    /// The size and contents of this field SHOULD be determined from the
    /// metafile record or object that contains this DeviceIndependentBitmap
    /// Object and from information in the DIBHeaderInfo field. See ColorUsage
    /// Enumeration and BitCount Enumeration for additional details.
    pub colors: Colors,
    /// BitmapBuffer (variable): A buffer containing the image, which is not
    /// required to be contiguous with the DIB header, unless this is a packed
    /// bitmap.
    pub bitmap_buffer: BitmapBuffer,
}

impl DeviceIndependentBitmap {
    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip_all,
        err(level = tracing::Level::ERROR, Display),
    ))]
    pub(crate) fn parse_with_color_usage<R: crate::Read>(
        buf: &mut R,
        color_usage: crate::parser::ColorUsage,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        use crate::parser::records::{read_bytes_field, read_with};

        let mut consumed_bytes: usize = 0;
        let dib_header_info = read_with(
            buf,
            &mut consumed_bytes,
            crate::parser::BitmapInfoHeader::parse,
        )?;
        let colors = read_with(buf, &mut consumed_bytes, |b| {
            Colors::parse(b, color_usage, &dib_header_info)
        })?;

        // [MS-WMF] does not specify how to derive the length of the
        // UndefinedSpace region, so it is silently skipped: aData follows
        // the color table directly in this implementation.
        let a_data =
            read_bytes_field(buf, &mut consumed_bytes, dib_header_info.size())?;

        Ok((
            Self {
                dib_header_info,
                colors,
                bitmap_buffer: BitmapBuffer { a_data },
            },
            consumed_bytes,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns a header with 2 colors.
    fn header(
        header_size: u32,
        bit_count: u16,
        compression: crate::parser::Compression,
    ) -> crate::parser::BitmapInfoHeader {
        let mut data = Vec::new();
        data.extend(header_size.to_le_bytes());
        data.extend(1_i32.to_le_bytes());
        data.extend(1_i32.to_le_bytes());
        data.extend(1_u16.to_le_bytes());
        data.extend(bit_count.to_le_bytes());
        data.extend((compression as u32).to_le_bytes());
        data.extend([0; 12]);
        data.extend(2_u32.to_le_bytes());
        data.resize(header_size as usize, 0);

        crate::parser::BitmapInfoHeader::parse(&mut &data[..]).unwrap().0
    }

    #[test]
    fn color_table_of_many_bits_is_only_skipped() {
        use crate::parser::{
            ColorUsage::{DIB_PAL_COLORS, DIB_RGB_COLORS},
            Compression::{BI_BITFIELDS, BI_JPEG, BI_RGB},
        };

        const INFO: u32 = 40;
        const V4: u32 = 108;

        for (header_size, bit_count, compression, usage, colors, consumed) in [
            (INFO, 16, BI_RGB, DIB_RGB_COLORS, 0, 8),
            (INFO, 24, BI_RGB, DIB_RGB_COLORS, 0, 8),
            (INFO, 32, BI_RGB, DIB_RGB_COLORS, 0, 8),
            (INFO, 16, BI_RGB, DIB_PAL_COLORS, 0, 4),
            (INFO, 24, BI_RGB, DIB_PAL_COLORS, 0, 4),
            (INFO, 16, BI_JPEG, DIB_RGB_COLORS, 0, 0),
            (INFO, 24, BI_JPEG, DIB_RGB_COLORS, 0, 8),
            (INFO, 32, BI_JPEG, DIB_RGB_COLORS, 0, 0),
            (INFO, 24, BI_BITFIELDS, DIB_RGB_COLORS, 0, 8),
            (V4, 16, BI_BITFIELDS, DIB_RGB_COLORS, 2, 8),
            (V4, 32, BI_BITFIELDS, DIB_RGB_COLORS, 2, 8),
        ] {
            let case = format!("{header_size} {bit_count} {compression:?}");
            let header = header(header_size, bit_count, compression);
            let (actual, actual_consumed) =
                Colors::parse(&mut &[0; 32][..], usage, &header).unwrap();
            let actual_colors = match actual {
                Colors::RGBQuad(values) => values.len(),
                Colors::Null => 0,
                _ => panic!("{case}: unexpected colors"),
            };

            assert_eq!(actual_colors, colors, "{case}");
            assert_eq!(actual_consumed, consumed, "{case}");
        }
    }

    #[test]
    fn color_tables_that_are_cut_off_are_rejected() {
        let header = header(40, 8, crate::parser::Compression::BI_RGB);

        for len in 0..8 {
            let err = Colors::parse(
                &mut &[0; 8][..len],
                crate::parser::ColorUsage::DIB_RGB_COLORS,
                &header,
            )
            .unwrap_err();

            assert!(
                matches!(
                    err,
                    crate::parser::ParseError::FailedReadBuffer { .. }
                ),
                "{len} bytes: {err:?}",
            );
        }
    }

    #[test]
    fn core_headers_have_a_color_table_for_indexed_colors() {
        use crate::parser::ColorUsage::{DIB_PAL_COLORS, DIB_RGB_COLORS};

        for (bit_count, expected) in [
            (crate::parser::BitCount::BI_BITCOUNT_0, None),
            (crate::parser::BitCount::BI_BITCOUNT_1, Some(2)),
            (crate::parser::BitCount::BI_BITCOUNT_2, Some(16)),
            (crate::parser::BitCount::BI_BITCOUNT_3, Some(256)),
            (crate::parser::BitCount::BI_BITCOUNT_4, None),
            (crate::parser::BitCount::BI_BITCOUNT_5, None),
            (crate::parser::BitCount::BI_BITCOUNT_6, None),
        ] {
            let header = crate::parser::BitmapInfoHeader::Core(
                crate::parser::BitmapInfoHeaderCore {
                    header_size: 12,
                    width: 1,
                    height: 1,
                    planes: 1,
                    bit_count,
                },
            );

            for (usage, entry_size) in
                [(DIB_RGB_COLORS, 3), (DIB_PAL_COLORS, 2)]
            {
                let case = format!("{bit_count:?} {usage:?}");
                let (colors, consumed) =
                    Colors::parse(&mut &[0; 1024][..], usage, &header).unwrap();
                let actual = match colors {
                    Colors::RGBTriple(values) => Some(values.len()),
                    Colors::PaletteIndices(values) => Some(values.len()),
                    Colors::Null => None,
                    Colors::RGBQuad(_) => panic!("{case}: unexpected colors"),
                };

                let size = expected.unwrap_or(0) * entry_size;

                assert_eq!(actual, expected, "{case}");
                assert_eq!(consumed, size, "{case}");

                if let Some(cut_off) = size.checked_sub(1) {
                    let data = vec![0; cut_off];
                    let err = Colors::parse(&mut &data[..], usage, &header)
                        .unwrap_err();

                    assert!(
                        matches!(
                            err,
                            crate::parser::ParseError::FailedReadBuffer { .. }
                        ),
                        "{case}: {err}",
                    );
                }
            }
        }
    }

    #[test]
    fn palette_indices_have_no_color_table() {
        const INFO: u32 = 40;
        const V4: u32 = 108;

        let core = |bit_count| {
            crate::parser::BitmapInfoHeader::Core(
                crate::parser::BitmapInfoHeaderCore {
                    header_size: 12,
                    width: 1,
                    height: 1,
                    planes: 1,
                    bit_count,
                },
            )
        };

        for (i, (header, masks, consumed)) in [
            (core(crate::parser::BitCount::BI_BITCOUNT_3), 0, 0),
            (core(crate::parser::BitCount::BI_BITCOUNT_5), 0, 0),
            (core(crate::parser::BitCount::BI_BITCOUNT_6), 0, 0),
            (header(INFO, 8, crate::parser::Compression::BI_RGB), 0, 0),
            (header(INFO, 16, crate::parser::Compression::BI_RGB), 0, 0),
            (header(INFO, 24, crate::parser::Compression::BI_RGB), 0, 0),
            (header(INFO, 16, crate::parser::Compression::BI_BITFIELDS), 3, 12),
            (header(INFO, 32, crate::parser::Compression::BI_BITFIELDS), 3, 12),
            (header(V4, 16, crate::parser::Compression::BI_BITFIELDS), 0, 0),
        ]
        .into_iter()
        .enumerate()
        {
            let (actual, actual_consumed) = Colors::parse(
                &mut &[0; 32][..],
                crate::parser::ColorUsage::DIB_PAL_INDICES,
                &header,
            )
            .unwrap();
            let actual_masks = match actual {
                Colors::RGBQuad(values) => values.len(),
                Colors::Null => 0,
                _ => panic!("case {i}: unexpected colors"),
            };

            assert_eq!(actual_masks, masks, "case {i}");
            assert_eq!(actual_consumed, consumed, "case {i}");
        }
    }
}
