use crate::{imports::*, parser::DeviceIndependentBitmap};

/// The Bitmap16 Object specifies information about the dimensions and color
/// format of a bitmap.
///
/// Bitmap16 object seems to be Windows DDB.
#[derive(Clone)]
pub struct Bitmap16 {
    /// Type (2 bytes): A 16-bit signed integer that defines the bitmap type.
    pub typ: i16,
    /// Width (2 bytes): A 16-bit signed integer that defines the width of the
    /// bitmap in pixels.
    pub width: i16,
    /// Height (2 bytes): A 16-bit signed integer that defines the height of
    /// the bitmap in scan lines.
    pub height: i16,
    /// WidthBytes (2 bytes): A 16-bit signed integer that defines the number
    /// of bytes per scan line.
    pub width_bytes: i16,
    /// Planes (1 byte): An 8-bit unsigned integer that defines the number of
    /// color planes in the bitmap. The value of this field MUST be 0x01.
    pub planes: u8,
    /// BitsPixel (1 byte): An 8-bit unsigned integer that defines the number
    /// of adjacent color bits on each plane.
    pub bits_pixel: u8,
    /// Bits (variable): A variable length array of bytes that defines the
    /// bitmap pixel data. The length of this field in bytes can be computed as
    /// follows.
    ///
    /// ```text
    /// (((Width * BitsPixel + 15) >> 4) << 1) * Height
    /// ```
    pub bits: Vec<u8>,
}

impl Bitmap16 {
    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip_all,
        err(level = tracing::Level::ERROR, Display),
    ))]
    pub fn parse<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        use crate::parser::records::{read_bytes_field, read_with};

        let mut consumed_bytes: usize = 0;
        let mut bitmap =
            read_with(buf, &mut consumed_bytes, Self::parse_without_bits)?;
        let bits =
            read_bytes_field(buf, &mut consumed_bytes, bitmap.calc_length())?;

        bitmap.bits = bits;

        Ok((bitmap, consumed_bytes))
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip_all,
        err(level = tracing::Level::ERROR, Display),
    ))]
    pub fn parse_without_bits<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        use crate::parser::records::read_field;

        let mut consumed_bytes: usize = 0;
        let typ = read_field(buf, &mut consumed_bytes)?;
        let width = read_field(buf, &mut consumed_bytes)?;
        let height = read_field(buf, &mut consumed_bytes)?;
        let width_bytes = read_field(buf, &mut consumed_bytes)?;
        let planes: u8 = read_field(buf, &mut consumed_bytes)?;
        let bits_pixel = read_field(buf, &mut consumed_bytes)?;

        crate::parser::ParseError::expect_eq("planes", planes, 0x01_u8)?;

        Ok((
            Self {
                typ,
                width,
                height,
                width_bytes,
                planes,
                bits_pixel,
                bits: vec![],
            },
            consumed_bytes,
        ))
    }
}

impl core::fmt::Debug for Bitmap16 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Bitmap16")
            .field("typ", &self.typ)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("width_bytes", &self.width_bytes)
            .field("planes", &self.planes)
            .field("bits_pixel", &self.bits_pixel)
            .field("bits", &crate::parser::DebugSize(self.bits.len()))
            .finish()
    }
}

impl Bitmap16 {
    /// The standard VGA colors as red, green and blue, in the order in which
    /// Windows numbers them for bitmaps with 4 bits per pixel.
    const VGA_COLORS: [[u8; 3]; 16] = [
        [0x00, 0x00, 0x00],
        [0x80, 0x00, 0x00],
        [0x00, 0x80, 0x00],
        [0x80, 0x80, 0x00],
        [0x00, 0x00, 0x80],
        [0x80, 0x00, 0x80],
        [0x00, 0x80, 0x80],
        [0x80, 0x80, 0x80],
        [0xC0, 0xC0, 0xC0],
        [0xFF, 0x00, 0x00],
        [0x00, 0xFF, 0x00],
        [0xFF, 0xFF, 0x00],
        [0x00, 0x00, 0xFF],
        [0xFF, 0x00, 0xFF],
        [0x00, 0xFF, 0xFF],
        [0xFF, 0xFF, 0xFF],
    ];

    pub fn calc_length(&self) -> usize {
        self.row_size().saturating_mul(self.height.into()).unsigned_abs()
            as usize
    }

