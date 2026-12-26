use wmf_core::parser::{RecordType, TernaryRasterOperation};

use super::{NullPlayer, RED, create_brush, delete, record_from_bytes, wmf};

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

/// Defines a font with an undefined pitch, and deletes it again.
fn create_font_with_undefined_pitch() -> Vec<u8> {
    let mut params = vec![0; 17];
    params.push(0x03); // PitchAndFamily
    params.extend(b"Arial\0");

    let mut records =
        record_from_bytes(RecordType::META_CREATEFONTINDIRECT as u16, &params);
    records.extend(delete(0));
    records
}

#[test]
fn records_do_not_flood_the_log() {
    struct TestCase {
        desc: &'static str,
        records: Vec<u8>,
        number_of_objects: u16,
        expected_events: usize,
    }

    let unsupported = |desc, record_type, params: &[i16]| TestCase {
        desc,
        records: record(record_type, params),
        number_of_objects: 0,
        expected_events: 1,
    };

    let cases = [
        unsupported("META_ANIMATEPALETTE", RecordType::META_ANIMATEPALETTE, &[
            0, 0,
        ]),
        unsupported(
            "META_CHORD without a radius",
            RecordType::META_CHORD,
            &[0; 8],
        ),
        unsupported(
            "META_ELLIPSE without a radius",
            RecordType::META_ELLIPSE,
            &[0; 4],
        ),
        unsupported(
            "META_EXTFLOODFILL",
            RecordType::META_EXTFLOODFILL,
            &[0; 5],
        ),
        unsupported("META_FLOODFILL", RecordType::META_FLOODFILL, &[0; 4]),
        unsupported("META_INVERTREGION", RecordType::META_INVERTREGION, &[0]),
        unsupported(
            "META_PATBLT without a size",
            RecordType::META_PATBLT,
            // PATCOPY, Height, Width, YLeft, XLeft
            &[0x0021, 0x00F0, 0, 0, 0, 0],
        ),
        unsupported(
            "META_POLYGON without points",
            RecordType::META_POLYGON,
            &[0],
        ),
        unsupported("META_REALIZEPALETTE", RecordType::META_REALIZEPALETTE, &[
        ]),
        unsupported("META_RESIZEPALETTE", RecordType::META_RESIZEPALETTE, &[0]),
        unsupported(
            "META_ROUNDRECT without a size",
            RecordType::META_ROUNDRECT,
            &[0; 6],
        ),
        unsupported("META_SETMAPPERFLAGS", RecordType::META_SETMAPPERFLAGS, &[
            0, 0,
        ]),
        unsupported("META_SETPALENTRIES", RecordType::META_SETPALENTRIES, &[
            0, 0,
        ]),
        unsupported("META_SETRELABS", RecordType::META_SETRELABS, &[]),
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
            desc: "Object that does not fit into the table",
            records: create_brush(RED),
            number_of_objects: 0,
            expected_events: 1,
        },
        TestCase {
            desc: "Deleted object is out of bounds",
            records: delete(1),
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
            desc: "Reserved field of a color is not zero",
            records: record(RecordType::META_SETTEXTCOLOR, &[0, 0x0100]),
            number_of_objects: 0,
            expected_events: 0,
        },
        TestCase {
            desc: "Undefined pitch of a font",
            records: create_font_with_undefined_pitch(),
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
        wmf_core::converter::convert(data.as_slice(), NullPlayer)
    });

    result.expect("conversion failed");
    assert_eq!(events, 0);
}
