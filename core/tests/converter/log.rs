use wmf_core::parser::{RecordType, TernaryRasterOperation};

use super::{record_from_bytes, wmf};

fn record(record_type: RecordType, params: &[i16]) -> Vec<u8> {
    super::record(record_type as u16, params)
}

/// Draws a bitmap of one pixel.
fn bit_blt(operation: TernaryRasterOperation) -> Vec<u8> {
    let mut params = (operation as u32).to_le_bytes().to_vec();
    // YSrc, XSrc, Height, Width, YDest, XDest
    for value in [0_u16, 0, 1, 1, 0, 0] {
        params.extend(value.to_le_bytes());
    }
    params.extend(12_u32.to_le_bytes()); // BitmapCoreHeader
    // Width, Height, Planes, BitCount
    for value in [1_u16, 1, 1, 24] {
        params.extend(value.to_le_bytes());
    }
    params.extend([0; 4]);

    record_from_bytes(RecordType::META_DIBBITBLT as u16, &params)
}

/// Defines a font, and deletes it again.
fn create_and_delete_font(clip_precision: u8, pitch_and_family: u8) -> Vec<u8> {
    let mut params = vec![0; 15];
    params.push(clip_precision);
    params.push(0); // Quality
    params.push(pitch_and_family);
    params.extend(b"Arial\0");

    let mut records =
        record_from_bytes(RecordType::META_CREATEFONTINDIRECT as u16, &params);
    records.extend(super::delete(0));
    records
}

