use crate::{imports::*, parser::*};

#[derive(Clone)]
pub struct Bitmap(Vec<u8>);

impl core::fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("Bitmap")
            .field(&format!("[u8; {}]", self.0.len()))
            .finish()
    }
}

impl Bitmap {
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }
}

impl From<DeviceIndependentBitmap> for Bitmap {
    fn from(dib: DeviceIndependentBitmap) -> Self {
        let dib = dib.expand_color_palette();

        let mut info_header = vec![];

        match dib.dib_header_info {
            BitmapInfoHeader::Core(BitmapInfoHeaderCore {
                header_size,
                width,
                height,
                planes,
                bit_count,
            }) => {
                info_header.extend(header_size.to_le_bytes());
                info_header.extend(width.to_le_bytes());
                info_header.extend(height.to_le_bytes());
                info_header.extend(planes.to_le_bytes());
                info_header.extend(u16::from(bit_count).to_le_bytes());
            }
            BitmapInfoHeader::Info(BitmapInfoHeaderInfo {
                header_size,
                width,
                height,
                planes,
                bit_count,
                compression,
                image_size,
                x_pels_per_meter,
                y_pels_per_meter,
                color_used,
                color_important,
            }) => {
                info_header.extend(header_size.to_le_bytes());
                info_header.extend(width.to_le_bytes());
                info_header.extend(height.to_le_bytes());
                info_header.extend(planes.to_le_bytes());
                info_header.extend(u16::from(bit_count).to_le_bytes());
                info_header.extend((compression as u32).to_le_bytes());
                info_header.extend(image_size.to_le_bytes());
                info_header.extend(x_pels_per_meter.to_le_bytes());
                info_header.extend(y_pels_per_meter.to_le_bytes());
                info_header.extend(color_used.to_le_bytes());
                info_header.extend(color_important.to_le_bytes());
            }
            BitmapInfoHeader::V4(BitmapInfoHeaderV4 {
                header_size,
                width,
                height,
                planes,
                bit_count,
                compression,
                image_size,
                x_pels_per_meter,
                y_pels_per_meter,
                color_used,
                color_important,
                red_mask,
                green_mask,
                blue_mask,
                alpha_mask,
                color_space_type,
                endpoints,
                gamma_red,
                gamma_green,
                gamma_blue,
            }) => {
                info_header.extend(header_size.to_le_bytes());
                info_header.extend(width.to_le_bytes());
                info_header.extend(height.to_le_bytes());
                info_header.extend(planes.to_le_bytes());
                info_header.extend(u16::from(bit_count).to_le_bytes());
                info_header.extend((compression as u32).to_le_bytes());
                info_header.extend(image_size.to_le_bytes());
                info_header.extend(x_pels_per_meter.to_le_bytes());
                info_header.extend(y_pels_per_meter.to_le_bytes());
                info_header.extend(color_used.to_le_bytes());
                info_header.extend(color_important.to_le_bytes());
                info_header.extend(red_mask.to_le_bytes());
                info_header.extend(green_mask.to_le_bytes());
                info_header.extend(blue_mask.to_le_bytes());
                info_header.extend(alpha_mask.to_le_bytes());
                info_header.extend((color_space_type as u32).to_le_bytes());
                info_header.extend(endpoints.red.x.to_le_bytes());
                info_header.extend(endpoints.red.y.to_le_bytes());
                info_header.extend(endpoints.red.z.to_le_bytes());
                info_header.extend(endpoints.green.x.to_le_bytes());
                info_header.extend(endpoints.green.y.to_le_bytes());
                info_header.extend(endpoints.green.z.to_le_bytes());
                info_header.extend(endpoints.blue.x.to_le_bytes());
                info_header.extend(endpoints.blue.y.to_le_bytes());
                info_header.extend(endpoints.blue.z.to_le_bytes());
                info_header.extend(gamma_red.to_le_bytes());
                info_header.extend(gamma_green.to_le_bytes());
                info_header.extend(gamma_blue.to_le_bytes());
            }
            BitmapInfoHeader::V5(BitmapInfoHeaderV5 {
                header_size,
                width,
                height,
                planes,
                bit_count,
                compression,
                image_size,
                x_pels_per_meter,
                y_pels_per_meter,
                color_used,
                color_important,
                red_mask,
                green_mask,
                blue_mask,
                alpha_mask,
                color_space_type,
                endpoints,
                gamma_red,
                gamma_green,
                gamma_blue,
                intent,
                profile_data,
                profile_size,
                reserved,
            }) => {
                info_header.extend(header_size.to_le_bytes());
                info_header.extend(width.to_le_bytes());
                info_header.extend(height.to_le_bytes());
                info_header.extend(planes.to_le_bytes());
                info_header.extend(u16::from(bit_count).to_le_bytes());
                info_header.extend((compression as u32).to_le_bytes());
                info_header.extend(image_size.to_le_bytes());
                info_header.extend(x_pels_per_meter.to_le_bytes());
                info_header.extend(y_pels_per_meter.to_le_bytes());
                info_header.extend(color_used.to_le_bytes());
                info_header.extend(color_important.to_le_bytes());
                info_header.extend(red_mask.to_le_bytes());
                info_header.extend(green_mask.to_le_bytes());
                info_header.extend(blue_mask.to_le_bytes());
                info_header.extend(alpha_mask.to_le_bytes());
                info_header.extend((color_space_type as u32).to_le_bytes());
                info_header.extend(endpoints.red.x.to_le_bytes());
                info_header.extend(endpoints.red.y.to_le_bytes());
                info_header.extend(endpoints.red.z.to_le_bytes());
                info_header.extend(endpoints.green.x.to_le_bytes());
                info_header.extend(endpoints.green.y.to_le_bytes());
                info_header.extend(endpoints.green.z.to_le_bytes());
                info_header.extend(endpoints.blue.x.to_le_bytes());
                info_header.extend(endpoints.blue.y.to_le_bytes());
                info_header.extend(endpoints.blue.z.to_le_bytes());
                info_header.extend(gamma_red.to_le_bytes());
                info_header.extend(gamma_green.to_le_bytes());
                info_header.extend(gamma_blue.to_le_bytes());
                info_header.extend((intent as u32).to_le_bytes());
                info_header.extend(profile_data.to_le_bytes());
                info_header.extend(profile_size.to_le_bytes());
                info_header.extend(reserved.to_le_bytes());
            }
        }

        // Only compressed bitmaps still have a color table here.
        if let Colors::RGBQuad(values) = dib.colors {
            for v in values {
                info_header.extend([v.red, v.green, v.blue, v.reserved]);
            }
        }

        let data = dib.bitmap_buffer.a_data;

        // BMP file header (14 bytes) + info header with colors + pixel data
        let bmp_file_header_size: u32 = 14;
        let info_header_len =
            u32::try_from(info_header.len()).expect("should be as u32");
        let data_len = u32::try_from(data.len()).expect("should be as u32");
        let file_size = bmp_file_header_size + info_header_len + data_len;
        let data_offset = bmp_file_header_size + info_header_len;

        let mut file_header = vec![];
        file_header.extend(b"BM");
        file_header.extend(file_size.to_le_bytes());
        file_header.extend(0u32.to_le_bytes());
        file_header.extend(data_offset.to_le_bytes());

        let data = {
            file_header.extend(info_header);
            file_header.extend(data);
            file_header
        };

        Self(data)
    }
}

