use super::{BLACK, create_palette, select, select_palette};

const BI_BITFIELDS: u32 = 3;
const BMP_FILE_HEADER_SIZE: usize = 14;
const INFO_HEADER_SIZE: usize = 40;

const BI_RGB: u32 = 0;

const BI_RLE8: u32 = 1;

const BI_RLE4: u32 = 2;

const DIB_PAL_COLORS: u16 = 1;

const DIB_PAL_INDICES: u16 = 2;

const DIB_RGB_COLORS: u16 = 0;

const LCS_SRGB: u32 = 0x7352_4742;

const META_BITBLT: u16 = 0x0922;

const META_CREATEPATTERNBRUSH: u16 = 0x01F9;

const META_DIBBITBLT: u16 = 0x0940;

const META_DIBSTRETCHBLT: u16 = 0x0B41;

const META_FILLREGION: u16 = 0x0228;

const META_SETBKCOLOR: u16 = 0x0201;
const META_SETBKMODE: u16 = 0x0102;

const META_SETDIBTODEV: u16 = 0x0D33;

const META_SETTEXTCOLOR: u16 = 0x0209;

const META_STRETCHBLT: u16 = 0x0B23;

const META_STRETCHDIB: u16 = 0x0F43;

const PATCOPY: u32 = 0x00F0_0021;

const SRCCOPY: u32 = 0x00CC_0020;

const BLUE: [u8; 4] = [0xFF, 0x00, 0x00, 0x00];

const GREEN: [u8; 4] = [0x00, 0xFF, 0x00, 0x00];

const RED: [u8; 4] = [0x00, 0x00, 0xFF, 0x00];

/// The colors of a Bitmap16 with 4 bits per pixel.
const VGA_COLORS: [[u8; 4]; 16] = [
    BLACK,
    [0x00, 0x00, 0x80, 0x00],
    [0x00, 0x80, 0x00, 0x00],
    [0x00, 0x80, 0x80, 0x00],
    [0x80, 0x00, 0x00, 0x00],
    [0x80, 0x00, 0x80, 0x00],
    [0x80, 0x80, 0x00, 0x00],
    [0x80, 0x80, 0x80, 0x00],
    [0xC0, 0xC0, 0xC0, 0x00],
    RED,
    GREEN,
    [0x00, 0xFF, 0xFF, 0x00],
    BLUE,
    [0xFF, 0x00, 0xFF, 0x00],
    [0xFF, 0xFF, 0x00, 0x00],
    super::WHITE,
];

/// The color masks for 5 bits of red, 6 bits of green and 5 bits of blue.
const MASKS_565: [[u8; 4]; 3] =
    [[0x00, 0xF8, 0x00, 0x00], [0xE0, 0x07, 0x00, 0x00], [
        0x1F, 0x00, 0x00, 0x00,
    ]];

/// A bitmap as it is stored in a file.
struct Bitmap16 {
    width: i16,
    height: i16,
    bits_pixel: u8,
    bits: Vec<u8>,
}

impl Bitmap16 {
    fn header(&self) -> [u8; 10] {
        let [width, height] = [self.width, self.height].map(i16::to_le_bytes);

        // Type, Width, Height, WidthBytes, Planes, BitsPixel
        let mut bytes = [0; 10];
        bytes[2..4].copy_from_slice(&width);
        bytes[4..6].copy_from_slice(&height);
        bytes[8] = 1;
        bytes[9] = self.bits_pixel;
        bytes
    }

    fn to_bytes(&self) -> Vec<u8> {
        [&self.header()[..], &self.bits].concat()
    }
}

/// A DIB as it is stored in a file, with a 40-byte BitmapInfoHeader.
#[derive(Clone)]
struct Dib {
    width: i32,
    height: i32,
    bit_count: u16,
    compression: u32,
    image_size: u32,
    color_used: u32,
    colors: Vec<[u8; 4]>,
    data: Vec<u8>,
}

impl Dib {
    fn header(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend(40_u32.to_le_bytes());
        bytes.extend(self.width.to_le_bytes());
        bytes.extend(self.height.to_le_bytes());
        bytes.extend(1_u16.to_le_bytes()); // Planes
        bytes.extend(self.bit_count.to_le_bytes());
        bytes.extend(self.compression.to_le_bytes());
        bytes.extend(self.image_size.to_le_bytes());
        bytes.extend([0; 8]); // XPelsPerMeter, YPelsPerMeter
        bytes.extend(self.color_used.to_le_bytes());
        bytes.extend(0_u32.to_le_bytes()); // ColorImportant
        bytes
    }

    /// The BMP file with the same content.
    fn to_bmp(&self) -> Vec<u8> {
        let content = self.to_bytes();
        let file_size =
            u32::try_from(BMP_FILE_HEADER_SIZE + content.len()).unwrap();
        let data_offset = file_size - u32::try_from(self.data.len()).unwrap();

        let mut bytes = b"BM".to_vec();
        bytes.extend(file_size.to_le_bytes());
        bytes.extend(0_u32.to_le_bytes());
        bytes.extend(data_offset.to_le_bytes());
        bytes.extend(content);
        bytes
    }

    fn to_bytes(&self) -> Vec<u8> {
        [&self.header()[..], &self.colors.concat(), &self.data].concat()
    }
}

fn bit_blt(bitmap: &Bitmap16) -> Vec<u8> {
    let mut params = SRCCOPY.to_le_bytes().to_vec();
    // YSrc, XSrc, Height, Width, YDest, XDest
    for value in [0_u16, 0, 10, 10, 0, 0] {
        params.extend(value.to_le_bytes());
    }
    params.extend(bitmap.to_bytes());

    super::record_from_bytes(META_BITBLT, &params)
}

fn create_bitmap16_brush(bitmap: &Bitmap16) -> Vec<u8> {
    let mut params = bitmap.header().to_vec();
    params.extend([0xEE; 4 + 18]); // Rest of the Bitmap16, Reserved
    params.extend(&bitmap.bits);

    super::record_from_bytes(META_CREATEPATTERNBRUSH, &params)
}

fn create_dib_brush(color_usage: u16, dib: &[u8]) -> Vec<u8> {
    const BS_DIBPATTERNPT: u16 = 6;

    let params =
        [&BS_DIBPATTERNPT.to_le_bytes()[..], &color_usage.to_le_bytes(), dib]
            .concat();

    super::record_from_bytes(super::META_DIBCREATEPATTERNBRUSH, &params)
}

/// Fills a rectangle with the selected brush.
fn pattern_copy() -> Vec<u8> {
    let mut params = PATCOPY.to_le_bytes().to_vec();
    // YSrc, XSrc, Reserved, Height, Width, YDest, XDest
    for value in [0_u16, 0, 0, 10, 10, 0, 0] {
        params.extend(value.to_le_bytes());
    }

    super::record_from_bytes(META_DIBBITBLT, &params)
}

/// Sets the text color and the background color.
fn set_colors(text: [u8; 4], background: [u8; 4]) -> Vec<u8> {
    let color = |function, [blue, green, red, _]: [u8; 4]| {
        super::record_from_bytes(function, &[red, green, blue, 0])
    };

    [color(META_SETTEXTCOLOR, text), color(META_SETBKCOLOR, background)]
        .concat()
}

