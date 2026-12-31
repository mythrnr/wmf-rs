use super::{create_brush, delete, select};

const META_SETPOLYFILLMODE: u16 = 0x0106;

const ALTERNATE: i16 = 1;
const WINDING: i16 = 2;

fn set_poly_fill_mode(mode: i16) -> Vec<u8> {
    super::record(META_SETPOLYFILLMODE, &[mode])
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
                create_brush(super::RED),
                create_brush(super::RED),
                create_brush(super::RED),
                delete(2),
                delete(0),
                create_brush(super::GREEN),
                create_brush(super::BLUE),
                select(0),
                super::draw(),
                select(1),
                super::draw(),
                select(2),
                super::draw(),
            ],
            expected_fills: &["#007F00", "#FF0000", "#0000FF"],
        },
        TestCase {
            desc: "A full table ignores new objects",
            number_of_objects: 1,
            records: vec![
                create_brush(super::RED),
                create_brush(super::GREEN),
                select(0),
                super::draw(),
            ],
            expected_fills: &["#FF0000"],
        },
        TestCase {
            desc: "Deleting twice or out of range frees nothing else",
            number_of_objects: 2,
            records: vec![
                create_brush(super::RED),
                delete(5),
                delete(0),
                delete(0),
                create_brush(super::GREEN),
                create_brush(super::BLUE),
                select(0),
                super::draw(),
                select(1),
                super::draw(),
            ],
            expected_fills: &["#007F00", "#0000FF"],
        },
        TestCase {
            desc: "Deleting a slot that was never used has no effect",
            number_of_objects: 2,
            records: vec![
                delete(1),
                create_brush(super::RED),
                create_brush(super::GREEN),
                select(0),
                super::draw(),
                select(1),
                super::draw(),
            ],
            expected_fills: &["#FF0000", "#007F00"],
        },
        TestCase {
            desc: "A selected object outlives its slot",
            number_of_objects: 1,
            records: vec![
                create_brush(super::RED),
                select(0),
                delete(0),
                create_brush(super::GREEN),
                super::draw(),
            ],
            expected_fills: &["#FF0000"],
        },
        TestCase {
            desc: "RESTOREDC keeps objects created since SAVEDC",
            number_of_objects: 1,
            records: vec![
                super::save(),
                create_brush(super::RED),
                super::restore(-1),
                select(0),
                super::draw(),
            ],
            expected_fills: &["#FF0000"],
        },
        TestCase {
            desc: "RESTOREDC does not bring back deleted objects",
            number_of_objects: 1,
            records: vec![
                create_brush(super::RED),
                super::save(),
                delete(0),
                super::restore(-1),
                create_brush(super::GREEN),
                select(0),
                super::draw(),
            ],
            expected_fills: &["#007F00"],
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let data = super::wmf(case.number_of_objects, &case.records);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .unwrap_or_else(|err| {
                panic!("case {i}: {}: conversion failed: {err}", case.desc)
            });

        assert_eq!(
            super::rect_attributes(&svg, "fill"),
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
            records: vec![create_brush(super::RED), delete(0), select(0)],
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let data = super::wmf(2, &case.records);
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
fn selecting_anything_but_a_palette_as_palette_fails() {
    for (desc, records) in [
        ("Never used", vec![super::select_palette(1)]),
        ("Out of range", vec![super::select_palette(9)]),
        ("Deleted", vec![
            super::create_palette(&[super::BLACK]),
            delete(0),
            super::select_palette(0),
        ]),
        ("Brush", vec![create_brush(super::RED), super::select_palette(0)]),
    ] {
        let data = super::wmf(2, &records);
        let result = wmf_core::converter::convert_to_svg(data.as_slice());

        assert!(
            matches!(
                result,
                Err(wmf_core::converter::ConvertError::PlayError { .. }),
            ),
            "{desc}: {result:?}",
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
        super::save(),
        set_poly_fill_mode(WINDING),
        super::save(),
        set_poly_fill_mode(ALTERNATE),
        super::save(),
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
            records.extend([super::restore(*saved_dc), super::draw()]);
        }

        let data = super::wmf(0, &records);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .unwrap_or_else(|err| {
                panic!("case {i}: {}: conversion failed: {err}", case.desc)
            });

        assert_eq!(
            super::rect_attributes(&svg, "fill-rule"),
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
        let data = super::wmf(0, &vec![super::save(); count]);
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
            repeated: vec![super::save()],
        },
        TestCase {
            desc: "SAVEDC and RESTOREDC with a large table",
            number_of_objects: u16::MAX,
            setup: vec![],
            repeated: vec![super::save(), super::restore(-1)],
        },
        TestCase {
            desc: "SELECTOBJECT of a pattern brush",
            number_of_objects: 1,
            setup: vec![super::create_pattern_brush(100, 0)],
            repeated: vec![select(0)],
        },
        TestCase {
            desc: "SELECTPALETTE and SETPALENTRIES of a large palette",
            number_of_objects: 1,
            setup: vec![super::create_palette(&[super::BLACK; 10_000])],
            repeated: vec![
                super::select_palette(0),
                super::set_palette_entries(0, &[super::WHITE]),
            ],
        },
        TestCase {
            desc: "SELECTOBJECT of a region",
            number_of_objects: 1,
            setup: vec![super::create_region(10_000)],
            repeated: vec![select(0)],
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let allocated = |repetitions: usize| {
            let mut records = case.setup.clone();
            for _ in 0..repetitions {
                records.extend(case.repeated.iter().cloned());
            }

            let data = super::wmf(case.number_of_objects, &records);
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