impl From<(ColorRef, HatchStyle)> for Bitmap {
    fn from((color_ref, brush_hatch): (ColorRef, HatchStyle)) -> Self {
        const WIDTH: usize = 10;
        const HEIGHT: usize = 10;
        // BMP rows must be aligned to 4-byte boundaries.
        // 10 pixels * 8 bits = 80 bits → ceil(80/32)*4 = 12 bytes
        const ROW_BYTES: usize = 12;
        const ROW_PADDING: usize = ROW_BYTES - WIDTH;

        let mut a_data = Vec::with_capacity(ROW_BYTES * HEIGHT);

        // Generate 8-bit indexed pixel data (palette index per pixel)
        match brush_hatch {
            HatchStyle::HS_HORIZONTAL => {
                for i in 0..HEIGHT {
                    let v = u8::from(i == 0);
                    a_data.extend([v; WIDTH]);
                    a_data.extend([0u8; ROW_PADDING]);
                }
            }
            HatchStyle::HS_VERTICAL => {
                for _ in 0..HEIGHT {
                    a_data.push(1);
                    a_data.extend([0u8; WIDTH - 1]);
                    a_data.extend([0u8; ROW_PADDING]);
                }
            }
            HatchStyle::HS_FDIAGONAL => {
                for i in 0..HEIGHT {
                    for j in 0..WIDTH {
                        a_data.push(u8::from(i + j == 9));
                    }
                    a_data.extend([0u8; ROW_PADDING]);
                }
            }
            HatchStyle::HS_BDIAGONAL => {
                for i in 0..HEIGHT {
                    for j in 0..WIDTH {
                        a_data.push(u8::from(i == j));
                    }
                    a_data.extend([0u8; ROW_PADDING]);
                }
            }
            HatchStyle::HS_CROSS => {
                for i in 0..HEIGHT {
                    if i == 0 {
                        a_data.extend([1u8; WIDTH]);
                    } else {
                        a_data.push(1);
                        a_data.extend([0u8; WIDTH - 1]);
                    }
                    a_data.extend([0u8; ROW_PADDING]);
                }
            }
            HatchStyle::HS_DIAGCROSS => {
                for i in 0..HEIGHT {
                    for j in 0..WIDTH {
                        a_data.push(u8::from(i == j || i + j == 9));
                    }
                    a_data.extend([0u8; ROW_PADDING]);
                }
            }
        }

        DeviceIndependentBitmap {
            dib_header_info: BitmapInfoHeader::Info(BitmapInfoHeaderInfo {
                header_size: 40,
                width: 10,
                height: 10,
                planes: 1,
                // 8-bit indexed: one palette index per byte
                bit_count: BitCount::BI_BITCOUNT_3,
                compression: Compression::BI_RGB,
                image_size: 0,
                x_pels_per_meter: 0,
                y_pels_per_meter: 0,
                color_used: 2,
                color_important: 2,
            }),
            colors: Colors::RGBTriple(vec![
                RGBTriple { red: 0, green: 0, blue: 0 },
                RGBTriple {
                    red: color_ref.red,
                    green: color_ref.green,
                    blue: color_ref.blue,
                },
            ]),
            bitmap_buffer: BitmapBuffer { a_data },
        }
        .into()
    }
}

