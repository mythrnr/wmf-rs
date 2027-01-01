use crate::imports::*;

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
    pub fn calc_length(&self) -> usize {
        // Widen to i32 to prevent overflow.
        // Spec: (((Width * BitsPixel + 15) >> 4) << 1) * Height
        let w = i32::from(self.width);
        let bp = i32::from(self.bits_pixel);
        let h = i32::from(self.height);

        let row_words = (w.saturating_mul(bp).saturating_add(15)) >> 4;
        let row_bytes = row_words << 1;

        row_bytes.saturating_mul(h).unsigned_abs() as usize
    }

    /// Returns what a DIB with the same bits needs besides them. A Bitmap16
    /// has no color table.
    pub(crate) fn dib_header_and_colors(
        &self,
    ) -> Result<
        (crate::parser::BitmapInfoHeader, crate::parser::Colors),
        crate::parser::ParseError,
    > {
        Ok((self.try_into()?, crate::parser::Colors::Null))
    }
}

/// Fails if BitsPixel is not a value of the BitCount Enumeration, because a DIB
/// cannot have another depth.
impl TryFrom<&Bitmap16> for crate::parser::BitmapInfoHeader {
    type Error = crate::parser::ParseError;

    fn try_from(v: &Bitmap16) -> Result<Self, Self::Error> {
        let bit_count = crate::parser::BitCount::from_repr(v.bits_pixel.into())
            .ok_or_else(|| crate::parser::ParseError::NotSupported {
                cause: format!("DIB with {} bits per pixel", v.bits_pixel)
                    .into(),
            })?;

        Ok(Self::Core(crate::parser::BitmapInfoHeaderCore {
            header_size: crate::parser::BitmapInfoHeaderCore::HEADER_SIZE,
            width: v.width as u16,
            height: v.height as u16,
            planes: v.planes.into(),
            bit_count,
        }))
    }
}

/// Fails for the same depths as the conversion into a `BitmapInfoHeader`.
impl TryFrom<Bitmap16> for crate::parser::DeviceIndependentBitmap {
    type Error = crate::parser::ParseError;

    fn try_from(v: Bitmap16) -> Result<Self, Self::Error> {
        let (dib_header_info, colors) = v.dib_header_and_colors()?;

        Ok(Self {
            dib_header_info,
            colors,
            bitmap_buffer: crate::parser::BitmapBuffer { a_data: v.bits },
        })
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
    fn dibs_need_a_depth_of_bit_count() {
        use crate::parser::Colors;

        for (bits_pixel, expected) in [
            (0, Ok(crate::parser::BitCount::BI_BITCOUNT_0)),
            (1, Ok(crate::parser::BitCount::BI_BITCOUNT_1)),
            (2, Err("not supported: DIB with 2 bits per pixel")),
            (4, Ok(crate::parser::BitCount::BI_BITCOUNT_2)),
            (8, Ok(crate::parser::BitCount::BI_BITCOUNT_3)),
            (15, Err("not supported: DIB with 15 bits per pixel")),
            (16, Ok(crate::parser::BitCount::BI_BITCOUNT_4)),
            (24, Ok(crate::parser::BitCount::BI_BITCOUNT_5)),
            (32, Ok(crate::parser::BitCount::BI_BITCOUNT_6)),
            (255, Err("not supported: DIB with 255 bits per pixel")),
        ] {
            let bitmap = Bitmap16 {
                typ: 0,
                width: 3,
                height: 2,
                width_bytes: 4,
                planes: 1,
                bits_pixel,
                bits: vec![1, 2, 3],
            };
            let bit_count = |header| {
                let crate::parser::BitmapInfoHeader::Core(core) = header else {
                    panic!("{bits_pixel}: {header:?}");
                };

                assert_eq!(
                    (core.header_size, core.width, core.height),
                    (12, 3, 2),
                );
                assert_eq!(core.planes, 1);
                core.bit_count
            };
            let expected = expected.map_err(ToOwned::to_owned);
            let message = |err: crate::parser::ParseError| err.to_string();

            assert_eq!(
                crate::parser::BitmapInfoHeader::try_from(&bitmap)
                    .map(bit_count)
                    .map_err(message),
                expected,
            );
            assert_eq!(
                crate::parser::DeviceIndependentBitmap::try_from(bitmap)
                    .map(|dib| {
                        assert!(matches!(dib.colors, Colors::Null));
                        assert_eq!(dib.bitmap_buffer.a_data, [1, 2, 3]);
                        bit_count(dib.dib_header_info)
                    })
                    .map_err(message),
                expected,
            );
        }
    }
}
