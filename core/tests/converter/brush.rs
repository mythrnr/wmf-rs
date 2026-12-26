use super::{
    RED, create_brush, create_pattern_brush, create_region, delete, draw,
    record, record_from_bytes, rect_attributes, select, wmf,
};

const META_DIBBITBLT: u16 = 0x0940;
const META_EXTTEXTOUT: u16 = 0x0A32;
const META_FILLREGION: u16 = 0x0228;
const META_FRAMEREGION: u16 = 0x0429;
const META_PAINTREGION: u16 = 0x012B;
const META_PATBLT: u16 = 0x061D;
const META_SETBKMODE: u16 = 0x0102;

const OPAQUE: i16 = 2;
const PATCOPY: u32 = 0x00F0_0021;

/// A record that starts with a raster operation, followed by 16-bit values.
fn raster_operation(function: u16, values: &[i16]) -> Vec<u8> {
    let mut params = PATCOPY.to_le_bytes().to_vec();
    params.extend(values.iter().flat_map(|value| value.to_le_bytes()));

    record_from_bytes(function, &params)
}

/// Returns the image of the pattern that `fill` refers to.
fn pattern_image<'a>(svg: &'a str, fill: &str) -> &'a str {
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
    let (_, rest) = pattern.split_once("href=\"").expect("no image");

    rest.split('"').next().unwrap()
}

/// However often a brush is used, its bitmap is written once.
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
        create_pattern_brush(100, 0),
        create_region(1),
        select(0),
        record(META_SETBKMODE, &[OPAQUE]),
    ];

    let cases = [
        TestCase { desc: "Shape", record: draw() },
        TestCase {
            desc: "PAINTREGION",
            record: record(META_PAINTREGION, &[1]),
        },
        TestCase {
            desc: "FILLREGION",
            record: record(META_FILLREGION, &[1, 0]),
        },
        TestCase {
            desc: "FRAMEREGION",
            record: record(META_FRAMEREGION, &[1, 0, 2, 2]),
        },
        TestCase {
            desc: "Background of opaque text",
            record: record(META_EXTTEXTOUT, &[0, 0, 0, 0]),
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
            let data = wmf(2, &records);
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
            svg.matches("=\"url(#").count(),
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

/// The memory of a deleted brush can be used for the next one, which must not
/// inherit the pattern.
#[test]
fn pattern_is_not_reused_for_another_brush() {
    const BRUSHES: u8 = 20;

    let mut records = vec![create_brush(RED)];
    for value in 0..BRUSHES {
        records.extend([
            create_pattern_brush(1, value),
            select(1),
            draw(),
            select(0),
            delete(1),
        ]);
    }

    let data = wmf(2, &records);
    let svg = wmf_core::converter::convert_to_svg(data.as_slice())
        .expect("conversion failed");
    let fills = rect_attributes(&svg, "fill");
    let svg = String::from_utf8(svg).expect("SVG is not UTF-8");
    let images: std::collections::BTreeSet<_> =
        fills.iter().map(|fill| pattern_image(&svg, fill)).collect();

    assert_eq!(fills.len(), usize::from(BRUSHES));
    assert_eq!(images.len(), usize::from(BRUSHES));
}