impl DeviceIndependentBitmap {
    fn expand_color_palette(self) -> Self {
        if matches!(
            self.colors,
            crate::parser::Colors::Null
                | crate::parser::Colors::PaletteIndices(_)
        ) || self.dib_header_info.is_compressed()
        {
            return self;
        }

        let Self { dib_header_info, colors, bitmap_buffer } = self;
        let bit_count = dib_header_info.bit_count();
        let palette: Vec<[u8; 3]> = match colors {
            Colors::RGBTriple(values) => {
                values.into_iter().map(|v| [v.red, v.green, v.blue]).collect()
            }
            Colors::RGBQuad(values) => {
                values.into_iter().map(|v| [v.red, v.green, v.blue]).collect()
            }
            _ => unreachable!(),
        };

        let new_bit_count = crate::parser::BitCount::BI_BITCOUNT_5;
        // With 3 bytes per pixel, the padding up to a multiple of 4 bytes is
        // the width modulo 4. Unlike the row size, this cannot overflow.
        let new_line_padding = dib_header_info.width() % 4;

        // Where usize has 32 bits, the row size can overflow. The saturated
        // value is longer than any record, so no row is found then.
        let line_bits =
            dib_header_info.width().saturating_mul(bit_count as usize);
        // `chunks_exact` panics for 0, which an empty row would result in.
        let line_bytes = (line_bits.div_ceil(32) * 4).max(4);
        let mut new_data = vec![];

        for line in bitmap_buffer
            .a_data
            .chunks_exact(line_bytes)
            .take(dib_header_info.height())
        {
            let mut reader = BitReader::new(line);

            for _ in 0..dib_header_info.width() {
                let Some(idx) = reader.read_bits(bit_count as u8) else {
                    break;
                };

                let rgb =
                    palette.get(idx as usize).copied().unwrap_or_else(|| {
                        warn!(
                            index = idx,
                            palette_size = palette.len(),
                            "palette index out of bounds, using black",
                        );
                        [0x00, 0x00, 0x00]
                    });

                new_data.extend(rgb);
            }

            new_data.extend(core::iter::repeat_n(0, new_line_padding));
        }

        Self {
            dib_header_info: match dib_header_info {
                crate::parser::BitmapInfoHeader::Core(v) => {
                    crate::parser::BitmapInfoHeader::Core(v)
                }
                crate::parser::BitmapInfoHeader::Info(v) => {
                    crate::parser::BitmapInfoHeader::Info(
                        crate::parser::BitmapInfoHeaderInfo {
                            bit_count: new_bit_count,
                            ..v
                        },
                    )
                }
                crate::parser::BitmapInfoHeader::V4(v) => {
                    crate::parser::BitmapInfoHeader::V4(
                        crate::parser::BitmapInfoHeaderV4 {
                            bit_count: new_bit_count,
                            ..v
                        },
                    )
                }
                crate::parser::BitmapInfoHeader::V5(v) => {
                    crate::parser::BitmapInfoHeader::V5(
                        crate::parser::BitmapInfoHeaderV5 {
                            bit_count: new_bit_count,
                            ..v
                        },
                    )
                }
            },
            colors: crate::parser::Colors::Null,
            bitmap_buffer: crate::parser::BitmapBuffer { a_data: new_data },
        }
    }
}

