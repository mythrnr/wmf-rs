//! Fixes the SVG output of every record that draws, so that a change to how
//! the output is built cannot alter it unnoticed.

// cspell:ignore DPSOON

use wmf_core::parser::{RecordType, TernaryRasterOperation};

use super::{record_from_bytes, select};

fn record(record_type: RecordType, params: &[i16]) -> Vec<u8> {
    super::record(record_type as u16, params)
}

fn words(values: &[i16]) -> Vec<u8> {
    values.iter().flat_map(|value| value.to_le_bytes()).collect()
}

fn create_brush(style: i16, hatch: i16) -> Vec<u8> {
    // BrushStyle, ColorRef, BrushHatch
    record(RecordType::META_CREATEBRUSHINDIRECT, &[style, 0x3412, 0x56, hatch])
}

/// A brush with a Bitmap16 of 2x1 pixels and 24 bits per pixel.
fn create_bitmap16_brush() -> Vec<u8> {
    let mut params = bitmap16();
    params.truncate(10);
    params.extend([0xEE; 4 + 18]); // Rest of the Bitmap16, Reserved
    params.extend([1, 2, 3, 4, 5, 6]); // Pattern

    record_from_bytes(RecordType::META_CREATEPATTERNBRUSH as u16, &params)
}

/// A brush with a DIB of 2x1 pixels and 24 bits per pixel.
fn create_dib_brush() -> Vec<u8> {
    let mut params = words(&[3, 0]); // BS_PATTERN, DIB_RGB_COLORS
    params.extend(dib());

    record_from_bytes(RecordType::META_DIBCREATEPATTERNBRUSH as u16, &params)
}

/// The outcome is the document or the message of the error.
type Expected = Result<&'static str, &'static str>;

struct FontParams {
    escapement: i16,
    orientation: i16,
    weight: i16,
    /// Italic, Underline, StrikeOut
    flags: [u8; 3],
    charset: u8,
    facename: &'static [u8],
}

const FONT: FontParams = FontParams {
    escapement: 0,
    orientation: 0,
    weight: 400,
    flags: [0; 3],
    charset: 0,
    facename: b"Arial\0",
};

const SHIFT_JIS: u8 = 128;
const SYMBOL: u8 = 2;
const VIETNAMESE: u8 = 163;

fn create_font(font: &FontParams) -> Vec<u8> {
    let mut params =
        words(&[-20, 0, font.escapement, font.orientation, font.weight]);
    params.extend(font.flags);
    params.push(font.charset);
    params.extend([0; 4]); // OutPrecision, ClipPrecision, Quality, Pitch
    params.extend(font.facename);

    record_from_bytes(RecordType::META_CREATEFONTINDIRECT as u16, &params)
}

fn create_pen(style: i16, width: i16) -> Vec<u8> {
    // PenStyle, Width, ColorRef
    record(RecordType::META_CREATEPENINDIRECT, &[style, width, 0, 0x3412, 0x56])
}

/// A region with the bounding rectangle (1, 2)-(30, 40). Each scan is given
/// as its top, its bottom and the ends of its scanlines.
fn create_region(scans: &[(u16, u16, &[[u16; 2]])]) -> Vec<u8> {
    let count = i16::try_from(scans.len()).unwrap();
    // nextInChain, ObjectType, ObjectCount, RegionSize, ScanCount, maxScan,
    // BoundingRectangle
    let mut params = words(&[0, 6, 0, 0, 0, count, 0, 1, 2, 30, 40]);

    for (top, bottom, lines) in scans {
        let count = u16::try_from(lines.len() * 2).unwrap();
        params.extend(count.to_le_bytes());
        params.extend(top.to_le_bytes());
        params.extend(bottom.to_le_bytes());
        for end in lines.iter().flatten() {
            params.extend(end.to_le_bytes());
        }
        params.extend(count.to_le_bytes());
    }

    record_from_bytes(RecordType::META_CREATEREGION as u16, &params)
}

fn bitmap16() -> Vec<u8> {
    // Type, Width, Height, WidthBytes, Planes and BitsPixel
    let mut bytes = words(&[0, 2, 1, 6, 0x1801]);
    bytes.extend([1, 2, 3, 4, 5, 6]);
    bytes
}

fn dib() -> Vec<u8> {
    let mut bytes = 12_u32.to_le_bytes().to_vec(); // BitmapCoreHeader
    bytes.extend(words(&[2, 1, 1, 24])); // Width, Height, Planes, BitCount
    bytes.extend([1, 2, 3, 4, 5, 6, 0, 0]);
    bytes
}

