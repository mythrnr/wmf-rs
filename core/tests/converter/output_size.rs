use super::{create_brush, create_region, delete, select};

const META_BITBLT: u16 = 0x0922;
const META_CREATEPATTERNBRUSH: u16 = 0x01F9;
const META_EXTTEXTOUT: u16 = 0x0A32;
const META_FILLREGION: u16 = 0x0228;
const META_FRAMEREGION: u16 = 0x0429;
const META_PAINTREGION: u16 = 0x012B;
const META_SCALEWINDOWEXT: u16 = 0x0410;
const META_SETDIBTODEV: u16 = 0x0D33;
const META_SETWINDOWORG: u16 = 0x020B;

/// A region that consists of `scans` scans without any scanline.
fn create_region_of_empty_scans(scans: i16) -> Vec<u8> {
    // nextInChain, ObjectType, ObjectCount, RegionSize
    let mut params = vec![0, 6, 0, 0, 0];
    params.extend([scans, 0]); // ScanCount, maxScan
    params.extend([0; 4]); // BoundingRectangle
    // Count, Top, Bottom, Count2
    params.extend([0; 4].repeat(scans.unsigned_abs().into()));

    super::record(super::META_CREATEREGION, &params)
}

/// A region of `lines` scanlines with a gap between every two of them.
fn create_region_with_gaps(lines: i16) -> Vec<u8> {
    let count = lines * 2;
    // nextInChain, ObjectType, ObjectCount, RegionSize
    let mut params = vec![0, 6, 0, 0, 0];
    params.extend([1, lines]); // ScanCount, maxScan
    params.extend([0; 4]); // BoundingRectangle
    params.extend([count, 0, 1]); // Count, Top, Bottom
    params.extend(0..count);
    params.push(count); // Count2

    super::record(super::META_CREATEREGION, &params)
}

/// Text of `length` characters that are positioned one by one.
fn spaced_text(length: u16) -> Vec<u8> {
    let count = usize::from(length);
    let mut params = Vec::new();
    params.extend([0; 4]); // Y, X
    params.extend(length.to_le_bytes());
    params.extend([0; 2]); // fwOpts
    params.extend(vec![b'a'; count.next_multiple_of(2)]);
    params.extend(1_u16.to_le_bytes().repeat(count));

    super::record_from_bytes(META_EXTTEXTOUT, &params)
}

fn convert(
    number_of_objects: u16,
    records: &[Vec<u8>],
) -> (String, crate::allocation::HeapUse) {
    let data = super::wmf(number_of_objects, records);
    let (result, heap) = crate::allocation::measure(|| {
        wmf_core::converter::convert_to_svg(data.as_slice())
    });
    let svg = result.expect("conversion failed");

    (String::from_utf8(svg).expect("SVG is not UTF-8"), heap)
}