    /// Returns the color table of a DIB without the help of a device context.
    ///
    /// MS-WMF does not define the colors of a Bitmap16. For 1 bit per pixel,
    /// Windows uses the text color and the background color, which are black
    /// and white by default. 8 bits are taken as an index of the selected
    /// palette. The colors of the default palette depend on the device, so this
    /// fails for them.
    fn default_colors(
        bit_count: crate::parser::BitCount,
    ) -> Result<crate::parser::Colors, crate::parser::ParseError> {
        use crate::parser::BitCount;

        let colors: &[[u8; 3]] = match bit_count {
            BitCount::BI_BITCOUNT_1 => &Self::monochrome_colors(
                &crate::parser::ColorRef::black(),
                &crate::parser::ColorRef::white(),
            ),
            BitCount::BI_BITCOUNT_2 => &Self::VGA_COLORS,
            BitCount::BI_BITCOUNT_3 => {
                return Err(crate::parser::ParseError::NotSupported {
                    cause: "bitmap with 8 bits per pixel without a palette"
                        .into(),
                });
            }
            _ => return Ok(crate::parser::Colors::Null),
        };

        Ok(crate::parser::Colors::RGBQuad(
            colors
                .iter()
                .map(|&[red, green, blue]| crate::parser::RGBQuad {
                    blue,
                    green,
                    red,
                    reserved: 0,
                })
                .collect(),
        ))
    }

    /// Returns the pixels in the order of a DIB. Only call this for a bitmap
    /// that can be converted into a `BitmapInfoHeader`, because others can have
    /// rows without a size, which cause a panic.
    fn dib_pixels(&self) -> Result<Vec<u8>, crate::parser::ParseError> {
        const ROW_ALIGNMENT: usize = 4;

        let row_size = self.row_size() as usize;
        // `calc_length` returns too little above 2 GiB. With up to 32 bits per
        // pixel, the length fits into a `usize` of 32 bits.
        let length = row_size * self.height as usize;
        let bits = self.bits.get(..length).ok_or_else(|| {
            crate::parser::ParseError::UnexpectedPattern {
                cause: format!(
                    "Bitmap16 with {} bytes of pixels instead of {length}",
                    self.bits.len(),
                )
                .into(),
            }
        })?;

        // A DIB begins with the bottom row, and its rows end at a multiple of
        // 4 bytes. MS-WMF does not say that a Bitmap16 begins with the top row,
        // but it is a device-dependent bitmap, which Windows stores like that.
        let rows = bits.chunks_exact(row_size).rev();
        let mut a_data = Vec::with_capacity(
            rows.len() * row_size.next_multiple_of(ROW_ALIGNMENT),
        );

        for row in rows {
            a_data.extend(row);
            a_data.resize(a_data.len().next_multiple_of(ROW_ALIGNMENT), 0);
        }

        Ok(a_data)
    }

    /// Returns the colors of the pixels 0 and 1 of a bitmap with 1 bit per
    /// pixel as red, green and blue.
    pub(crate) fn monochrome_colors(
        text: &crate::parser::ColorRef,
        background: &crate::parser::ColorRef,
    ) -> [[u8; 3]; 2] {
        [text, background].map(|color| [color.red, color.green, color.blue])
    }

    /// Returns the size of a row in bytes. A row ends at a multiple of 2 bytes.
    fn row_size(&self) -> i32 {
        const BITS_PER_WORD: i32 = 16;
        const BYTES_PER_WORD: i32 = 2;

        // Widen to i32 to prevent overflow.
        let w = i32::from(self.width);
        let bp = i32::from(self.bits_pixel);

        w.saturating_mul(bp)
            .saturating_add(BITS_PER_WORD - 1)
            .div_euclid(BITS_PER_WORD)
            * BYTES_PER_WORD
    }

    /// Returns a DIB with the same pixels. `colors` is its color table, which
    /// defaults to the colors that are known without a device context.
    pub(crate) fn to_dib(
        &self,
        colors: Option<crate::parser::Colors>,
    ) -> Result<DeviceIndependentBitmap, crate::parser::ParseError> {
        let dib_header_info = crate::parser::BitmapInfoHeader::try_from(self)?;
        let colors = match colors {
            Some(colors) => colors,
            None => Self::default_colors(dib_header_info.bit_count())?,
        };
        let a_data = self.dib_pixels()?;

        Ok(DeviceIndependentBitmap {
            dib_header_info,
            colors,
            bitmap_buffer: crate::parser::BitmapBuffer { a_data },
        })
    }
}

