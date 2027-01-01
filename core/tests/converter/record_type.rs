/// Draws a rectangle that can be told apart by its width.
fn rectangle(function: u16, width: i16) -> Vec<u8> {
    // Bottom, Right, Top, Left
    super::record(function, &[10, width, 0, 0])
}

#[test]
fn only_unknown_records_are_skipped() {
    struct TestCase {
        desc: &'static str,
        record: Vec<u8>,
        expected_widths: &'static [&'static str],
    }

    let cases = [
        TestCase {
            desc: "Unknown record without parameters",
            record: super::record(super::UNKNOWN, &[]),
            expected_widths: &["1", "3"],
        },
        TestCase {
            desc: "Unknown record whose parameters look like META_EOF",
            record: super::record(super::UNKNOWN, &[3, 0, 0]),
            expected_widths: &["1", "3"],
        },
        TestCase {
            desc: "Unknown record that is longer than READ_CHUNK_SIZE",
            record: super::record(super::UNKNOWN, &[0; 5000]),
            expected_widths: &["1", "3"],
        },
        TestCase {
            desc: "Unknown record with the low-order byte of META_EOF",
            record: super::record(0x0100, &[]),
            expected_widths: &["1", "3"],
        },
        TestCase {
            desc: "META_RECTANGLE with another high-order byte",
            record: rectangle(0xFF1B, 2),
            expected_widths: &["1", "2", "3"],
        },
        TestCase {
            desc: "META_RECTANGLE with 0 as the high-order byte",
            record: rectangle(0x001B, 2),
            expected_widths: &["1", "2", "3"],
        },
    ];

    for (i, case) in cases.into_iter().enumerate() {
        let data = super::wmf_binary(&[
            rectangle(super::META_RECTANGLE, 1),
            case.record,
            rectangle(super::META_RECTANGLE, 3),
            super::record(super::META_EOF, &[]),
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .unwrap_or_else(|err| {
                panic!("case {i}: {}: conversion failed: {err}", case.desc)
            });

        assert_eq!(
            super::rect_attributes(&svg, "width"),
            case.expected_widths,
            "case {i}: {}",
            case.desc,
        );
    }
}
