const META_CREATEBRUSHINDIRECT: u16 = 0x02FC;
const META_CREATEREGION: u16 = 0x06FF;
const META_DELETEOBJECT: u16 = 0x01F0;
const META_DIBCREATEPATTERNBRUSH: u16 = 0x0142;
const META_RESTOREDC: u16 = 0x0127;
const META_SAVEDC: u16 = 0x001E;
const META_SELECTOBJECT: u16 = 0x012D;
const META_SETPOLYFILLMODE: u16 = 0x0106;

const ALTERNATE: i16 = 1;
const WINDING: i16 = 2;

const BLUE: [i16; 2] = [0x0000, 0x00FF];
const GREEN: [i16; 2] = [0x7F00, 0x0000];
const RED: [i16; 2] = [0x00FF, 0x0000];

fn create_brush(color: [i16; 2]) -> Vec<u8> {
    // BrushStyle BS_SOLID, ColorRef, BrushHatch
    super::record(META_CREATEBRUSHINDIRECT, &[0, color[0], color[1], 0])
}

/// A pattern brush whose 24-bit bitmap has `rows` rows of 1000 bytes.
fn create_pattern_brush(rows: u16) -> Vec<u8> {
    let mut params = Vec::new();
    params.extend(3_u16.to_le_bytes()); // BS_PATTERN
    params.extend(0_u16.to_le_bytes()); // DIB_RGB_COLORS
    params.extend(12_u32.to_le_bytes()); // BitmapCoreHeader
    params.extend(333_u16.to_le_bytes()); // Width
    params.extend(rows.to_le_bytes()); // Height
    params.extend(1_u16.to_le_bytes()); // Planes
    params.extend(24_u16.to_le_bytes()); // BitCount
    params.resize(params.len() + 1000 * usize::from(rows), 0);

    super::record_from_bytes(META_DIBCREATEPATTERNBRUSH, &params)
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

    super::record_from_bytes(META_CREATEREGION, &params)
}

fn delete(index: i16) -> Vec<u8> {
    super::record(META_DELETEOBJECT, &[index])
}

fn draw() -> Vec<u8> {
    super::record(super::META_RECTANGLE, &[10, 10, 0, 0])
}

fn restore(saved_dc: i16) -> Vec<u8> {
    super::record(META_RESTOREDC, &[saved_dc])
}

fn save() -> Vec<u8> {
    super::record(META_SAVEDC, &[])
}

fn select(index: i16) -> Vec<u8> {
    super::record(META_SELECTOBJECT, &[index])
}

fn set_poly_fill_mode(mode: i16) -> Vec<u8> {
    super::record(META_SETPOLYFILLMODE, &[mode])
}

