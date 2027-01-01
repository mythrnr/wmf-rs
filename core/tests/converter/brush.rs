const META_CHORD: u16 = 0x0830;
const META_DIBBITBLT: u16 = 0x0940;
const META_ELLIPSE: u16 = 0x0418;
const META_FILLREGION: u16 = 0x0228;
const META_FRAMEREGION: u16 = 0x0429;
const META_PAINTREGION: u16 = 0x012B;
const META_PATBLT: u16 = 0x061D;
const META_PIE: u16 = 0x081A;
const META_POLYGON: u16 = 0x0324;
const META_POLYPOLYGON: u16 = 0x0538;
const META_ROUNDRECT: u16 = 0x061C;
const META_SETBKCOLOR: u16 = 0x0201;
const META_SETBKMODE: u16 = 0x0102;

const PATCOPY: u32 = 0x00F0_0021;

/// A record that starts with a raster operation, followed by 16-bit values.
fn raster_operation(function: u16, values: &[i16]) -> Vec<u8> {
    let mut params = PATCOPY.to_le_bytes().to_vec();
    params.extend(values.iter().flat_map(|value| value.to_le_bytes()));

    super::record_from_bytes(function, &params)
}

/// Returns the markup of the pattern that `fill` refers to.
fn pattern<'a>(svg: &'a str, fill: &str) -> &'a str {
    let id = fill
        .strip_prefix("url(#")
        .and_then(|fill| fill.strip_suffix(')'))
        .unwrap_or_else(|| panic!("`{fill}` does not refer to a pattern"));
    let id = format!(" id=\"{id}\"");
    let pattern = svg
        .split("<pattern")
        .skip(1)
        .find(|pattern| pattern.split('>').next().unwrap().contains(&id))
        .unwrap_or_else(|| panic!("no pattern with{id}"));

    pattern.split("</pattern>").next().unwrap()
}

/// Returns the image of the pattern that `fill` refers to.
fn pattern_image<'a>(svg: &'a str, fill: &str) -> &'a str {
    let (_, rest) = pattern(svg, fill).split_once("href=\"").expect("no image");

    rest.split('"').next().unwrap()
}

/// The background mode and the background color belong to the device context,
/// so a brush can need several patterns. Each of them is defined once.
#[test]
fn gaps_of_hatched_brushes_follow_the_device_context() {
    struct TestCase {
        desc: &'static str,
        records: Vec<Vec<u8>>,
        /// The color that fills the gaps, for each element that is drawn
        expected: Vec<Option<&'static str>>,
        patterns: usize,
    }

    let setup = [
        // BS_HATCHED, ColorRef, HS_CROSS
        super::record(super::META_CREATEBRUSHINDIRECT, &[2, 0, 0, 4]),
        super::create_region(1),
        super::select(0),
    ];

    let set_bk_color = |color: [i16; 2]| super::record(META_SETBKCOLOR, &color);
    let transparent = || super::record(META_SETBKMODE, &[1]);
    let opaque = || super::record(META_SETBKMODE, &[2]);
    let opaque_case = |desc, record| TestCase {
        desc,
        records: vec![opaque(), record],
        expected: vec![Some("#FFFFFF")],
        patterns: 1,
    };

    let cases = [
        TestCase {
            desc: "No mode",
            records: vec![super::draw()],
            expected: vec![None],
            patterns: 1,
        },
        TestCase {
            desc: "TRANSPARENT",
            records: vec![transparent(), super::draw()],
            expected: vec![None],
            patterns: 1,
        },
        opaque_case("OPAQUE", super::draw()),
        TestCase {
            desc: "Changed colors",
            records: vec![
                opaque(),
                set_bk_color(super::RED),
                super::draw(),
                set_bk_color(super::GREEN),
                super::draw(),
                set_bk_color(super::RED),
                super::draw(),
            ],
            expected: vec![Some("#FF0000"), Some("#007F00"), Some("#FF0000")],
            patterns: 2,
        },
        TestCase {
            desc: "Colors that differ from black in one component",
            records: vec![
                opaque(),
                set_bk_color([0, 0]),
                super::draw(),
                set_bk_color(super::RED),
                super::draw(),
                set_bk_color(super::GREEN),
                super::draw(),
                set_bk_color(super::BLUE),
                super::draw(),
            ],
            expected: vec![
                Some("#000000"),
                Some("#FF0000"),
                Some("#007F00"),
                Some("#0000FF"),
            ],
            patterns: 4,
        },
        TestCase {
            desc: "Changed modes",
            records: vec![
                set_bk_color(super::RED),
                opaque(),
                super::draw(),
                transparent(),
                super::draw(),
                opaque(),
                super::draw(),
            ],
            expected: vec![Some("#FF0000"), None, Some("#FF0000")],
            patterns: 2,
        },
        TestCase {
            desc: "Changed color that is not used",
            records: vec![
                super::draw(),
                set_bk_color(super::RED),
                super::draw(),
            ],
            expected: vec![None, None],
            patterns: 1,
        },
        TestCase {
            desc: "Restored mode",
            records: vec![
                super::save(),
                opaque(),
                super::draw(),
                super::restore(-1),
                super::draw(),
            ],
            expected: vec![Some("#FFFFFF"), None],
            patterns: 2,
        },
        // Region
        opaque_case("PAINTREGION", super::record(META_PAINTREGION, &[1])),
        // Region, Brush
        opaque_case("FILLREGION", super::record(META_FILLREGION, &[1, 0])),
        // Region, Brush, Height, Width
        opaque_case(
            "FRAMEREGION",
            super::record(META_FRAMEREGION, &[1, 0, 2, 2]),
        ),
        opaque_case("PATBLT", raster_operation(META_PATBLT, &[10, 10, 0, 0])),
    ];

    for (i, case) in cases.into_iter().enumerate() {
        let mut records = setup.to_vec();
        records.extend(case.records);
        let data = super::wmf(2, &records);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .unwrap_or_else(|err| {
                panic!("case {i}: {}: conversion failed: {err}", case.desc)
            });
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");
        let (_, elements) = svg.split_once("</defs>").expect("no definitions");
        let colors: Vec<_> = elements
            .split(" fill=\"")
            .skip(1)
            .map(|rest| {
                let pattern = pattern(&svg, rest.split('"').next().unwrap());
                let (_, rect) = pattern.split_once("<rect fill=\"")?;
                rect.split('"').next()
            })
            .collect();

        assert_eq!(colors, case.expected, "case {i}: {}: {svg}", case.desc);
        assert_eq!(
            svg.matches("<pattern").count(),
            case.patterns,
            "case {i}: {}: number of patterns",
            case.desc,
        );
    }
}

