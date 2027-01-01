#[cfg(feature = "svg")]
mod bitmap;
#[cfg(feature = "svg")]
mod brush;
mod escape;
#[cfg(feature = "tracing")]
mod log;
#[cfg(feature = "svg")]
mod object_table;
#[cfg(feature = "svg")]
mod output_size;
mod record_size;
#[cfg(feature = "svg")]
mod record_type;
#[cfg(feature = "svg")]
mod rendering;

/// Builds a minimal `META_HEADER` (memory metafile, version 3) so each
/// test case can focus on the records that follow it.
fn wmf_header() -> Vec<u8> {
    let mut data = Vec::new();
    data.extend_from_slice(&0x0001_u16.to_le_bytes()); // Type: memory
    data.extend_from_slice(&9_u16.to_le_bytes()); // HeaderSize in words
    data.extend_from_slice(&0x0300_u16.to_le_bytes()); // Version
    data.extend_from_slice(&0_u16.to_le_bytes()); // SizeLow
    data.extend_from_slice(&0_u16.to_le_bytes()); // SizeHigh
    data.extend_from_slice(&0_u16.to_le_bytes()); // NumberOfObjects
    data.extend_from_slice(&0_u32.to_le_bytes()); // MaxRecord
    data.extend_from_slice(&0_u16.to_le_bytes()); // NumberOfMembers
    data
}

/// Encodes a record as `RecordSize` + `RecordFunction` + params, with
/// the size derived from the parameter count so cases stay consistent.
fn record(function: u16, params: &[i16]) -> Vec<u8> {
    let bytes: Vec<u8> =
        params.iter().flat_map(|param| param.to_le_bytes()).collect();

    record_from_bytes(function, &bytes)
}

/// Like `record`, for payloads that are not made of 16-bit values. An odd
/// number of bytes is padded, because the record size is counted in words.
fn record_from_bytes(function: u16, params: &[u8]) -> Vec<u8> {
    let words =
        3 + u32::try_from(params.len().div_ceil(2)).expect("too many params");
    let mut data = Vec::new();
    data.extend_from_slice(&words.to_le_bytes());
    data.extend_from_slice(&function.to_le_bytes());
    data.extend_from_slice(params);
    data.resize(data.len().next_multiple_of(2), 0);

    data
}

fn wmf_binary(records: &[Vec<u8>]) -> Vec<u8> {
    let mut data = wmf_header();

    for r in records {
        data.extend_from_slice(r);
    }

    data
}

const META_CREATEBRUSHINDIRECT: u16 = 0x02FC;
const META_CREATEPALETTE: u16 = 0x00F7;
const META_CREATEREGION: u16 = 0x06FF;
const META_DELETEOBJECT: u16 = 0x01F0;
const META_DIBCREATEPATTERNBRUSH: u16 = 0x0142;
const META_EOF: u16 = 0x0000;
const META_RECTANGLE: u16 = 0x041B;
const META_RESTOREDC: u16 = 0x0127;
const META_SAVEDC: u16 = 0x001E;
const META_SELECTOBJECT: u16 = 0x012D;
const META_SELECTPALETTE: u16 = 0x0234;
const META_SETLAYOUT: u16 = 0x0149;
const META_SETPALENTRIES: u16 = 0x0037;
const META_SETROP2: u16 = 0x0104;
const META_SETSTRETCHBLTMODE: u16 = 0x0107;
const META_SETWINDOWEXT: u16 = 0x020C;
/// MS-WMF defines no record with this low-order byte.
const UNKNOWN: u16 = 0x0099;

const BLUE: [i16; 2] = [0x0000, 0x00FF];
const GREEN: [i16; 2] = [0x7F00, 0x0000];
const RED: [i16; 2] = [0x00FF, 0x0000];

/// Colors in the order of a color table: blue, green, red and a reserved byte.
const BLACK: [u8; 4] = [0; 4];
const WHITE: [u8; 4] = [0xFF, 0xFF, 0xFF, 0x00];