/// Fails if Width or Height is not positive, or if a DIB with uncompressed
/// pixels cannot have the depth.
impl TryFrom<&Bitmap16> for crate::parser::BitmapInfoHeader {
    type Error = crate::parser::ParseError;

    fn try_from(v: &Bitmap16) -> Result<Self, Self::Error> {
        use crate::parser::BitCount;

        let bit_count = BitCount::from_repr(v.bits_pixel.into())
            // 0 stands for a JPEG or PNG image.
            .filter(|bit_count| *bit_count != BitCount::BI_BITCOUNT_0)
            .ok_or_else(|| crate::parser::ParseError::NotSupported {
                cause: format!("DIB with {} bits per pixel", v.bits_pixel)
                    .into(),
            })?;

        if v.width <= 0 || v.height <= 0 {
            return Err(crate::parser::ParseError::NotSupported {
                cause: format!("bitmap of {}x{} pixels", v.width, v.height)
                    .into(),
            });
        }

        // Windows does not allow 16 and 32 bits in a BitmapCoreHeader.
        Ok(Self::Info(crate::parser::BitmapInfoHeaderInfo {
            header_size: crate::parser::BitmapInfoHeaderInfo::HEADER_SIZE,
            width: v.width.into(),
            height: v.height.into(),
            planes: v.planes.into(),
            bit_count,
            compression: crate::parser::Compression::BI_RGB,
            image_size: 0,
            x_pels_per_meter: 0,
            y_pels_per_meter: 0,
            color_used: 0,
            color_important: 0,
        }))
    }
}

/// Fails for the same bitmaps as the conversion into a `BitmapInfoHeader`, for
/// those with 8 bits per pixel, because their palette is not known, and for
/// those with too few bytes of pixels. With 1 bit per pixel, 0 becomes black
/// and 1 becomes white.
impl TryFrom<Bitmap16> for DeviceIndependentBitmap {
    type Error = crate::parser::ParseError;