/// A bitmap of `width` x 1 pixels, which have to fit into 2 bytes.
fn bitmap16(width: u16, bits_pixel: u8) -> Vec<u8> {
    // Type, Width, Height, WidthBytes, Planes and BitsPixel, Bits
    [0, width, 1, 2, u16::from_le_bytes([1, bits_pixel]), 0]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn bit_blt_bitmap16(bitmap: &[u8]) -> Vec<u8> {
    let mut params =
        (TernaryRasterOperation::SRCCOPY as u32).to_le_bytes().to_vec();
    params.extend([0; 12]); // YSrc, XSrc, Height, Width, YDest, XDest
    params.extend(bitmap);

    record_from_bytes(RecordType::META_BITBLT as u16, &params)
}

/// Defines a pattern brush, which gets the given slot of the object table,
/// draws two rectangles with it, and deletes it again.
fn draw_with_bitmap16_brush(slot: i16, bitmap: &[u8]) -> Vec<u8> {
    let mut params = bitmap[..10].to_vec();
    params.extend([0; 4 + 18]); // Rest of the Bitmap16, Reserved
    params.extend([0; 2]); // Pattern

    [
        record_from_bytes(RecordType::META_CREATEPATTERNBRUSH as u16, &params),
        super::select(slot),
        super::draw(),
        super::draw(),
        super::delete(slot),
    ]
    .concat()
}

/// Selects a new palette with `size` colors before `records`, and deletes it
/// afterwards. It gets slot 0 of the object table.
fn with_palette(size: usize, records: Vec<u8>) -> Vec<u8> {
    [
        super::create_palette(&vec![super::WHITE; size]),
        super::select_palette(0),
        records,
        super::delete(0),
    ]
    .concat()
}

/// A bitmap of one pixel with 1 bit, whose colors come from a palette.
fn dib_with_palette_indices() -> Vec<u8> {
    let mut dib = 12_u32.to_le_bytes().to_vec(); // BitmapCoreHeader
    // Width, Height, Planes, BitCount
    dib.extend([1_u16, 1, 1, 1].into_iter().flat_map(u16::to_le_bytes));
    dib.extend([0; 4]); // Two palette indexes
    dib.extend([0; 4]);
    dib
}

fn set_dib_with_palette_indices() -> Vec<u8> {
    let mut params = vec![1, 0]; // DIB_PAL_COLORS
    params.extend([0; 16]); // ScanCount to xDest
    params.extend(dib_with_palette_indices());

    record_from_bytes(RecordType::META_SETDIBTODEV as u16, &params)
}

/// Like `draw_with_bitmap16_brush` with slot 0, but with a DIB that has palette
/// indexes.
fn draw_with_palette_brush() -> Vec<u8> {
    let mut params = vec![6, 0, 1, 0]; // BS_DIBPATTERNPT, DIB_PAL_COLORS
    params.extend(dib_with_palette_indices());

    [
        record_from_bytes(
            RecordType::META_DIBCREATEPATTERNBRUSH as u16,
            &params,
        ),
        super::select(0),
        super::draw(),
        super::draw(),
        super::delete(0),
    ]
    .concat()
}

#[cfg(feature = "svg")]
#[test]
fn records_do_not_flood_the_log() {
    struct TestCase {
        desc: &'static str,
        records: Vec<u8>,
        number_of_objects: u16,
        expected_events: usize,
    }

    let skipped = |desc, record_type, params: &[i16]| TestCase {
        desc,
        records: record(record_type, params),
        number_of_objects: 0,
        expected_events: 1,
    };

    let cases = [
        skipped("META_ANIMATEPALETTE", RecordType::META_ANIMATEPALETTE, &[
            0, 0,
        ]),
        skipped("META_CHORD without a radius", RecordType::META_CHORD, &[0; 8]),
        skipped(
            "META_ELLIPSE without a radius",
            RecordType::META_ELLIPSE,
            &[0; 4],
        ),
        skipped("META_EXTFLOODFILL", RecordType::META_EXTFLOODFILL, &[0; 5]),
        skipped("META_FLOODFILL", RecordType::META_FLOODFILL, &[0; 4]),
        TestCase {
            desc: "META_FRAMEREGION without a size",
            records: [
                super::create_region(1),
                super::create_brush(super::RED),
                record(RecordType::META_FRAMEREGION, &[0, 1, 0, 0]),
                super::delete(0),
                super::delete(1),
            ]
            .concat(),
            number_of_objects: 2,
            expected_events: 1,
        },
        skipped("META_INVERTREGION", RecordType::META_INVERTREGION, &[0]),
        skipped(
            "META_PATBLT without a size",
            RecordType::META_PATBLT,
            // PATCOPY, Height, Width, YLeft, XLeft
            &[0x0021, 0x00F0, 0, 0, 0, 0],
        ),
        skipped(
            "META_PATBLT with an operation that needs a bitmap",
            RecordType::META_PATBLT,
            // SRCCOPY, Height, Width, YLeft, XLeft
            &[0x0020, 0x00CC, 1, 1, 0, 0],
        ),
        skipped("META_POLYGON without points", RecordType::META_POLYGON, &[0]),
        skipped("META_REALIZEPALETTE", RecordType::META_REALIZEPALETTE, &[]),
        skipped("META_RESIZEPALETTE", RecordType::META_RESIZEPALETTE, &[0]),
        skipped(
            "META_ROUNDRECT without a size",
            RecordType::META_ROUNDRECT,
            &[0; 6],
        ),
        skipped("META_SETMAPPERFLAGS", RecordType::META_SETMAPPERFLAGS, &[
            0, 0,
        ]),
        skipped("META_SETPALENTRIES", RecordType::META_SETPALENTRIES, &[0, 0]),
        skipped("META_SETRELABS", RecordType::META_SETRELABS, &[]),
        TestCase {
            desc: "Raster operation that is approximated: SRCERASE",
            records: bit_blt(TernaryRasterOperation::SRCERASE),
            number_of_objects: 0,
            expected_events: 1,
        },
        TestCase {
            desc: "Raster operation that is approximated: NOTSRCERASE",
            records: bit_blt(TernaryRasterOperation::NOTSRCERASE),
            number_of_objects: 0,
            expected_events: 1,
        },
        TestCase {
            desc: "Raster operation that is not implemented",
            records: bit_blt(TernaryRasterOperation::D),
            number_of_objects: 0,
            expected_events: 1,
        },
        TestCase {
            desc: "Bitmap of a depth that is not drawn",
            records: bit_blt_bitmap16(&bitmap16(2, 2)),
            number_of_objects: 0,
            expected_events: 1,
        },
        TestCase {
            desc: "Pattern brush with a bitmap of a depth that is not drawn",
            records: draw_with_bitmap16_brush(0, &bitmap16(2, 2)),
            number_of_objects: 1,
            expected_events: 1,
        },
        TestCase {
            desc: "Bitmap16 with palette indexes without a palette",
            records: bit_blt_bitmap16(&bitmap16(2, 8)),
            number_of_objects: 0,
            expected_events: 1,
        },
        TestCase {
            desc: "Bitmap16 with palette indexes and a small palette",
            records: with_palette(1, bit_blt_bitmap16(&bitmap16(2, 8))),
            number_of_objects: 1,
            expected_events: 1,
        },
        TestCase {
            desc: "Bitmap16 with palette indexes and a full palette",
            records: with_palette(256, bit_blt_bitmap16(&bitmap16(2, 8))),
            number_of_objects: 1,
            expected_events: 0,
        },
        TestCase {
            desc: "Bitmap16 with palette indexes but without pixels",
            records: with_palette(1, bit_blt_bitmap16(&bitmap16(0, 8))),
            number_of_objects: 1,
            expected_events: 1,
        },
        TestCase {
            desc: "Bitmap16 brush with palette indexes and a small palette",
            records: with_palette(
                1,
                draw_with_bitmap16_brush(1, &bitmap16(2, 8)),
            ),
            number_of_objects: 2,
            expected_events: 1,
        },
        TestCase {
            desc: "Bitmap with palette indexes without a palette",
            records: set_dib_with_palette_indices(),
            number_of_objects: 0,
            expected_events: 1,
        },
        TestCase {
            desc: "Bitmap with palette indexes",
            records: with_palette(1, set_dib_with_palette_indices()),
            number_of_objects: 1,
            expected_events: 0,
        },
        TestCase {
            desc: "Bitmap with palette indexes of an entry without a color",
            records: [
                super::create_palette(&[[0, 0, 7, 0x02]]), // PC_EXPLICIT
                super::select_palette(0),
                set_dib_with_palette_indices(),
                super::delete(0),
            ]
            .concat(),
            number_of_objects: 1,
            expected_events: 1,
        },
        TestCase {
            desc: "Pattern brush with palette indexes without a palette",
            records: draw_with_palette_brush(),
            number_of_objects: 1,
            expected_events: 1,
        },
        TestCase {
            desc: "Object that does not fit into the table",
            records: super::create_brush(super::RED),
            number_of_objects: 0,
            expected_events: 1,
        },
        TestCase {
            desc: "Deleted object is out of bounds",
            records: super::delete(1),
            number_of_objects: 1,
            expected_events: 1,
        },
        TestCase {
            desc: "Selected region is out of bounds",
            records: record(RecordType::META_SELECTCLIPREGION, &[1]),
            number_of_objects: 1,
            expected_events: 1,
        },
        TestCase {
            desc: "Unknown record",
            records: super::record(super::UNKNOWN, &[]),
            number_of_objects: 0,
            expected_events: 1,
        },
        TestCase {
            desc: "Reserved field of a color is not zero",
            records: record(RecordType::META_SETTEXTCOLOR, &[0, 0x0100]),
            number_of_objects: 0,
            expected_events: 0,
        },
        TestCase {
            desc: "Undefined clipping precision of a font",
            records: create_and_delete_font(0x0C, 0),
            number_of_objects: 1,
            expected_events: 0,
        },
        TestCase {
            desc: "Undefined pitch of a font",
            records: create_and_delete_font(0, 0x03),
            number_of_objects: 1,
            expected_events: 0,
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let convert = |repeat: usize| {
            let data = wmf(case.number_of_objects, &vec![
                case.records.clone();
                repeat
            ]);
            let (result, events) = crate::log_events::count(|| {
                wmf_core::converter::convert_to_svg(data.as_slice())
            });

            result.unwrap_or_else(|err| {
                panic!("case {i}: {}: conversion failed: {err}", case.desc)
            });
            events
        };

        assert_eq!(
            convert(1),
            case.expected_events,
            "case {i}: {}: events of a single record",
            case.desc,
        );
        assert_eq!(
            convert(1500),
            convert(3000),
            "case {i}: {}: the log grows with the number of records",
            case.desc,
        );
    }
}

#[test]
fn default_handlers_do_not_flood_the_log() {
    let data = wmf(0, &vec![record(RecordType::META_REALIZEPALETTE, &[]); 10]);
    let (result, events) = crate::log_events::count(|| {
        wmf_core::converter::convert(data.as_slice(), super::NullPlayer)
    });

    result.expect("conversion failed");
    assert_eq!(events, 0);
}