fn wmf(number_of_objects: u16, records: &[Vec<u8>]) -> Vec<u8> {
    let mut data = super::wmf_binary(records);
    data[10..12].copy_from_slice(&number_of_objects.to_le_bytes());
    data.extend(super::record(super::META_EOF, &[]));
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

#[test]
fn objects_are_looked_up_by_slot() {
    struct TestCase {
        desc: &'static str,
        number_of_objects: u16,
        records: Vec<Vec<u8>>,
        expected_fills: &'static [&'static str],
    }

    let cases = [
        TestCase {
            desc: "A new object takes the lowest free slot",
            number_of_objects: 3,
            records: vec![
                create_brush(RED),
                create_brush(RED),
                create_brush(RED),
                delete(2),
                delete(0),
                create_brush(GREEN),
                create_brush(BLUE),
                select(0),
                draw(),
                select(1),
                draw(),
                select(2),
                draw(),
            ],
            expected_fills: &["#007F00", "#FF0000", "#0000FF"],
        },
        TestCase {
            desc: "A full table ignores new objects",
            number_of_objects: 1,
            records: vec![
                create_brush(RED),
                create_brush(GREEN),
                select(0),
                draw(),
            ],
            expected_fills: &["#FF0000"],
        },
        TestCase {
            desc: "Deleting twice or out of range frees nothing else",
            number_of_objects: 2,
            records: vec![
                create_brush(RED),
                delete(5),
                delete(0),
                delete(0),
                create_brush(GREEN),
                create_brush(BLUE),
                select(0),
                draw(),
                select(1),
                draw(),
            ],
            expected_fills: &["#007F00", "#0000FF"],
        },
        TestCase {
            desc: "Deleting a slot that was never used has no effect",
            number_of_objects: 2,
            records: vec![
                delete(1),
                create_brush(RED),
                create_brush(GREEN),
                select(0),
                draw(),
                select(1),
                draw(),
            ],
            expected_fills: &["#FF0000", "#007F00"],
        },
        TestCase {
            desc: "A selected object outlives its slot",
            number_of_objects: 1,
            records: vec![
                create_brush(RED),
                select(0),
                delete(0),
                create_brush(GREEN),
                draw(),
            ],
            expected_fills: &["#FF0000"],
        },
        TestCase {
            desc: "RESTOREDC keeps objects created since SAVEDC",
            number_of_objects: 1,
            records: vec![
                save(),
                create_brush(RED),
                restore(-1),
                select(0),
                draw(),
            ],
            expected_fills: &["#FF0000"],
        },
        TestCase {
            desc: "RESTOREDC does not bring back deleted objects",
            number_of_objects: 1,
            records: vec![
                create_brush(RED),
                save(),
                delete(0),
                restore(-1),
                create_brush(GREEN),
                select(0),
                draw(),
            ],
            expected_fills: &["#007F00"],
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let data = wmf(case.number_of_objects, &case.records);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .unwrap_or_else(|err| {
                panic!("case {i}: {}: conversion failed: {err}", case.desc)
            });

        assert_eq!(
            rect_attributes(&svg, "fill"),
            case.expected_fills,
            "case {i}: {}",
            case.desc,
        );
    }
}

#[test]
fn selecting_an_empty_slot_fails() {
    struct TestCase {
        desc: &'static str,
        records: Vec<Vec<u8>>,
    }

    let cases = [
        TestCase { desc: "Never used", records: vec![select(1)] },
        TestCase { desc: "Out of range", records: vec![select(9)] },
        TestCase {
            desc: "Deleted",
            records: vec![create_brush(RED), delete(0), select(0)],
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let data = wmf(2, &case.records);
        let result = wmf_core::converter::convert_to_svg(data.as_slice());

        assert!(
            matches!(
                result,
                Err(wmf_core::converter::ConvertError::PlayError { .. }),
            ),
            "case {i}: {}: {result:?}",
            case.desc,
        );
    }
}

#[test]
fn restore_dc_selects_the_saved_state() {
    struct TestCase {
        desc: &'static str,
        restore: Vec<i16>,
        expected_rules: &'static [&'static str],
    }

    // Saved states: 1 = evenodd, 2 = nonzero, 3 = evenodd, then nonzero.
    let setup = [
        save(),
        set_poly_fill_mode(WINDING),
        save(),
        set_poly_fill_mode(ALTERNATE),
        save(),
        set_poly_fill_mode(WINDING),
    ];

    let cases = [
        TestCase {
            desc: "Negative values count back from the latest state",
            restore: vec![-1, -1, -1],
            expected_rules: &["evenodd", "nonzero", "evenodd"],
        },
        TestCase {
            desc: "Going back several states discards the later ones",
            restore: vec![-2, -1],
            expected_rules: &["nonzero", "evenodd"],
        },
        TestCase {
            desc: "Positive values are absolute",
            restore: vec![2, 1],
            expected_rules: &["nonzero", "evenodd"],
        },
        TestCase {
            desc: "States that do not exist are ignored",
            restore: vec![0, 4, -4, i16::MIN, i16::MAX],
            expected_rules: &[
                "nonzero", "nonzero", "nonzero", "nonzero", "nonzero",
            ],
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let mut records = setup.to_vec();
        for saved_dc in &case.restore {
            records.extend([restore(*saved_dc), draw()]);
        }

        let data = wmf(0, &records);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .unwrap_or_else(|err| {
                panic!("case {i}: {}: conversion failed: {err}", case.desc)
            });

        assert_eq!(
            rect_attributes(&svg, "fill-rule"),
            case.expected_rules,
            "case {i}: {}",
            case.desc,
        );
    }
}

#[test]
fn save_dc_depth_is_limited() {
    // The largest state that the 16-bit nSavedDC field can name.
    let max = usize::from(i16::MAX.unsigned_abs());

    for (count, converts) in [(max, true), (max + 1, false)] {
        let data = wmf(0, &vec![save(); count]);
        let result = wmf_core::converter::convert_to_svg(data.as_slice());

        assert_eq!(result.is_ok(), converts, "{count} states: {result:?}");
    }
}

/// Records of a few bytes must not copy the object table or large objects.
#[test]
fn small_records_do_not_copy_objects() {
    struct TestCase {
        desc: &'static str,
        number_of_objects: u16,
        setup: Vec<Vec<u8>>,
        repeated: Vec<Vec<u8>>,
    }

    const REPETITIONS: usize = 20;
    const MAX_BYTES_PER_REPETITION: usize = 4096;

    let cases = [
        TestCase {
            desc: "SAVEDC with a large table",
            number_of_objects: u16::MAX,
            setup: vec![],
            repeated: vec![save()],
        },
        TestCase {
            desc: "SAVEDC and RESTOREDC with a large table",
            number_of_objects: u16::MAX,
            setup: vec![],
            repeated: vec![save(), restore(-1)],
        },
        TestCase {
            desc: "SELECTOBJECT of a pattern brush",
            number_of_objects: 1,
            setup: vec![create_pattern_brush(100)],
            repeated: vec![select(0)],
        },
        TestCase {
            desc: "SELECTOBJECT of a region",
            number_of_objects: 1,
            setup: vec![create_region(10_000)],
            repeated: vec![select(0)],
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let allocated = |repetitions: usize| {
            let mut records = case.setup.clone();
            for _ in 0..repetitions {
                records.extend(case.repeated.iter().cloned());
            }

            let data = wmf(case.number_of_objects, &records);
            let (result, heap) = crate::allocation::measure(|| {
                wmf_core::converter::convert_to_svg(data.as_slice())
            });

            assert!(result.is_ok(), "case {i}: {}: {result:?}", case.desc);
            heap.total
        };

        let per_repetition =
            (allocated(REPETITIONS) - allocated(0)) / REPETITIONS;

        assert!(
            per_repetition <= MAX_BYTES_PER_REPETITION,
            "case {i}: {}: allocated {per_repetition} bytes per repetition",
            case.desc,
        );
    }
}
