const BI_BITFIELDS: u32 = 3;
const BMP_FILE_HEADER_SIZE: usize = 14;
const INFO_HEADER_SIZE: usize = 40;

const BI_RGB: u32 = 0;

const BI_RLE8: u32 = 1;

const BI_RLE4: u32 = 2;

const DIB_PAL_COLORS: u16 = 1;

const DIB_PAL_INDICES: u16 = 2;

const DIB_RGB_COLORS: u16 = 0;

const META_DIBBITBLT: u16 = 0x0940;

const META_DIBSTRETCHBLT: u16 = 0x0B41;

const META_SETDIBTODEV: u16 = 0x0D33;

const SRCCOPY: u32 = 0x00CC_0020;

const BLACK: [u8; 4] = [0x00, 0x00, 0x00, 0x00];

const BLUE: [u8; 4] = [0xFF, 0x00, 0x00, 0x00];

const RED: [u8; 4] = [0x00, 0x00, 0xFF, 0x00];

/// The color masks for 5 bits of red, 6 bits of green and 5 bits of blue.
const MASKS_565: [[u8; 4]; 3] =
    [[0x00, 0xF8, 0x00, 0x00], [0xE0, 0x07, 0x00, 0x00], [
        0x1F, 0x00, 0x00, 0x00,
    ]];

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

/// A metafile that draws `dib` with a single META_SETDIBTODEV record.
fn wmf_with_dib(color_usage: u16, dib: &[u8]) -> Vec<u8> {
    let mut params = color_usage.to_le_bytes().to_vec();
    // ScanCount, StartScan, yDib, xDib, Height, Width, yDest, xDest
    for value in [1_u16, 0, 0, 0, 10, 10, 0, 0] {
        params.extend(value.to_le_bytes());
    }
    params.extend(dib);

    super::wmf(0, &[super::record_from_bytes(META_SETDIBTODEV, &params)])
}

/// Returns the content of the only image in the document.
fn embedded_bmp(svg: &[u8]) -> Vec<u8> {
    use base64::Engine;

    let svg = core::str::from_utf8(svg).expect("SVG output is not UTF-8");
    let (_, rest) = svg
        .split_once("data:image/bmp;base64,")
        .expect("the document has no image");
    let (encoded, _) = rest.split_once('"').expect("unterminated attribute");

    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .expect("invalid base64")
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
        bits_pixel: wmf_core::parser::BitCount::BI_BITCOUNT_3,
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
             1, bits_pixel: BI_BITCOUNT_3, bits: \"[u8; 2]\" }",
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
             1, bits_pixel: BI_BITCOUNT_3, bits: \"[u8; 2]\" }, reserved: [0, \
             0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], pattern: \
             \"[u8; 3]\" }",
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
    v4.extend(0x7352_4742_u32.to_le_bytes()); // LCS_sRGB
    v4.extend([0; 48]); // Endpoints, GammaRed, GammaGreen, GammaBlue
    v4.extend([0x00, 0xF8, 0x1F, 0x00]);

    // Every field has a value of its own, so that none can be mixed up.
    let mut v5 = Dib { bit_count: 24, compression: BI_RGB, ..info }.header();
    v5[..4].copy_from_slice(&124_u32.to_le_bytes());
    // Masks, AlphaMask
    v5.extend((1..=4_u32).flat_map(u32::to_le_bytes));
    v5.extend(0x7352_4742_u32.to_le_bytes()); // LCS_sRGB
    // Endpoints, GammaRed, GammaGreen, GammaBlue
    v5.extend((5..=16_u32).flat_map(u32::to_le_bytes));
    v5.extend(4_u32.to_le_bytes()); // Intent
    // ProfileData, ProfileSize, Reserved
    v5.extend((17..=19_u32).flat_map(u32::to_le_bytes));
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