fn create_brush(color: [i16; 2]) -> Vec<u8> {
    // BrushStyle BS_SOLID, ColorRef, BrushHatch
    record(META_CREATEBRUSHINDIRECT, &[0, color[0], color[1], 0])
}

fn create_palette(colors: &[[u8; 4]]) -> Vec<u8> {
    palette_record(META_CREATEPALETTE, 0x0300, colors)
}

/// A pattern brush whose 24-bit bitmap has `rows` rows of 1000 bytes,
/// all of them `value`.
fn create_pattern_brush(rows: u16, value: u8) -> Vec<u8> {
    let mut params = Vec::new();
    params.extend(3_u16.to_le_bytes()); // BS_PATTERN
    params.extend(0_u16.to_le_bytes()); // DIB_RGB_COLORS
    params.extend(12_u32.to_le_bytes()); // BitmapCoreHeader
    params.extend(333_u16.to_le_bytes()); // Width
    params.extend(rows.to_le_bytes()); // Height
    params.extend(1_u16.to_le_bytes()); // Planes
    params.extend(24_u16.to_le_bytes()); // BitCount
    params.resize(params.len() + 1000 * usize::from(rows), value);

    record_from_bytes(META_DIBCREATEPATTERNBRUSH, &params)
}

/// A region that consists of one scan with `lines` scanlines.
fn create_region(lines: u16) -> Vec<u8> {
    let count = (lines * 2).to_le_bytes();
    let mut params = Vec::new();
    params.extend([0; 2]); // nextInChain
    params.extend(6_i16.to_le_bytes()); // ObjectType
    params.extend([0; 4]); // ObjectCount
    params.extend([0; 2]); // RegionSize
    params.extend(1_i16.to_le_bytes()); // ScanCount
    params.extend(lines.to_le_bytes()); // maxScan
    params.extend([0; 8]); // BoundingRectangle
    params.extend(count);
    params.extend([0; 4]); // Top, Bottom
    params.resize(params.len() + 4 * usize::from(lines), 0);
    params.extend(count);

    record_from_bytes(META_CREATEREGION, &params)
}

fn delete(index: i16) -> Vec<u8> {
    record(META_DELETEOBJECT, &[index])
}

fn draw() -> Vec<u8> {
    record(META_RECTANGLE, &[10, 10, 0, 0])
}

/// A record that consists of a Palette Object, whose entries begin with red.
/// The last byte of a color is its PaletteEntryFlag.
fn palette_record(function: u16, start: u16, colors: &[[u8; 4]]) -> Vec<u8> {
    let count = u16::try_from(colors.len()).expect("too many colors");
    let mut params = [start.to_le_bytes(), count.to_le_bytes()].concat();
    for [blue, green, red, flag] in colors {
        params.extend([*red, *green, *blue, *flag]);
    }

    record_from_bytes(function, &params)
}

fn restore(saved_dc: i16) -> Vec<u8> {
    record(META_RESTOREDC, &[saved_dc])
}

fn save() -> Vec<u8> {
    record(META_SAVEDC, &[])
}

fn select(index: i16) -> Vec<u8> {
    record(META_SELECTOBJECT, &[index])
}

fn select_palette(index: i16) -> Vec<u8> {
    record(META_SELECTPALETTE, &[index])
}

fn set_palette_entries(start: u16, colors: &[[u8; 4]]) -> Vec<u8> {
    palette_record(META_SETPALENTRIES, start, colors)
}

fn wmf(number_of_objects: u16, records: &[Vec<u8>]) -> Vec<u8> {
    let mut data = wmf_binary(records);
    data[10..12].copy_from_slice(&number_of_objects.to_le_bytes());
    data.extend(record(META_EOF, &[]));
    data
}