struct BitReader<'a> {
    data: &'a [u8],
    byte_index: usize,
    bit_index: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        BitReader { data, byte_index: 0, bit_index: 0 }
    }

    fn read_bits(&mut self, num_bits: u8) -> Option<u32> {
        if num_bits == 0 || num_bits > 32 {
            return None;
        }

        let mut value = 0u32;
        for _ in 0..num_bits {
            if self.byte_index >= self.data.len() {
                return None;
            }

            let bit = (self.data[self.byte_index] >> (7 - self.bit_index)) & 1;
            value = (value << 1) | u32::from(bit);

            self.bit_index += 1;
            if self.bit_index >= 8 {
                self.bit_index = 0;
                self.byte_index += 1;
            }
        }

        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fields of a DIB are public, so its buffer does not have to match
    /// the header, although the parser never produces such a value.
    #[test]
    fn expand_color_palette_stops_at_the_end_of_the_buffer() {
        struct TestCase {
            desc: &'static str,
            width: i32,
            height: i32,
            a_data: Vec<u8>,
            expected: Vec<u8>,
        }

        let row = [7, 8, 9, 7, 8, 9, 0, 0];
        let cases = [
            TestCase {
                desc: "Second row is missing",
                width: 2,
                height: 2,
                a_data: vec![0; 4],
                expected: row.to_vec(),
            },
            TestCase {
                desc: "Second row is incomplete",
                width: 2,
                height: 2,
                a_data: vec![0; 7],
                expected: row.to_vec(),
            },
            TestCase {
                desc: "More rows than the height",
                width: 2,
                height: -1,
                a_data: vec![0; 12],
                expected: row.to_vec(),
            },
            TestCase {
                desc: "Empty buffer",
                width: i32::MAX,
                height: i32::MAX,
                a_data: vec![],
                expected: vec![],
            },
            TestCase {
                desc: "Empty rows",
                width: 0,
                height: 1,
                a_data: vec![],
                expected: vec![],
            },
        ];

        for (i, case) in cases.into_iter().enumerate() {
            let dib = DeviceIndependentBitmap {
                dib_header_info: BitmapInfoHeader::Info(BitmapInfoHeaderInfo {
                    header_size: 40,
                    width: case.width,
                    height: case.height,
                    planes: 1,
                    bit_count: BitCount::BI_BITCOUNT_3,
                    compression: Compression::BI_RGB,
                    image_size: 0,
                    x_pels_per_meter: 0,
                    y_pels_per_meter: 0,
                    color_used: 1,
                    color_important: 0,
                }),
                colors: Colors::RGBQuad(vec![RGBQuad {
                    red: 7,
                    green: 8,
                    blue: 9,
                    reserved: 0,
                }]),
                bitmap_buffer: BitmapBuffer { a_data: case.a_data },
            };

            assert_eq!(
                dib.expand_color_palette().bitmap_buffer.a_data,
                case.expected,
                "case {i}: {}",
                case.desc,
            );
        }
    }
}