fn set_dib_to_dev(color_usage: u16, dib: &[u8]) -> Vec<u8> {
    let mut params = color_usage.to_le_bytes().to_vec();
    // ScanCount, StartScan, yDib, xDib, Height, Width, yDest, xDest
    for value in [1_u16, 0, 0, 0, 10, 10, 0, 0] {
        params.extend(value.to_le_bytes());
    }
    params.extend(dib);

    super::record_from_bytes(META_SETDIBTODEV, &params)
}

fn stretch_blt(bitmap: &Bitmap16) -> Vec<u8> {
    let mut params = SRCCOPY.to_le_bytes().to_vec();
    // SrcHeight, SrcWidth, YSrc, XSrc, DestHeight, DestWidth, YDest, XDest
    for value in [bitmap.height, bitmap.width, 0, 0, 10, 10, 0, 0] {
        params.extend(value.to_le_bytes());
    }
    params.extend(bitmap.to_bytes());

    super::record_from_bytes(META_STRETCHBLT, &params)
}

fn stretch_dib(color_usage: u16, dib: &[u8]) -> Vec<u8> {
    let mut params = SRCCOPY.to_le_bytes().to_vec();
    params.extend(color_usage.to_le_bytes());
    // SrcHeight, SrcWidth, YSrc, XSrc, DestHeight, DestWidth, yDst, xDst
    for value in [1_u16, 2, 0, 0, 10, 10, 0, 0] {
        params.extend(value.to_le_bytes());
    }
    params.extend(dib);

    super::record_from_bytes(META_STRETCHDIB, &params)
}

/// A metafile that draws `dib` with a single META_SETDIBTODEV record.
fn wmf_with_dib(color_usage: u16, dib: &[u8]) -> Vec<u8> {
    super::wmf(0, &[set_dib_to_dev(color_usage, dib)])
}

/// Returns the content of the only image in the document.
fn embedded_bmp(svg: &[u8]) -> Vec<u8> {
    let mut images = embedded_images(svg);
    let bmp = images.pop().expect("the document has no image");
    assert!(images.is_empty(), "the document has several images");
    bmp
}

/// Returns the content of every image in the document.
fn embedded_images(svg: &[u8]) -> Vec<Vec<u8>> {
    use base64::Engine;

    core::str::from_utf8(svg)
        .expect("SVG output is not UTF-8")
        .split("data:image/bmp;base64,")
        .skip(1)
        .map(|rest| {
            let (encoded, _) =
                rest.split_once('"').expect("unterminated attribute");

            base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .expect("invalid base64")
        })
        .collect()
}

/// A bitmap of 2x1 pixels with the first two colors of the selected palette.
fn dib_with_palette_indices() -> Vec<u8> {
    let mut dib = Dib {
        width: 2,
        height: 1,
        bit_count: 1,
        compression: BI_RGB,
        image_size: 0,
        color_used: 0,
        colors: vec![],
        data: vec![],
    }
    .header();
    dib.extend([0, 0, 1, 0]); // Palette indexes 0 and 1
    dib.extend([0b0100_0000, 0, 0, 0]);
    dib
}

/// A BitmapV5Header for 2x1 pixels without compression. The fields behind
/// Compression have different values. ColorUsed is 0.
fn v5_header(bit_count: u16, color_space: u32) -> Vec<u8> {
    let mut header = Dib {
        width: 2,
        height: 1,
        bit_count,
        compression: BI_RGB,
        image_size: 20,
        color_used: 0,
        colors: vec![],
        data: vec![],
    }
    .header();
    header[..4].copy_from_slice(&124_u32.to_le_bytes());
    header[24..28].copy_from_slice(&21_u32.to_le_bytes()); // XPelsPerMeter
    header[28..32].copy_from_slice(&22_u32.to_le_bytes()); // YPelsPerMeter
    header[36..40].copy_from_slice(&23_u32.to_le_bytes()); // ColorImportant
    // Masks, AlphaMask
    header.extend((24..=27_u32).flat_map(u32::to_le_bytes));
    header.extend(color_space.to_le_bytes());
    // Endpoints, GammaRed, GammaGreen, GammaBlue
    header.extend((5..=16_u32).flat_map(u32::to_le_bytes));
    header.extend(4_u32.to_le_bytes()); // Intent
    // ProfileData, ProfileSize, Reserved
    header.extend((17..=19_u32).flat_map(u32::to_le_bytes));
    header
}

/// Returns the first two colors of a BMP with a 40-byte header.
fn first_two_colors(bmp: &[u8]) -> [[u8; 4]; 2] {
    let table = &bmp[BMP_FILE_HEADER_SIZE + INFO_HEADER_SIZE..][..8];

    [table[..4].try_into().unwrap(), table[4..].try_into().unwrap()]
}