/// Returns the value of `attribute` of every rectangle in the document.
fn rect_attributes(svg: &[u8], attribute: &str) -> Vec<String> {
    let svg = core::str::from_utf8(svg).expect("SVG output is not UTF-8");
    let start = format!(" {attribute}=\"");

    svg.split("<rect")
        .skip(1)
        .map(|rect| {
            let (_, rest) = rect.split_once(&start).expect("no attribute");
            let (value, _) = rest.split_once('"').expect("unterminated");
            value.to_owned()
        })
        .collect()
}

#[cfg(feature = "svg")]
#[test]
fn convert_to_svg_renders_records() {
    struct TestCase {
        desc: &'static str,
        records: Vec<Vec<u8>>,
        expected_svg: &'static str,
    }

    let cases = [
        TestCase {
            desc: "Empty metafile produces an empty SVG document",
            records: vec![record(META_EOF, &[])],
            expected_svg: r#"<svg viewBox="0 0 0 0" xmlns="http://www.w3.org/2000/svg"></svg>"#,
        },
        TestCase {
            desc: "Window extent becomes the viewBox",
            records: vec![
                // META_SETWINDOWEXT carries Y then X on the wire.
                record(META_SETWINDOWEXT, &[200, 320]),
                record(META_EOF, &[]),
            ],
            expected_svg: r#"<svg viewBox="0 0 320 200" xmlns="http://www.w3.org/2000/svg"></svg>"#,
        },
        TestCase {
            desc: "Rectangle is rendered with default pen and brush",
            records: vec![
                record(META_SETWINDOWEXT, &[200, 200]),
                // META_RECTANGLE carries Bottom, Right, Top, Left.
                record(META_RECTANGLE, &[120, 150, 20, 10]),
                record(META_EOF, &[]),
            ],
            expected_svg: r##"<svg viewBox="0 0 200 200" xmlns="http://www.w3.org/2000/svg"><rect fill="none" fill-rule="evenodd" height="100" id="elem2" stroke="#000000" stroke-dasharray="none" stroke-linecap="butt" stroke-linejoin="miter" stroke-opacity="1.00" stroke-width="1" width="140" x="10" y="20"></rect></svg>"##,
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let data = wmf_binary(&case.records);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .unwrap_or_else(|err| {
                panic!("case {i}: {}: conversion failed: {err}", case.desc)
            });
        let svg_str = String::from_utf8(svg).expect("SVG output is not UTF-8");

        assert_eq!(
            svg_str.trim(),
            case.expected_svg.trim(),
            "case {i}: {}: SVG output does not match expected",
            case.desc,
        );
    }
}

#[cfg(feature = "svg")]
#[test]
fn convert_to_svg_rejects_broken_input() {
    use wmf_core::converter::ConvertError;

    struct TestCase {
        desc: &'static str,
        data: Vec<u8>,
    }

    let cases = [
        TestCase { desc: "Empty input", data: Vec::new() },
        TestCase {
            desc: "Truncated metafile header",
            data: wmf_header()[..8].to_vec(),
        },
        TestCase {
            desc: "Undefined MetafileType",
            data: {
                let mut data = wmf_binary(&[record(META_EOF, &[])]);
                data[0] = 3;
                data
            },
        },
        TestCase { desc: "Header without any record", data: wmf_binary(&[]) },
        TestCase {
            desc: "Record size smaller than the record header",
            data: {
                let mut data = wmf_header();
                data.extend_from_slice(&0_u32.to_le_bytes());
                data.extend_from_slice(&META_EOF.to_le_bytes());
                data
            },
        },
        TestCase {
            desc: "Unknown record shorter than the declared size",
            data: {
                let mut data = wmf_header();
                // Declares 5 words but provides no parameters.
                data.extend_from_slice(&5_u32.to_le_bytes());
                data.extend_from_slice(&UNKNOWN.to_le_bytes());
                data
            },
        },
        TestCase {
            desc: "Record payload shorter than the declared size",
            data: {
                let mut data = wmf_header();
                // Declares 5 words but provides no parameters.
                data.extend_from_slice(&5_u32.to_le_bytes());
                data.extend_from_slice(&META_SETWINDOWEXT.to_le_bytes());
                data
            },
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let result = wmf_core::converter::convert_to_svg(case.data.as_slice());

        assert!(
            matches!(result, Err(ConvertError::ParseError { .. })),
            "case {i}: {}: expected ParseError, got {result:?}",
            case.desc,
        );
    }
}

/// A player that ignores every record, to prove that `convert` drives
/// any `Player` implementation and that unhandled records fall back to
/// the trait's default no-op handlers.
struct NullPlayer;

impl wmf_core::converter::Player for NullPlayer {
    fn generate(self) -> Result<Vec<u8>, wmf_core::converter::PlayError> {
        Ok(b"custom output".to_vec())
    }

    fn header(
        self,
        _record_number: usize,
        _header: wmf_core::parser::MetafileHeader,
    ) -> Result<Self, wmf_core::converter::PlayError> {
        Ok(self)
    }
}

#[test]
fn convert_drives_custom_player() {
    let data = wmf_binary(&[
        record(META_SETWINDOWEXT, &[200, 200]),
        record(META_RECTANGLE, &[120, 150, 20, 10]),
        record(META_EOF, &[]),
    ]);

    let output = wmf_core::converter::convert(data.as_slice(), NullPlayer)
        .expect("conversion failed");

    assert_eq!(output, b"custom output");
}

/// Outputs the layout, the draw mode and the stretch mode. An SVG does not
/// depend on them.
#[derive(Default)]
struct StatePlayer(Vec<String>);

impl wmf_core::converter::Player for StatePlayer {
    fn generate(self) -> Result<Vec<u8>, wmf_core::converter::PlayError> {
        Ok(self.0.join(" ").into_bytes())
    }

    fn header(
        self,
        _record_number: usize,
        _header: wmf_core::parser::MetafileHeader,
    ) -> Result<Self, wmf_core::converter::PlayError> {
        Ok(self)
    }

    fn set_layout(
        mut self,
        record_number: usize,
        record: wmf_core::parser::META_SETLAYOUT,
    ) -> Result<Self, wmf_core::converter::PlayError> {
        self.0.push(format!("{record_number}: {:?}", record.layout));
        Ok(self)
    }

    fn set_raster_operation(
        mut self,
        record_number: usize,
        record: wmf_core::parser::META_SETROP2,
    ) -> Result<Self, wmf_core::converter::PlayError> {
        self.0.push(format!("{record_number}: {:?}", record.draw_mode));
        Ok(self)
    }

    fn set_stretch_blt_mode(
        mut self,
        record_number: usize,
        record: wmf_core::parser::META_SETSTRETCHBLTMODE,
    ) -> Result<Self, wmf_core::converter::PlayError> {
        self.0.push(format!("{record_number}: {:?}", record.stretch_mode));
        Ok(self)
    }
}

#[test]
fn state_records_reach_the_player() {
    let data = wmf_binary(&[
        record(META_SETLAYOUT, &[1, 0]),
        record(META_SETROP2, &[2, 0]),
        record(META_SETSTRETCHBLTMODE, &[3, 0]),
        record(META_EOF, &[]),
    ]);

    let output =
        wmf_core::converter::convert(data.as_slice(), StatePlayer::default())
            .expect("conversion failed");

    assert_eq!(
        String::from_utf8(output).unwrap(),
        "1: LAYOUT_RTL 2: R2_NOTMERGEPEN 3: COLORONCOLOR",
    );
}

/// An `SVGPlayer` shares palettes that can change. A `RefCell` would restrict
/// that to one thread.
#[cfg(feature = "svg")]
#[test]
fn svg_player_can_be_shared_between_threads() {
    fn assert_send_and_sync<T: Send + Sync>() {}

    assert_send_and_sync::<wmf_core::converter::SVGPlayer>();
}
