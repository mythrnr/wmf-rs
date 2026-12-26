const BI_BITFIELDS: u32 = 3;
const BI_RGB: u32 = 0;
const BI_RLE8: u32 = 1;
const BI_RLE4: u32 = 2;
const DIB_PAL_COLORS: u16 = 1;
const DIB_RGB_COLORS: u16 = 0;
const META_SETDIBTODEV: u16 = 0x0D33;

const BLACK: [u8; 4] = [0x00, 0x00, 0x00, 0x00];
const BLUE: [u8; 4] = [0xFF, 0x00, 0x00, 0x00];
const RED: [u8; 4] = [0x00, 0x00, 0xFF, 0x00];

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

    fn to_bytes(&self) -> Vec<u8> {
        [self.header(), self.colors.concat(), self.data.clone()].concat()
    }

    /// The BMP file with the same content.
    fn to_bmp(&self) -> Vec<u8> {
        let content = self.to_bytes();
        let file_size = u32::try_from(14 + content.len()).unwrap();
        let data_offset = file_size - u32::try_from(self.data.len()).unwrap();

        let mut bytes = b"BM".to_vec();
        bytes.extend(file_size.to_le_bytes());
        bytes.extend(0_u32.to_le_bytes());
        bytes.extend(data_offset.to_le_bytes());
        bytes.extend(content);
        bytes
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

    let bit_fields = Dib {
        bit_count: 16,
        compression: BI_BITFIELDS,
        color_used: 3,
        colors: vec![[0x00, 0xF8, 0x00, 0x00], [0xE0, 0x07, 0x00, 0x00], [
            0x1F, 0x00, 0x00, 0x00,
        ]],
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
            desc: "Color masks are kept in place of the color table",
            dib: bit_fields.clone(),
            expected: bit_fields,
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

/// The color table of a BitmapCoreHeader has 3 bytes per entry.
#[test]
fn dib_with_core_header_keeps_its_color_table() {
    let mut dib = Vec::new();
    dib.extend(12_u32.to_le_bytes()); // HeaderSize
    dib.extend(2_u16.to_le_bytes()); // Width
    dib.extend(1_u16.to_le_bytes()); // Height
    dib.extend(1_u16.to_le_bytes()); // Planes
    dib.extend(1_u16.to_le_bytes()); // BitCount
    dib.extend(&BLUE[..3]);
    dib.extend(&RED[..3]);
    dib.extend([0b1000_0000, 0, 0, 0]);

    let wmf = wmf_with_dib(DIB_RGB_COLORS, &dib);
    let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())
        .expect("conversion failed");

    assert_eq!(embedded_bmp(&svg)[14..], dib);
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