/// However often a region is painted or framed, its outline and its frame are
/// written once.
#[test]
fn region_paths_are_defined_once() {
    struct TestCase {
        desc: &'static str,
        record: Vec<u8>,
        expected_paths: usize,
    }

    const REPETITIONS: usize = 20;
    const MAX_BYTES_PER_REPETITION: usize = 8192;

    let setup = [create_brush(super::RED), create_region(5000), select(0)];
    let cases = [
        TestCase {
            desc: "PAINTREGION",
            record: super::record(META_PAINTREGION, &[1]),
            expected_paths: 1,
        },
        TestCase {
            desc: "FILLREGION",
            record: super::record(META_FILLREGION, &[1, 0]),
            expected_paths: 1,
        },
        TestCase {
            desc: "FRAMEREGION",
            record: super::record(META_FRAMEREGION, &[1, 0, 2, 3]),
            expected_paths: 2,
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let convert = |repetitions: usize| {
            let mut records = setup.to_vec();
            records.extend(vec![case.record.clone(); repetitions]);
            convert(2, &records)
        };
        let (_, heap_of_one) = convert(1);
        let (svg, heap) = convert(REPETITIONS);

        assert_eq!(
            svg.matches("<path").count(),
            case.expected_paths,
            "case {i}: {}: number of outlines and frames",
            case.desc,
        );
        assert_eq!(
            svg.matches("fill=\"#FF0000\"").count(),
            REPETITIONS,
            "case {i}: {}: number of painted regions",
            case.desc,
        );

        let per_repetition =
            (heap.total - heap_of_one.total) / (REPETITIONS - 1);

        assert!(
            per_repetition <= MAX_BYTES_PER_REPETITION,
            "case {i}: {}: allocated {per_repetition} bytes per repetition",
            case.desc,
        );
    }
}

/// An outline holds converted coordinates, so it is only valid for the same
/// region and the same mapping. A frame also belongs to its size.
#[test]
fn region_paths_are_not_reused_for_other_coordinates_or_sizes() {
    struct TestCase {
        desc: &'static str,
        records: Vec<Vec<u8>>,
        expected_paths: usize,
    }

    let paint = || super::record(META_PAINTREGION, &[0]);
    let setup =
        || [create_region_with_gaps(1), create_brush(super::RED)].concat();
    // Region, Brush, Height, Width
    let frame =
        |height, width| super::record(META_FRAMEREGION, &[0, 1, height, width]);
    let move_origin = |x: i16| super::record(META_SETWINDOWORG, &[0, x]);

    let cases = [
        TestCase {
            desc: "Same mapping",
            records: vec![create_region(1), paint(), move_origin(0), paint()],
            expected_paths: 1,
        },
        TestCase {
            desc: "Different origin",
            records: vec![create_region(1), paint(), move_origin(-7), paint()],
            expected_paths: 2,
        },
        TestCase {
            desc: "Another region in the same slot",
            records: (1..=10)
                .flat_map(|lines| [create_region(lines), paint(), delete(0)])
                .collect(),
            expected_paths: 10,
        },
        TestCase {
            desc: "Same frame",
            records: vec![
                setup(),
                frame(2, 3),
                move_origin(0),
                frame(2, 3),
                frame(-2, -3),
                paint(),
            ],
            expected_paths: 2,
        },
        TestCase {
            desc: "Frames of different sizes",
            records: vec![setup(), frame(2, 3), frame(3, 2), frame(2, 2)],
            expected_paths: 4,
        },
        TestCase {
            desc: "Frames with different origins",
            records: vec![setup(), frame(2, 3), move_origin(-7), frame(2, 3)],
            expected_paths: 4,
        },
        TestCase {
            desc: "Frame of another region in the same slot",
            records: (1..=10)
                .flat_map(|lines| {
                    [
                        create_region_with_gaps(lines),
                        create_brush(super::RED),
                        frame(2, 3),
                        delete(0),
                        delete(1),
                    ]
                })
                .collect(),
            expected_paths: 20,
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let (svg, _) = convert(2, &case.records);
        let paths: std::collections::BTreeSet<_> = svg
            .split("<path")
            .skip(1)
            .map(|path| {
                let (_, rest) = path.split_once(" d=\"").expect("no data");
                rest.split('"').next().unwrap()
            })
            .collect();

        assert_eq!(paths.len(), case.expected_paths, "case {i}: {}", case.desc);
    }
}

/// Records of a few bytes can demand the outline of a large region for yet
/// another mapping, or a frame of yet another size, so that is not done without
/// a limit.
#[test]
fn repeated_region_paths_are_limited() {
    struct TestCase {
        desc: &'static str,
        records: Vec<Vec<u8>>,
        converts: bool,
    }

    const REPETITIONS: usize = 1000;

    let paint = || super::record(META_PAINTREGION, &[0]);
    let move_origin = |x: i16| super::record(META_SETWINDOWORG, &[0, x]);
    let alternate_origin = |draw: Vec<u8>, repetitions: usize| {
        let step = vec![move_origin(0), draw.clone(), move_origin(1), draw];
        let setup = vec![create_region(5000), create_brush(super::RED)];
        [setup, vec![step; repetitions / 2].concat()].concat()
    };
    let frames = |region, heights: &[i16]| {
        let mut records = vec![region, create_brush(super::RED)];
        // Region, Brush, Height, Width
        records.extend(heights.iter().map(|height| {
            super::record(META_FRAMEREGION, &[0, 1, *height, 1])
        }));
        records
    };
    // A scale that is not a number never equals itself.
    let lose_scale = || {
        let grow = super::record(META_SCALEWINDOWEXT, &[1, 1, 1, i16::MAX]);
        let clear = super::record(META_SCALEWINDOWEXT, &[1, 1, 1, 0]);
        [vec![grow; 10], vec![clear]].concat()
    };

    let cases = [
        TestCase {
            desc: "One mapping",
            records: [vec![create_region(5000)], vec![paint(); REPETITIONS]]
                .concat(),
            converts: true,
        },
        TestCase {
            desc: "A few mappings",
            records: alternate_origin(paint(), 10),
            converts: true,
        },
        TestCase {
            desc: "Many mappings",
            records: alternate_origin(paint(), REPETITIONS),
            converts: false,
        },
        TestCase {
            desc: "Many mappings and a brush from the object table",
            records: alternate_origin(
                super::record(META_FILLREGION, &[0, 1]),
                REPETITIONS,
            ),
            converts: false,
        },
        TestCase {
            desc: "Many mappings and a frame",
            records: alternate_origin(
                super::record(META_FRAMEREGION, &[0, 1, 1, 1]),
                REPETITIONS,
            ),
            converts: false,
        },
        TestCase {
            desc: "Scans without scanlines and a scale that is not a number",
            records: [
                vec![create_region_of_empty_scans(5000)],
                lose_scale(),
                vec![paint(); REPETITIONS],
            ]
            .concat(),
            converts: false,
        },
        TestCase {
            desc: "Frames of one size",
            records: frames(create_region(5000), &[1; REPETITIONS]),
            converts: true,
        },
        TestCase {
            desc: "Frames of a few sizes",
            records: frames(create_region(5000), &[1, 2, 3, 4]),
            converts: true,
        },
        TestCase {
            desc: "Frames of two sizes in turn",
            records: frames(
                create_region(5000),
                &[1, 2].repeat(REPETITIONS / 2),
            ),
            converts: true,
        },
        TestCase {
            desc: "First frames of many painted regions",
            records: [vec![create_brush(super::RED)], vec![
                [
                    create_region_of_empty_scans(5000),
                    super::record(META_PAINTREGION, &[1]),
                    super::record(META_FRAMEREGION, &[1, 0, 1, 1]),
                    delete(1),
                ]
                .concat();
                REPETITIONS / 2
            ]]
            .concat(),
            converts: true,
        },
        TestCase {
            desc: "Frames of many sizes and scans without scanlines",
            records: frames(
                create_region_of_empty_scans(5000),
                &(1..).take(REPETITIONS).collect::<Vec<_>>(),
            ),
            converts: false,
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let data = super::wmf(2, &case.records);
        let result = wmf_core::converter::convert_to_svg(data.as_slice());

        match result {
            Ok(_) => assert!(case.converts, "case {i}: {}", case.desc),
            Err(err) => {
                assert!(!case.converts, "case {i}: {}: {err}", case.desc);
                assert!(
                    err.to_string().contains("outlines of regions"),
                    "case {i}: {}: unexpected error: {err}",
                    case.desc,
                );
            }
        }
    }
}

#[test]
fn deleted_palettes_are_freed() {
    let peak = |count| {
        let records = [super::create_palette(&[super::BLACK; 100]), delete(0)];
        let (_, heap) = convert(1, &vec![records; count].concat());

        heap.peak
    };
    let one = peak(1);
    let many = peak(1000);

    assert!(many <= 2 * one, "held {many} bytes, but {one} for one palette");
}

/// While converting, no more is held than a small multiple of what the file
/// contains and what is written for it.
#[test]
fn memory_use_follows_the_size_of_input_and_output() {
    struct TestCase {
        desc: &'static str,
        number_of_objects: u16,
        records: Vec<Vec<u8>>,
    }

    let bitmap = {
        let mut params = Vec::new();
        params.extend([0; 18]); // ColorUsage to xDest
        params.extend(40_u32.to_le_bytes());
        params.extend(4096_i32.to_le_bytes()); // Width
        params.extend(4096_i32.to_le_bytes()); // Height
        params.extend(1_u16.to_le_bytes()); // Planes
        params.extend(1_u16.to_le_bytes()); // BitCount
        params.extend([0; 24]); // Compression to ColorImportant
        params.extend([0; 8]); // Colors
        params.resize(params.len() + 4096 / 8 * 4096, 0);

        super::record_from_bytes(META_SETDIBTODEV, &params)
    };
    let narrow_bitmap16 = {
        let mut params = Vec::new();
        params.extend(0x00CC_0020_u32.to_le_bytes()); // SRCCOPY
        params.extend([0; 12]); // YSrc to XDest
        params.extend([0; 2]); // Type
        params.extend(1_i16.to_le_bytes()); // Width
        params.extend(i16::MAX.to_le_bytes()); // Height
        params.extend([0; 2]); // WidthBytes
        params.extend([1, 1]); // Planes, BitsPixel
        params.resize(params.len() + 2 * 0x7FFF, 0);

        super::record_from_bytes(META_BITBLT, &params)
    };
    let brush_without_pixels = {
        let mut params = vec![0; 4]; // Type, Width
        params.extend(1_i16.to_le_bytes()); // Height
        params.extend([0; 2]); // WidthBytes
        params.extend([1, 8]); // Planes, BitsPixel
        params.extend([0; 4 + 18]); // Rest of the Bitmap16, Reserved

        super::record_from_bytes(META_CREATEPATTERNBRUSH, &params)
    };
    let draw_with_changed_palette = |index: u16| {
        let [blue, green] = index.to_le_bytes();

        [super::set_palette_entries(0, &[[blue, green, 0, 0]]), super::draw()]
    };

    let cases = [
        TestCase {
            desc: "Characters that are positioned one by one",
            number_of_objects: 0,
            records: vec![spaced_text(1000); 200],
        },
        TestCase {
            desc: "Bitmap with 1 bit per pixel",
            number_of_objects: 0,
            records: vec![bitmap],
        },
        TestCase {
            desc: "Bitmap16 whose rows become twice as long",
            number_of_objects: 0,
            records: vec![narrow_bitmap16],
        },
        TestCase {
            desc: "Palettes that do not fit into the object table",
            number_of_objects: 0,
            records: vec![super::create_palette(&[]); 1025],
        },
        TestCase {
            desc: "Brush that cannot be drawn, with changing palettes",
            number_of_objects: 2,
            records: [
                super::create_palette(&[super::WHITE]),
                super::select_palette(0),
                brush_without_pixels,
                select(1),
            ]
            .into_iter()
            .chain((0..1000).flat_map(draw_with_changed_palette))
            .collect(),
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let (svg, heap) = convert(case.number_of_objects, &case.records);
        let input: usize = case.records.iter().map(Vec::len).sum();
        let limit = 4 * (input + svg.len());

        assert!(
            heap.peak <= limit,
            "case {i}: {}: held {} bytes to turn {input} into {}",
            case.desc,
            heap.peak,
            svg.len(),
        );
        assert!(
            svg.len() <= 32 * input,
            "case {i}: {}: turned {input} bytes into {}",
            case.desc,
            svg.len(),
        );
    }
}