/// Bitmaps that cannot be drawn. The one with 8 bits needs a palette, which no
/// record selects.
fn unsupported_bitmaps() -> [(&'static str, Vec<u8>); 7] {
    [
        ("2 bits", 2, 1, 2, vec![0xE4, 0]),
        ("0 bits", 2, 1, 0, vec![]),
        ("8 bits without a palette", 2, 1, 8, vec![1, 2]),
        ("Width 0", 0, 1, 24, vec![]),
        ("Negative Width", -2, 1, 24, vec![1, 2, 3, 4, 5, 6]),
        ("Height 0", 2, 0, 24, vec![]),
        ("Negative Height", 2, -1, 24, vec![1, 2, 3, 4, 5, 6]),
    ]
    .map(|(desc, width, height, bits_pixel, bits)| {
        // Type, Width, Height, WidthBytes, Planes and BitsPixel
        let mut bytes = words(&[0, width, height, 2, bits_pixel << 8 | 1]);
        bytes.extend(bits);
        (desc, bytes)
    })
}

/// A record that starts with a raster operation and ends with `bitmap`.
fn raster(
    record_type: RecordType,
    operation: TernaryRasterOperation,
    values: &[i16],
    bitmap: &[u8],
) -> Vec<u8> {
    let mut params = (operation as u32).to_le_bytes().to_vec();
    params.extend(words(values));
    params.extend(bitmap);

    record_from_bytes(record_type as u16, &params)
}

/// A DIB of 4x3 pixels with 24 bits per pixel. Its rows are stored from the top
/// down if `height` is negative.
fn dib_of_4x3(height: i32) -> Vec<u8> {
    let mut bytes = 40_u32.to_le_bytes().to_vec(); // BitmapInfoHeader
    bytes.extend(4_i32.to_le_bytes());
    bytes.extend(height.to_le_bytes());
    bytes.extend(words(&[1, 24])); // Planes, BitCount
    bytes.resize(40 + 36, 0);
    bytes
}

/// Converts a record that draws a bitmap. Returns the part of the bitmap that
/// the SVG shows, or `None` if it shows the whole bitmap.
fn drawn_part(record: Vec<u8>) -> Option<String> {
    let data = super::wmf(0, &[record]);
    let svg = wmf_core::converter::convert_to_svg(data.as_slice())
        .expect("conversion failed");
    let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

    assert_eq!(svg.matches("<image").count(), 1, "{svg}");
    assert!(!svg.contains("matrix("), "{svg}");

    // The first viewBox is that of the document.
    let (part, _) = svg.split("viewBox=\"").nth(2)?.split_once('"')?;
    Some(part.to_owned())
}

fn dib_bit_blt(operation: TernaryRasterOperation) -> Vec<u8> {
    // YSrc, XSrc, Height, Width, YDest, XDest
    raster(
        RecordType::META_DIBBITBLT,
        operation,
        &[0, 0, 10, 20, 30, 40],
        &dib(),
    )
}

fn dib_bit_blt_without_bitmap(operation: TernaryRasterOperation) -> Vec<u8> {
    // YSrc, XSrc, Reserved, Height, Width, YDest, XDest
    raster(
        RecordType::META_DIBBITBLT,
        operation,
        &[0, 0, 0, 10, 20, 30, 40],
        &[],
    )
}

fn text_out(text: &[u8]) -> Vec<u8> {
    let mut params = words(&[i16::try_from(text.len()).unwrap()]);
    params.extend(text);
    params.resize(params.len().next_multiple_of(2), 0);
    params.extend(words(&[50, 60])); // YStart, XStart

    record_from_bytes(RecordType::META_TEXTOUT as u16, &params)
}

const ETO_CLIPPED: i16 = 0x0004;
const ETO_OPAQUE: i16 = 0x0002;

/// Draws `text` at (60, 50). `ETO_CLIPPED` and `ETO_OPAQUE` use the rectangle
/// (1, 2)-(30, 40).
fn ext_text_out(text: &[u8], options: i16, dx: &[i16]) -> Vec<u8> {
    let length = i16::try_from(text.len()).unwrap();
    let mut params = words(&[50, 60, length, options]);
    if options & (ETO_CLIPPED | ETO_OPAQUE) != 0 {
        params.extend(words(&[1, 2, 30, 40]));
    }
    params.extend(text);
    params.resize(params.len().next_multiple_of(2), 0);
    params.extend(words(dx));

    record_from_bytes(RecordType::META_EXTTEXTOUT as u16, &params)
}

struct TestCase {
    desc: &'static str,
    records: Vec<Vec<u8>>,
    expected: Expected,
}

fn assert_cases(cases: &[TestCase]) {
    for (i, case) in cases.iter().enumerate() {
        let data = super::wmf(8, &case.records);
        let actual = wmf_core::converter::convert_to_svg(data.as_slice())
            .map(|svg| String::from_utf8(svg).expect("SVG is not UTF-8"))
            .map_err(|err| err.to_string());

        assert_eq!(
            actual.as_deref().map_err(String::as_str),
            case.expected,
            "case {i}: {}",
            case.desc,
        );
    }
}

#[test]
fn shapes() {
    use RecordType::{META_CHORD, META_LINETO, META_MOVETO, META_POLYPOLYGON};

    let case = |desc, records, expected| TestCase { desc, records, expected };
    // Bottom, Right, Top, Left
    let bounds = [80, 100, 20, 10];
    let with_bounds = |record_type, params: &[i16]| {
        vec![record(record_type, &[params, &bounds].concat())]
    };

    assert_cases(&[
        // YEnd, XEnd, YStart, XStart
        case(
            "Arc below 180 degrees",
            with_bounds(RecordType::META_ARC, &[20, 55, 50, 100]),
            Ok(
                r##"<svg viewBox="0 0 100 50" xmlns="http://www.w3.org/2000/svg"><path d="M 100 50 A 45 30 0 0 0 55 20" fill="none" id="elem1" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path></svg>"##,
            ),
        ),
        case(
            "Arc above 180 degrees",
            with_bounds(RecordType::META_ARC, &[50, 100, 20, 55]),
            Ok(
                r##"<svg viewBox="0 0 100 80" xmlns="http://www.w3.org/2000/svg"><path d="M 55 20 A 45 30 0 1 0 100 50" fill="none" id="elem1" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path></svg>"##,
            ),
        ),
        case(
            "Arc does not move the current position",
            vec![
                with_bounds(RecordType::META_ARC, &[20, 55, 50, 100]).concat(),
                record(META_LINETO, &[1, 2]),
            ],
            Ok(
                r##"<svg viewBox="0 0 100 50" xmlns="http://www.w3.org/2000/svg"><path d="M 100 50 A 45 30 0 0 0 55 20" fill="none" id="elem1" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><path d="M 0 0 L 2 1" fill="none" id="elem2" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path></svg>"##,
            ),
        ),
        case(
            "Arc without a width",
            vec![record(RecordType::META_ARC, &[1, 2, 3, 4, 80, 10, 20, 10])],
            Ok(
                r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        case(
            "Chord",
            with_bounds(META_CHORD, &[20, 55, 50, 100]),
            Ok(
                r##"<svg viewBox="0 0 100 50" xmlns="http://www.w3.org/2000/svg"><path d="M 100 50 A 45 30 0 0 0 55 20 Z" fill="none" fill-rule="evenodd" id="elem1" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path></svg>"##,
            ),
        ),
        case(
            "Chord without a height",
            vec![record(META_CHORD, &[1, 2, 3, 4, 20, 100, 20, 10])],
            Ok(
                r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        case(
            "Ellipse",
            with_bounds(RecordType::META_ELLIPSE, &[]),
            Ok(
                r##"<svg viewBox="0 0 100 80" xmlns="http://www.w3.org/2000/svg"><ellipse cx="55" cy="50" fill="none" fill-rule="evenodd" id="elem1" rx="45" ry="30" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
        case(
            "Ellipse without a width",
            vec![record(RecordType::META_ELLIPSE, &[80, 10, 20, 10])],
            Ok(
                r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        case(
            "Pie without a height",
            vec![record(RecordType::META_PIE, &[1, 2, 3, 4, 20, 100, 20, 10])],
            Ok(
                r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        case(
            "Pie does not move the current position",
            vec![
                with_bounds(RecordType::META_PIE, &[20, 55, 50, 100]).concat(),
                record(META_LINETO, &[1, 2]),
            ],
            Ok(
                r##"<svg viewBox="0 0 100 50" xmlns="http://www.w3.org/2000/svg"><path d="M 100 50 A 45 30 0 0 0 55 20 L 55 50 Z" fill="none" fill-rule="evenodd" id="elem1" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><path d="M 0 0 L 2 1" fill="none" id="elem2" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path></svg>"##,
            ),
        ),
        case(
            "Line",
            vec![record(META_MOVETO, &[5, 6]), record(META_LINETO, &[70, 80])],
            Ok(
                r##"<svg viewBox="0 0 80 70" xmlns="http://www.w3.org/2000/svg"><path d="M 6 5 L 80 70" fill="none" id="elem2" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path></svg>"##,
            ),
        ),
        case(
            "Polyline without points",
            vec![record(RecordType::META_POLYLINE, &[0])],
            Err("play error: invalid record: aPoints[0] is not defined"),
        ),
        case(
            "Polyline with a single point",
            vec![record(RecordType::META_POLYLINE, &[1, 3, 4])],
            Ok(
                r##"<svg viewBox="0 0 3 4" xmlns="http://www.w3.org/2000/svg"><path d="M 3 4" fill="none" id="elem1" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path></svg>"##,
            ),
        ),
        case(
            "Polyline and the line from its end",
            vec![
                record(RecordType::META_POLYLINE, &[3, 3, 4, 50, 60, -7, 8]),
                record(META_LINETO, &[1, 2]),
            ],
            Ok(
                r##"<svg viewBox="-7 0 57 60" xmlns="http://www.w3.org/2000/svg"><path d="M 3 4 L 50 60 L -7 8" fill="none" id="elem1" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><path d="M -7 8 L 2 1" fill="none" id="elem2" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path></svg>"##,
            ),
        ),
        case(
            "Polygon without points",
            vec![record(RecordType::META_POLYGON, &[0])],
            Ok(
                r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        case(
            "Polygon",
            vec![record(RecordType::META_POLYGON, &[3, 3, 4, 50, 60, -7, 8])],
            Ok(
                r##"<svg viewBox="-7 0 57 60" xmlns="http://www.w3.org/2000/svg"><polygon fill="none" fill-rule="evenodd" id="elem1" points="3,4 50,60 -7,8" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></polygon></svg>"##,
            ),
        ),
        case(
            "Polygon with the winding fill mode",
            vec![
                record(RecordType::META_SETPOLYFILLMODE, &[2]),
                record(RecordType::META_POLYGON, &[3, 3, 4, 50, 60, -7, 8]),
            ],
            Ok(
                r##"<svg viewBox="-7 0 57 60" xmlns="http://www.w3.org/2000/svg"><polygon fill="none" fill-rule="nonzero" id="elem2" points="3,4 50,60 -7,8" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></polygon></svg>"##,
            ),
        ),
        case(
            "Polygons without points",
            vec![record(META_POLYPOLYGON, &[1, 0])],
            Ok(
                r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        case(
            "Polygons of which one has no points",
            vec![record(META_POLYPOLYGON, &[3, 2, 0, 1, 3, 4, 50, 60, -7, 8])],
            Ok(
                r##"<svg viewBox="-7 0 57 60" xmlns="http://www.w3.org/2000/svg"><path d="M 3,4 L 50,60 Z M -7,8 Z" fill="none" fill-rule="evenodd" id="elem1" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path></svg>"##,
            ),
        ),
        case(
            "Rectangle",
            with_bounds(RecordType::META_RECTANGLE, &[]),
            Ok(
                r##"<svg viewBox="0 0 100 80" xmlns="http://www.w3.org/2000/svg"><rect fill="none" fill-rule="evenodd" height="60" id="elem1" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="90" x="10" y="20"></rect></svg>"##,
            ),
        ),
        case(
            "Rectangle with swapped corners",
            vec![record(RecordType::META_RECTANGLE, &[20, 10, 80, 100])],
            Ok(
                r##"<svg viewBox="0 0 100 80" xmlns="http://www.w3.org/2000/svg"><rect fill="none" fill-rule="evenodd" height="60" id="elem1" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="90" x="10" y="20"></rect></svg>"##,
            ),
        ),
        // Height, Width
        case(
            "Rounded rectangle",
            with_bounds(RecordType::META_ROUNDRECT, &[6, 8]),
            Ok(
                r##"<svg viewBox="0 0 100 80" xmlns="http://www.w3.org/2000/svg"><rect fill="none" fill-rule="evenodd" height="60" id="elem1" rx="4" ry="3" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="90" x="10" y="20"></rect></svg>"##,
            ),
        ),
        case(
            "Rounded rectangle without a width",
            vec![record(RecordType::META_ROUNDRECT, &[6, 8, 80, 10, 20, 10])],
            Ok(
                r#"<svg viewBox="0 0 10 80" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        case(
            "Rounded rectangle without a height",
            vec![record(RecordType::META_ROUNDRECT, &[6, 8, 20, 100, 20, 10])],
            Ok(
                r#"<svg viewBox="0 0 100 20" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        case(
            "Pixel",
            vec![record(RecordType::META_SETPIXEL, &[0x3412, 0x56, 5, 6])],
            Ok(
                r##"<svg viewBox="0 0 6 5" xmlns="http://www.w3.org/2000/svg"><rect fill="#123456" height="1" id="elem1" stroke="none" width="1" x="6" y="5"></rect></svg>"##,
            ),
        ),
    ]);
}

#[test]
fn pens() {
    let case = |desc, style, width, expected| TestCase {
        desc,
        records: vec![
            create_pen(style, width),
            select(0),
            record(RecordType::META_LINETO, &[10, 20]),
        ],
        expected,
    };

    assert_cases(&[
        case(
            "Solid with round ends and joins",
            0x0000,
            3,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="none" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="1.00" stroke-width="3"></path></svg>"##,
            ),
        ),
        case(
            "Square ends and beveled joins",
            0x1100,
            3,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="none" stroke-linecap="square" stroke-linejoin="bevel" stroke-opacity="1.00" stroke-width="3"></path></svg>"##,
            ),
        ),
        case(
            "Flat ends and mitered joins",
            0x2200,
            3,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="3"></path></svg>"##,
            ),
        ),
        case(
            "Unknown ends and joins",
            0x3300,
            3,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="3"></path></svg>"##,
            ),
        ),
        case(
            "Dash",
            0x0001,
            3,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="12 6" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="1.00" stroke-width="3"></path></svg>"##,
            ),
        ),
        case(
            "Dot",
            0x0002,
            3,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="3 6" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="1.00" stroke-width="3"></path></svg>"##,
            ),
        ),
        case(
            "Dash and dot",
            0x0003,
            3,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="12 6 3 6" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="1.00" stroke-width="3"></path></svg>"##,
            ),
        ),
        case(
            "Dash and two dots",
            0x0004,
            3,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="12 6 3 6 3 6" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="1.00" stroke-width="3"></path></svg>"##,
            ),
        ),
        case(
            "Null",
            0x0005,
            3,
            Ok(
                r#"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="none"></path></svg>"#,
            ),
        ),
        case(
            "Inside the frame",
            0x0006,
            3,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="none" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="1.00" stroke-width="3"></path></svg>"##,
            ),
        ),
        case(
            "Alternate",
            0x0008,
            3,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="1 1" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="1.00" stroke-width="3"></path></svg>"##,
            ),
        ),
        case(
            "Dash with the smallest width",
            0x0001,
            0,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="4 2" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="1.00" stroke-width="1"></path></svg>"##,
            ),
        ),
        case(
            "Dash with a width of 1",
            0x0001,
            1,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="4 2" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="1.00" stroke-width="1"></path></svg>"##,
            ),
        ),
        case(
            "Dash with a negative width",
            0x0001,
            -1,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="4 2" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="1.00" stroke-width="1"></path></svg>"##,
            ),
        ),
        case(
            "Dash with the largest width",
            0x0001,
            i16::MAX,
            Ok(
                r##"<svg viewBox="0 0 20 10" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 20 10" fill="none" id="elem3" stroke="#123456" stroke-dasharray="131068 65534" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="1.00" stroke-width="32767"></path></svg>"##,
            ),
        ),
    ]);
}

#[test]
fn brushes() {
    const BS_SOLID: i16 = 0;
    const BS_NULL: i16 = 1;
    const BS_HATCHED: i16 = 2;

    let case = |desc, brush, expected| TestCase {
        desc,
        records: vec![
            brush,
            select(0),
            record(RecordType::META_RECTANGLE, &[40, 30, 20, 10]),
        ],
        expected,
    };

    assert_cases(&[
        case(
            "Solid",
            create_brush(BS_SOLID, 0),
            Ok(
                r##"<svg viewBox="0 0 30 40" xmlns="http://www.w3.org/2000/svg"><rect fill="#123456" fill-rule="evenodd" height="20" id="elem3" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="20" x="10" y="20"></rect></svg>"##,
            ),
        ),
        case(
            "Null",
            create_brush(BS_NULL, 0),
            Ok(
                r##"<svg viewBox="0 0 30 40" xmlns="http://www.w3.org/2000/svg"><rect fill="none" fill-rule="evenodd" height="20" id="elem3" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="20" x="10" y="20"></rect></svg>"##,
            ),
        ),
        case(
            "Horizontal hatch",
            create_brush(BS_HATCHED, 0),
            Ok(
                r##"<svg viewBox="0 0 30 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="10" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="10" x="0" y="0"><path d="M 0 0.5 L 10 0.5" stroke="#123456"></path></pattern></defs><rect fill="url(#defs0)" fill-rule="evenodd" height="20" id="elem3" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="20" x="10" y="20"></rect></svg>"##,
            ),
        ),
        case(
            "Vertical hatch",
            create_brush(BS_HATCHED, 1),
            Ok(
                r##"<svg viewBox="0 0 30 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="10" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="10" x="0" y="0"><path d="M 0.5 0 L 0.5 10" stroke="#123456"></path></pattern></defs><rect fill="url(#defs0)" fill-rule="evenodd" height="20" id="elem3" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="20" x="10" y="20"></rect></svg>"##,
            ),
        ),
        case(
            "Forward diagonal hatch",
            create_brush(BS_HATCHED, 2),
            Ok(
                r##"<svg viewBox="0 0 30 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="10" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="10" x="0" y="0"><path d="M -1 -1 L 11 11 M -1 9 L 1 11 M 9 -1 L 11 1" stroke="#123456"></path></pattern></defs><rect fill="url(#defs0)" fill-rule="evenodd" height="20" id="elem3" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="20" x="10" y="20"></rect></svg>"##,
            ),
        ),
        case(
            "Backward diagonal hatch",
            create_brush(BS_HATCHED, 3),
            Ok(
                r##"<svg viewBox="0 0 30 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="10" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="10" x="0" y="0"><path d="M -1 11 L 11 -1 M -1 1 L 1 -1 M 9 11 L 11 9" stroke="#123456"></path></pattern></defs><rect fill="url(#defs0)" fill-rule="evenodd" height="20" id="elem3" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="20" x="10" y="20"></rect></svg>"##,
            ),
        ),
        case(
            "Cross hatch",
            create_brush(BS_HATCHED, 4),
            Ok(
                r##"<svg viewBox="0 0 30 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="10" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="10" x="0" y="0"><path d="M 0 0.5 L 10 0.5 M 0.5 0 L 0.5 10" stroke="#123456"></path></pattern></defs><rect fill="url(#defs0)" fill-rule="evenodd" height="20" id="elem3" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="20" x="10" y="20"></rect></svg>"##,
            ),
        ),
        case(
            "Diagonal cross hatch",
            create_brush(BS_HATCHED, 5),
            Ok(
                r##"<svg viewBox="0 0 30 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="10" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="10" x="0" y="0"><path d="M -1 -1 L 11 11 M -1 9 L 1 11 M 9 -1 L 11 1 M -1 11 L 11 -1 M -1 1 L 1 -1 M 9 11 L 11 9" stroke="#123456"></path></pattern></defs><rect fill="url(#defs0)" fill-rule="evenodd" height="20" id="elem3" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="20" x="10" y="20"></rect></svg>"##,
            ),
        ),
        case(
            "Hatch with the background mode OPAQUE",
            [
                create_brush(BS_HATCHED, 4),
                record(RecordType::META_SETBKMODE, &[2]),
            ]
            .concat(),
            Ok(
                r##"<svg viewBox="0 0 30 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="10" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="10" x="0" y="0"><g><rect fill="#FFFFFF" height="10" width="10"></rect><path d="M 0 0.5 L 10 0.5 M 0.5 0 L 0.5 10" stroke="#123456"></path></g></pattern></defs><rect fill="url(#defs0)" fill-rule="evenodd" height="20" id="elem4" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="20" x="10" y="20"></rect></svg>"##,
            ),
        ),
        case(
            "Bitmap16 pattern",
            create_bitmap16_brush(),
            Ok(
                r##"<svg viewBox="0 0 30 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0+AAAAAAAAADYAAAAoAAAAAgAAAAEAAAABABgAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAQIDBAUGAAA=" width="2" x="0" y="0"></image></pattern></defs><rect fill="url(#defs0)" fill-rule="evenodd" height="20" id="elem3" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="20" x="10" y="20"></rect></svg>"##,
            ),
        ),
        case(
            "DIB pattern",
            create_dib_brush(),
            Ok(
                r##"<svg viewBox="0 0 30 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><rect fill="url(#defs0)" fill-rule="evenodd" height="20" id="elem3" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="20" x="10" y="20"></rect></svg>"##,
            ),
        ),
    ]);
}

#[test]
fn regions() {
    use RecordType::META_SELECTCLIPREGION;

    // From (-50, -40) to (50, 40)
    const AROUND_ORIGIN: &[(u16, u16, &[[u16; 2]])] =
        &[(65496, 0, &[[65486, 0], [0, 50]]), (0, 40, &[[65486, 50]])];

    let case = |desc, record, expected| TestCase {
        desc,
        // Slots: region with scans, region without scans, brush, font
        records: vec![
            create_region(&[
                (2, 10, &[[1, 5], [7, 9]]),
                (10, 40, &[[3, 30], [40000, 50000]]),
            ]),
            create_region(&[]),
            create_brush(0, 0),
            create_font(&FONT),
            select(2),
            record,
        ],
        expected,
    };

    assert_cases(&[
        case(
            "Paint",
            record(RecordType::META_PAINTREGION, &[0]),
            Ok(
                r##"<svg viewBox="-25536 0 25566 40" xmlns="http://www.w3.org/2000/svg"><defs><path d="M 1 2 L 5 2 L 5 10 L 1 10 Z M 7 2 L 9 2 L 9 10 L 7 10 Z M 3 10 L 30 10 L 30 40 L 3 40 Z M -25536 10 L -15536 10 L -15536 40 L -25536 40 Z" id="region0"></path></defs><use fill="#123456" href="#region0" id="elem6" stroke="none"></use></svg>"##,
            ),
        ),
        case(
            "Paint without scans",
            record(RecordType::META_PAINTREGION, &[1]),
            Ok(
                r##"<svg viewBox="0 0 30 40" xmlns="http://www.w3.org/2000/svg"><defs><path d="M 1 2 L 30 2 L 30 40 L 1 40 Z" id="region0"></path></defs><use fill="#123456" href="#region0" id="elem6" stroke="none"></use></svg>"##,
            ),
        ),
        case(
            "Paint a font",
            record(RecordType::META_PAINTREGION, &[3]),
            Err("play error: invalid record: object at index 3 is not a Region"),
        ),
        case(
            "Paint an empty slot",
            record(RecordType::META_PAINTREGION, &[4]),
            Err("play error: invalid record: object at index 4 is not a Region"),
        ),
        case(
            "Paint outside of the table",
            record(RecordType::META_PAINTREGION, &[8]),
            Err("play error: invalid record: object at index 8 is not a Region"),
        ),
        // Region, Brush
        case(
            "Fill",
            record(RecordType::META_FILLREGION, &[0, 2]),
            Ok(
                r##"<svg viewBox="-25536 0 25566 40" xmlns="http://www.w3.org/2000/svg"><defs><path d="M 1 2 L 5 2 L 5 10 L 1 10 Z M 7 2 L 9 2 L 9 10 L 7 10 Z M 3 10 L 30 10 L 30 40 L 3 40 Z M -25536 10 L -15536 10 L -15536 40 L -25536 40 Z" id="region0"></path></defs><use fill="#123456" href="#region0" id="elem6" stroke="none"></use></svg>"##,
            ),
        ),
        case(
            "Fill around the origin",
            [
                create_region(AROUND_ORIGIN),
                record(RecordType::META_FILLREGION, &[4, 2]),
            ]
            .concat(),
            Ok(
                r##"<svg viewBox="-50 -40 100 80" xmlns="http://www.w3.org/2000/svg"><defs><path d="M -50 -40 L 0 -40 L 0 0 L -50 0 Z M 0 -40 L 50 -40 L 50 0 L 0 0 Z M -50 0 L 50 0 L 50 40 L -50 40 Z" id="region0"></path></defs><use fill="#123456" href="#region0" id="elem7" stroke="none"></use></svg>"##,
            ),
        ),
        case(
            "Fill with a font",
            record(RecordType::META_FILLREGION, &[0, 3]),
            Err("play error: invalid brush: object at index 3 is not a Brush"),
        ),
        // Region, Brush, Height, Width
        case(
            "Frame",
            record(RecordType::META_FRAMEREGION, &[0, 2, 3, 4]),
            Ok(
                r##"<svg viewBox="-25536 0 25566 40" xmlns="http://www.w3.org/2000/svg"><defs><path d="M 1 2 L 5 2 L 5 10 L 1 10 Z M 7 2 L 9 2 L 9 10 L 7 10 Z M 3 10 L 30 10 L 30 40 L 3 40 Z M -25536 10 L -15536 10 L -15536 40 L -25536 40 Z" id="region0"></path><clipPath id="clip_region1"><use href="#region0"></use></clipPath><path clip-path="url(#clip_region1)" d="M -3 -1 L 5 -1 L 5 13 L -3 13 Z M 1 -1 L 9 -1 L 9 13 L 1 13 Z M 3 -1 L 11 -1 L 11 13 L 3 13 Z M 5 -1 L 13 -1 L 13 13 L 5 13 Z M -3 -1 L 9 -1 L 9 5 L -3 5 Z M 3 -1 L 13 -1 L 13 5 L 3 5 Z M -3 7 L 7 7 L 7 13 L -3 13 Z M -25540 7 L -25532 7 L -25532 43 L -25540 43 Z M -15540 7 L -15532 7 L -15532 43 L -15540 43 Z M -1 7 L 7 7 L 7 43 L -1 43 Z M 26 7 L 34 7 L 34 43 L 26 43 Z M -25540 7 L -15532 7 L -15532 13 L -25540 13 Z M 1 7 L 11 7 L 11 13 L 1 13 Z M 5 7 L 34 7 L 34 13 L 5 13 Z M -25540 37 L -15532 37 L -15532 43 L -25540 43 Z M -1 37 L 34 37 L 34 43 L -1 43 Z" id="frame2"></path></defs><use fill="#123456" href="#frame2" id="elem6" stroke="none"></use></svg>"##,
            ),
        ),
        case(
            "Frame without scans",
            record(RecordType::META_FRAMEREGION, &[1, 2, 3, 4]),
            Ok(
                r##"<svg viewBox="0 0 30 40" xmlns="http://www.w3.org/2000/svg"><defs><path d="M 1 2 L 30 2 L 30 40 L 1 40 Z" id="region0"></path><clipPath id="clip_region1"><use href="#region0"></use></clipPath><path clip-path="url(#clip_region1)" d="M -3 -1 L 5 -1 L 5 43 L -3 43 Z M 26 -1 L 34 -1 L 34 43 L 26 43 Z M -3 -1 L 34 -1 L 34 5 L -3 5 Z M -3 37 L 34 37 L 34 43 L -3 43 Z" id="frame2"></path></defs><use fill="#123456" href="#frame2" id="elem6" stroke="none"></use></svg>"##,
            ),
        ),
        case(
            "Frame around the origin",
            [
                create_region(AROUND_ORIGIN),
                record(RecordType::META_FRAMEREGION, &[4, 2, 3, 4]),
            ]
            .concat(),
            Ok(
                r##"<svg viewBox="-50 -40 100 80" xmlns="http://www.w3.org/2000/svg"><defs><path d="M -50 -40 L 0 -40 L 0 0 L -50 0 Z M 0 -40 L 50 -40 L 50 0 L 0 0 Z M -50 0 L 50 0 L 50 40 L -50 40 Z" id="region0"></path><clipPath id="clip_region1"><use href="#region0"></use></clipPath><path clip-path="url(#clip_region1)" d="M -54 -43 L -46 -43 L -46 3 L -54 3 Z M 46 -43 L 54 -43 L 54 3 L 46 3 Z M -54 -43 L 54 -43 L 54 -37 L -54 -37 Z M -54 -3 L -46 -3 L -46 43 L -54 43 Z M 46 -3 L 54 -3 L 54 43 L 46 43 Z M -54 37 L 54 37 L 54 43 L -54 43 Z" id="frame2"></path></defs><use fill="#123456" href="#frame2" id="elem7" stroke="none"></use></svg>"##,
            ),
        ),
        case(
            "Frame without a size",
            record(RecordType::META_FRAMEREGION, &[1, 2, 0, 0]),
            Ok(
                r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        case(
            "Frame without a size, with a font",
            record(RecordType::META_FRAMEREGION, &[1, 3, 0, 0]),
            Ok(
                r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        case(
            "Frame a brush without a size",
            record(RecordType::META_FRAMEREGION, &[2, 2, 0, 0]),
            Err("play error: invalid record: object at index 2 is not a Region"),
        ),
        case(
            "Frame without scanlines",
            [
                create_region(&[(2, 10, &[])]),
                record(RecordType::META_FRAMEREGION, &[4, 2, 3, 4]),
            ]
            .concat(),
            Ok(
                r##"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"><defs><path d="" id="region0"></path><clipPath id="clip_region1"><use href="#region0"></use></clipPath><path clip-path="url(#clip_region1)" d="" id="frame2"></path></defs><use fill="#123456" href="#frame2" id="elem7" stroke="none"></use></svg>"##,
            ),
        ),
        case(
            "Frame with a font",
            record(RecordType::META_FRAMEREGION, &[1, 3, 3, 4]),
            Err("play error: invalid brush: object at index 3 is not a Brush"),
        ),
        case(
            "Select a region",
            select(0),
            Ok(
                r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        case(
            "Select an empty slot",
            select(4),
            Err("play error: unexpected graphics object: Graphics Object is \
                 null"),
        ),
        case(
            "Clip, then draw",
            [record(META_SELECTCLIPREGION, &[0]), super::draw()].concat(),
            Ok(
                r##"<svg viewBox="0 0 10 10" xmlns="http://www.w3.org/2000/svg"><defs><clipPath id="clip6"><rect height="38" width="29" x="1" y="2"></rect></clipPath></defs><rect clip-path="url(#clip6)" fill="#123456" fill-rule="evenodd" height="10" id="elem7" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="10" x="0" y="0"></rect></svg>"##,
            ),
        ),
        case(
            "Stop clipping, then draw",
            [
                record(META_SELECTCLIPREGION, &[0]),
                record(META_SELECTCLIPREGION, &[4]),
                super::draw(),
            ]
            .concat(),
            Ok(
                r##"<svg viewBox="0 0 10 10" xmlns="http://www.w3.org/2000/svg"><defs><clipPath id="clip6"><rect height="38" width="29" x="1" y="2"></rect></clipPath></defs><rect fill="#123456" fill-rule="evenodd" height="10" id="elem8" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="10" x="0" y="0"></rect></svg>"##,
            ),
        ),
    ]);
}

#[test]
fn clipping_and_mapping() {
    use RecordType::{META_SCALEVIEWPORTEXT, META_SCALEWINDOWEXT};

    const MM_LOMETRIC: i16 = 2;
    const MM_ISOTROPIC: i16 = 7;
    const MM_ANISOTROPIC: i16 = 8;

    let case = |desc, mut records: Vec<Vec<u8>>, expected| {
        records.push(record(RecordType::META_LINETO, &[70, 80]));
        records.push(record(RecordType::META_ELLIPSE, &[40, 30, 20, 10]));
        TestCase { desc, records, expected }
    };
    let extents = [
        record(RecordType::META_SETMAPMODE, &[MM_ANISOTROPIC]),
        record(RecordType::META_SETWINDOWEXT, &[100, 200]),
        record(RecordType::META_SETVIEWPORTEXT, &[300, 400]),
    ]
    .concat();

    assert_cases(&[
        case(
            "Exclude",
            vec![record(RecordType::META_EXCLUDECLIPRECT, &[4, 3, 2, 1])],
            Ok(
                r##"<svg viewBox="0 0 80 70" xmlns="http://www.w3.org/2000/svg"><defs><clipPath id="clip_excl1"><path clip-rule="evenodd" d="M-32768,-32768 H32767 V32767 H-32768 Z M1,2 L3,2 L3,4 L1,4 Z"></path></clipPath></defs><path clip-path="url(#clip_excl1)" d="M 0 0 L 80 70" fill="none" id="elem2" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><ellipse clip-path="url(#clip_excl1)" cx="20" cy="30" fill="none" fill-rule="evenodd" id="elem3" rx="10" ry="10" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
        case(
            "Intersect",
            vec![record(RecordType::META_INTERSECTCLIPRECT, &[4, 3, 2, 1])],
            Ok(
                r##"<svg viewBox="0 0 80 70" xmlns="http://www.w3.org/2000/svg"><defs><clipPath id="clip1"><rect height="2" width="2" x="1" y="2"></rect></clipPath></defs><path clip-path="url(#clip1)" d="M 0 0 L 80 70" fill="none" id="elem2" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><ellipse clip-path="url(#clip1)" cx="20" cy="30" fill="none" fill-rule="evenodd" id="elem3" rx="10" ry="10" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
        case(
            "Offset without a region",
            vec![record(RecordType::META_OFFSETCLIPRGN, &[5, 6])],
            Ok(
                r##"<svg viewBox="0 0 80 70" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 80 70" fill="none" id="elem2" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><ellipse cx="20" cy="30" fill="none" fill-rule="evenodd" id="elem3" rx="10" ry="10" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
        case(
            "Intersect, then offset",
            vec![
                record(RecordType::META_INTERSECTCLIPRECT, &[4, 3, 2, 1]),
                record(RecordType::META_OFFSETCLIPRGN, &[5, 6]),
            ],
            Ok(
                r##"<svg viewBox="0 0 80 70" xmlns="http://www.w3.org/2000/svg"><defs><clipPath id="clip1"><rect height="2" width="2" x="1" y="2"></rect></clipPath><clipPath id="clip2"><rect height="2" width="2" x="7" y="7"></rect></clipPath></defs><path clip-path="url(#clip2)" d="M 0 0 L 80 70" fill="none" id="elem3" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><ellipse clip-path="url(#clip2)" cx="20" cy="30" fill="none" fill-rule="evenodd" id="elem4" rx="10" ry="10" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
        case(
            "Window origin",
            vec![
                record(RecordType::META_SETWINDOWEXT, &[100, 200]),
                record(RecordType::META_SETWINDOWORG, &[5, 6]),
                record(RecordType::META_OFFSETWINDOWORG, &[1, 2]),
            ],
            Ok(
                r##"<svg viewBox="0 0 200 100" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 72 64" fill="none" id="elem4" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><ellipse cx="12" cy="24" fill="none" fill-rule="evenodd" id="elem5" rx="10" ry="10" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
        case(
            "Viewport",
            vec![
                extents.clone(),
                record(RecordType::META_SETVIEWPORTORG, &[5, 6]),
                record(RecordType::META_OFFSETVIEWPORTORG, &[1, 2]),
            ],
            Ok(
                r##"<svg viewBox="0 0 200 216" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 168 216" fill="none" id="elem6" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><ellipse cx="48" cy="96" fill="none" fill-rule="evenodd" id="elem7" rx="20" ry="30" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
        // YDenom, YNum, XDenom, XNum
        case(
            "Scaled viewport",
            vec![extents.clone(), record(META_SCALEVIEWPORTEXT, &[2, 1, 4, 1])],
            Ok(
                r##"<svg viewBox="0 0 200 105" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 40 105" fill="none" id="elem5" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><ellipse cx="10" cy="45" fill="none" fill-rule="evenodd" id="elem6" rx="5" ry="15" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
        case(
            "Scaled window",
            vec![extents.clone(), record(META_SCALEWINDOWEXT, &[2, 1, 4, 1])],
            Ok(
                r##"<svg viewBox="0 0 640 420" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 640 420" fill="none" id="elem5" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><ellipse cx="160" cy="180" fill="none" fill-rule="evenodd" id="elem6" rx="80" ry="60" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
        case(
            "Viewport scaled by zero in x",
            vec![record(META_SCALEVIEWPORTEXT, &[1, 1, 0, 1])],
            Err("play error: invalid record: META_SCALEVIEWPORTEXT has zero \
                 denominator: x_denom=0, y_denom=1"),
        ),
        case(
            "Window scaled by zero in y",
            vec![record(META_SCALEWINDOWEXT, &[0, 1, 1, 1])],
            Err("play error: invalid record: META_SCALEWINDOWEXT has zero \
                 denominator: x_denom=1, y_denom=0"),
        ),
        case(
            "Viewport without a window extent",
            vec![
                record(RecordType::META_SETMAPMODE, &[MM_ANISOTROPIC]),
                record(RecordType::META_SETWINDOWEXT, &[0, 0]),
                record(RecordType::META_SETVIEWPORTEXT, &[300, 400]),
            ],
            Ok(
                r##"<svg viewBox="0 0 80 70" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 80 70" fill="none" id="elem4" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><ellipse cx="20" cy="30" fill="none" fill-rule="evenodd" id="elem5" rx="10" ry="10" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
        case(
            "Isotropic viewport",
            vec![
                record(RecordType::META_SETMAPMODE, &[MM_ISOTROPIC]),
                record(RecordType::META_SETWINDOWEXT, &[-100, 200]),
                record(RecordType::META_SETVIEWPORTEXT, &[300, 400]),
            ],
            Ok(
                r##"<svg viewBox="0 -140 200 240" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 160 -140" fill="none" id="elem4" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><ellipse cx="40" cy="-60" fill="none" fill-rule="evenodd" id="elem5" rx="20" ry="20" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
        case(
            "Metric mode",
            vec![record(RecordType::META_SETMAPMODE, &[MM_LOMETRIC])],
            Ok(
                r##"<svg viewBox="0 -70 80 70" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 80 -70" fill="none" id="elem2" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><ellipse cx="20" cy="-30" fill="none" fill-rule="evenodd" id="elem3" rx="10" ry="10" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
        case(
            "Saved and restored",
            vec![
                record(RecordType::META_SAVEDC, &[]),
                extents,
                record(RecordType::META_LINETO, &[1000, 900]),
                record(RecordType::META_RESTOREDC, &[-1]),
            ],
            Ok(
                r##"<svg viewBox="0 0 1800 3000" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 1800 3000" fill="none" id="elem5" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><path d="M 0 0 L 80 70" fill="none" id="elem7" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><ellipse cx="20" cy="30" fill="none" fill-rule="evenodd" id="elem8" rx="10" ry="10" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
        case(
            "Restored without a saved context",
            vec![record(RecordType::META_RESTOREDC, &[-1])],
            Ok(
                r##"<svg viewBox="0 0 80 70" xmlns="http://www.w3.org/2000/svg"><path d="M 0 0 L 80 70" fill="none" id="elem2" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></path><ellipse cx="20" cy="30" fill="none" fill-rule="evenodd" id="elem3" rx="10" ry="10" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1"></ellipse></svg>"##,
            ),
        ),
    ]);
}

/// Raster operations are left out if they need a bitmap that cannot be drawn,
/// as if their record did not exist.
#[test]
fn unsupported_bitmaps_are_skipped() {
    use RecordType::META_BITBLT;
    use TernaryRasterOperation as Rop;

    let convert = |record: Vec<u8>| {
        let data = super::wmf(1, &[
            super::draw(),
            create_dib_brush(),
            select(0),
            record,
            // YEnd, XEnd
            super::record(RecordType::META_LINETO as u16, &[70, 80]),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");

        String::from_utf8(svg).expect("SVG is not UTF-8")
    };
    // YSrc, XSrc, Height, Width, YDest, XDest
    let bit_blt = |operation, bitmap: &[u8]| {
        raster(META_BITBLT, operation, &[0, 0, 10, 20, 30, 40], bitmap)
    };
    // SrcHeight, SrcWidth, then as META_BITBLT
    let stretch_blt = |operation, bitmap: &[u8]| {
        raster(
            RecordType::META_STRETCHBLT,
            operation,
            &[1, 2, 0, 0, 10, 20, 30, 40],
            bitmap,
        )
    };
    let bitmaps = unsupported_bitmaps();
    let assert_unsupported = |operation, expected: &str| {
        for (desc, unsupported) in &bitmaps {
            for record in [
                bit_blt(operation, unsupported),
                stretch_blt(operation, unsupported),
            ] {
                assert_eq!(convert(record), expected, "{operation:?}: {desc}");
            }
        }
    };
    let supported = bitmap16();
    let without_record = convert(record(RecordType::META_SETRELABS, &[]));

    for operation in [
        Rop::MERGECOPY,
        Rop::MERGEPAINT,
        Rop::NOTSRCCOPY,
        Rop::NOTSRCERASE,
        Rop::PATPAINT,
        Rop::SRCAND,
        Rop::SRCCOPY,
        Rop::SRCERASE,
        Rop::SRCINVERT,
        Rop::SRCPAINT,
    ] {
        assert_unsupported(operation, &without_record);
    }

    // These do not need the source.
    for operation in [Rop::BLACKNESS, Rop::PATCOPY] {
        let expected = convert(bit_blt(operation, &supported));

        assert_ne!(expected, without_record, "{operation:?}");
        assert_unsupported(operation, &expected);
    }
}

/// A pattern brush with a bitmap that cannot be drawn fills nothing, like a
/// brush of BS_NULL.
#[test]
fn pattern_brushes_with_unsupported_bitmaps_paint_nothing() {
    const BS_NULL: i16 = 1;

    let convert = |brush: Vec<u8>| {
        let data =
            super::wmf(1, &[brush, select(0), super::draw(), super::draw()]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");

        String::from_utf8(svg).expect("SVG is not UTF-8")
    };
    let expected = convert(create_brush(BS_NULL, 0));

    assert_eq!(expected.matches(r#"fill="none""#).count(), 2, "{expected}");
    for (desc, bitmap) in unsupported_bitmaps() {
        let (header, pattern) = bitmap.split_at(10);
        // Rest of the Bitmap16, Reserved
        let params = [header, &[0xEE; 4 + 18], pattern].concat();
        let brush = record_from_bytes(
            RecordType::META_CREATEPATTERNBRUSH as u16,
            &params,
        );

        assert_eq!(convert(brush), expected, "{desc}");
    }
}

/// The brush is #123456. An operation with two parts draws them in turn.
#[test]
fn brushes_are_combined_with_the_surface() {
    use TernaryRasterOperation as Rop;

    const BRUSH: &str = r##"fill="#123456""##;
    const INVERTED: &str = r##"fill="#123456" filter="url(#rop_inv0)""##;
    const AND: &str = r#" style="mix-blend-mode: multiply;""#;
    const OR: &str = r#" style="mix-blend-mode: screen;""#;
    const XOR: &str = r#" style="mix-blend-mode: difference;""#;
    const INVERSION: (&str, &str) =
        (r##"fill="#123456" filter="url(#rop_white0)""##, XOR);

    for (operation, parts) in [
        (Rop::BLACKNESS, &[(r#"fill="black""#, r#" stroke="none""#)][..]),
        (Rop::DPON, &[(BRUSH, OR), INVERSION]),
        (Rop::DPNA, &[(INVERTED, AND)]),
        (Rop::PN, &[(INVERTED, "")]),
        (Rop::PDNA, &[INVERSION, (BRUSH, AND)]),
        (Rop::DSTINVERT, &[(
            r#"fill="white""#,
            r#" stroke="none" style="mix-blend-mode: difference;""#,
        )]),
        (Rop::PATINVERT, &[(BRUSH, XOR)]),
        (Rop::DPAN, &[(BRUSH, AND), INVERSION]),
        (Rop::DPA, &[(BRUSH, AND)]),
        (Rop::PDXN, &[(INVERTED, XOR)]),
        (Rop::DPNO, &[(INVERTED, OR)]),
        (Rop::PATCOPY, &[(BRUSH, "")]),
        (Rop::PDNO, &[INVERSION, (BRUSH, OR)]),
        (Rop::DPO, &[(BRUSH, OR)]),
        (Rop::WHITENESS, &[(r#"fill="white""#, r#" stroke="none""#)]),
    ] {
        let data = super::wmf(1, &[
            create_brush(0, 0),
            select(0),
            // Height, Width, YLeft, XLeft
            raster(RecordType::META_PATBLT, operation, &[10, 20, 30, 40], &[]),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");
        let expected: Vec<_> = ["elem3", "elem3-1"]
            .iter()
            .zip(parts)
            .map(|(id, (before_height, after_id))| {
                format!(
                    r#"<rect {before_height} height="10" id="{id}"{after_id} width="20" x="40" y="30"></rect>"#
                )
            })
            .collect();
        let expected = expected.concat();

        assert!(
            svg.ends_with(&format!("{expected}</svg>")),
            "{operation:?}: {expected}: {svg}",
        );
        assert!(svg.contains(r#"viewBox="0 0 60 40""#), "{operation:?}: {svg}");
    }
}

/// What is inside of a clipped element does not blend with the surface, so the
/// blend mode has to be on the clipped element itself.
#[test]
fn clipped_bitmaps_blend_with_the_surface() {
    use TernaryRasterOperation as Rop;

    const AND: &str = r#"style="mix-blend-mode: multiply;""#;
    const CLIP: &str = r#"clip-path="url(#clip3)""#;
    const IMAGE: &str = r#"height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==""#;
    const INVERTED: &str = r#"filter="url(#rop_inv1)""#;
    const MIRRORED: &str = r#"preserveAspectRatio="none" transform="matrix(-1 0 0 1 100 0)" width="20" x="40" y="30""#;
    const OR: &str = r#"style="mix-blend-mode: screen;""#;
    const PLACE: &str = r#"width="20" x="40" y="30""#;
    const STRETCHED: &str = r#"preserveAspectRatio="none""#;
    const WHITE: &str = r#"filter="url(#rop_white2)""#;
    const XOR: &str = r#"style="mix-blend-mode: difference;""#;

    // Width, XDest
    let upright = [20, 40];
    let mirrored = [-20, 60];

    for (operation, [width, x], expected) in [
        (
            Rop::SRCAND,
            upright,
            format!(
                r#"<image {CLIP} {IMAGE} id="elem4" {STRETCHED} {AND} {PLACE}></image>"#
            ),
        ),
        (
            Rop::SRCAND,
            mirrored,
            format!(
                r#"<g {CLIP} id="elem4" {AND}><image {IMAGE} {MIRRORED}></image></g>"#
            ),
        ),
        (
            Rop::MERGEPAINT,
            mirrored,
            format!(
                r#"<g {CLIP} id="elem4" {OR}><image {INVERTED} {IMAGE} {MIRRORED}></image></g>"#
            ),
        ),
        (
            Rop::PATPAINT,
            upright,
            format!(
                r##"<image {CLIP} {INVERTED} {IMAGE} id="elem4" {STRETCHED} {OR} {PLACE}></image><rect {CLIP} fill="#123456" height="10" id="elem4-1" {OR} {PLACE}></rect>"##
            ),
        ),
        (
            Rop::PATPAINT,
            mirrored,
            format!(
                r##"<g {CLIP} id="elem4" {OR}><image {INVERTED} {IMAGE} {MIRRORED}></image></g><rect {CLIP} fill="#123456" height="10" id="elem4-1" {OR} {PLACE}></rect>"##
            ),
        ),
        (
            Rop::SRCERASE,
            mirrored,
            format!(
                r##"<use {CLIP} {WHITE} href="#rop_src1" id="elem4" {XOR}></use><use {CLIP} href="#rop_src1" id="elem4-1" {AND}></use>"##
            ),
        ),
        (
            Rop::NOTSRCERASE,
            mirrored,
            format!(
                r##"<use {CLIP} href="#rop_src1" id="elem4" {OR}></use><use {CLIP} {WHITE} href="#rop_src1" id="elem4-1" {XOR}></use>"##
            ),
        ),
    ] {
        let data = super::wmf(1, &[
            create_brush(0, 0),
            select(0),
            // Bottom, Right, Top, Left
            record(RecordType::META_INTERSECTCLIPRECT, &[38, 55, 32, 45]),
            // YSrc, XSrc, Height, Width, YDest, XDest
            raster(
                RecordType::META_DIBBITBLT,
                operation,
                &[0, 0, 10, width, 30, x],
                &dib(),
            ),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        assert!(
            svg.ends_with(&format!("</defs>{expected}</svg>")),
            "{operation:?}, width {width}: {expected}: {svg}",
        );
    }
}

/// A viewer shows nothing for these bitmaps, so only elements that show the
/// bitmap may change the surface.
#[test]
fn invisible_bitmaps_leave_the_surface() {
    use TernaryRasterOperation as Rop;

    // BitmapCoreHeader
    let core = |width, height| {
        let mut bytes = 12_u32.to_le_bytes().to_vec();
        bytes.extend(words(&[width, height, 1, 24])); // Planes, BitCount
        bytes.extend([0; 4]);
        bytes
    };
    // BitmapInfoHeader
    let info = |compression: u32| {
        let mut bytes = 40_u32.to_le_bytes().to_vec();
        bytes.extend(words(&[2, 0, 1, 0, 1, 0])); // Width, Height, Planes, BitCount
        // Compression, ImageSize, XPelsPerMeter, YPelsPerMeter, ColorUsed,
        // ColorImportant
        for value in [compression, 4, 0, 0, 0, 0] {
            bytes.extend(value.to_le_bytes());
        }
        bytes.extend([0; 4]);
        bytes
    };

    for (desc, bitmap) in [
        ("no width", core(0, 1)),
        ("no height", core(1, 0)),
        ("BI_JPEG", info(4)),
        ("BI_PNG", info(5)),
    ] {
        for operation in [Rop::SRCERASE, Rop::NOTSRCERASE] {
            // YSrc, XSrc, Height, Width, YDest, XDest
            let values = [0, 0, 10, 20, 30, 40];
            let data = super::wmf(1, &[raster(
                RecordType::META_DIBBITBLT,
                operation,
                &values,
                &bitmap,
            )]);
            let svg = wmf_core::converter::convert_to_svg(data.as_slice())
                .expect("conversion failed");
            let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

            assert!(!svg.contains("<rect "), "{operation:?}, {desc}: {svg}");
        }
    }
}

/// Where the brush paints nothing, the surface is not inverted either.
#[test]
fn null_brushes_leave_the_surface() {
    use TernaryRasterOperation as Rop;

    for (operation, expected) in [
        (Rop::DPON, 2),
        (Rop::DPNA, 1),
        (Rop::PN, 1),
        (Rop::PDNA, 2),
        (Rop::PATINVERT, 1),
        (Rop::DPAN, 2),
        (Rop::DPA, 1),
        (Rop::PDXN, 1),
        (Rop::DPNO, 1),
        (Rop::PATCOPY, 1),
        (Rop::PDNO, 2),
        (Rop::DPO, 1),
    ] {
        let data = super::wmf(1, &[
            create_brush(1, 0), // BS_NULL
            select(0),
            // Height, Width, YLeft, XLeft
            raster(RecordType::META_PATBLT, operation, &[10, 20, 30, 40], &[]),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        assert_eq!(
            svg.matches(r#"<rect fill="none" "#).count(),
            expected,
            "{operation:?}: {svg}",
        );
        assert_eq!(
            svg.matches("<rect ").count(),
            expected,
            "{operation:?}: {svg}"
        );
    }
}

#[test]
fn raster_operations() {
    use RecordType::{META_BITBLT, META_PATBLT};
    use TernaryRasterOperation as Rop;

    let case = |desc, record, expected| TestCase {
        desc,
        records: vec![create_dib_brush(), select(0), record],
        expected,
    };

    assert_cases(&[
        case(
            "BLACKNESS",
            dib_bit_blt(Rop::BLACKNESS),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><rect fill="black" height="10" id="elem3" stroke="none" width="20" x="40" y="30"></rect></svg>"#,
            ),
        ),
        case(
            "WHITENESS",
            dib_bit_blt(Rop::WHITENESS),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><rect fill="white" height="10" id="elem3" stroke="none" width="20" x="40" y="30"></rect></svg>"#,
            ),
        ),
        case(
            "SRCCOPY",
            dib_bit_blt(Rop::SRCCOPY),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><image height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" id="elem3" preserveAspectRatio="none" width="20" x="40" y="30"></image></svg>"#,
            ),
        ),
        case(
            "PATCOPY",
            dib_bit_blt(Rop::PATCOPY),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><rect fill="url(#defs0)" height="10" id="elem3" width="20" x="40" y="30"></rect></svg>"#,
            ),
        ),
        case(
            "NOTSRCCOPY",
            dib_bit_blt(Rop::NOTSRCCOPY),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><filter color-interpolation-filters="sRGB" id="rop_inv0"><feComponentTransfer><feFuncR tableValues="1 0" type="table"></feFuncR><feFuncG tableValues="1 0" type="table"></feFuncG><feFuncB tableValues="1 0" type="table"></feFuncB></feComponentTransfer></filter></defs><image filter="url(#rop_inv0)" height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" id="elem3" preserveAspectRatio="none" width="20" x="40" y="30"></image></svg>"#,
            ),
        ),
        case(
            "SRCPAINT",
            dib_bit_blt(Rop::SRCPAINT),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><image height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" id="elem3" preserveAspectRatio="none" style="mix-blend-mode: screen;" width="20" x="40" y="30"></image></svg>"#,
            ),
        ),
        case(
            "SRCAND",
            dib_bit_blt(Rop::SRCAND),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><image height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" id="elem3" preserveAspectRatio="none" style="mix-blend-mode: multiply;" width="20" x="40" y="30"></image></svg>"#,
            ),
        ),
        case(
            "SRCINVERT",
            dib_bit_blt(Rop::SRCINVERT),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><image height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" id="elem3" preserveAspectRatio="none" style="mix-blend-mode: difference;" width="20" x="40" y="30"></image></svg>"#,
            ),
        ),
        case(
            "SRCERASE",
            dib_bit_blt(Rop::SRCERASE),
            Ok(
                r##"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><image height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" id="rop_src0" preserveAspectRatio="none" width="20" x="40" y="30"></image><filter id="rop_white1"><feColorMatrix values="0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0 0 0 1 0"></feColorMatrix></filter></defs><use filter="url(#rop_white1)" href="#rop_src0" id="elem3" style="mix-blend-mode: difference;"></use><use href="#rop_src0" id="elem3-1" style="mix-blend-mode: multiply;"></use></svg>"##,
            ),
        ),
        case(
            "NOTSRCERASE",
            dib_bit_blt(Rop::NOTSRCERASE),
            Ok(
                r##"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><image height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" id="rop_src0" preserveAspectRatio="none" width="20" x="40" y="30"></image><filter id="rop_white1"><feColorMatrix values="0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0 0 0 1 0"></feColorMatrix></filter></defs><use href="#rop_src0" id="elem3" style="mix-blend-mode: screen;"></use><use filter="url(#rop_white1)" href="#rop_src0" id="elem3-1" style="mix-blend-mode: difference;"></use></svg>"##,
            ),
        ),
        case(
            "DSTINVERT",
            dib_bit_blt(Rop::DSTINVERT),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><rect fill="white" height="10" id="elem3" stroke="none" style="mix-blend-mode: difference;" width="20" x="40" y="30"></rect></svg>"#,
            ),
        ),
        case(
            "PATINVERT",
            dib_bit_blt(Rop::PATINVERT),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><rect fill="url(#defs0)" height="10" id="elem3" style="mix-blend-mode: difference;" width="20" x="40" y="30"></rect></svg>"#,
            ),
        ),
        case(
            "MERGECOPY",
            dib_bit_blt(Rop::MERGECOPY),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><g id="elem3" style="isolation: isolate;"><rect fill="url(#defs0)" height="10" width="20" x="40" y="30"></rect><image height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" preserveAspectRatio="none" style="mix-blend-mode: multiply;" width="20" x="40" y="30"></image></g></svg>"#,
            ),
        ),
        case(
            "MERGEPAINT",
            dib_bit_blt(Rop::MERGEPAINT),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><filter color-interpolation-filters="sRGB" id="rop_inv0"><feComponentTransfer><feFuncR tableValues="1 0" type="table"></feFuncR><feFuncG tableValues="1 0" type="table"></feFuncG><feFuncB tableValues="1 0" type="table"></feFuncB></feComponentTransfer></filter></defs><image filter="url(#rop_inv0)" height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" id="elem3" preserveAspectRatio="none" style="mix-blend-mode: screen;" width="20" x="40" y="30"></image></svg>"#,
            ),
        ),
        case(
            "PATPAINT",
            dib_bit_blt(Rop::PATPAINT),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><filter color-interpolation-filters="sRGB" id="rop_inv0"><feComponentTransfer><feFuncR tableValues="1 0" type="table"></feFuncR><feFuncG tableValues="1 0" type="table"></feFuncG><feFuncB tableValues="1 0" type="table"></feFuncB></feComponentTransfer></filter><pattern height="1" id="defs1" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><image filter="url(#rop_inv0)" height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" id="elem3" preserveAspectRatio="none" style="mix-blend-mode: screen;" width="20" x="40" y="30"></image><rect fill="url(#defs1)" height="10" id="elem3-1" style="mix-blend-mode: screen;" width="20" x="40" y="30"></rect></svg>"#,
            ),
        ),
        case(
            "PN",
            dib_bit_blt(Rop::PN),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><filter color-interpolation-filters="sRGB" id="rop_inv0"><feComponentTransfer><feFuncR tableValues="1 0" type="table"></feFuncR><feFuncG tableValues="1 0" type="table"></feFuncG><feFuncB tableValues="1 0" type="table"></feFuncB></feComponentTransfer></filter><pattern height="1" id="defs1" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><rect fill="url(#defs1)" filter="url(#rop_inv0)" height="10" id="elem3" width="20" x="40" y="30"></rect></svg>"#,
            ),
        ),
        case(
            "Not implemented",
            dib_bit_blt(Rop::DPSOON),
            Ok(
                r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        case(
            "PATCOPY without a bitmap",
            dib_bit_blt_without_bitmap(Rop::PATCOPY),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><rect fill="url(#defs0)" height="10" id="elem3" width="20" x="40" y="30"></rect></svg>"#,
            ),
        ),
        case(
            "SRCCOPY without a bitmap",
            dib_bit_blt_without_bitmap(Rop::SRCCOPY),
            Ok(
                r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        // YSrc, XSrc, Height, Width, YDest, XDest
        case(
            "BITBLT",
            raster(
                META_BITBLT,
                Rop::MERGECOPY,
                &[0, 0, 10, 20, 30, 40],
                &bitmap16(),
            ),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><g id="elem3" style="isolation: isolate;"><rect fill="url(#defs0)" height="10" width="20" x="40" y="30"></rect><image height="10" href="data:image/bmp;base64,Qk0+AAAAAAAAADYAAAAoAAAAAgAAAAEAAAABABgAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAQIDBAUGAAA=" preserveAspectRatio="none" style="mix-blend-mode: multiply;" width="20" x="40" y="30"></image></g></svg>"#,
            ),
        ),
        case(
            "BITBLT without a bitmap",
            raster(META_BITBLT, Rop::PATCOPY, &[0, 0, 0, 10, 20, 30, 40], &[]),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><rect fill="url(#defs0)" height="10" id="elem3" width="20" x="40" y="30"></rect></svg>"#,
            ),
        ),
        // SrcHeight, SrcWidth, YSrc, XSrc, DestHeight, DestWidth, YDest, XDest
        case(
            "STRETCHBLT",
            raster(
                RecordType::META_STRETCHBLT,
                Rop::MERGECOPY,
                &[1, 2, 0, 0, 10, 20, 30, 40],
                &bitmap16(),
            ),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><g id="elem3" style="isolation: isolate;"><rect fill="url(#defs0)" height="10" width="20" x="40" y="30"></rect><image height="10" href="data:image/bmp;base64,Qk0+AAAAAAAAADYAAAAoAAAAAgAAAAEAAAABABgAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAQIDBAUGAAA=" preserveAspectRatio="none" style="mix-blend-mode: multiply;" width="20" x="40" y="30"></image></g></svg>"#,
            ),
        ),
        case(
            "STRETCHBLT without a bitmap",
            raster(
                RecordType::META_STRETCHBLT,
                Rop::PATCOPY,
                &[1, 2, 0, 0, 0, 10, 20, 30, 40],
                &[],
            ),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><rect fill="url(#defs0)" height="10" id="elem3" width="20" x="40" y="30"></rect></svg>"#,
            ),
        ),
        case(
            "DIBSTRETCHBLT",
            raster(
                RecordType::META_DIBSTRETCHBLT,
                Rop::MERGECOPY,
                &[1, 2, 0, 0, 10, 20, 30, 40],
                &dib(),
            ),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><g id="elem3" style="isolation: isolate;"><rect fill="url(#defs0)" height="10" width="20" x="40" y="30"></rect><image height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" preserveAspectRatio="none" style="mix-blend-mode: multiply;" width="20" x="40" y="30"></image></g></svg>"#,
            ),
        ),
        case(
            "DIBSTRETCHBLT without a bitmap",
            raster(
                RecordType::META_DIBSTRETCHBLT,
                Rop::PATCOPY,
                &[1, 2, 0, 0, 0, 10, 20, 30, 40],
                &[],
            ),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><rect fill="url(#defs0)" height="10" id="elem3" width="20" x="40" y="30"></rect></svg>"#,
            ),
        ),
        // ColorUsage, then as META_STRETCHBLT
        case(
            "STRETCHDIB",
            raster(
                RecordType::META_STRETCHDIB,
                Rop::MERGECOPY,
                &[0, 1, 2, 0, 0, 10, 20, 30, 40],
                &dib(),
            ),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><g id="elem3" style="isolation: isolate;"><rect fill="url(#defs0)" height="10" width="20" x="40" y="30"></rect><image height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" preserveAspectRatio="none" style="mix-blend-mode: multiply;" width="20" x="40" y="30"></image></g></svg>"#,
            ),
        ),
        // Height, Width, YLeft, XLeft
        case(
            "PATBLT",
            raster(META_PATBLT, Rop::PATCOPY, &[10, 20, 30, 40], &[]),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><rect fill="url(#defs0)" height="10" id="elem3" width="20" x="40" y="30"></rect></svg>"#,
            ),
        ),
        case(
            "PATBLT with negative sizes",
            raster(META_PATBLT, Rop::PATCOPY, &[-10, -20, 30, 40], &[]),
            Ok(
                r#"<svg viewBox="0 0 40 30" xmlns="http://www.w3.org/2000/svg"><defs><pattern height="1" id="defs0" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><rect fill="url(#defs0)" height="10" id="elem3" width="20" x="20" y="20"></rect></svg>"#,
            ),
        ),
        case(
            "PATBLT with an operation that inverts the surface",
            raster(META_PATBLT, Rop::PDNA, &[10, 20, 30, 40], &[]),
            Ok(
                r#"<svg viewBox="0 0 60 40" xmlns="http://www.w3.org/2000/svg"><defs><filter id="rop_white0"><feColorMatrix values="0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0 0 0 1 0"></feColorMatrix></filter><pattern height="1" id="defs1" patternContentUnits="userSpaceOnUse" patternUnits="userSpaceOnUse" width="2" x="0" y="0"><image height="1" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" width="2" x="0" y="0"></image></pattern></defs><rect fill="url(#defs1)" filter="url(#rop_white0)" height="10" id="elem3" style="mix-blend-mode: difference;" width="20" x="40" y="30"></rect><rect fill="url(#defs1)" height="10" id="elem3-1" style="mix-blend-mode: multiply;" width="20" x="40" y="30"></rect></svg>"#,
            ),
        ),
        case(
            "PATBLT with an operation that leaves the surface",
            raster(META_PATBLT, Rop::D, &[10, 20, 30, 40], &[]),
            Ok(
                r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        case(
            "PATBLT with an operation that needs a bitmap",
            raster(META_PATBLT, Rop::SRCCOPY, &[10, 20, 30, 40], &[]),
            Ok(
                r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
            ),
        ),
        // ColorUsage, ScanCount, StartScan, yDib, xDib, Height, Width, yDest,
        // xDest
        case(
            "SETDIBTODEV outside of the i16 range",
            record_from_bytes(
                RecordType::META_SETDIBTODEV as u16,
                &[words(&[0, 1, 0, 0, 0, 10, 20, -1, -1]), dib()].concat(),
            ),
            Ok(
                r#"<svg viewBox="-1 -1 20 10" xmlns="http://www.w3.org/2000/svg"><image height="10" href="data:image/bmp;base64,Qk0iAAAAAAAAABoAAAAMAAAAAgABAAEAGAABAgMEBQYAAA==" id="elem3" preserveAspectRatio="none" width="20" x="-1" y="-1"></image></svg>"#,
            ),
        ),
    ]);
}

#[test]
fn texts() {
    const OPAQUE: i16 = 2;
    const TA_UPDATECP: i16 = 0x0001;
    const TA_RIGHT: i16 = 0x0002;
    const TA_CENTER: i16 = 0x0006;
    const TA_BOTTOM: i16 = 0x0008;
    const TA_BASELINE: i16 = 0x0018;

    let case =
        |desc, font: &FontParams, state: &[Vec<u8>], text, expected| TestCase {
            desc,
            records: [&[create_font(font), select(0)], state, &[text]].concat(),
            expected,
        };
    let align = |mode| record(RecordType::META_SETTEXTALIGN, &[mode]);
    let plain = || ext_text_out(b"a<b", 0, &[]);
    let styled = FontParams { flags: [1, 1, 1], weight: 0, ..FONT };
    let shift_jis = FontParams { charset: SHIFT_JIS, ..FONT };
    let symbol = FontParams { charset: SYMBOL, ..FONT };
    // Two characters of two bytes each, and one of a single byte
    let japanese = [0x82, 0xA0, 0x82, 0xA2, b'c'];

    assert_cases(&[
        case(
            "EXTTEXTOUT",
            &FONT,
            &[],
            plain(),
            Ok(
                r##"<svg viewBox="0 0 90 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66">a&lt;b</text></svg>"##,
            ),
        ),
        case(
            "Right",
            &FONT,
            &[align(TA_RIGHT)],
            plain(),
            Ok(
                r##"<svg viewBox="0 0 60 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem4" text-anchor="end" x="60" y="66">a&lt;b</text></svg>"##,
            ),
        ),
        case(
            "Center",
            &FONT,
            &[align(TA_CENTER)],
            plain(),
            Ok(
                r##"<svg viewBox="0 0 75 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem4" text-anchor="middle" x="60" y="66">a&lt;b</text></svg>"##,
            ),
        ),
        case(
            "Bottom",
            &FONT,
            &[align(TA_BOTTOM)],
            plain(),
            Ok(
                r##"<svg viewBox="0 0 90 50" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem4" text-anchor="start" x="60" y="46">a&lt;b</text></svg>"##,
            ),
        ),
        case(
            "Baseline",
            &FONT,
            &[align(TA_BASELINE)],
            plain(),
            Ok(
                r##"<svg viewBox="0 0 90 54" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem4" text-anchor="start" x="60" y="50">a&lt;b</text></svg>"##,
            ),
        ),
        case(
            "From the current position, twice",
            &FONT,
            &[align(TA_UPDATECP), plain()],
            plain(),
            Ok(
                r##"<svg viewBox="0 0 60 20" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem4" text-anchor="start" x="0" y="16">a&lt;b</text><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem5" text-anchor="start" x="30" y="16">a&lt;b</text></svg>"##,
            ),
        ),
        case(
            "Clipped",
            &FONT,
            &[],
            ext_text_out(b"ab", ETO_CLIPPED, &[]),
            Ok(
                r##"<svg viewBox="0 0 80 70" xmlns="http://www.w3.org/2000/svg"><defs><clipPath id="clip_text0"><rect height="38" width="29" x="1" y="2"></rect></clipPath></defs><g id="elem3"><g clip-path="url(#clip_text0)"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" text-anchor="start" x="60" y="66">ab</text></g></g></svg>"##,
            ),
        ),
        case(
            "Clipped from the current position",
            &FONT,
            &[record(RecordType::META_MOVETO, &[7, 9]), align(TA_UPDATECP)],
            ext_text_out(b"ab", ETO_CLIPPED, &[]),
            Ok(
                r##"<svg viewBox="0 0 29 27" xmlns="http://www.w3.org/2000/svg"><defs><clipPath id="clip_text0"><rect height="38" width="29" x="1" y="2"></rect></clipPath></defs><g id="elem5"><g clip-path="url(#clip_text0)"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" text-anchor="start" x="9" y="23">ab</text></g></g></svg>"##,
            ),
        ),
        case(
            "A single distance",
            &FONT,
            &[],
            ext_text_out(b"ab", 0, &[5]),
            Ok(
                r##"<svg viewBox="0 0 80 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66">ab</text></svg>"##,
            ),
        ),
        case(
            "Distances",
            &FONT,
            &[],
            ext_text_out(b"abcd", 0, &[5, -6, 7, 8]),
            Ok(
                r##"<svg viewBox="0 0 74 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66"><tspan>a</tspan><tspan x="65">b</tspan><tspan x="59">c</tspan><tspan x="66">d</tspan></text></svg>"##,
            ),
        ),
        case(
            "Fewer distances than characters",
            &FONT,
            &[],
            ext_text_out(b"abcd", 0, &[5, 6]),
            Ok(
                r##"<svg viewBox="0 0 71 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66"><tspan>a</tspan><tspan x="65">b</tspan><tspan x="71">c</tspan><tspan x="71">d</tspan></text></svg>"##,
            ),
        ),
        case(
            "Distances of double-byte characters",
            &shift_jis,
            &[],
            ext_text_out(&japanese, 0, &[1, 20, 3, 40, 5]),
            Ok(
                r##"<svg viewBox="0 0 129 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="70"><tspan>あ</tspan><tspan x="81">い</tspan><tspan x="124">c</tspan></text></svg>"##,
            ),
        ),
        case(
            "Distances that end within a double-byte character",
            &shift_jis,
            &[],
            ext_text_out(&japanese, 0, &[1, 20, 3]),
            Ok(
                r##"<svg viewBox="0 0 84 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="70"><tspan>あ</tspan><tspan x="81">い</tspan><tspan x="84">c</tspan></text></svg>"##,
            ),
        ),
        case(
            "Distances of symbols",
            &symbol,
            &[],
            ext_text_out(b"abc", 0, &[5, 6, 7]),
            Ok(
                r##"<svg viewBox="0 0 78 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66"><tspan>α</tspan><tspan x="65">β</tspan><tspan x="71">χ</tspan></text></svg>"##,
            ),
        ),
        case(
            "Distances of bytes without a symbol",
            &symbol,
            &[],
            ext_text_out(b"\x80a\x81\x82b\x83", 0, &[1, 2, 4, 8, 16, 32]),
            Ok(
                r##"<svg viewBox="0 0 123 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66"><tspan x="61">α</tspan><tspan x="75">β</tspan></text></svg>"##,
            ),
        ),
        case(
            "Distances without any symbol",
            &symbol,
            &[],
            ext_text_out(b"\x80\x81", 0, &[5, 6]),
            Ok(
                r##"<svg viewBox="0 0 71 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66"></text></svg>"##,
            ),
        ),
        case(
            "Distances of a character with a combining accent",
            &FontParams { charset: VIETNAMESE, ..FONT },
            &[],
            ext_text_out(b"a\xCCb", 0, &[5, 6, 7]),
            Ok(
                "<svg viewBox=\"0 0 78 70\" xmlns=\"http://www.w3.org/2000/svg\"><text fill=\"#000000\" font-family=\"&apos;Arial&apos;\" font-size=\"20\" font-weight=\"400\" id=\"elem3\" text-anchor=\"start\" x=\"60\" y=\"66\"><tspan>a\u{300}</tspan><tspan x=\"71\">b</tspan></text></svg>",
            ),
        ),
        case(
            "Distances of null characters",
            &FONT,
            &[],
            ext_text_out(b"a\0b", 0, &[5, 6, 7]),
            Ok(
                r##"<svg viewBox="0 0 78 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66"><tspan>a</tspan><tspan x="71">b</tspan></text></svg>"##,
            ),
        ),
        case(
            "Distances that end within null characters",
            &FONT,
            &[],
            ext_text_out(b"a\0\0b", 0, &[5, 6]),
            Ok(
                r##"<svg viewBox="0 0 71 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66"><tspan>a</tspan><tspan x="71">b</tspan></text></svg>"##,
            ),
        ),
        case(
            "Font named Symbol without the charset of symbols",
            &FontParams { facename: b"Symbol\0", ..FONT },
            &[],
            ext_text_out(b"abc", 0, &[]),
            Ok(
                r##"<svg viewBox="0 0 90 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Symbol&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66">αβχ</text></svg>"##,
            ),
        ),
        case(
            "Latin text in a font whose name contains Symbol",
            &FontParams { facename: b"Segoe UI Symbol\0", ..FONT },
            &[],
            ext_text_out(b"abc", 0, &[]),
            Ok(
                r##"<svg viewBox="0 0 90 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Segoe UI Symbol&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66">abc</text></svg>"##,
            ),
        ),
        case(
            "Special characters in the facename",
            &FontParams { facename: b"'\\\0", ..FONT },
            &[],
            ext_text_out(b"abc", 0, &[]),
            Ok(
                r##"<svg viewBox="0 0 90 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;\&apos;\\&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66">abc</text></svg>"##,
            ),
        ),
        case(
            "Styles",
            &styled,
            &[],
            plain(),
            Ok(
                r##"<svg viewBox="0 0 90 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="normal" id="elem3" style="font-style: italic;text-decoration: underline line-through;" text-anchor="start" x="60" y="66">a&lt;b</text></svg>"##,
            ),
        ),
        case(
            "Rotated",
            &FontParams { escapement: 455, orientation: 900, ..FONT },
            &[],
            plain(),
            Ok(
                r##"<svg viewBox="0 0 95 64" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" transform="rotate(-45.5, 71 61)" x="71" y="61">a&lt;b</text></svg>"##,
            ),
        ),
        case(
            "Spacing",
            &FONT,
            &[
                record(RecordType::META_SETTEXTCHAREXTRA, &[3]),
                // BreakCount, BreakExtra
                record(RecordType::META_SETTEXTJUSTIFICATION, &[4, 6]),
            ],
            ext_text_out(b"ab", ETO_CLIPPED, &[]),
            Ok(
                r##"<svg viewBox="0 0 80 70" xmlns="http://www.w3.org/2000/svg"><defs><clipPath id="clip_text0"><rect height="38" width="29" x="1" y="2"></rect></clipPath></defs><g id="elem5"><g clip-path="url(#clip_text0)"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" style="letter-spacing: 3px;word-spacing: 1.5px;" text-anchor="start" x="60" y="66">ab</text></g></g></svg>"##,
            ),
        ),
        case(
            "Opaque",
            &FONT,
            &[record(RecordType::META_SETBKMODE, &[OPAQUE])],
            plain(),
            Ok(
                r##"<svg viewBox="0 0 90 70" xmlns="http://www.w3.org/2000/svg"><g id="elem4"><rect fill="#FFFFFF" height="20" stroke="none" width="30" x="60" y="50"></rect><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" text-anchor="start" x="60" y="66">a&lt;b</text></g></svg>"##,
            ),
        ),
        case(
            "Opaque and right",
            &FONT,
            &[record(RecordType::META_SETBKMODE, &[OPAQUE]), align(TA_RIGHT)],
            plain(),
            Ok(
                r##"<svg viewBox="0 0 60 70" xmlns="http://www.w3.org/2000/svg"><g id="elem5"><rect fill="#FFFFFF" height="20" stroke="none" width="30" x="30" y="50"></rect><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" text-anchor="end" x="60" y="66">a&lt;b</text></g></svg>"##,
            ),
        ),
        case(
            "Opaque and center",
            &FONT,
            &[record(RecordType::META_SETBKMODE, &[OPAQUE]), align(TA_CENTER)],
            plain(),
            Ok(
                r##"<svg viewBox="0 0 75 70" xmlns="http://www.w3.org/2000/svg"><g id="elem5"><rect fill="#FFFFFF" height="20" stroke="none" width="30" x="45" y="50"></rect><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" text-anchor="middle" x="60" y="66">a&lt;b</text></g></svg>"##,
            ),
        ),
        case(
            "TEXTOUT",
            &FONT,
            &[],
            text_out(b"a<b"),
            Ok(
                r##"<svg viewBox="0 0 90 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66">a&lt;b</text></svg>"##,
            ),
        ),
        case(
            "TEXTOUT with a padding other than 0",
            &FONT,
            &[],
            // StringLength, String, YStart, XStart
            record_from_bytes(
                RecordType::META_TEXTOUT as u16,
                b"\x03\0a<b\xEE\x32\0\x3C\0",
            ),
            Ok(
                r##"<svg viewBox="0 0 90 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" id="elem3" text-anchor="start" x="60" y="66">a&lt;b</text></svg>"##,
            ),
        ),
        case(
            "TEXTOUT with styles and spacing",
            &styled,
            &[
                record(RecordType::META_SETTEXTCHAREXTRA, &[3]),
                record(RecordType::META_SETTEXTJUSTIFICATION, &[4, 6]),
            ],
            text_out(b"ab"),
            Ok(
                r##"<svg viewBox="0 0 80 70" xmlns="http://www.w3.org/2000/svg"><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="normal" id="elem5" style="font-style: italic;text-decoration: underline line-through;letter-spacing: 3px;word-spacing: 1.5px;" text-anchor="start" x="60" y="66">ab</text></svg>"##,
            ),
        ),
        case(
            "Opaque TEXTOUT",
            &FONT,
            &[record(RecordType::META_SETBKMODE, &[OPAQUE])],
            text_out(b"ab"),
            Ok(
                r##"<svg viewBox="0 0 80 70" xmlns="http://www.w3.org/2000/svg"><g id="elem4"><rect fill="#FFFFFF" height="20" stroke="none" width="20" x="60" y="50"></rect><text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" text-anchor="start" x="60" y="66">ab</text></g></svg>"##,
            ),
        ),
    ]);
}

/// Draws a line with a region in slot 0 and nothing in slot 1, and compares
/// the `clipPath` elements and the one that the line refers to.
#[test]
fn clips_are_combined() {
    use RecordType::{
        META_EXCLUDECLIPRECT, META_INTERSECTCLIPRECT, META_OFFSETCLIPRGN,
        META_RESTOREDC, META_SAVEDC, META_SELECTCLIPREGION,
        META_SETVIEWPORTEXT, META_SETWINDOWEXT,
    };

    struct ClipCase {
        desc: &'static str,
        records: Vec<Vec<u8>>,
        definitions: &'static str,
        used: Option<&'static str>,
    }

    // Bottom, Right, Top, Left
    let intersect = |l, t, r, b| record(META_INTERSECTCLIPRECT, &[b, r, t, l]);
    let exclude = |l, t, r, b| record(META_EXCLUDECLIPRECT, &[b, r, t, l]);
    let doubled = || {
        [
            record(RecordType::META_SETMAPMODE, &[8]), // MM_ANISOTROPIC
            record(META_SETWINDOWEXT, &[100, 100]),
            record(META_SETVIEWPORTEXT, &[200, 200]),
        ]
        .concat()
    };

    let cases = [
        ClipCase {
            desc: "Rectangles that overlap",
            records: vec![intersect(10, 20, 50, 60), intersect(30, 0, 70, 40)],
            definitions: r#"<clipPath id="clip2"><rect height="40" width="40" x="10" y="20"></rect></clipPath><clipPath id="clip3"><rect height="20" width="20" x="30" y="20"></rect></clipPath>"#,
            used: Some("clip3"),
        },
        ClipCase {
            desc: "Rectangles without a common area hide everything",
            records: vec![intersect(0, 0, 10, 10), intersect(20, 30, 40, 50)],
            definitions: r#"<clipPath id="clip2"><rect height="10" width="10" x="0" y="0"></rect></clipPath><clipPath id="clip3"><rect height="0" width="0" x="20" y="30"></rect></clipPath>"#,
            used: Some("clip3"),
        },
        ClipCase {
            desc: "Inverted corners",
            records: vec![intersect(50, 60, 10, 20)],
            definitions: r#"<clipPath id="clip2"><rect height="40" width="40" x="10" y="20"></rect></clipPath>"#,
            used: Some("clip2"),
        },
        ClipCase {
            desc: "The largest rectangle",
            records: vec![intersect(i16::MIN, i16::MIN, i16::MAX, i16::MAX)],
            definitions: r#"<clipPath id="clip2"><rect height="65535" width="65535" x="-32768" y="-32768"></rect></clipPath>"#,
            used: Some("clip2"),
        },
        ClipCase {
            desc: "Exclusion from a rectangle",
            records: vec![intersect(0, 0, 50, 50), exclude(10, 20, 30, 40)],
            definitions: r#"<clipPath id="clip2"><rect height="50" width="50" x="0" y="0"></rect></clipPath><clipPath clip-path="url(#clip2)" id="clip_excl3"><path clip-rule="evenodd" d="M-32768,-32768 H32767 V32767 H-32768 Z M10,20 L30,20 L30,40 L10,40 Z"></path></clipPath>"#,
            used: Some("clip_excl3"),
        },
        ClipCase {
            desc: "A rectangle keeps earlier exclusions",
            records: vec![exclude(10, 20, 30, 40), intersect(0, 0, 50, 50)],
            definitions: r#"<clipPath id="clip_excl2"><path clip-rule="evenodd" d="M-32768,-32768 H32767 V32767 H-32768 Z M10,20 L30,20 L30,40 L10,40 Z"></path></clipPath><clipPath clip-path="url(#clip_excl2)" id="clip3"><rect height="50" width="50" x="0" y="0"></rect></clipPath>"#,
            used: Some("clip3"),
        },
        ClipCase {
            desc: "An exclusion within the one before is not repeated",
            records: vec![exclude(10, 20, 30, 40), exclude(10, 25, 30, 40)],
            definitions: r#"<clipPath id="clip_excl2"><path clip-rule="evenodd" d="M-32768,-32768 H32767 V32767 H-32768 Z M10,20 L30,20 L30,40 L10,40 Z"></path></clipPath>"#,
            used: Some("clip_excl2"),
        },
        ClipCase {
            desc: "A region replaces the clip",
            records: vec![
                exclude(10, 20, 30, 40),
                intersect(5, 5, 10, 10),
                record(META_SELECTCLIPREGION, &[0]),
                intersect(0, 0, 20, 20),
            ],
            definitions: r#"<clipPath id="clip_excl2"><path clip-rule="evenodd" d="M-32768,-32768 H32767 V32767 H-32768 Z M10,20 L30,20 L30,40 L10,40 Z"></path></clipPath><clipPath clip-path="url(#clip_excl2)" id="clip3"><rect height="5" width="5" x="5" y="5"></rect></clipPath><clipPath id="clip4"><rect height="38" width="29" x="1" y="2"></rect></clipPath><clipPath id="clip5"><rect height="18" width="19" x="1" y="2"></rect></clipPath>"#,
            used: Some("clip5"),
        },
        ClipCase {
            desc: "No region removes the clip",
            records: vec![
                intersect(5, 5, 10, 10),
                record(META_SELECTCLIPREGION, &[1]),
            ],
            definitions: r#"<clipPath id="clip2"><rect height="5" width="5" x="5" y="5"></rect></clipPath>"#,
            used: None,
        },
        ClipCase {
            desc: "The mapping applies to a region",
            records: vec![doubled(), record(META_SELECTCLIPREGION, &[0])],
            definitions: r#"<clipPath id="clip5"><rect height="76" width="58" x="2" y="4"></rect></clipPath>"#,
            used: Some("clip5"),
        },
        ClipCase {
            desc: "A later mapping does not move the clip",
            records: vec![
                intersect(0, 0, 50, 50),
                doubled(),
                intersect(0, 0, 20, 100),
            ],
            definitions: r#"<clipPath id="clip2"><rect height="50" width="50" x="0" y="0"></rect></clipPath><clipPath id="clip6"><rect height="50" width="40" x="0" y="0"></rect></clipPath>"#,
            used: Some("clip6"),
        },
        ClipCase {
            desc: "The mapping applies to an offset",
            records: vec![
                doubled(),
                intersect(0, 0, 10, 10),
                record(META_OFFSETCLIPRGN, &[5, 6]),
            ],
            definitions: r#"<clipPath id="clip5"><rect height="20" width="20" x="0" y="0"></rect></clipPath><clipPath id="clip6"><rect height="20" width="20" x="12" y="10"></rect></clipPath>"#,
            used: Some("clip6"),
        },
        ClipCase {
            desc: "Restored to no clip",
            records: vec![
                record(META_SAVEDC, &[]),
                record(META_SELECTCLIPREGION, &[0]),
                record(META_RESTOREDC, &[-1]),
            ],
            definitions: r#"<clipPath id="clip3"><rect height="38" width="29" x="1" y="2"></rect></clipPath>"#,
            used: None,
        },
        ClipCase {
            desc: "Restored to the clip before",
            records: vec![
                intersect(0, 0, 50, 50),
                record(META_SAVEDC, &[]),
                intersect(0, 0, 10, 10),
                record(META_RESTOREDC, &[-1]),
            ],
            definitions: r#"<clipPath id="clip2"><rect height="50" width="50" x="0" y="0"></rect></clipPath><clipPath id="clip4"><rect height="10" width="10" x="0" y="0"></rect></clipPath>"#,
            used: Some("clip2"),
        },
    ];

    for case in cases {
        let mut records = vec![create_region(&[])];
        records.extend(case.records);
        records.push(record(RecordType::META_LINETO, &[9, 9]));

        let data = super::wmf(2, &records);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");
        let line = match case.used {
            Some(id) => format!(r#"<path clip-path="url(#{id})" d="M 0 0 L"#),
            None => r#"<path d="M 0 0 L"#.to_owned(),
        };

        assert!(
            svg.contains(&format!("<defs>{}</defs>", case.definitions)),
            "{}: {svg}",
            case.desc,
        );
        assert!(svg.contains(&line), "{}: {svg}", case.desc);
    }
}

/// The mapping applies to the ellipses of the corners as well.
#[test]
fn round_corners_are_scaled() {
    for (window, viewport, expected) in [
        ([100, 100], [300, 200], r#"rx="8" ry="9""#),
        ([100, 100], [-300, 200], r#"rx="8" ry="9""#),
        ([-100, 100], [100, 100], r#"rx="4" ry="3""#),
    ] {
        // Y, X
        let data = super::wmf(0, &[
            record(RecordType::META_SETMAPMODE, &[8]), // MM_ANISOTROPIC
            record(RecordType::META_SETWINDOWEXT, &window),
            record(RecordType::META_SETVIEWPORTEXT, &viewport),
            // Height, Width, Bottom, Right, Top, Left
            record(RecordType::META_ROUNDRECT, &[6, -8, 80, 100, 20, 10]),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        assert!(svg.contains(expected), "{window:?}, {viewport:?}: {svg}");
    }
}

/// The selected brush is #123456, and the background color is #00FF00.
#[test]
fn text_backgrounds_have_the_background_color() {
    const TRANSPARENT: i16 = 1;
    const OPAQUE: i16 = 2;

    let ext_text_out = |text: &[u8], options| {
        // Y, X, StringLength, fwOpts, Rectangle
        let length = i16::try_from(text.len()).unwrap();
        let mut params = words(&[50, 60, length, options]);
        if options != 0 {
            params.extend(words(&[10, 20, 150, 90]));
        }
        params.extend(text);

        record_from_bytes(RecordType::META_EXTTEXTOUT as u16, &params)
    };
    let cell = r##"<rect fill="#00FF00" height="20" stroke="none" width="20" x="60" y="50"></rect>"##;
    let rectangle = r##"<rect fill="#00FF00" height="70" stroke="none" width="140" x="10" y="20"></rect>"##;
    let text = r##"<text fill="#000000" font-family="&apos;Arial&apos;" font-size="20" font-weight="400" text-anchor="start" x="60" y="66">ab</text>"##;
    let clipped = r#"<g clip-path="url(#clip_text0)">"#;

    for (desc, mode, record, expected) in [
        (
            "Opaque",
            OPAQUE,
            ext_text_out(b"ab", 0),
            format!(r#"<g id="elem7">{cell}{text}</g>"#),
        ),
        (
            "Opaque TEXTOUT",
            OPAQUE,
            text_out(b"ab"),
            format!(r#"<g id="elem7">{cell}{text}</g>"#),
        ),
        (
            "Rectangle",
            TRANSPARENT,
            ext_text_out(b"ab", ETO_OPAQUE),
            format!(r#"<g id="elem7">{rectangle}{text}</g>"#),
        ),
        (
            "Opaque and rectangle",
            OPAQUE,
            ext_text_out(b"ab", ETO_OPAQUE),
            format!(r#"<g id="elem7">{rectangle}<g>{cell}{text}</g></g>"#),
        ),
        (
            "Clipped to the rectangle",
            OPAQUE,
            ext_text_out(b"ab", ETO_OPAQUE | ETO_CLIPPED),
            format!(
                r#"<g id="elem7">{rectangle}<g>{clipped}<g>{cell}{text}</g></g></g></g>"#
            ),
        ),
    ] {
        let data = super::wmf(2, &[
            create_font(&FONT),
            select(0),
            create_brush(0, 0),
            select(1),
            record_from_bytes(RecordType::META_SETBKCOLOR as u16, &[
                0, 0xFF, 0, 0,
            ]),
            super::record(RecordType::META_SETBKMODE as u16, &[mode]),
            record,
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        assert!(svg.contains(&expected), "{desc}: {expected}: {svg}");
    }
}

/// The clip of the device context applies in addition to that of the text.
#[test]
fn clipped_texts_stay_within_the_clip() {
    let data = super::wmf(1, &[
        create_font(&FONT),
        select(0),
        // Bottom, Right, Top, Left
        record(RecordType::META_INTERSECTCLIPRECT, &[40, 30, 20, 10]),
        ext_text_out(b"ab", ETO_CLIPPED, &[]),
    ]);
    let svg = wmf_core::converter::convert_to_svg(data.as_slice())
        .expect("conversion failed");
    let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

    for part in [
        r#"<clipPath id="clip3"><rect height="20" width="20" x="10" y="20">"#,
        r#"<clipPath id="clip_text1"><rect height="38" width="29" x="1" y="2">"#,
        r#"<g clip-path="url(#clip3)" id="elem4"><g clip-path="url(#clip_text1)"><text "#,
    ] {
        assert!(svg.contains(part), "{part}: {svg}");
    }
}

/// The background covers the text only if both are turned.
#[test]
fn backgrounds_of_rotated_texts_are_rotated() {
    let font = FontParams { escapement: 900, ..FONT };
    let data = super::wmf(1, &[
        create_font(&font),
        select(0),
        record(RecordType::META_SETBKMODE, &[2]), // OPAQUE
        text_out(b"ab"),
    ]);
    let svg = wmf_core::converter::convert_to_svg(data.as_slice())
        .expect("conversion failed");
    let svg = String::from_utf8(svg).expect("SVG is not UTF-8");
    let rotation = r#"transform="rotate(-90, 76 50)""#;

    assert_eq!(svg.matches(rotation).count(), 2, "{svg}");
    assert!(
        svg.contains(&format!(
            r#"stroke="none" {rotation} width="20" x="76" y="34""#
        )),
        "{svg}",
    );
}

/// The font size is 20, and the text starts at 50. East Asian fonts have a
/// lower baseline.
#[test]
fn baseline_depends_on_the_charset() {
    for (charset, y) in [
        (0, 66), // ANSI
        (SHIFT_JIS, 70),
        (129, 70), // HANGUL
        (130, 70), // JOHAB
        (134, 70), // GB2312
        (136, 70), // CHINESEBIG5
    ] {
        let data = super::wmf(1, &[
            create_font(&FontParams { charset, ..FONT }),
            select(0),
            text_out(b"a"),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        assert!(
            svg.contains(&format!(r#"x="60" y="{y}">a</text>"#)),
            "{charset}: {svg}",
        );
    }
}

/// The window is stretched to three times its width and twice its height.
#[test]
fn texts_are_scaled() {
    const OPAQUE: i16 = 2;
    const TA_UPDATECP: i16 = 0x0001;
    const TA_RIGHT: i16 = 0x0002;

    for (desc, records, expected) in [
        ("Size", vec![text_out(b"a")], vec![
            r#"font-size="40""#,
            r#"x="180" y="132""#,
        ]),
        ("Distances", vec![ext_text_out(b"abc", 0, &[5, 6, 7])], vec![
            r#"font-size="40""#,
            r#"<tspan x="195">b"#,
            r#"<tspan x="213">c"#,
        ]),
        (
            "Spacing",
            vec![
                record(RecordType::META_SETTEXTCHAREXTRA, &[3]),
                record(RecordType::META_SETTEXTJUSTIFICATION, &[4, 6]),
                text_out(b"a"),
            ],
            vec!["letter-spacing: 9px;word-spacing: 4.5px;"],
        ),
        (
            "Background",
            vec![
                record(RecordType::META_SETBKMODE, &[OPAQUE]),
                record(RecordType::META_SETTEXTALIGN, &[TA_RIGHT]),
                ext_text_out(b"abc", 0, &[5, 6, 7]),
            ],
            vec![
                r#"height="40" stroke="none" width="54" x="126" y="100""#,
                r#"text-anchor="start" x="126" y="132""#,
            ],
        ),
        (
            "Current position",
            vec![
                record(RecordType::META_SETTEXTALIGN, &[TA_UPDATECP]),
                ext_text_out(b"abc", 0, &[5, 6, 7]),
                record(RecordType::META_LINETO, &[10, 10]),
            ],
            vec![r#"d="M 54 0 L 30 20""#],
        ),
        ("Clip", vec![ext_text_out(b"a", ETO_CLIPPED, &[])], vec![
            r#"<clipPath id="clip_text0"><rect height="76" width="87" x="3" y="4">"#,
        ]),
        ("Opaque rectangle", vec![ext_text_out(b"a", ETO_OPAQUE, &[])], vec![
            r#"height="76" stroke="none" width="87" x="3" y="4""#,
        ]),
    ] {
        let mut all = vec![
            record(RecordType::META_SETMAPMODE, &[8]), // MM_ANISOTROPIC
            record(RecordType::META_SETWINDOWEXT, &[100, 100]),
            record(RecordType::META_SETVIEWPORTEXT, &[200, 300]),
            create_font(&FONT),
            select(0),
        ];
        all.extend(records);

        let svg =
            wmf_core::converter::convert_to_svg(super::wmf(1, &all).as_slice())
                .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        for part in expected {
            assert!(svg.contains(part), "{desc}: {part}: {svg}");
        }
    }
}

/// A window that is scaled by zero has no size to scale the text with.
#[test]
fn texts_in_an_empty_window_have_a_size() {
    let data = super::wmf(1, &[
        create_font(&FONT),
        select(0),
        // YDenom, YNum, XDenom, XNum
        record(RecordType::META_SCALEWINDOWEXT, &[1, 0, 1, 0]),
        text_out(b"a"),
        record(RecordType::META_ROUNDRECT, &[6, 8, 80, 100, 20, 10]),
    ]);
    let svg = wmf_core::converter::convert_to_svg(data.as_slice())
        .expect("conversion failed");
    let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

    assert!(svg.contains(r#"font-size="20""#), "{svg}");
    assert!(!svg.contains("NaN") && !svg.contains("inf"), "{svg}");
}

/// The characters have positions of their own, which SVG aligns one by one.
#[test]
fn texts_with_distances_are_aligned_as_a_whole() {
    for (mode, x, second) in
        [(0x0000, "60", "70"), (0x0002, "15", "25"), (0x0006, "37.5", "47.5")]
    {
        let data = super::wmf(1, &[
            create_font(&FONT),
            select(0),
            record(RecordType::META_SETTEXTALIGN, &[mode]),
            ext_text_out(b"abc", 0, &[10, 15, 20]),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");
        let text = format!(
            r#"text-anchor="start" x="{x}" y="66"><tspan>a</tspan><tspan x="{second}">b"#
        );

        assert!(svg.contains(&text), "{mode}: {text}: {svg}");
    }
}

/// The text runs upwards from (100, 80), so its top is on the left and the
/// next text begins above it.
#[test]
fn rotated_texts_follow_their_direction() {
    let font = FontParams { escapement: 900, ..FONT };
    let data = super::wmf(1, &[
        create_font(&font),
        select(0),
        // Y, X
        record(RecordType::META_MOVETO, &[80, 100]),
        record(RecordType::META_SETTEXTALIGN, &[0x0001]), // TA_UPDATECP
        text_out(b"abc"),
        text_out(b"d"),
    ]);
    let svg = wmf_core::converter::convert_to_svg(data.as_slice())
        .expect("conversion failed");
    let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

    for part in [
        r#"transform="rotate(-90, 116 80)" x="116" y="80">abc"#,
        r#"transform="rotate(-90, 116 50)" x="116" y="50">d"#,
    ] {
        assert!(svg.contains(part), "{part}: {svg}");
    }
}

/// A line from the current position (100, 40) tells where the text has moved
/// it. The records have the coordinates (60, 50), which must not matter.
#[test]
fn texts_move_the_current_position() {
    const TA_LEFT: i16 = 0x0000;
    const TA_UPDATECP: i16 = 0x0001;
    const TA_RIGHT: i16 = 0x0002;
    const TA_CENTER: i16 = 0x0006;
    const TA_BASELINE: i16 = 0x0018;

    let distances = [10, 20, 30];

    for (desc, mode, text, anchor, line) in [
        ("TEXTOUT", TA_LEFT, text_out(b"abc"), "start", "M 130 40 L 9 9"),
        ("TEXTOUT, right", TA_RIGHT, text_out(b"abc"), "end", "M 70 40 L 9 9"),
        (
            "TEXTOUT, center",
            TA_CENTER,
            text_out(b"abc"),
            "middle",
            "M 100 40 L 9 9",
        ),
        (
            "TEXTOUT, baseline",
            TA_BASELINE,
            text_out(b"abc"),
            "start",
            "M 130 40 L 9 9",
        ),
        (
            "EXTTEXTOUT",
            TA_LEFT,
            ext_text_out(b"abc", 0, &[]),
            "start",
            "M 130 40 L 9 9",
        ),
        (
            "EXTTEXTOUT, distances",
            TA_LEFT,
            ext_text_out(b"abc", 0, &distances),
            "start",
            "M 160 40 L 9 9",
        ),
        (
            "EXTTEXTOUT, right",
            TA_RIGHT,
            ext_text_out(b"abc", 0, &[]),
            "end",
            "M 70 40 L 9 9",
        ),
    ] {
        let y = if mode == TA_BASELINE { 40 } else { 56 };
        let data = super::wmf(1, &[
            create_font(&FONT),
            select(0),
            // Y, X
            record(RecordType::META_MOVETO, &[40, 100]),
            record(RecordType::META_SETTEXTALIGN, &[mode | TA_UPDATECP]),
            text,
            record(RecordType::META_LINETO, &[9, 9]),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");
        let position = format!(r#"text-anchor="{anchor}" x="100" y="{y}""#);

        assert!(svg.contains(&position), "{desc}: {svg}");
        assert!(svg.contains(&format!(r#" d="{line}""#)), "{desc}: {svg}");
    }
}

/// The alignment applies to the background of the text as well.
#[test]
fn text_out_is_aligned() {
    const OPAQUE: i16 = 2;

    for (mode, anchor, background_x) in [
        (0x0000, "start", 60),
        (0x0002, "end", 30),
        (0x0006, "middle", 45),
        // TA_RTLREADING | TA_CENTER
        (0x0106, "middle", 45),
    ] {
        let data = super::wmf(1, &[
            create_font(&FONT),
            select(0),
            record(RecordType::META_SETBKMODE, &[OPAQUE]),
            record(RecordType::META_SETTEXTALIGN, &[mode]),
            text_out(b"abc"),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        for part in [
            format!(r#"width="30" x="{background_x}" y="50""#),
            format!(r#"text-anchor="{anchor}" x="60" y="66""#),
        ] {
            assert!(svg.contains(&part), "{mode}: {part}: {svg}");
        }
    }
}

/// The size of these rectangles does not fit into an i16.
#[test]
fn large_rectangles_have_a_positive_size() {
    let (low, high) = (-20000, 20000);

    for (desc, record_type, params, expected) in [
        (
            "Rectangle",
            RecordType::META_RECTANGLE,
            vec![high, high, low, low],
            r#"height="40000" id="elem6""#,
        ),
        (
            "Rectangle, all coordinates",
            RecordType::META_RECTANGLE,
            vec![i16::MAX, i16::MAX, i16::MIN, i16::MIN],
            r#"height="65535" id="elem6""#,
        ),
        (
            "Rounded rectangle",
            RecordType::META_ROUNDRECT,
            vec![8, 8, high, high, low, low],
            r#"height="40000" id="elem6""#,
        ),
        // RasterOperation PATCOPY, Height, Width, YLeft, XLeft. The far
        // corner is cut off at the largest coordinate.
        (
            "PATBLT",
            RecordType::META_PATBLT,
            vec![0x0021, 0x00F0, high, high, high, high],
            r#"height="12767" id="elem6" width="12767" x="20000" y="20000""#,
        ),
        (
            "PATBLT to the other side",
            RecordType::META_PATBLT,
            vec![0x0021, 0x00F0, low, low, low, low],
            r#"height="12768" id="elem6" width="12768" x="-32768" y="-32768""#,
        ),
        // Region, Brush, Height, Width
        (
            "FRAMEREGION",
            RecordType::META_FRAMEREGION,
            vec![1, 0, 1, i16::MIN],
            r#"d="M -32767 1 L 32769 1 L 32769 41 L -32767 41 Z"#,
        ),
    ] {
        let data = super::wmf(2, &[
            create_brush(0, 0),
            create_region(&[]),
            select(0),
            record(RecordType::META_SETWINDOWORG, &[0, 0]),
            record(RecordType::META_SETWINDOWEXT, &[i16::MAX, i16::MAX]),
            record(record_type, &params),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        assert!(svg.contains(expected), "{desc}: {expected}: {svg}");
    }
}

/// The bounding box is wider than an i16, so its right end is cut off, but it
/// must not count as mirrored.
#[test]
fn large_bounding_boxes_are_not_mirrored() {
    let bounds: [i16; 4] = [-20000, -10000, 20000, 10000];
    let mut data = 0x9AC6_CDD7_u32.to_le_bytes().to_vec();
    data.extend(words(&[0])); // HWmf
    data.extend(words(&bounds));
    data.extend(words(&[1440, 0, 0])); // Inch, Reserved
    let checksum = data
        .chunks_exact(2)
        .fold(0, |sum, word| sum ^ u16::from_le_bytes([word[0], word[1]]));
    data.extend(checksum.to_le_bytes());
    data.extend(super::wmf(0, &[
        // Bottom, Right, Top, Left
        record(RecordType::META_RECTANGLE, &[-9000, -18000, -9500, -19000]),
    ]));

    let svg = wmf_core::converter::convert_to_svg(data.as_slice())
        .expect("conversion failed");
    let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

    assert!(svg.contains(r#"viewBox="0 0 32767 20000""#), "{svg}");
    assert!(svg.contains(r#"width="1000" x="1000" y="500""#), "{svg}");
}

/// The source rectangle has the size of the destination. One that reaches
/// beyond the bitmap, which has 4x3 pixels, stands for the whole bitmap.
#[test]
fn copies_cut_out_their_source_rectangle() {
    // Type, Width, Height, WidthBytes, Planes and BitsPixel
    let mut bitmap16 = words(&[0, 4, 3, 12, 0x1801]);
    bitmap16.extend([0; 36]);

    for (kind, record_type, bitmap) in [
        ("BITBLT", RecordType::META_BITBLT, bitmap16),
        ("DIBBITBLT, bottom-up", RecordType::META_DIBBITBLT, dib_of_4x3(3)),
        ("DIBBITBLT, top-down", RecordType::META_DIBBITBLT, dib_of_4x3(-3)),
    ] {
        // YSrc, XSrc, Height, Width, and the part in the SVG
        for (desc, source, expected) in [
            ("Upper left corner", [0, 0, 1, 2], Some("0 0 2 1")),
            ("Lower right corner", [1, 3, 2, 1], Some("3 1 1 2")),
            ("Middle", [1, 1, 1, 2], Some("1 1 2 1")),
            ("Whole width", [1, 0, 1, 4], Some("0 1 4 1")),
            ("Negative width", [0, 4, 1, -2], Some("2 0 2 1")),
            ("Negative height", [3, 0, -2, 1], Some("0 1 1 2")),
            ("Whole bitmap", [0, 0, 3, 4], None),
            ("Beyond the left edge", [0, -1, 1, 2], None),
            ("Beyond the upper edge", [-1, 0, 2, 1], None),
            ("Beyond the right edge", [0, 3, 1, 2], None),
            ("Beyond the lower edge", [2, 0, 2, 1], None),
            ("Larger than the bitmap", [0, 0, 30, 40], None),
        ] {
            let part = drawn_part(raster(
                record_type,
                TernaryRasterOperation::SRCCOPY,
                &[&source[..], &[50, 50]].concat(), // YDest, XDest
                &bitmap,
            ));

            assert_eq!(part.as_deref(), expected, "{kind}: {desc}");
        }
    }
}

/// The source and the destination of a copy have the same Width and Height, so
/// the bitmap is mirrored only if an axis points to the left or upwards. A
/// source rectangle that reaches beyond the bitmap, which has 4x3 pixels, has
/// no direction.
#[test]
fn copies_follow_the_direction_of_their_source_rectangle() {
    const DOWN: i16 = 100;
    const UP: i16 = -100;
    const MIRRORED_X: Option<&str> = Some("-1 0 0 1");
    const MIRRORED_Y: Option<&str> = Some("1 0 0 -1");

    // Type, Width, Height, WidthBytes, Planes and BitsPixel
    let mut bitmap16 = words(&[0, 4, 3, 12, 0x1801]);
    bitmap16.extend([0; 36]);

    for (kind, record_type, bitmap) in [
        ("BITBLT", RecordType::META_BITBLT, bitmap16),
        ("DIBBITBLT", RecordType::META_DIBBITBLT, dib_of_4x3(3)),
    ] {
        // The height of the window, and YSrc, XSrc, Height, Width
        for (desc, window_height, source, expected) in [
            ("Whole bitmap", DOWN, [0, 0, 3, 4], None),
            ("Negative width", DOWN, [0, 4, 3, -4], None),
            ("Negative height", DOWN, [3, 0, -3, 4], None),
            ("Beyond the left edge", DOWN, [0, 0, 3, -4], MIRRORED_X),
            ("Beyond the upper edge", DOWN, [0, 0, -3, 4], MIRRORED_Y),
            ("Whole bitmap, y axis up", UP, [0, 0, 3, 4], MIRRORED_Y),
            ("Negative height, y axis up", UP, [3, 0, -3, 4], MIRRORED_Y),
            ("Part, y axis up", UP, [3, 0, -2, 1], MIRRORED_Y),
            ("Beyond the upper edge, y axis up", UP, [0, 0, -3, 4], None),
            ("Larger than the bitmap, y axis up", UP, [0, 0, -30, 40], None),
        ] {
            let data = super::wmf(0, &[
                record(RecordType::META_SETMAPMODE, &[8]), // MM_ANISOTROPIC
                record(RecordType::META_SETWINDOWEXT, &[window_height, 100]),
                record(RecordType::META_SETVIEWPORTEXT, &[100, 100]),
                raster(
                    record_type,
                    TernaryRasterOperation::SRCCOPY,
                    &[&source[..], &[50, 50]].concat(), // YDest, XDest
                    &bitmap,
                ),
            ]);
            let svg = wmf_core::converter::convert_to_svg(data.as_slice())
                .expect("conversion failed");
            let svg = String::from_utf8(svg).expect("SVG is not UTF-8");
            let scale =
                svg.split_once("matrix(").and_then(|(_, rest)| rest.get(..8));

            assert_eq!(scale, expected, "{kind}: {desc}: {svg}");
        }
    }
}

/// META_SETDIBTODEV and META_STRETCHDIB count the rows from the lower edge of
/// a bitmap that is stored from the bottom up.
#[test]
fn source_rectangles_follow_the_order_of_the_rows() {
    let mut core_dib = 12_u32.to_le_bytes().to_vec(); // BitmapCoreHeader
    core_dib.extend(words(&[4, 3, 1, 24])); // Width, Height, Planes, BitCount
    core_dib.extend([0; 36]);

    for (desc, dib, expected) in [
        ("BitmapCoreHeader", core_dib, "1 2 2 1"),
        ("Bottom-up", dib_of_4x3(3), "1 2 2 1"),
        ("Top-down", dib_of_4x3(-3), "1 0 2 1"),
    ] {
        // ColorUsage, ScanCount, StartScan, yDib, xDib, Height, Width, yDest,
        // xDest
        let mut params = words(&[0, 3, 0, 0, 1, 1, 2, 50, 50]);
        params.extend(&dib);
        let set_dib_to_dev =
            record_from_bytes(RecordType::META_SETDIBTODEV as u16, &params);
        let stretch_dib = raster(
            RecordType::META_STRETCHDIB,
            TernaryRasterOperation::SRCCOPY,
            // ColorUsage, SrcHeight, SrcWidth, YSrc, XSrc, DestHeight,
            // DestWidth, yDst, xDst
            &[0, 1, 2, 0, 1, 10, 20, 50, 50],
            &dib,
        );

        for record in [set_dib_to_dev, stretch_dib] {
            assert_eq!(drawn_part(record).as_deref(), Some(expected), "{desc}");
        }
    }
}

/// The lower edge of the source rectangle does not fit into an `i32`.
#[test]
fn source_rectangles_below_the_tallest_bitmap_are_not_cut_out() {
    // The compression is BI_RLE8, because an uncompressed bitmap has to
    // contain all of its rows.
    let mut dib = 40_u32.to_le_bytes().to_vec(); // BitmapInfoHeader
    dib.extend(4_i32.to_le_bytes());
    dib.extend(i32::MAX.to_le_bytes());
    dib.extend(words(&[1, 8])); // Planes, BitCount
    dib.extend([1_u32, 4, 0, 0, 1, 0].iter().flat_map(|v| v.to_le_bytes()));
    dib.extend([0; 4]); // Colors
    dib.extend([0; 4]); // aData

    let record = raster(
        RecordType::META_STRETCHDIB,
        TernaryRasterOperation::SRCCOPY,
        // ColorUsage, SrcHeight, SrcWidth, YSrc, XSrc, DestHeight, DestWidth,
        // yDst, xDst
        &[0, -2, 2, 0, 1, -10, 20, 50, 50],
        &dib,
    );

    assert_eq!(drawn_part(record), None);
}

/// The bitmaps have 2x1 pixels and are drawn to 20x10 logical units.
#[test]
fn bitmaps_follow_the_mapping() {
    use RecordType::{
        META_DIBSTRETCHBLT, META_SETDIBTODEV, META_SETVIEWPORTEXT,
        META_SETWINDOWEXT, META_SETWINDOWORG, META_STRETCHDIB,
    };

    const SRCCOPY: TernaryRasterOperation = TernaryRasterOperation::SRCCOPY;

    let stretch_dib = |source: [i16; 4], dest: [i16; 4]| {
        // ColorUsage, SrcHeight, SrcWidth, YSrc, XSrc, DestHeight, DestWidth,
        // YDst, XDst
        let values = [&[0], &source[..], &dest[..]].concat();
        raster(META_STRETCHDIB, SRCCOPY, &values, &dib())
    };
    let stretch_blt = |source: [i16; 4], dest: [i16; 4]| {
        let values = [source, dest].concat();
        raster(META_DIBSTRETCHBLT, SRCCOPY, &values, &dib())
    };
    let to_dev = |dest: [i16; 4]| {
        // ColorUsage, ScanCount, StartScan, YDib, XDib, Height, Width, YDest,
        // XDest
        let mut params = words(&[0, 1, 0, 0, 0]);
        params.extend(words(&dest));
        params.extend(dib());
        record_from_bytes(META_SETDIBTODEV as u16, &params)
    };
    // MM_ANISOTROPIC, from 100x100 to 200x300
    let scaled = vec![
        record(RecordType::META_SETMAPMODE, &[8]),
        record(META_SETWINDOWEXT, &[100, 100]),
        record(META_SETVIEWPORTEXT, &[300, 200]),
    ];
    // The y-axis points up from (-50, 50) at the upper left.
    let upwards = vec![
        record(META_SETWINDOWORG, &[50, -50]),
        record(META_SETWINDOWEXT, &[-100, 100]),
    ];
    let whole = [1, 2, 0, 0];
    let plain = |x, y, width, height| {
        (
            format!(r#"<image height="{height}" href="#),
            format!(r#"width="{width}" x="{x}" y="{y}"></image>"#),
            false,
        )
    };
    let mirrored = |x, y, width, height| {
        let (start, end, _) = plain(x, y, width, height);
        (start, end, true)
    };

    for (desc, mapping, bitmap, (start, end, is_mirrored)) in [
        (
            "STRETCHDIB, scaled",
            &scaled,
            stretch_dib(whole, [10, 20, 30, 40]),
            plain(80, 90, 40, 30),
        ),
        (
            "DIBSTRETCHBLT, scaled",
            &scaled,
            stretch_blt(whole, [10, 20, 30, 40]),
            plain(80, 90, 40, 30),
        ),
        (
            "SETDIBTODEV, scaled",
            &scaled,
            to_dev([10, 20, 30, 40]),
            plain(80, 90, 40, 30),
        ),
        (
            "Negative width",
            &scaled,
            stretch_dib(whole, [10, -20, 30, 40]),
            mirrored(40, 90, 40, 30),
        ),
        (
            "A negative height on an axis that points up is upright",
            &upwards,
            stretch_dib(whole, [-10, 20, 30, -40]),
            plain(10, 20, 20, 10),
        ),
        (
            "A positive height on an axis that points up is mirrored",
            &upwards,
            stretch_dib(whole, [10, 20, 30, -40]),
            mirrored(10, 10, 20, 10),
        ),
        (
            "SETDIBTODEV is not mirrored",
            &upwards,
            to_dev([10, 20, 30, -40]),
            plain(10, 20, 20, 10),
        ),
        (
            "SETDIBTODEV at a negative position",
            &upwards,
            to_dev([10, 20, -30, -40]),
            plain(10, 80, 20, 10),
        ),
    ] {
        let mut records = mapping.clone();
        records.push(bitmap);
        let data = super::wmf(0, &records);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        assert!(svg.contains(&start), "{desc}: {start}: {svg}");
        assert!(svg.contains(&end), "{desc}: {end}: {svg}");
        assert_eq!(svg.contains("matrix("), is_mirrored, "{desc}: {svg}");
    }

    // The second pixel of the bitmap, clipped to a rectangle
    let data = super::wmf(0, &[
        record(RecordType::META_INTERSECTCLIPRECT, &[99, 99, 0, 0]),
        stretch_dib([1, -1, 0, 2], [10, 20, 30, 40]),
    ]);
    let svg = wmf_core::converter::convert_to_svg(data.as_slice())
        .expect("conversion failed");
    let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

    for part in [
        r#"<g clip-path="url(#clip1)" id="elem2"><g transform="matrix(-1 0 0 1 100 0)"><svg height="10" "#,
        r#"viewBox="1 0 1 1" width="20" x="40" y="30"><image height="1" "#,
        r#"viewBox="0 0 60 40""#,
    ] {
        assert!(svg.contains(part), "{part}: {svg}");
    }
}

/// The scale is that of the x-axis. A line is at least one pixel wide.
#[test]
fn pens_are_scaled() {
    const PS_SOLID: i16 = 0;
    const PS_DASHDOT: i16 = 3;

    for (desc, viewport, style, width, expected) in [
        ("Enlarged", 300, PS_SOLID, 10, [
            r#"stroke-dasharray="none""#,
            r#"stroke-width="30""#,
        ]),
        ("Enlarged and dashed", 250, PS_DASHDOT, 1, [
            r#"stroke-dasharray="10 5 2.5 5""#,
            r#"stroke-width="2.5""#,
        ]),
        ("Reduced", 25, PS_SOLID, 10, [
            r#"stroke-dasharray="none""#,
            r#"stroke-width="2.5""#,
        ]),
        ("Reduced below a pixel", 25, PS_DASHDOT, 2, [
            r#"stroke-dasharray="4 2 1 2""#,
            r#"stroke-width="1""#,
        ]),
        ("Without a width", 300, PS_SOLID, 0, [
            r#"stroke-dasharray="none""#,
            r#"stroke-width="1""#,
        ]),
        ("Negative", 300, PS_SOLID, -10, [
            r#"stroke-dasharray="none""#,
            r#"stroke-width="30""#,
        ]),
    ] {
        let data = super::wmf(1, &[
            record(RecordType::META_SETMAPMODE, &[8]), // MM_ANISOTROPIC
            record(RecordType::META_SETWINDOWEXT, &[100, 100]),
            record(RecordType::META_SETVIEWPORTEXT, &[100, viewport]),
            create_pen(style, width),
            select(0),
            record(RecordType::META_LINETO, &[9, 9]),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        for part in expected {
            assert!(svg.contains(part), "{desc}: {part}: {svg}");
        }
    }
}

/// The vertical sides of a frame are as thick as its Width, and the horizontal
/// ones as its Height.
#[test]
fn frames_are_scaled() {
    // The strip along the left or the upper edge
    for (desc, viewport, [height, width], expected) in [
        ("Scaled", [200, 900], [2, 3], "M -6 0 L 12 0 L 12 84 L -6 84 Z"),
        ("Upwards", [-200, 900], [2, 3], "M -6 -84 L 12 -84 L 12 0 L -6 0 Z"),
        ("Leftwards", [200, -900], [2, 3], "M -99 0 L 6 0 L 6 8 L -99 8 Z"),
        ("Rounded", [50, 100], [1, 1], "M -0.33 0.5 L 0.33 0.5 L 0.33 20.5"),
    ] {
        let data = super::wmf(2, &[
            record(RecordType::META_SETMAPMODE, &[8]), // MM_ANISOTROPIC
            record(RecordType::META_SETWINDOWEXT, &[100, 300]),
            record(RecordType::META_SETVIEWPORTEXT, &viewport),
            create_brush(0, 0),
            create_region(&[]),
            record(RecordType::META_FRAMEREGION, &[1, 0, height, width]),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        assert!(svg.contains(expected), "{desc}: {expected}: {svg}");
    }
}

/// The frame lies inside of the region. In the pictures, `#` is the frame,
/// and `.` is the rest of the region.
#[test]
fn frames_follow_the_shape_of_their_region() {
    /// Returns the left, upper, right and lower ends of the rectangles in the
    /// path with an id that begins with `prefix`.
    fn rectangles(svg: &str, prefix: &str) -> Vec<[i32; 4]> {
        let (before_id, _) =
            svg.split_once(&format!(r#"" id="{prefix}"#)).expect("no path");
        let data = before_id.split(r#" d=""#).last().expect("no data");

        data.split_terminator('Z')
            .map(|rectangle| {
                let ends: Vec<i32> = rectangle
                    .split_whitespace()
                    .filter_map(|word| word.parse().ok())
                    .collect();
                let (x1, y1, x2, y2) = (ends[0], ends[1], ends[4], ends[5]);
                [x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)]
            })
            .collect()
    }

    const L_SHAPE: &[(u16, u16, &[[u16; 2]])] =
        &[(0, 3, &[[0, 3]]), (3, 6, &[[0, 8]])];
    const RECTANGLE: &[(u16, u16, &[[u16; 2]])] = &[(0, 5, &[[0, 8]])];

    #[rustfmt::skip]
    let cases = [
        ("Rectangle", RECTANGLE, [1, 2], &[
            "########",
            "##....##",
            "##....##",
            "##....##",
            "########",
        ][..]),
        ("Negative sizes", RECTANGLE, [-1, -2], &[
            "########",
            "##....##",
            "##....##",
            "##....##",
            "########",
        ]),
        ("Width 0", RECTANGLE, [1, 0], &[
            "########",
            "........",
            "........",
            "........",
            "########",
        ]),
        ("Height 0", RECTANGLE, [0, 1], &[
            "#......#",
            "#......#",
            "#......#",
            "#......#",
            "#......#",
        ]),
        ("Larger than the region", RECTANGLE, [i16::MIN, i16::MAX], &[
            "########",
            "########",
            "########",
            "########",
            "########",
        ]),
        ("Inner corner", L_SHAPE, [1, 1], &[
            "###     ",
            "#.#     ",
            "#.#     ",
            "#.######",
            "#......#",
            "########",
        ]),
        ("Thick inner corner", L_SHAPE, [2, 1], &[
            "###     ",
            "###     ",
            "#.#     ",
            "#.######",
            "########",
            "########",
        ]),
        (
            "Hole",
            &[(0, 2, &[[0, 7]]), (2, 4, &[[0, 3], [4, 7]]), (4, 6, &[[0, 7]])],
            [1, 1],
            &[
                "#######",
                "#.###.#",
                "#.# #.#",
                "#.# #.#",
                "#.###.#",
                "#######",
            ],
        ),
        (
            "Scans that continue each other",
            &[(0, 2, &[[0, 5]]), (2, 5, &[[0, 5]])],
            [1, 1],
            &[
                "#####",
                "#...#",
                "#...#",
                "#...#",
                "#####",
            ],
        ),
        (
            "Scans with a gap",
            &[(0, 3, &[[0, 5]]), (4, 7, &[[0, 5]])],
            [1, 1],
            &[
                "#####",
                "#...#",
                "#####",
                "     ",
                "#####",
                "#...#",
                "#####",
            ],
        ),
        (
            "Scanlines that partly cover each other",
            &[(0, 3, &[[0, 6], [7, 13]]), (3, 6, &[[3, 10], [11, 16]])],
            [1, 1],
            &[
                "###### ######   ",
                "#....# #....#   ",
                "####.# #.####   ",
                "   #.###.# #####",
                "   #.....# #...#",
                "   ####### #####",
            ],
        ),
        (
            "Scanlines that touch each other",
            &[(0, 4, &[[0, 4], [4, 8]])],
            [1, 1],
            &[
                "########",
                "#......#",
                "#......#",
                "########",
            ],
        ),
        (
            "Scanlines that overlap each other",
            &[(0, 4, &[[0, 6], [1, 3], [5, 8]])],
            [1, 1],
            &[
                "########",
                "#......#",
                "#......#",
                "########",
            ],
        ),
        (
            "Scanlines from right to left",
            &[(0, 3, &[[8, 5], [3, 0]]), (3, 6, &[[8, 5], [3, 0]])],
            [1, 1],
            &[
                "###  ###",
                "#.#  #.#",
                "#.#  #.#",
                "#.#  #.#",
                "#.#  #.#",
                "###  ###",
            ],
        ),
        (
            "Scans from bottom to top",
            &[(6, 4, &[[0, 5]]), (4, 2, &[[0, 5]]), (2, 0, &[[0, 5]])],
            [1, 1],
            &[
                "#####",
                "#...#",
                "#...#",
                "#...#",
                "#...#",
                "#####",
            ],
        ),
        (
            "Scans that cover nothing",
            &[
                (0, 3, &[[0, 5]]),
                (2, 3, &[]),
                (2, 4, &[[1, 1]]),
                (3, 3, &[[1, 2]]),
                (3, 6, &[[0, 5]]),
            ],
            [1, 1],
            &[
                "#####",
                "#...#",
                "#...#",
                "#...#",
                "#...#",
                "#####",
            ],
        ),
    ];

    for (desc, scans, [height, width], expected) in cases {
        let data = super::wmf(2, &[
            create_brush(0, 0),
            create_region(scans),
            record(RecordType::META_FRAMEREGION, &[1, 0, height, width]),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");
        let region = rectangles(&svg, "region");
        let frame = rectangles(&svg, "frame");

        for (y, line) in (0..).zip(expected) {
            let covered = |rectangles: &[[i32; 4]], x: i32| {
                rectangles.iter().any(|[left, top, right, bottom]| {
                    (left..right).contains(&&x) && (top..bottom).contains(&&y)
                })
            };
            let actual: String = (0..)
                .take(line.len())
                .map(|x| match (covered(&region, x), covered(&frame, x)) {
                    (true, true) => '#',
                    (true, false) => '.',
                    (false, _) => ' ',
                })
                .collect();

            assert_eq!(actual, *line, "{desc}: line {y}: {svg}");
        }
    }
}

/// The width of a text is an estimate, so it must not change what a file
/// declares as its size.
#[test]
fn texts_extend_the_view_box_only_without_an_extent() {
    let upwards = FontParams { escapement: 900, ..FONT };

    for (desc, font, extent, expected) in [
        ("Without an extent", FONT, None, "0 0 90 70"),
        ("Upwards, without an extent", upwards, None, "0 0 80 50"),
        ("With an extent", FONT, Some([68, 65]), "0 0 65 68"),
    ] {
        let mut records = vec![create_font(&font), select(0)];
        if let Some(extent) = extent {
            records.push(record(RecordType::META_SETWINDOWEXT, &extent));
        }
        records.push(text_out(b"abc"));

        let data = super::wmf(1, &records);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        assert!(
            svg.contains(&format!(r#"viewBox="{expected}""#)),
            "{desc}: {svg}",
        );
    }
}

/// The text fills (60, 50)-(80, 70).
#[test]
fn opaque_rectangles_extend_the_view_box() {
    for (options, expected) in
        [(ETO_OPAQUE, "-10 -20 160 110"), (ETO_CLIPPED, "0 0 80 70")]
    {
        // Y, X, StringLength, fwOpts, Rectangle
        let mut params = words(&[50, 60, 2, options, -10, -20, 150, 90]);
        params.extend(b"ab");
        let data = super::wmf(1, &[
            create_font(&FONT),
            select(0),
            record_from_bytes(RecordType::META_EXTTEXTOUT as u16, &params),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        assert!(
            svg.contains(&format!(r#"viewBox="{expected}""#)),
            "{options}: {svg}",
        );
    }
}

/// The clip must not turn with the text.
#[test]
fn rotated_text_is_clipped_in_a_group() {
    let font = FontParams { escapement: 900, ..FONT };
    let data = super::wmf(1, &[
        create_font(&font),
        select(0),
        // Bottom, Right, Top, Left
        record(RecordType::META_INTERSECTCLIPRECT, &[40, 30, 20, 10]),
        text_out(b"a"),
    ]);
    let svg = wmf_core::converter::convert_to_svg(data.as_slice())
        .expect("conversion failed");
    let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

    assert!(
        svg.contains(
            r##"<g clip-path="url(#clip3)" id="elem4"><text fill="#000000""##
        ),
        "{svg}",
    );
    assert_eq!(svg.matches("clip-path=").count(), 1, "{svg}");
}

/// The current position tells which of the contexts was restored.
#[test]
fn restore_selects_a_saved_context() {
    use RecordType::META_MOVETO;

    for (saved_dc, expected) in [
        (-1, "M 30 30 L 9 9"),
        (-3, "M 10 10 L 9 9"),
        (-4, "M 40 40 L 9 9"),
        (0, "M 40 40 L 9 9"),
        (1, "M 10 10 L 9 9"),
        (3, "M 30 30 L 9 9"),
        (4, "M 40 40 L 9 9"),
    ] {
        let mut records = Vec::new();
        for position in [10, 20, 30] {
            records.push(record(META_MOVETO, &[position, position]));
            records.push(record(RecordType::META_SAVEDC, &[]));
        }
        records.push(record(META_MOVETO, &[40, 40]));
        records.push(record(RecordType::META_RESTOREDC, &[saved_dc]));
        records.push(record(RecordType::META_LINETO, &[9, 9]));

        let data = super::wmf(0, &records);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        assert!(
            svg.contains(&format!(" d=\"{expected}\"")),
            "{saved_dc}: {svg}"
        );
    }
}

/// The brush, the pen and the font are part of the device context, even if
/// they have been deleted from the object table in the meantime.
#[test]
fn restore_selects_the_saved_objects() {
    let draw = || {
        [record(RecordType::META_RECTANGLE, &[9, 9, 0, 0]), text_out(b"a")]
            .concat()
    };
    let other_font = FontParams { facename: b"Courier\0", ..FONT };
    let data = super::wmf(6, &[
        create_brush(0, 0),
        create_pen(0, 3),
        create_font(&FONT),
        super::create_brush(super::RED),
        create_pen(0, 7),
        create_font(&other_font),
        select(0),
        select(1),
        select(2),
        record(RecordType::META_SAVEDC, &[]),
        select(3),
        select(4),
        select(5),
        draw(),
        record(RecordType::META_DELETEOBJECT, &[0]),
        record(RecordType::META_RESTOREDC, &[-1]),
        draw(),
    ]);
    let svg = wmf_core::converter::convert_to_svg(data.as_slice())
        .expect("conversion failed");
    let svg = String::from_utf8(svg).expect("SVG is not UTF-8");
    let elements: Vec<&str> =
        svg.split_inclusive('>').filter(|tag| tag.contains("id=")).collect();
    let [changed_rect, changed_text, restored_rect, restored_text] =
        elements[..]
    else {
        panic!("unexpected elements: {svg}");
    };

    for (element, parts) in [
        (changed_rect, [r##"fill="#FF0000""##, r#"stroke-width="7""#]),
        (changed_text, ["Courier", "font-size"]),
        (restored_rect, [r##"fill="#123456""##, r#"stroke-width="3""#]),
        (restored_text, ["Arial", "font-size"]),
    ] {
        for part in parts {
            assert!(element.contains(part), "{part}: {element}");
        }
    }
}

/// What was drawn before RESTOREDC stays visible.
#[test]
fn restore_keeps_the_drawn_range() {
    for (before, after, expected) in [
        // Y, X
        ([5, 6], [-30, -40], "-40 -30 46 35"),
        ([5, 6], [50, 60], "0 0 60 50"),
        ([-30, 60], [5, -6], "-6 -30 66 35"),
    ] {
        let data = super::wmf(0, &[
            record(RecordType::META_LINETO, &before),
            record(RecordType::META_SAVEDC, &[]),
            record(RecordType::META_LINETO, &after),
            record(RecordType::META_RESTOREDC, &[-1]),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .expect("conversion failed");
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        assert!(
            svg.contains(&format!("viewBox=\"{expected}\"")),
            "{before:?}, {after:?}: {svg}",
        );
    }
}

/// The parser never returns such records, but a caller can build them.
#[test]
fn missing_points_are_reported() {
    use wmf_core::{
        converter::{Player, SVGPlayer},
        parser::META_POLYPOLYGON,
    };

    let record_size = wmf_core::parser::RecordSize::from_raw(0);
    let points = || vec![wmf_core::parser::PointS { x: 1, y: 2 }];
    let poly_polygon = |a_points_per_polygon| META_POLYPOLYGON {
        record_size,
        record_function: 0,
        poly_polygon: wmf_core::parser::PolyPolygon {
            number_of_polygons: 1,
            a_points_per_polygon,
            a_points: points(),
        },
    };

    for (desc, result, expected) in [
        (
            "Polyline",
            SVGPlayer::new().polyline(1, wmf_core::parser::META_POLYLINE {
                record_size,
                record_function: 0,
                number_of_points: 2,
                a_points: points(),
            }),
            "invalid record: aPoints[1] is not defined",
        ),
        (
            "Polygon",
            SVGPlayer::new().polygon(1, wmf_core::parser::META_POLYGON {
                record_size,
                record_function: 0,
                number_of_points: 2,
                a_points: points(),
            }),
            "invalid record: aPoints[1] is not defined",
        ),
        (
            "Polygons",
            SVGPlayer::new().poly_polygon(1, poly_polygon(vec![2])),
            "invalid record: aPoints[1] is not defined",
        ),
        (
            "Polygons without a number of points",
            SVGPlayer::new().poly_polygon(1, poly_polygon(vec![])),
            "invalid record: aPointsPerPolygon[0] is not defined",
        ),
    ] {
        let err = result.err().unwrap_or_else(|| panic!("{desc}: no error"));

        assert_eq!(err.to_string(), expected, "{desc}");
    }
}