/// However often a brush is used with the same colors, its bitmap is written
/// once.
#[test]
fn pattern_is_defined_once_per_brush() {
    struct TestCase {
        desc: &'static str,
        record: Vec<u8>,
    }

    const REPETITIONS: usize = 20;
    const MAX_BYTES_PER_REPETITION: usize = 8192;

    // Slot 0 holds the brush, which is also selected, and slot 1 a region.
    let setup = [
        super::create_pattern_brush(100, 0),
        super::create_region(1),
        super::select(0),
    ];

    let cases = [
        TestCase { desc: "Shape", record: super::draw() },
        TestCase {
            desc: "PAINTREGION",
            record: super::record(META_PAINTREGION, &[1]),
        },
        TestCase {
            desc: "FILLREGION",
            record: super::record(META_FILLREGION, &[1, 0]),
        },
        TestCase {
            desc: "FRAMEREGION",
            record: super::record(META_FRAMEREGION, &[1, 0, 2, 2]),
        },
        TestCase {
            desc: "PATBLT",
            record: raster_operation(META_PATBLT, &[10, 10, 0, 0]),
        },
        TestCase {
            desc: "Bitmap record without a bitmap",
            record: raster_operation(META_DIBBITBLT, &[0, 0, 0, 10, 10, 0, 0]),
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let convert = |repetitions: usize| {
            let mut records = setup.to_vec();
            records.extend(vec![case.record.clone(); repetitions]);
            let data = super::wmf(2, &records);
            let (result, heap) = crate::allocation::measure(|| {
                wmf_core::converter::convert_to_svg(data.as_slice())
            });
            let svg = result.unwrap_or_else(|err| {
                panic!("case {i}: {}: conversion failed: {err}", case.desc)
            });

            (String::from_utf8(svg).expect("SVG is not UTF-8"), heap.total)
        };

        let (_, total_of_one) = convert(1);
        let (svg, total) = convert(REPETITIONS);

        assert_eq!(
            svg.matches("<pattern").count(),
            1,
            "case {i}: {}: number of patterns",
            case.desc,
        );
        assert_eq!(
            svg.matches("fill=\"url(#").count(),
            REPETITIONS,
            "case {i}: {}: number of elements that use the pattern",
            case.desc,
        );

        let per_repetition = (total - total_of_one) / (REPETITIONS - 1);

        assert!(
            per_repetition <= MAX_BYTES_PER_REPETITION,
            "case {i}: {}: allocated {per_repetition} bytes per repetition",
            case.desc,
        );
    }
}

/// The size of the document is checked when an element is added. Without one,
/// patterns could pile up beyond the limit, because every change of the palette
/// can lead to another pattern.
#[test]
fn pattern_is_not_defined_for_skipped_shapes() {
    for (desc, record) in [
        ("CHORD", super::record(META_CHORD, &[0; 8])),
        ("ELLIPSE", super::record(META_ELLIPSE, &[0; 4])),
        ("PATBLT", raster_operation(META_PATBLT, &[0; 4])),
        ("PIE", super::record(META_PIE, &[0; 8])),
        ("POLYGON", super::record(META_POLYGON, &[0])),
        ("POLYPOLYGON", super::record(META_POLYPOLYGON, &[1, 0])),
        ("ROUNDRECT", super::record(META_ROUNDRECT, &[0; 6])),
    ] {
        let data = super::wmf(1, &[
            super::create_pattern_brush(1, 0),
            super::select(0),
            record,
        ]);
        let svg = wmf_core::converter::convert_to_svg(data.as_slice())
            .unwrap_or_else(|err| panic!("{desc}: conversion failed: {err}"));
        let svg = String::from_utf8(svg).expect("SVG is not UTF-8");

        assert!(!svg.contains("<pattern"), "{desc}: {svg}");
    }
}

/// The memory of a deleted brush can be used for the next one, which must not
/// inherit the pattern.
#[test]
fn pattern_is_not_reused_for_another_brush() {
    const BRUSHES: u8 = 20;

    let mut records = vec![super::create_brush(super::RED)];
    for value in 0..BRUSHES {
        records.extend([
            super::create_pattern_brush(1, value),
            super::select(1),
            super::draw(),
            super::select(0),
            super::delete(1),
        ]);
    }

    let data = super::wmf(2, &records);
    let svg = wmf_core::converter::convert_to_svg(data.as_slice())
        .expect("conversion failed");
    let fills = super::rect_attributes(&svg, "fill");
    let svg = String::from_utf8(svg).expect("SVG is not UTF-8");
    let images: std::collections::BTreeSet<_> =
        fills.iter().map(|fill| pattern_image(&svg, fill)).collect();

    assert_eq!(fills.len(), usize::from(BRUSHES));
    assert_eq!(images.len(), usize::from(BRUSHES));
}