    fn try_from(v: Bitmap16) -> Result<Self, Self::Error> {
        v.to_dib(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a minimal Bitmap16 header (no `bits`) with valid planes.
    fn build_header(width: i16, height: i16, bits_pixel: u8) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(&0_i16.to_le_bytes()); // typ
        data.extend_from_slice(&width.to_le_bytes());
        data.extend_from_slice(&height.to_le_bytes());
        data.extend_from_slice(&width.to_le_bytes()); // width_bytes (matches `width` for simplicity)
        data.push(0x01); // planes (must be 0x01)
        data.push(bits_pixel);
        data
    }

    fn bitmap(
        width: i16,
        height: i16,
        bits_pixel: u8,
        bits: Vec<u8>,
    ) -> Bitmap16 {
        Bitmap16 {
            typ: 0,
            width,
            height,
            width_bytes: 0,
            planes: 1,
            bits_pixel,
            bits,
        }
    }

    #[test]
    fn parse_without_bits_ok() {
        let data = build_header(8, 4, 0x01);
        let mut reader = &data[..];
        let (b, consumed) = Bitmap16::parse_without_bits(&mut reader).unwrap();
        assert_eq!(b.width, 8);
        assert_eq!(b.height, 4);
        assert_eq!(b.planes, 0x01);
        assert_eq!(b.bits_pixel, 1);
        assert_eq!(consumed, 10);
    }

    #[test]
    fn parse_rejects_planes_not_one() {
        let mut data = build_header(1, 1, 0x01);
        data[8] = 0x02; // planes byte is at offset 8
        let mut reader = &data[..];
        let err = Bitmap16::parse_without_bits(&mut reader).unwrap_err();
        assert!(matches!(err, crate::parser::ParseError::MismatchedField {
            field: "planes",
            ..
        },));
    }

    #[test]
    fn parse_full_bitmap_includes_bits() {
        // 8 bpp, 2x2 image: row stride padded to a 16-bit
        // boundary makes 2 bytes/row, 4 bytes total.
        let mut data = build_header(2, 2, 0x08);
        data.extend_from_slice(&[0x01, 0x02, 0x03, 0x04]);
        let mut reader = &data[..];
        let (b, _) = Bitmap16::parse(&mut reader).unwrap();
        assert_eq!(b.bits, vec![0x01, 0x02, 0x03, 0x04]);
    }

    #[test]
    fn calc_length_matches_spec() {
        // 4x2 image at 8 bpp: row stride = ((4*8+15) >> 4) << 1 = 4 bytes,
        // total = 4 * 2 = 8.
        let bm = Bitmap16 {
            typ: 0,
            width: 4,
            height: 2,
            width_bytes: 4,
            planes: 1,
            bits_pixel: 8,
            bits: vec![],
        };
        assert_eq!(bm.calc_length(), 8);
    }

    #[test]
    fn calc_length_of_unusual_sizes() {
        for (width, height, bits_pixel, expected) in [
            (0, 1, 24, 0),
            (2, 0, 24, 0),
            // A negative Width is rounded to the next larger row.
            (-2, 1, 1, 0),
            (-16, 1, 1, 2),
            (-2, 1, 24, 6),
            (2, -1, 24, 6),
            (-2, -1, 24, 6),
            (i16::MIN, 1, 255, 1_044_480),
            (i16::MAX, 1, 255, 1_044_450),
            // More bytes than an i32 can count.
            (i16::MAX, i16::MAX, 255, 0x7FFF_FFFF),
            (i16::MAX, i16::MIN, 255, 0x8000_0000),
        ] {
            assert_eq!(
                bitmap(width, height, bits_pixel, vec![]).calc_length(),
                expected,
                "{width}x{height}, {bits_pixel} bits",
            );
        }
    }

    /// The size of the bits follows from the depth, whether a DIB can have
    /// that depth or not.
    #[test]
    fn parse_reads_any_depth() {
        // (BitsPixel, size of the bits of 5x2 pixels)
        for (bits_pixel, size) in [
            (0, 0),
            (1, 4),
            (2, 4),
            (15, 20),
            (16, 20),
            (24, 32),
            (32, 40),
            (255, 320),
        ] {
            let mut data = build_header(5, 2, bits_pixel);
            data.extend((0..size).map(|i| (i % 251) as u8));
            data.push(0xEE);
            let mut reader = &data[..];
            let (bitmap, consumed) = Bitmap16::parse(&mut reader).unwrap();

            assert_eq!(bitmap.bits_pixel, bits_pixel);
            assert_eq!(bitmap.calc_length(), size, "{bits_pixel}");
            assert_eq!(bitmap.bits, data[10..10 + size], "{bits_pixel}");
            assert_eq!(consumed, 10 + size, "{bits_pixel}");
            assert_eq!(reader, [0xEE], "{bits_pixel}");
        }
    }

    #[test]
    fn parse_truncated() {
        let mut data = build_header(5, 2, 2);
        data.extend([0x01, 0x02, 0x03, 0x04]);

        assert!(Bitmap16::parse(&mut &data[..]).is_ok());
        for len in 0..data.len() {
            let err = Bitmap16::parse(&mut &data[..len]).unwrap_err();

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
    fn dibs_need_pixels_of_a_usable_depth() {
        use crate::parser::Compression;

        for (width, height, bits_pixel, expected) in [
            (3, 2, 0, Err("not supported: DIB with 0 bits per pixel")),
            (3, 2, 1, Ok(crate::parser::BitCount::BI_BITCOUNT_1)),
            (3, 2, 2, Err("not supported: DIB with 2 bits per pixel")),
            (3, 2, 4, Ok(crate::parser::BitCount::BI_BITCOUNT_2)),
            (3, 2, 8, Ok(crate::parser::BitCount::BI_BITCOUNT_3)),
            (3, 2, 15, Err("not supported: DIB with 15 bits per pixel")),
            (3, 2, 16, Ok(crate::parser::BitCount::BI_BITCOUNT_4)),
            (3, 2, 24, Ok(crate::parser::BitCount::BI_BITCOUNT_5)),
            (3, 2, 32, Ok(crate::parser::BitCount::BI_BITCOUNT_6)),
            (3, 2, 255, Err("not supported: DIB with 255 bits per pixel")),
            (1, 1, 1, Ok(crate::parser::BitCount::BI_BITCOUNT_1)),
            (0, 2, 1, Err("not supported: bitmap of 0x2 pixels")),
            (-1, 2, 1, Err("not supported: bitmap of -1x2 pixels")),
            (3, 0, 1, Err("not supported: bitmap of 3x0 pixels")),
            (3, -1, 1, Err("not supported: bitmap of 3x-1 pixels")),
        ] {
            let desc = format!("{width}x{height}, {bits_pixel} bits");
            let bit_count = |header| {
                let crate::parser::BitmapInfoHeader::Info(info) = header else {
                    panic!("{desc}: {header:?}");
                };

                assert_eq!(
                    (info.header_size, info.width, info.height, info.planes),
                    (40, width.into(), height.into(), 1),
                    "{desc}",
                );
                assert_eq!(info.compression, Compression::BI_RGB, "{desc}");
                assert_eq!(
                    (info.image_size, info.color_used, info.color_important),
                    (0, 0, 0),
                    "{desc}",
                );
                assert_eq!(
                    (info.x_pels_per_meter, info.y_pels_per_meter),
                    (0, 0),
                    "{desc}",
                );
                info.bit_count
            };
            let message = |err: crate::parser::ParseError| err.to_string();
            let bitmap = bitmap(width, height, bits_pixel, vec![0; 32]);
            let expected = expected.map_err(ToOwned::to_owned);

            assert_eq!(
                crate::parser::BitmapInfoHeader::try_from(&bitmap)
                    .map(bit_count)
                    .map_err(message),
                expected,
                "{desc}",
            );
            // The colors for 8 bits are not known.
            assert_eq!(
                DeviceIndependentBitmap::try_from(bitmap)
                    .map(|dib| {
                        assert_eq!(
                            matches!(dib.colors, crate::parser::Colors::Null),
                            bits_pixel > 8,
                            "{desc}",
                        );
                        bit_count(dib.dib_header_info)
                    })
                    .map_err(message),
                if bits_pixel == 8 {
                    Err("not supported: bitmap with 8 bits per pixel without \
                         a palette"
                        .to_owned())
                } else {
                    expected
                },
                "{desc}",
            );
        }
    }

    #[test]
    fn dibs_need_all_pixels() {
        for (size, expected) in [
            (0, Err("0 bytes of pixels instead of 6")),
            (5, Err("5 bytes of pixels instead of 6")),
            (6, Ok([5, 6, 0, 0, 3, 4, 0, 0, 1, 2, 0, 0])),
            (8, Ok([5, 6, 0, 0, 3, 4, 0, 0, 1, 2, 0, 0])),
        ] {
            let bits = [1, 2, 3, 4, 5, 6, 7, 8][..size].to_vec();
            let actual =
                DeviceIndependentBitmap::try_from(bitmap(1, 3, 16, bits))
                    .map(|dib| dib.bitmap_buffer.a_data)
                    .map_err(|err| err.to_string());
            let expected = expected.map(Vec::from).map_err(|cause| {
                format!("unexpected bytes pattern: Bitmap16 with {cause}")
            });

            assert_eq!(actual, expected, "{size} bytes");
        }
    }

    /// `calc_length` saturates for this bitmap.
    #[test]
    fn dibs_need_all_pixels_above_2_gib() {
        let bitmap = bitmap(i16::MAX, i16::MAX, 32, vec![]);

        assert_eq!(
            DeviceIndependentBitmap::try_from(bitmap)
                .map_err(|err| err.to_string())
                .err()
                .as_deref(),
            Some(
                "unexpected bytes pattern: Bitmap16 with 0 bytes of pixels \
                 instead of 4294705156",
            ),
        );
    }

    #[test]
    fn dibs_report_the_first_of_several_problems() {
        for (width, bits_pixel, expected) in [
            (0, 2, "not supported: DIB with 2 bits per pixel"),
            (0, 8, "not supported: bitmap of 0x2 pixels"),
            (
                3,
                8,
                "not supported: bitmap with 8 bits per pixel without a palette",
            ),
            (
                3,
                1,
                "unexpected bytes pattern: Bitmap16 with 0 bytes of pixels \
                 instead of 4",
            ),
        ] {
            let without_bits = bitmap(width, 2, bits_pixel, vec![]);

            assert_eq!(
                DeviceIndependentBitmap::try_from(without_bits)
                    .map_err(|err| err.to_string())
                    .err()
                    .as_deref(),
                Some(expected),
                "{width}x2, {bits_pixel} bits",
            );
        }
    }
}