#[test]
fn dib_is_embedded_as_bmp() {
    struct TestCase {
        desc: &'static str,
        dib: Dib,
        expected: Dib,
    }

    let base = Dib {
        width: 2,
        height: 1,
        bit_count: 8,
        compression: BI_RGB,
        image_size: 0,
        color_used: 2,
        colors: vec![BLUE, RED],
        data: vec![1, 0, 0, 0],
    };
    let rle8 = Dib {
        width: 4,
        compression: BI_RLE8,
        image_size: 6,
        // 3 x index 1, 1 x index 0, end of bitmap
        data: vec![3, 1, 1, 0, 0, 1],
        ..base.clone()
    };

    let cases = [
        TestCase {
            desc: "Indexed colors are kept, with their color table",
            dib: base.clone(),
            expected: base.clone(),
        },
        TestCase {
            desc: "ColorUsed 0 stands for a full color table",
            dib: Dib { bit_count: 1, color_used: 0, ..base.clone() },
            expected: Dib { bit_count: 1, color_used: 0, ..base.clone() },
        },
        TestCase {
            desc: "ColorUsed above the maximum is corrected",
            dib: Dib { bit_count: 1, color_used: 3, ..base.clone() },
            expected: Dib { bit_count: 1, color_used: 2, ..base.clone() },
        },
        TestCase {
            desc: "RLE8 is kept as it is, with its color table",
            dib: rle8.clone(),
            expected: rle8,
        },
        TestCase {
            desc: "24 bits per pixel are kept as they are",
            dib: Dib {
                width: 1,
                bit_count: 24,
                color_used: 0,
                colors: vec![],
                data: vec![1, 2, 3, 0],
                ..base.clone()
            },
            expected: Dib {
                width: 1,
                bit_count: 24,
                color_used: 0,
                colors: vec![],
                data: vec![1, 2, 3, 0],
                ..base
            },
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let wmf = wmf_with_dib(DIB_RGB_COLORS, &case.dib.to_bytes());
        let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
            .unwrap_or_else(|err| {
                panic!("case {i}: {}: conversion failed: {err}", case.desc)
            });

        assert_eq!(
            embedded_bmp(&svg),
            case.expected.to_bmp(),
            "case {i}: {}",
            case.desc,
        );
    }
}

/// The masks follow a 40-byte header whatever ColorUsed says, because it only
/// counts the entries of the color table behind them.
#[test]
fn dib_with_color_masks_is_embedded_with_them() {
    struct TestCase {
        desc: &'static str,
        color_usage: u16,
        dib: Dib,
        /// The color table that follows the masks.
        table: Vec<u8>,
    }

    let bits_16 = Dib {
        width: 2,
        height: 1,
        bit_count: 16,
        compression: BI_BITFIELDS,
        image_size: 0,
        color_used: 0,
        colors: MASKS_565.to_vec(),
        data: vec![0x00, 0xF8, 0x1F, 0x00],
    };
    let bits_32 = Dib {
        width: 1,
        bit_count: 32,
        colors: vec![[0x00, 0x00, 0xFF, 0x00], [0x00, 0xFF, 0x00, 0x00], [
            0xFF, 0x00, 0x00, 0x00,
        ]],
        data: vec![0x01, 0x02, 0x03, 0x00],
        ..bits_16.clone()
    };

    let cases = [
        TestCase {
            desc: "16 bits per pixel",
            color_usage: DIB_RGB_COLORS,
            dib: bits_16.clone(),
            table: vec![],
        },
        TestCase {
            desc: "32 bits per pixel",
            color_usage: DIB_RGB_COLORS,
            dib: bits_32.clone(),
            table: vec![],
        },
        TestCase {
            desc: "Masks that use the highest byte",
            color_usage: DIB_RGB_COLORS,
            dib: Dib {
                colors: vec![
                    [0x00, 0x00, 0x00, 0xFF],
                    [0x00, 0x00, 0xFF, 0x00],
                    [0x00, 0xFF, 0x00, 0x00],
                ],
                ..bits_32
            },
            table: vec![],
        },
        TestCase {
            desc: "Color table with fewer entries than there are masks",
            color_usage: DIB_RGB_COLORS,
            dib: Dib { color_used: 1, ..bits_16.clone() },
            table: BLUE.to_vec(),
        },
        TestCase {
            desc: "Color table with as many entries as there are masks",
            color_usage: DIB_RGB_COLORS,
            dib: Dib { color_used: 3, ..bits_16.clone() },
            table: [BLUE, RED, BLACK].concat(),
        },
        TestCase {
            desc: "Color table with palette indexes",
            color_usage: DIB_PAL_COLORS,
            dib: Dib { color_used: 2, ..bits_16.clone() },
            table: vec![1, 0, 2, 0],
        },
        TestCase {
            desc: "Pixels that are palette indexes",
            color_usage: DIB_PAL_INDICES,
            dib: bits_16,
            table: vec![],
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let dib = [
            &case.dib.header()[..],
            &case.dib.colors.concat(),
            &case.table,
            &case.dib.data,
        ]
        .concat();
        let wmf = wmf_with_dib(case.color_usage, &dib);
        let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
            .unwrap_or_else(|err| {
                panic!("case {i}: {}: conversion failed: {err}", case.desc)
            });

        assert_eq!(
            embedded_bmp(&svg),
            case.dib.to_bmp(),
            "case {i}: {}",
            case.desc,
        );
    }
}

/// These records have no field for the color usage, so their color tables
/// always contain RGB values.
#[test]
fn dib_is_embedded_by_records_without_color_usage() {
    struct Record {
        desc: &'static str,
        function: u16,
        /// The fields between the raster operation and the DIB.
        fields: &'static [u16],
    }

    struct TestCase {
        desc: &'static str,
        dib: Dib,
    }

    let records = [
        Record {
            desc: "META_DIBBITBLT",
            function: META_DIBBITBLT,
            // YSrc, XSrc, Height, Width, YDest, XDest
            fields: &[0, 0, 1, 2, 0, 0],
        },
        Record {
            desc: "META_DIBSTRETCHBLT",
            function: META_DIBSTRETCHBLT,
            // SrcHeight, SrcWidth, YSrc, XSrc,
            // DestHeight, DestWidth, YDest, XDest
            fields: &[1, 2, 0, 0, 1, 2, 0, 0],
        },
    ];

    let bits_1 = Dib {
        width: 2,
        height: 1,
        bit_count: 1,
        compression: BI_RGB,
        image_size: 0,
        color_used: 0,
        colors: vec![BLUE, RED],
        data: vec![0b0100_0000, 0, 0, 0],
    };
    let cases = [
        TestCase {
            desc: "1 bit per pixel with a full color table",
            dib: bits_1.clone(),
        },
        TestCase {
            desc: "4 bits per pixel with a partial color table",
            dib: Dib {
                bit_count: 4,
                color_used: 2,
                data: vec![0x01, 0, 0, 0],
                ..bits_1.clone()
            },
        },
        TestCase {
            desc: "8 bits per pixel with a partial color table",
            dib: Dib {
                bit_count: 8,
                color_used: 2,
                data: vec![0, 1, 0, 0],
                ..bits_1.clone()
            },
        },
        TestCase {
            desc: "RLE8",
            dib: Dib {
                bit_count: 8,
                compression: BI_RLE8,
                image_size: 6,
                color_used: 2,
                // 1 x index 0, 1 x index 1, end of bitmap
                data: vec![1, 0, 1, 1, 0, 1],
                ..bits_1.clone()
            },
        },
        TestCase {
            desc: "16 bits per pixel with color masks",
            dib: Dib {
                bit_count: 16,
                compression: BI_BITFIELDS,
                colors: MASKS_565.to_vec(),
                data: vec![0x00, 0xF8, 0x1F, 0x00],
                ..bits_1.clone()
            },
        },
        TestCase {
            desc: "24 bits per pixel",
            dib: Dib {
                bit_count: 24,
                colors: vec![],
                data: vec![1, 2, 3, 4, 5, 6, 0, 0],
                ..bits_1
            },
        },
    ];

    for record in &records {
        for (i, case) in cases.iter().enumerate() {
            let desc = format!("{}: case {i}: {}", record.desc, case.desc);
            let mut params = SRCCOPY.to_le_bytes().to_vec();
            for value in record.fields {
                params.extend(value.to_le_bytes());
            }
            params.extend(case.dib.to_bytes());

            let record = super::record_from_bytes(record.function, &params);
            let wmf = super::wmf(0, &[record]);
            let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
                .unwrap_or_else(|err| {
                    panic!("{desc}: conversion failed: {err}")
                });

            assert_eq!(embedded_bmp(&svg), case.dib.to_bmp(), "{desc}");
        }
    }
}

#[test]
fn hatch_is_drawn_in_its_color() {
    struct TestCase {
        desc: &'static str,
        /// Red, green and blue.
        color: [u8; 3],
        expected: [u8; 4],
    }

    let cases = [
        TestCase { desc: "red", color: [0xFF, 0x00, 0x00], expected: RED },
        TestCase {
            desc: "green",
            color: [0x00, 0xFF, 0x00],
            expected: [0x00, 0xFF, 0x00, 0x00],
        },
        TestCase { desc: "blue", color: [0x00, 0x00, 0xFF], expected: BLUE },
        TestCase {
            desc: "mixed",
            color: [0x12, 0x34, 0x56],
            expected: [0x56, 0x34, 0x12, 0x00],
        },
    ];

    for case in cases {
        let [red, green, blue] = case.color;
        let bitmap = wmf_core::converter::Bitmap::from((
            wmf_core::parser::ColorRef { red, green, blue, reserved: 0 },
            wmf_core::parser::HatchStyle::HS_CROSS,
        ));

        // The color table follows the headers of 14 and 40 bytes.
        assert_eq!(
            bitmap.as_slice()[BMP_FILE_HEADER_SIZE + INFO_HEADER_SIZE..][..8],
            [BLACK, case.expected].concat(),
            "{}",
            case.desc,
        );
    }
}

/// Pixel data can have megabytes, so only its size is shown.
#[test]
fn debug_output_leaves_out_pixels() {
    use wmf_core::parser::BitmapBuffer;

    let bitmap16 = wmf_core::parser::Bitmap16 {
        typ: 0,
        width: 2,
        height: 1,
        width_bytes: 2,
        planes: 1,
        bits_pixel: 8,
        bits: vec![1, 2],
    };
    let record = wmf_core::parser::META_CREATEPATTERNBRUSH {
        record_size: wmf_core::parser::RecordSize::from_raw(0),
        record_function: 0,
        bitmap16: bitmap16.clone(),
        reserved: [0; 18],
        pattern: vec![0; 3],
    };

    for (actual, expected) in [
        (
            format!(
                "{:?}",
                wmf_core::converter::Bitmap::from((
                    wmf_core::parser::ColorRef::black(),
                    wmf_core::parser::HatchStyle::HS_CROSS,
                ))
            ),
            r#"Bitmap("[u8; 182]")"#,
        ),
        (
            format!("{bitmap16:?}"),
            "Bitmap16 { typ: 0, width: 2, height: 1, width_bytes: 2, planes: \
             1, bits_pixel: 8, bits: \"[u8; 2]\" }",
        ),
        (
            format!("{:?}", BitmapBuffer { a_data: vec![0; 5] }),
            r#"BitmapBuffer { a_data: "[u8; 5]" }"#,
        ),
        (
            format!("{record:?}"),
            "META_CREATEPATTERNBRUSH { record_size: RecordSize(size: \
             0x00000000, consumed_bytes: 0), record_function: 0, bitmap16: \
             Bitmap16 { typ: 0, width: 2, height: 1, width_bytes: 2, planes: \
             1, bits_pixel: 8, bits: \"[u8; 2]\" }, reserved: [0, 0, 0, 0, 0, \
             0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], pattern: \"[u8; 3]\" }",
        ),
    ] {
        assert_eq!(actual, expected);
    }
}

/// The rows are listed from the bottom to the top, as they are stored.
#[test]
fn hatch_has_its_pattern() {
    use wmf_core::converter::Bitmap;

    const COLOR_TABLE_SIZE: usize = 8;
    const ROW_BYTES: usize = 12;
    const WIDTH: usize = 10;

    const FULL: &str = "##########";
    const LEFT: &str = "#.........";
    const NONE: &str = "..........";

    let falling = [
        ".........#",
        "........#.",
        ".......#..",
        "......#...",
        ".....#....",
        "....#.....",
        "...#......",
        "..#.......",
        ".#........",
        "#.........",
    ];
    let rising = [
        "#.........",
        ".#........",
        "..#.......",
        "...#......",
        "....#.....",
        ".....#....",
        "......#...",
        ".......#..",
        "........#.",
        ".........#",
    ];
    let crossed = [
        "#........#",
        ".#......#.",
        "..#....#..",
        "...#..#...",
        "....##....",
        "....##....",
        "...#..#...",
        "..#....#..",
        ".#......#.",
        "#........#",
    ];
    let first = |first, others| {
        let mut rows = [others; 10];
        rows[0] = first;
        rows
    };

    for (style, expected) in [
        (wmf_core::parser::HatchStyle::HS_HORIZONTAL, first(FULL, NONE)),
        (wmf_core::parser::HatchStyle::HS_VERTICAL, [LEFT; 10]),
        (wmf_core::parser::HatchStyle::HS_FDIAGONAL, falling),
        (wmf_core::parser::HatchStyle::HS_BDIAGONAL, rising),
        (wmf_core::parser::HatchStyle::HS_CROSS, first(FULL, LEFT)),
        (wmf_core::parser::HatchStyle::HS_DIAGCROSS, crossed),
    ] {
        let bitmap = Bitmap::from((wmf_core::parser::ColorRef::black(), style));
        let (header, rows) = bitmap.as_slice().split_at(
            BMP_FILE_HEADER_SIZE + INFO_HEADER_SIZE + COLOR_TABLE_SIZE,
        );
        // Width, Height
        assert_eq!(header[18..26], [10, 0, 0, 0, 10, 0, 0, 0], "{style:?}");

        let actual: Vec<String> = rows
            .chunks(ROW_BYTES)
            .map(|row| {
                assert_eq!(row[WIDTH..], [0; 2], "{style:?}: padding");
                row[..WIDTH]
                    .iter()
                    .map(|index| if *index == 1 { '#' } else { '.' })
                    .collect()
            })
            .collect();

        assert_eq!(actual, expected, "{style:?}");
    }
}

#[test]
fn dib_headers_are_kept() {
    // The color table of a BitmapCoreHeader has 3 bytes per entry.
    let mut core = Vec::new();
    core.extend(12_u32.to_le_bytes()); // HeaderSize
    core.extend(2_u16.to_le_bytes()); // Width
    core.extend(1_u16.to_le_bytes()); // Height
    core.extend(1_u16.to_le_bytes()); // Planes
    core.extend(1_u16.to_le_bytes()); // BitCount
    core.extend(&BLUE[..3]);
    core.extend(&RED[..3]);
    core.extend([0b1000_0000, 0, 0, 0]);

    let info = Dib {
        width: 2,
        height: 1,
        bit_count: 16,
        compression: BI_BITFIELDS,
        image_size: 0,
        color_used: 0,
        colors: vec![],
        data: vec![],
    };

    // A BitmapV4Header contains the masks, so no others follow it.
    let mut v4 = info.header();
    v4[..4].copy_from_slice(&108_u32.to_le_bytes());
    v4.extend(MASKS_565.concat());
    v4.extend(0_u32.to_le_bytes()); // AlphaMask
    v4.extend(LCS_SRGB.to_le_bytes());
    v4.extend([0; 48]); // Endpoints, GammaRed, GammaGreen, GammaBlue
    v4.extend([0x00, 0xF8, 0x1F, 0x00]);

    let mut v5 = v5_header(24, LCS_SRGB);
    v5.extend([1, 2, 3, 4, 5, 6, 0, 0]);

    for (desc, dib) in [
        ("BitmapCoreHeader", core),
        ("BitmapV4Header", v4),
        ("BitmapV5Header", v5),
    ] {
        let wmf = wmf_with_dib(DIB_RGB_COLORS, &dib);
        let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
            .unwrap_or_else(|err| panic!("{desc}: conversion failed: {err}"));

        assert_eq!(embedded_bmp(&svg)[BMP_FILE_HEADER_SIZE..], dib, "{desc}");
    }
}

/// The BMP gets a header of a defined size. The fields that the DIB lacks are
/// 0.
#[test]
fn dib_headers_of_unusual_sizes_are_completed() {
    let full_header = v5_header(1, LCS_SRGB);
    let colors_and_pixels = [RED, BLUE, [0x40, 0, 0, 0]].concat();

    for (size, bmp_header_size) in [
        (16_u8, 40_u8),
        (39, 40),
        (41, 108),
        (52, 108),
        (56, 108),
        (107, 108),
        (109, 124),
        (112, 124),
        (123, 124),
    ] {
        let mut header = full_header[..size.into()].to_vec();
        header[0] = size;
        let dib = [&header[..], &colors_and_pixels].concat();

        header[0] = bmp_header_size;
        header.resize(bmp_header_size.into(), 0);
        let expected = [&header[..], &colors_and_pixels].concat();

        let wmf = wmf_with_dib(DIB_RGB_COLORS, &dib);
        let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
            .unwrap_or_else(|err| panic!("{size}: conversion failed: {err}"));
        let bmp = embedded_bmp(&svg);
        let (file_header, content) = bmp.split_at(BMP_FILE_HEADER_SIZE);
        let data_offset = file_header.len() + usize::from(bmp_header_size) + 8;

        assert_eq!(content, expected, "{size}");
        assert_eq!(
            file_header[10..],
            u32::try_from(data_offset).unwrap().to_le_bytes(),
            "{size}: position of the pixels",
        );
    }
}

/// The profile is behind the pixels and not part of the BMP.
#[test]
fn dibs_do_not_refer_to_their_color_profile() {
    const LCS_PROFILE_EMBEDDED: u32 = 0x4D42_4544;
    const LCS_PROFILE_LINKED: u32 = 0x4C49_4E4B;
    const LCS_WINDOWS_COLOR_SPACE: u32 = 0x5769_6E20;

    for (color_space, keeps_profile) in [
        (0, true), // LCS_CALIBRATED_RGB
        (LCS_SRGB, true),
        (LCS_WINDOWS_COLOR_SPACE, true),
        (LCS_PROFILE_EMBEDDED, false),
        (LCS_PROFILE_LINKED, false),
    ] {
        let full_header = v5_header(24, color_space);

        for size in [108_u8, 124] {
            let mut dib = full_header[..size.into()].to_vec();
            dib[0] = size;
            dib.extend([1, 2, 3, 4, 5, 6, 0, 0]);
            let mut expected = dib.clone();
            if !keeps_profile {
                expected[56..60].copy_from_slice(&LCS_SRGB.to_le_bytes());
                if size == 124 {
                    expected[112..120].fill(0); // ProfileData, ProfileSize
                }
            }

            let wmf = wmf_with_dib(DIB_RGB_COLORS, &dib);
            let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
                .expect("conversion failed");

            assert_eq!(
                embedded_bmp(&svg)[BMP_FILE_HEADER_SIZE..],
                expected,
                "{color_space:#X}, {size} bytes",
            );
        }
    }
}

/// None of these files is larger than a few hundred bytes, so whatever the
/// header claims, converting them must stay cheap and must not panic.
#[test]
fn dib_header_does_not_control_resource_use() {
    struct TestCase {
        desc: &'static str,
        color_usage: u16,
        dib: Dib,
        converts: bool,
    }

    const MAX_PEAK_BYTES: usize = 1024 * 1024;

    let base = Dib {
        width: 1,
        height: 1,
        bit_count: 8,
        compression: BI_RGB,
        image_size: 0,
        color_used: 1,
        colors: vec![BLACK],
        data: vec![0; 4],
    };

    let cases = [
        TestCase {
            desc: "RLE8 without any pixel data",
            color_usage: DIB_RGB_COLORS,
            dib: Dib { compression: BI_RLE8, data: vec![], ..base.clone() },
            converts: true,
        },
        TestCase {
            desc: "RLE4 whose row size overflows 32 bits",
            color_usage: DIB_RGB_COLORS,
            dib: Dib {
                width: 0x4000_0000,
                height: 4,
                bit_count: 4,
                compression: BI_RLE4,
                data: vec![],
                ..base.clone()
            },
            converts: true,
        },
        TestCase {
            desc: "RLE8 with the largest dimensions",
            color_usage: DIB_RGB_COLORS,
            dib: Dib {
                width: i32::MAX,
                height: i32::MIN,
                compression: BI_RLE8,
                data: vec![],
                ..base.clone()
            },
            converts: true,
        },
        TestCase {
            desc: "Largest ColorUsed with 8 bits per pixel",
            color_usage: DIB_RGB_COLORS,
            dib: Dib { color_used: u32::MAX, ..base.clone() },
            converts: false,
        },
        TestCase {
            desc: "Largest ColorUsed with 24 bits per pixel",
            color_usage: DIB_RGB_COLORS,
            dib: Dib { bit_count: 24, color_used: u32::MAX, ..base.clone() },
            converts: false,
        },
        TestCase {
            desc: "Largest ColorUsed with palette indexes",
            color_usage: DIB_PAL_COLORS,
            dib: Dib { bit_count: 24, color_used: u32::MAX, ..base.clone() },
            converts: false,
        },
        TestCase {
            desc: "Largest dimensions without compression",
            color_usage: DIB_RGB_COLORS,
            dib: Dib {
                width: i32::MAX,
                height: i32::MAX,
                bit_count: 24,
                color_used: 0,
                colors: vec![],
                ..base.clone()
            },
            converts: false,
        },
        TestCase {
            desc: "Largest ImageSize",
            color_usage: DIB_RGB_COLORS,
            dib: Dib { compression: BI_RLE8, image_size: u32::MAX, ..base },
            converts: false,
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let wmf = wmf_with_dib(case.color_usage, &case.dib.to_bytes());
        let (result, heap) = crate::allocation::measure(|| {
            wmf_core::converter::convert_to_svg(wmf.as_slice())
        });

        assert_eq!(
            result.is_ok(),
            case.converts,
            "case {i}: {}: {result:?}",
            case.desc,
        );
        assert!(
            heap.peak <= MAX_PEAK_BYTES,
            "case {i}: {}: held {} bytes for a file of {} bytes",
            case.desc,
            heap.peak,
            wmf.len(),
        );
    }
}

/// Pixels of up to 8 bits get their colors from the palette, whatever draws the
/// bitmap.
#[test]
fn palette_indices_become_colors() {
    struct TestCase {
        desc: &'static str,
        color_usage: u16,
        /// The color table in the WMF file.
        indices: Vec<u16>,
        /// The bitmap with the color table that is expected.
        dib: Dib,
    }

    const PALETTE: [[u8; 4]; 4] = [super::WHITE, RED, GREEN, BLUE];

    let bits_1 = Dib {
        width: 2,
        height: 1,
        bit_count: 1,
        compression: BI_RGB,
        image_size: 0,
        color_used: 0,
        colors: vec![],
        data: vec![0b0100_0000, 0, 0, 0],
    };
    let bits_4 =
        Dib { bit_count: 4, data: vec![0x12, 0, 0, 0], ..bits_1.clone() };
    let bits_8 = Dib { bit_count: 8, data: vec![1, 2, 0, 0], ..bits_1.clone() };
    let padded = |count| {
        let mut colors = PALETTE.to_vec();
        colors.resize(count, BLACK);
        colors
    };

    let cases = [
        TestCase {
            desc: "DIB_PAL_COLORS, 1 bit",
            color_usage: DIB_PAL_COLORS,
            indices: vec![3, 1],
            dib: Dib { colors: vec![BLUE, RED], ..bits_1.clone() },
        },
        TestCase {
            desc: "DIB_PAL_COLORS, 4 bits",
            color_usage: DIB_PAL_COLORS,
            indices: vec![1, 1, 3],
            dib: Dib {
                color_used: 3,
                colors: vec![RED, RED, BLUE],
                ..bits_4.clone()
            },
        },
        TestCase {
            desc: "DIB_PAL_COLORS, 8 bits",
            color_usage: DIB_PAL_COLORS,
            indices: vec![0, 2, 0x0100],
            dib: Dib {
                color_used: 3,
                colors: vec![super::WHITE, GREEN, BLACK],
                ..bits_8.clone()
            },
        },
        TestCase {
            desc: "DIB_PAL_COLORS, RLE8",
            color_usage: DIB_PAL_COLORS,
            indices: vec![2, 3],
            dib: Dib {
                compression: BI_RLE8,
                image_size: 6,
                color_used: 2,
                colors: vec![GREEN, BLUE],
                data: vec![1, 0, 1, 1, 0, 1],
                ..bits_8.clone()
            },
        },
        TestCase {
            desc: "DIB_PAL_INDICES, 1 bit",
            color_usage: DIB_PAL_INDICES,
            indices: vec![],
            dib: Dib { colors: PALETTE[..2].to_vec(), ..bits_1.clone() },
        },
        TestCase {
            desc: "DIB_PAL_INDICES, 4 bits",
            color_usage: DIB_PAL_INDICES,
            indices: vec![],
            dib: Dib { colors: padded(16), ..bits_4.clone() },
        },
        TestCase {
            desc: "DIB_PAL_INDICES, 4 bits with ColorUsed",
            color_usage: DIB_PAL_INDICES,
            indices: vec![],
            dib: Dib { color_used: 3, colors: PALETTE[..3].to_vec(), ..bits_4 },
        },
        TestCase {
            desc: "DIB_PAL_INDICES, 8 bits",
            color_usage: DIB_PAL_INDICES,
            indices: vec![],
            dib: Dib { colors: padded(256), ..bits_8 },
        },
        TestCase {
            desc: "DIB_PAL_INDICES, 24 bits",
            color_usage: DIB_PAL_INDICES,
            indices: vec![],
            dib: Dib {
                bit_count: 24,
                data: vec![1, 2, 3, 4, 5, 6, 0, 0],
                ..bits_1
            },
        },
    ];

    let setup = [create_palette(&PALETTE), select_palette(0)];

    for (i, case) in cases.iter().enumerate() {
        let mut dib = case.dib.header();
        dib.extend(case.indices.iter().flat_map(|index| index.to_le_bytes()));
        dib.extend(&case.dib.data);

        // The brush gets slot 1, behind the palette.
        let brush = create_dib_brush(case.color_usage, &dib);
        let expected = case.dib.to_bmp();

        for (name, records) in [
            ("SETDIBTODEV", vec![set_dib_to_dev(case.color_usage, &dib)]),
            ("STRETCHDIB", vec![stretch_dib(case.color_usage, &dib)]),
            ("Selected brush", vec![brush.clone(), select(1), super::draw()]),
            ("Raster operation with a brush", vec![
                brush.clone(),
                select(1),
                pattern_copy(),
            ]),
            ("FILLREGION", vec![
                brush,
                super::create_region(1),
                super::record(META_FILLREGION, &[2, 1]),
            ]),
        ] {
            let desc = format!("case {i}: {}: {name}", case.desc);
            let wmf = super::wmf(3, &[&setup[..], &records].concat());
            let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
                .unwrap_or_else(|err| {
                    panic!("{desc}: conversion failed: {err}")
                });

            assert_eq!(embedded_bmp(&svg), expected, "{desc}");
        }
    }
}

/// The color table of a BitmapCoreHeader has 3 bytes per entry.
#[test]
fn palette_indices_become_colors_of_a_core_header() {
    let mut header = 12_u32.to_le_bytes().to_vec(); // HeaderSize
    // Width, Height, Planes, BitCount
    header.extend([2_u16, 1, 1, 1].into_iter().flat_map(u16::to_le_bytes));
    let data = [0b0100_0000, 0, 0, 0];

    for (color_usage, indices, colors) in [
        (DIB_PAL_COLORS, &[1, 0, 0, 0][..], [GREEN, RED]),
        (DIB_PAL_INDICES, &[], [RED, GREEN]),
    ] {
        let wmf = super::wmf(1, &[
            create_palette(&[RED, GREEN]),
            select_palette(0),
            set_dib_to_dev(color_usage, &[&header, indices, &data].concat()),
        ]);
        let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
            .expect("conversion failed");
        let expected =
            [&header, &colors[0][..3], &colors[1][..3], &data].concat();

        assert_eq!(
            embedded_bmp(&svg)[BMP_FILE_HEADER_SIZE..],
            expected,
            "{color_usage}",
        );
    }
}

#[test]
fn dibs_use_the_selected_palette() {
    use super::set_palette_entries;

    const PC_EXPLICIT: u8 = 0x02;
    const PC_NOCOLLAPSE: u8 = 0x04;
    const PC_RESERVED: u8 = 0x01;

    // The index 0x0907 of a hardware palette in the place of red and green
    let explicit = [0x00, 0x09, 0x07, PC_EXPLICIT];
    let with_flag =
        |[blue, green, red, _]: [u8; 4], flag| [blue, green, red, flag];
    let first = || create_palette(&[RED, GREEN]);
    let second = || create_palette(&[BLUE, super::WHITE]);

    for (desc, records, expected) in [
        ("No palette is selected", vec![first()], [BLACK, BLACK]),
        ("Too few entries", vec![create_palette(&[RED]), select_palette(0)], [
            RED, BLACK,
        ]),
        (
            "Another palette is selected",
            vec![first(), second(), select_palette(0), select_palette(1)],
            [BLUE, super::WHITE],
        ),
        (
            "SELECTOBJECT does not select palettes",
            vec![first(), second(), select_palette(0), select(1)],
            [RED, GREEN],
        ),
        (
            "Changed entry",
            vec![first(), select_palette(0), set_palette_entries(1, &[BLUE])],
            [RED, BLUE],
        ),
        (
            "Changed entries that reach beyond the end of the palette",
            vec![
                first(),
                select_palette(0),
                set_palette_entries(1, &[BLUE, super::WHITE]),
                set_palette_entries(2, &[super::WHITE]),
            ],
            [RED, BLUE],
        ),
        (
            "Changes do not enlarge the palette",
            vec![
                create_palette(&[RED]),
                select_palette(0),
                set_palette_entries(0, &[BLUE, super::WHITE]),
            ],
            [BLUE, BLACK],
        ),
        (
            "Changes right behind the last entry",
            vec![
                create_palette(&[RED]),
                select_palette(0),
                set_palette_entries(1, &[super::WHITE]),
            ],
            [RED, BLACK],
        ),
        (
            "Only the selected palette is changed",
            vec![
                first(),
                second(),
                select_palette(0),
                set_palette_entries(0, &[super::WHITE]),
                select_palette(1),
            ],
            [BLUE, super::WHITE],
        ),
        (
            "Changes outlast the selection",
            vec![
                first(),
                second(),
                select_palette(0),
                set_palette_entries(0, &[super::WHITE]),
                select_palette(1),
                select_palette(0),
            ],
            [super::WHITE, GREEN],
        ),
        (
            "Changes without entries",
            vec![first(), select_palette(0), set_palette_entries(0, &[])],
            [RED, GREEN],
        ),
        (
            "Entries with a color and a flag",
            vec![
                create_palette(&[
                    with_flag(RED, PC_RESERVED),
                    with_flag(GREEN, PC_NOCOLLAPSE),
                ]),
                select_palette(0),
            ],
            [RED, GREEN],
        ),
        (
            "Entry with an index of a hardware palette",
            vec![create_palette(&[explicit, GREEN]), select_palette(0)],
            [BLACK, GREEN],
        ),
        (
            "Entry that is changed into an index of a hardware palette",
            vec![
                first(),
                select_palette(0),
                set_palette_entries(1, &[explicit]),
            ],
            [RED, BLACK],
        ),
        (
            "Index of a hardware palette that is changed into a color",
            vec![
                create_palette(&[RED, explicit]),
                select_palette(0),
                set_palette_entries(1, &[with_flag(BLUE, PC_RESERVED)]),
            ],
            [RED, BLUE],
        ),
        (
            "Changes without a selected palette",
            vec![first(), set_palette_entries(0, &[BLUE]), select_palette(0)],
            [RED, GREEN],
        ),
        (
            "Deleted palettes stay selected",
            vec![
                first(),
                select_palette(0),
                super::delete(0),
                second(),
                set_palette_entries(1, &[BLUE]),
            ],
            [RED, BLUE],
        ),
        (
            "RESTOREDC selects the saved palette",
            vec![
                first(),
                second(),
                select_palette(0),
                super::save(),
                select_palette(1),
                super::restore(-1),
            ],
            [RED, GREEN],
        ),
        (
            "RESTOREDC does not undo changes",
            vec![
                first(),
                select_palette(0),
                super::save(),
                set_palette_entries(0, &[BLUE]),
                super::restore(-1),
            ],
            [BLUE, GREEN],
        ),
    ] {
        let mut records = records;
        records
            .push(set_dib_to_dev(DIB_PAL_COLORS, &dib_with_palette_indices()));
        let wmf = super::wmf(2, &records);
        let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
            .unwrap_or_else(|err| panic!("{desc}: conversion failed: {err}"));

        assert_eq!(first_two_colors(&embedded_bmp(&svg)), expected, "{desc}");
    }
}

/// A brush has the colors of the palette that is selected when something is
/// drawn with it.
#[test]
fn pattern_is_defined_once_per_brush_and_colors() {
    let wmf = super::wmf(3, &[
        create_palette(&[RED, GREEN]),
        create_dib_brush(DIB_PAL_COLORS, &dib_with_palette_indices()),
        create_palette(&[BLUE, super::WHITE]),
        select(1),
        super::draw(),
        select_palette(0),
        super::draw(),
        select_palette(2),
        super::draw(),
        select_palette(0),
        super::draw(),
        super::set_palette_entries(0, &[BLUE, super::WHITE]),
        super::draw(),
    ]);
    let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
        .expect("conversion failed");
    let tables: Vec<_> =
        embedded_images(&svg).iter().map(|bmp| first_two_colors(bmp)).collect();
    let fills = super::rect_attributes(&svg, "fill");

    assert_eq!(tables, [[BLACK, BLACK], [RED, GREEN], [BLUE, super::WHITE]]);
    assert_eq!(fills.len(), 5);
    assert_eq!(fills[1], fills[3]);
    assert_eq!(fills[2], fills[4]);
}

/// `Bitmap::from` does not know the palette.
#[test]
fn palette_indices_without_a_palette_are_black() {
    use wmf_core::parser::{
        BitmapBuffer, BitmapInfoHeader, BitmapInfoHeaderInfo, Colors,
    };

    let expected = Dib {
        width: 2,
        height: 1,
        bit_count: 1,
        compression: BI_RGB,
        image_size: 0,
        color_used: 0,
        colors: vec![BLACK, BLACK],
        data: vec![0b0100_0000, 0, 0, 0],
    };
    let expected_bmp = expected.to_bmp();

    for colors in [Colors::Null, Colors::PaletteIndices(vec![1, 0])] {
        let desc = format!("{colors:?}");
        let dib = wmf_core::parser::DeviceIndependentBitmap {
            dib_header_info: BitmapInfoHeader::Info(BitmapInfoHeaderInfo {
                header_size: 40,
                width: expected.width,
                height: expected.height,
                planes: 1,
                bit_count: wmf_core::parser::BitCount::BI_BITCOUNT_1,
                compression: wmf_core::parser::Compression::BI_RGB,
                image_size: 0,
                x_pels_per_meter: 0,
                y_pels_per_meter: 0,
                color_used: 0,
                color_important: 0,
            }),
            colors,
            bitmap_buffer: BitmapBuffer { a_data: expected.data.clone() },
        };
        let bitmap = wmf_core::converter::Bitmap::from(dib);

        assert_eq!(bitmap.as_slice(), expected_bmp, "{desc}");
    }
}

/// A Bitmap16 begins with the top row, and its rows end at a multiple of 2
/// bytes. A DIB begins with the bottom row, and its rows end at a multiple of 4
/// bytes.
#[test]
fn bitmap16_becomes_a_dib() {
    struct TestCase {
        desc: &'static str,
        bitmap: Bitmap16,
        /// The pixels of the DIB.
        data: Vec<u8>,
    }

    const PALETTE: [[u8; 4]; 4] = [super::WHITE, RED, GREEN, BLUE];

    let case = |desc, (width, height), bits_pixel, bits: &[u8], data: &[u8]| {
        TestCase {
            desc,
            bitmap: Bitmap16 { width, height, bits_pixel, bits: bits.into() },
            data: data.into(),
        }
    };
    let cases = [
        case(
            "1 bit, longer rows",
            (9, 3),
            1,
            &[0x01, 0x80, 0x02, 0x80, 0x03, 0x80],
            &[0x03, 0x80, 0, 0, 0x02, 0x80, 0, 0, 0x01, 0x80, 0, 0],
        ),
        case("1 bit, rows of the same size", (32, 1), 1, &[1, 2, 3, 4], &[
            1, 2, 3, 4,
        ]),
        case(
            "4 bits, longer rows",
            (3, 3),
            4,
            &[0x12, 0x30, 0x45, 0x60, 0x78, 0x90],
            &[0x78, 0x90, 0, 0, 0x45, 0x60, 0, 0, 0x12, 0x30, 0, 0],
        ),
        case("4 bits, rows of the same size", (8, 1), 4, &[1, 2, 3, 4], &[
            1, 2, 3, 4,
        ]),
        case(
            "8 bits, longer rows",
            (1, 3),
            8,
            &[1, 0xEE, 2, 0xEE, 3, 0xEE],
            &[3, 0xEE, 0, 0, 2, 0xEE, 0, 0, 1, 0xEE, 0, 0],
        ),
        case("8 bits, rows of the same size", (4, 1), 8, &[1, 2, 3, 4], &[
            1, 2, 3, 4,
        ]),
        case("16 bits, longer rows", (1, 3), 16, &[1, 2, 3, 4, 5, 6], &[
            5, 6, 0, 0, 3, 4, 0, 0, 1, 2, 0, 0,
        ]),
        case("16 bits, rows of the same size", (2, 1), 16, &[1, 2, 3, 4], &[
            1, 2, 3, 4,
        ]),
        case("24 bits, longer rows", (2, 1), 24, &[1, 2, 3, 4, 5, 6], &[
            1, 2, 3, 4, 5, 6, 0, 0,
        ]),
        case(
            "24 bits, rows of the same size",
            (1, 3),
            24,
            &[1, 2, 3, 0xEE, 4, 5, 6, 0xEE, 7, 8, 9, 0xEE],
            &[7, 8, 9, 0xEE, 4, 5, 6, 0xEE, 1, 2, 3, 0xEE],
        ),
        case(
            "32 bits, rows of the same size",
            (1, 3),
            32,
            &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
            &[9, 10, 11, 12, 5, 6, 7, 8, 1, 2, 3, 4],
        ),
    ];

    let setup = [create_palette(&PALETTE), select_palette(0)];

    for (i, case) in cases.into_iter().enumerate() {
        let Bitmap16 { width, height, bits_pixel, .. } = case.bitmap;
        let colors = match bits_pixel {
            1 => vec![BLACK, super::WHITE],
            4 => VGA_COLORS.to_vec(),
            8 => {
                let mut colors = PALETTE.to_vec();
                colors.resize(256, BLACK);
                colors
            }
            _ => vec![],
        };
        let expected = Dib {
            width: width.into(),
            height: height.into(),
            bit_count: bits_pixel.into(),
            compression: BI_RGB,
            image_size: 0,
            color_used: 0,
            colors,
            data: case.data,
        }
        .to_bmp();

        // The brush gets slot 1, behind the palette.
        let brush = create_bitmap16_brush(&case.bitmap);

        for (name, records) in [
            ("BITBLT", vec![bit_blt(&case.bitmap)]),
            ("STRETCHBLT", vec![stretch_blt(&case.bitmap)]),
            ("Selected brush", vec![brush.clone(), select(1), super::draw()]),
            ("Raster operation with a brush", vec![
                brush.clone(),
                select(1),
                pattern_copy(),
            ]),
            ("FILLREGION", vec![
                brush,
                super::create_region(1),
                super::record(META_FILLREGION, &[2, 1]),
            ]),
        ] {
            let desc = format!("case {i}: {}: {name}", case.desc);
            let wmf = super::wmf(3, &[&setup[..], &records].concat());
            let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
                .unwrap_or_else(|err| {
                    panic!("{desc}: conversion failed: {err}")
                });

            assert_eq!(embedded_bmp(&svg), expected, "{desc}");
        }

        let bitmap = wmf_core::parser::Bitmap16 {
            typ: 0,
            width,
            height,
            width_bytes: 0,
            planes: 1,
            bits_pixel,
            bits: case.bitmap.bits,
        };
        let converted = wmf_core::converter::Bitmap::try_from(&bitmap);

        // The conversions without a device context do not know the palette.
        if bits_pixel == 8 {
            assert_eq!(
                converted.map_err(|err| err.to_string()).err().as_deref(),
                Some(
                    "not supported: bitmap with 8 bits per pixel without a \
                     palette"
                ),
                "case {i}: {}",
                case.desc,
            );
            continue;
        }

        let converted = converted.expect("conversion failed");
        let dib = wmf_core::parser::DeviceIndependentBitmap::try_from(bitmap)
            .expect("conversion failed");

        assert_eq!(converted.as_slice(), expected, "case {i}: {}", case.desc);
        assert_eq!(
            wmf_core::converter::Bitmap::from(dib).as_slice(),
            expected,
            "case {i}: {}",
            case.desc,
        );
    }
}

/// A bitmap has the palette and the colors that are set when it is drawn.
#[test]
fn bitmap16_uses_the_colors_of_the_device_context() {
    let bits_1 = Bitmap16 {
        width: 2,
        height: 1,
        bits_pixel: 1,
        bits: vec![0b0100_0000, 0],
    };
    let bits_8 = Bitmap16 { bits_pixel: 8, bits: vec![0, 1], ..bits_1 };
    let select_second = [
        create_palette(&[BLUE, super::WHITE]), // Slot 2
        select_palette(2),
    ];

    for (desc, bitmap, set_first, set_second, change_back) in [
        (
            "1 bit",
            bits_1,
            set_colors(RED, GREEN),
            set_colors(BLUE, super::WHITE),
            set_colors(RED, GREEN),
        ),
        (
            "8 bits",
            bits_8,
            select_palette(0),
            select_second.concat(),
            select_palette(0),
        ),
    ] {
        let wmf = super::wmf(3, &[
            create_palette(&[RED, GREEN]),
            create_bitmap16_brush(&bitmap),
            select(1),
            set_first,
            super::draw(),
            bit_blt(&bitmap),
            set_second,
            super::draw(),
            bit_blt(&bitmap),
            change_back,
            super::draw(),
            bit_blt(&bitmap),
        ]);
        let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
            .unwrap_or_else(|err| panic!("{desc}: conversion failed: {err}"));
        let tables: Vec<_> = embedded_images(&svg)
            .iter()
            .map(|bmp| first_two_colors(bmp))
            .collect();
        let fills = super::rect_attributes(&svg, "fill");
        let [first, second] = [[RED, GREEN], [BLUE, super::WHITE]];

        // The document begins with the definitions of the brush, one for each
        // pair of colors.
        assert_eq!(tables, [first, second, first, second, first], "{desc}");
        assert_eq!(fills.len(), 3, "{desc}");
        assert_ne!(fills[0], fills[1], "{desc}");
        assert_eq!(fills[0], fills[2], "{desc}");
    }
}

/// A brush is not defined again if colors change that its bitmap does not use.
#[test]
fn patterns_ignore_colors_that_they_do_not_use() {
    let bitmap16 = |bits_pixel, bits: &[u8]| {
        create_bitmap16_brush(&Bitmap16 {
            width: 2,
            height: 1,
            bits_pixel,
            bits: bits.into(),
        })
    };
    let dib = Dib {
        width: 2,
        height: 1,
        bit_count: 1,
        compression: BI_RGB,
        image_size: 0,
        color_used: 0,
        colors: vec![BLUE, RED],
        data: vec![0b0100_0000, 0, 0, 0],
    };
    let change_colors = set_colors(RED, GREEN);
    // OPAQUE
    let change_colors_and_mode =
        [change_colors.as_slice(), &super::record(META_SETBKMODE, &[2])]
            .concat();
    let change_palette =
        super::set_palette_entries(0, &[BLUE, RED, super::WHITE]);

    for (desc, brush, change) in [
        ("1 bit, changed palette", bitmap16(1, &[0x40, 0]), &change_palette),
        ("4 bits, changed colors", bitmap16(4, &[0x12, 0]), &change_colors),
        ("4 bits, changed palette", bitmap16(4, &[0x12, 0]), &change_palette),
        ("8 bits, changed colors", bitmap16(8, &[1, 2]), &change_colors),
        ("24 bits, changed colors", bitmap16(24, &[0; 6]), &change_colors),
        ("24 bits, changed palette", bitmap16(24, &[0; 6]), &change_palette),
        (
            "DIB, changed colors",
            create_dib_brush(DIB_RGB_COLORS, &dib.to_bytes()),
            &change_colors,
        ),
        (
            "DIB with palette indexes, changed colors",
            create_dib_brush(DIB_PAL_COLORS, &dib_with_palette_indices()),
            &change_colors,
        ),
        (
            "24 bits, changed colors and mode",
            bitmap16(24, &[0; 6]),
            &change_colors_and_mode,
        ),
        (
            "DIB, changed colors and mode",
            create_dib_brush(DIB_RGB_COLORS, &dib.to_bytes()),
            &change_colors_and_mode,
        ),
    ] {
        let wmf = super::wmf(2, &[
            create_palette(&[RED, GREEN, BLUE]),
            select_palette(0),
            brush,
            select(1),
            super::draw(),
            change.clone(),
            super::draw(),
        ]);
        let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
            .unwrap_or_else(|err| panic!("{desc}: conversion failed: {err}"));
        let fills = super::rect_attributes(&svg, "fill");

        assert_eq!(embedded_images(&svg).len(), 1, "{desc}");
        assert_eq!(fills.len(), 2, "{desc}");
        assert_eq!(fills[0], fills[1], "{desc}");
    }
}
