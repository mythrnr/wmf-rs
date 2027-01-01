//! Shared parse tests for `META_ESCAPE` sub-records. Centralizing the
//! escape parser tests in one file (instead of a per-variant module) is
//! a deliberate trade-off: most variants follow the same "fixed
//! `byte_count` + small payload" shape and benefit from data-driven
//! coverage, while the few variants that have variable-length payloads
//! get bespoke tests further down.

use crate::{
    imports::*,
    parser::{
        META_ESCAPE, MetafileEscapes, ParseError,
        records::test_helpers::{
            build_escape_record, parse_escape_record, parse_record_header,
        },
    },
};

/// Verifies that the variant produced by `META_ESCAPE::parse` matches
/// the closure expectation. Closures (rather than `matches!`) keep the
/// table syntax compact while still letting the assertion message
/// identify which row failed.
fn assert_variant<F>(
    escape_id: MetafileEscapes,
    byte_count: u16,
    payload: &[u8],
    check: F,
) where
    F: Fn(&META_ESCAPE) -> bool,
{
    let data = build_escape_record(escape_id, byte_count, payload);
    let parsed = parse_escape_record(&data)
        .unwrap_or_else(|e| panic!("escape {escape_id:?} parse failed: {e}"));
    assert!(
        check(&parsed),
        "escape {escape_id:?} parsed into unexpected variant: {parsed:?}",
    );
}

/// Whether an escape is the expected variant. Written out in the tables of
/// `empty_payload_variants_parse` and `payload_variants_parse`, the type would
/// be too complex for clippy (`type_complexity`).
type Check = fn(&META_ESCAPE) -> bool;

/// The escape functions that can result in `META_ESCAPE::GENERIC`.
const GENERIC_FUNCTIONS: [MetafileEscapes; 18] = [
    MetafileEscapes::FLUSHOUT,
    MetafileEscapes::DRAFTMODE,
    MetafileEscapes::SETABORTPROC,
    MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
    MetafileEscapes::SETPENWIDTH,
    MetafileEscapes::SETPAPERSOURCE,
    MetafileEscapes::GETTECHNOLOGY,
    MetafileEscapes::BANDINFO,
    MetafileEscapes::GETVECTORPENSIZE,
    MetafileEscapes::GETVECTORBRUSHSIZE,
    MetafileEscapes::ENABLEDUPLEX,
    MetafileEscapes::GETSETPAPERBINS,
    MetafileEscapes::GETSETPRINTORIENT,
    MetafileEscapes::ENUMPAPERBINS,
    MetafileEscapes::SETDIBSCALING,
    MetafileEscapes::ENUMPAPERMETRICS,
    MetafileEscapes::GETSETPAPERMETRICS,
    MetafileEscapes::MXDC_ESCAPE,
];

/// Builds the 34 bytes of the fixed fields of `META_ESCAPE_ENHANCED_METAFILE`
/// without any EMF data behind them.
fn enhanced_metafile_fixed_fields(
    current_record_size: u32,
    remaining_bytes: u32,
    enhanced_metafile_data_size: u32,
) -> Vec<u8> {
    let mut payload = Vec::new();
    // CommentIdentifier
    payload.extend_from_slice(&0x4346_4D57_u32.to_le_bytes());
    payload.extend_from_slice(&0x0000_0001_u32.to_le_bytes()); // CommentType
    payload.extend_from_slice(&0x0001_0000_u32.to_le_bytes()); // Version
    payload.extend_from_slice(&0_u16.to_le_bytes()); // Checksum
    payload.extend_from_slice(&0_u32.to_le_bytes()); // Flags
    payload.extend_from_slice(&1_u32.to_le_bytes()); // CommentRecordCount
    payload.extend_from_slice(&current_record_size.to_le_bytes());
    payload.extend_from_slice(&remaining_bytes.to_le_bytes());
    payload.extend_from_slice(&enhanced_metafile_data_size.to_le_bytes());
    payload
}

/// Sanity check that the no-payload escapes (byte_count == 0x0000) all
/// round-trip. Cheap coverage for ~20 variants in one test.
#[test]
fn empty_payload_variants_parse() {
    let cases: &[(MetafileEscapes, Check)] = &[
        (MetafileEscapes::ABORTDOC, |v| {
            matches!(v, META_ESCAPE::ABORTDOC { .. })
        }),
        (MetafileEscapes::BEGIN_PATH, |v| {
            matches!(v, META_ESCAPE::BEGIN_PATH { .. })
        }),
        (MetafileEscapes::CLOSECHANNEL, |v| {
            matches!(v, META_ESCAPE::CLOSECHANNEL { .. })
        }),
        (MetafileEscapes::DOWNLOADFACE, |v| {
            matches!(v, META_ESCAPE::DOWNLOADFACE { .. })
        }),
        (MetafileEscapes::DOWNLOADHEADER, |v| {
            matches!(v, META_ESCAPE::DOWNLOADHEADER { .. })
        }),
        (MetafileEscapes::ENDDOC, |v| matches!(v, META_ESCAPE::ENDDOC { .. })),
        (MetafileEscapes::END_PATH, |v| {
            matches!(v, META_ESCAPE::END_PATH { .. })
        }),
        (MetafileEscapes::EXTTEXTOUT, |v| {
            matches!(v, META_ESCAPE::EXTTEXTOUT { .. })
        }),
        (MetafileEscapes::GETDEVICEUNITS, |v| {
            matches!(v, META_ESCAPE::GETDEVICEUNITS { .. })
        }),
        (MetafileEscapes::GETEXTENDEDTEXTMETRICS, |v| {
            matches!(v, META_ESCAPE::GETEXTENDEDTEXTMETRICS { .. })
        }),
        (MetafileEscapes::GETFACENAME, |v| {
            matches!(v, META_ESCAPE::GETFACENAME { .. })
        }),
        (MetafileEscapes::GETPAIRKERNTABLE, |v| {
            matches!(v, META_ESCAPE::GETPAIRKERNTABLE { .. })
        }),
        (MetafileEscapes::GETPHYSPAGESIZE, |v| {
            matches!(v, META_ESCAPE::GETPHYSPAGESIZE { .. })
        }),
        (MetafileEscapes::GETPRINTINGOFFSET, |v| {
            matches!(v, META_ESCAPE::GETPRINTINGOFFSET { .. })
        }),
        (MetafileEscapes::GETSCALINGFACTOR, |v| {
            matches!(v, META_ESCAPE::GETSCALINGFACTOR { .. })
        }),
        (MetafileEscapes::METAFILE_DRIVER, |v| {
            matches!(v, META_ESCAPE::METAFILE_DRIVER { .. })
        }),
        (MetafileEscapes::NEWFRAME, |v| {
            matches!(v, META_ESCAPE::NEWFRAME { .. })
        }),
        (MetafileEscapes::NEXTBAND, |v| {
            matches!(v, META_ESCAPE::NEXTBAND { .. })
        }),
        (MetafileEscapes::OPENCHANNEL, |v| {
            matches!(v, META_ESCAPE::OPENCHANNEL { .. })
        }),
        (MetafileEscapes::POSTSCRIPT_IGNORE, |v| {
            matches!(v, META_ESCAPE::POSTSCRIPT_IGNORE { .. })
        }),
        (MetafileEscapes::QUERYDIBSUPPORT, |v| {
            matches!(v, META_ESCAPE::QUERYDIBSUPPORT { .. })
        }),
    ];

    for (escape_id, check) in cases {
        assert_variant(*escape_id, 0x0000, &[], check);
    }
}

/// Each empty-payload variant must reject a non-zero `byte_count` with
/// the structured `MismatchedField` so callers can tell why parsing
/// failed without scraping `cause` strings.
#[test]
fn empty_payload_variants_reject_nonzero_byte_count() {
    let escapes = [
        MetafileEscapes::ABORTDOC,
        MetafileEscapes::END_PATH,
        MetafileEscapes::NEWFRAME,
    ];

    for escape_id in escapes {
        let data = build_escape_record(escape_id, 0x0001, &[0x42, 0x00]);
        let err = parse_escape_record(&data).unwrap_err();
        assert!(
            matches!(err, ParseError::MismatchedField {
                field: "byte_count",
                ..
            }),
            "escape {escape_id:?}: expected MismatchedField, got {err:?}",
        );
    }
}

#[test]
fn payload_variants_parse() {
    let enhanced_metafile = enhanced_metafile_fixed_fields(0, 0, 0);
    let cases: &[(MetafileEscapes, &[u8], Check)] = &[
        (MetafileEscapes::EPSPRINTING, &[1, 0], |v| {
            matches!(v, META_ESCAPE::EPSPRINTING { set_eps_printing: 1, .. })
        }),
        (
            MetafileEscapes::QUERYESCSUPPORT,
            &(MetafileEscapes::ABORTDOC as u16).to_le_bytes(),
            |v| matches!(v, META_ESCAPE::QUERYESCSUPPORT { .. }),
        ),
        (MetafileEscapes::SETCOPYCOUNT, &[5, 0], |v| {
            matches!(v, META_ESCAPE::SETCOPYCOUNT { copy_count: 5, .. })
        }),
        (MetafileEscapes::CLIP_TO_PATH, &[0; 4], |v| {
            matches!(v, META_ESCAPE::CLIP_TO_PATH { reserved1: 0, .. })
        }),
        (MetafileEscapes::CLIP_TO_PATH, &[0, 0, 1, 2], |v| {
            matches!(v, META_ESCAPE::CLIP_TO_PATH { reserved1: 0x0201, .. })
        }),
        (
            MetafileEscapes::DRAWPATTERNRECT,
            &[1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 5, 0, 6, 0],
            |v| {
                matches!(v, META_ESCAPE::DRAWPATTERNRECT {
                    position: crate::parser::PointL { x: 1, y: 2 },
                    size: crate::parser::PointL { x: 3, y: 4 },
                    style: 5,
                    pattern: 6,
                    ..
                })
            },
        ),
        (MetafileEscapes::SETLINECAP, &[0; 4], |v| {
            matches!(v, META_ESCAPE::SETLINECAP { .. })
        }),
        (MetafileEscapes::SETLINEJOIN, &[0; 4], |v| {
            matches!(v, META_ESCAPE::SETLINEJOIN { .. })
        }),
        (MetafileEscapes::SETMITERLIMIT, &[10, 0, 0, 0], |v| {
            matches!(v, META_ESCAPE::SETMITERLIMIT { miter_limit: 10, .. })
        }),
        (MetafileEscapes::STARTDOC, b"hello.ps", |v| {
            matches!(
                v,
                META_ESCAPE::STARTDOC { doc_name, .. }
                    if doc_name == b"hello.ps"
            )
        }),
        (
            MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
            &enhanced_metafile,
            |v| {
                matches!(v, META_ESCAPE::META_ESCAPE_ENHANCED_METAFILE {
                    comment_identifier: 0x4346_4D57,
                    ..
                })
            },
        ),
        (MetafileEscapes::PASSTHROUGH, b"raw data", |v| {
            matches!(
                v,
                META_ESCAPE::PASSTHROUGH { data, .. } if data == b"raw data"
            )
        }),
        (MetafileEscapes::POSTSCRIPT_DATA, b"showpage\n", |v| {
            matches!(
                v,
                META_ESCAPE::POSTSCRIPT_DATA { data, .. }
                    if data == b"showpage\n"
            )
        }),
    ];

    for (escape_id, payload, check) in cases {
        assert_variant(*escape_id, payload.len() as u16, payload, check);
    }
}

#[test]
fn invalid_payloads_are_rejected() {
    let enhanced_metafile = |offset: usize, value: u32| {
        let mut payload = enhanced_metafile_fixed_fields(0, 0, 0);
        payload[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        payload
    };

    for (escape_id, byte_count, payload, expected) in [
        (MetafileEscapes::CLIP_TO_PATH, 3, vec![0; 4], "byte_count"),
        (MetafileEscapes::CLIP_TO_PATH, 6, vec![0; 6], "byte_count"),
        (MetafileEscapes::DRAWPATTERNRECT, 19, vec![0; 20], "byte_count"),
        (MetafileEscapes::DRAWPATTERNRECT, 22, vec![0; 22], "byte_count"),
        (MetafileEscapes::EPSPRINTING, 1, vec![0; 2], "byte_count"),
        (MetafileEscapes::EPSPRINTING, 4, vec![0; 4], "byte_count"),
        // The record data ends 12 bytes behind the beginning of the record.
        (
            MetafileEscapes::GETCOLORTABLE,
            2,
            vec![13, 0],
            "start (vs end of the record data)",
        ),
        // Start is behind the record data and also below its minimum.
        (
            MetafileEscapes::GETCOLORTABLE,
            0,
            vec![11, 0],
            "start (vs end of the record data)",
        ),
        (MetafileEscapes::GET_PS_FEATURESETTING, 3, vec![0; 4], "byte_count"),
        (MetafileEscapes::GET_PS_FEATURESETTING, 6, vec![0; 6], "byte_count"),
        (MetafileEscapes::QUERYESCSUPPORT, 1, vec![1, 0], "byte_count"),
        (MetafileEscapes::QUERYESCSUPPORT, 4, vec![1, 0, 0, 0], "byte_count"),
        (MetafileEscapes::SETCOPYCOUNT, 1, vec![0; 2], "byte_count"),
        (MetafileEscapes::SETCOPYCOUNT, 4, vec![0; 4], "byte_count"),
        (MetafileEscapes::SETLINECAP, 3, vec![0; 4], "byte_count"),
        (MetafileEscapes::SETLINECAP, 6, vec![0; 6], "byte_count"),
        (MetafileEscapes::SETLINEJOIN, 3, vec![0; 4], "byte_count"),
        (MetafileEscapes::SETLINEJOIN, 6, vec![0; 6], "byte_count"),
        (MetafileEscapes::SETMITERLIMIT, 3, vec![0; 4], "byte_count"),
        (MetafileEscapes::SETMITERLIMIT, 6, vec![0; 6], "byte_count"),
        // ByteCount must be below 260.
        (MetafileEscapes::STARTDOC, 300, vec![0x41; 300], "byte_count"),
        (
            MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
            34,
            enhanced_metafile(4, 0),
            "comment_type",
        ),
        (
            MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
            34,
            enhanced_metafile(4, 2),
            "comment_type",
        ),
        (
            MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
            34,
            enhanced_metafile(14, 1),
            "flags",
        ),
    ] {
        let data = build_escape_record(escape_id, byte_count, &payload);
        let err = parse_escape_record(&data).unwrap_err();
        let (ParseError::FieldOutOfRange { field, .. }
        | ParseError::MismatchedField { field, .. }) = err
        else {
            panic!("escape {escape_id:?}: unexpected error {err:?}");
        };

        assert_eq!(
            field, expected,
            "escape {escape_id:?} with ByteCount {byte_count}",
        );
    }
}

/// The fields count from different places, so the error has to show both values
/// from the same one.
#[test]
fn values_above_their_maximum_are_rejected() {
    for (escape_id, byte_count, payload, expected) in [
        (MetafileEscapes::GETCOLORTABLE, 2, vec![13, 0], (13, 12, 32)),
        (
            MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
            37,
            [&enhanced_metafile_fixed_fields(4, 0, 4)[..], &[1, 2, 3, 4]]
                .concat(),
            (38, 37, 32),
        ),
    ] {
        let record = build_escape_record(escape_id, byte_count, &payload);
        let err = parse_escape_record(&record).unwrap_err();
        let ParseError::FieldOutOfRange { actual, max, width_bits, .. } = err
        else {
            panic!("escape {escape_id:?}: unexpected error {err:?}");
        };

        assert_eq!((actual, max, width_bits), expected, "escape {escape_id:?}");
    }
}

/// The minimum depends on the fields in front of the data, so the message has
/// to show it.
#[test]
fn values_below_their_minimum_are_rejected() {
    for (escape_id, byte_count, payload, expected) in [
        (
            MetafileEscapes::ENCAPSULATED_POSTSCRIPT,
            34,
            [&[31][..], &[0; 33]].concat(),
            "The size field must be at least 32, got 31",
        ),
        (
            MetafileEscapes::ENCAPSULATED_POSTSCRIPT,
            31,
            [&[34][..], &[0; 33]].concat(),
            "The byte_count field must be at least 32, got 31",
        ),
        (
            MetafileEscapes::GETCOLORTABLE,
            6,
            vec![11, 0, 1, 2, 3, 4],
            "The start field must be at least 12, got 11",
        ),
    ] {
        let record = build_escape_record(escape_id, byte_count, &payload);
        let err = parse_escape_record(&record).unwrap_err();
        let ParseError::UnexpectedPattern { cause } = err else {
            panic!("escape {escape_id:?}: unexpected error {err:?}");
        };

        assert_eq!(cause, expected, "escape {escape_id:?}");
    }
}

/// The records claim to be longer than they are.
#[test]
fn truncated_payloads_are_rejected() {
    for (escape_id, data, lengths) in [
        (MetafileEscapes::CLIP_TO_PATH, vec![0; 4], &[0, 1, 2, 3][..]),
        // Size, Version and each of the points
        (MetafileEscapes::ENCAPSULATED_POSTSCRIPT, vec![0; 32], &[
            3, 7, 8, 15, 16, 23, 24, 31,
        ]),
        // The data, and the bytes behind ByteCount that Size includes
        (
            MetafileEscapes::ENCAPSULATED_POSTSCRIPT,
            [&[36][..], &[0; 35]].concat(),
            &[32, 33, 34, 35],
        ),
        (MetafileEscapes::GETCOLORTABLE, vec![0; 2], &[0, 1]),
        (MetafileEscapes::GET_PS_FEATURESETTING, vec![0; 4], &[0, 3]),
        // CommentIdentifier, the other fixed fields, and the bytes behind them
        (
            MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
            enhanced_metafile_fixed_fields(0, 0, 0),
            &[0, 3, 4, 33, 34],
        ),
        // The data of a comment without an EMF, and the bytes behind it
        (MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE, vec![0; 34], &[
            33, 34,
        ]),
        // The data, and the bytes behind it
        (MetafileEscapes::PASSTHROUGH, vec![0; 34], &[33, 34]),
    ] {
        let mut header = (escape_id as u16).to_le_bytes().to_vec();
        header.extend_from_slice(&34_u16.to_le_bytes()); // ByteCount

        for length in lengths {
            let payload = [&header[..], &data[..*length]].concat();
            let record = crate::parser::records::test_helpers::build_record(
                100,
                crate::parser::RecordType::META_ESCAPE as u16,
                &payload,
            );
            let err = parse_escape_record(&record).unwrap_err();

            assert!(
                matches!(err, ParseError::FailedReadBuffer { .. }),
                "escape {escape_id:?} with {length} bytes: {err:?}",
            );
        }
    }
}

#[test]
fn undefined_values_are_rejected() {
    for (escape_id, payload) in [
        (MetafileEscapes::CLIP_TO_PATH, &[3, 0, 0, 0][..]),
        (MetafileEscapes::QUERYESCSUPPORT, &[0, 0]),
        (MetafileEscapes::SETLINECAP, &[3, 0, 0, 0]),
        (MetafileEscapes::SETLINEJOIN, &[3, 0, 0, 0]),
    ] {
        let record =
            build_escape_record(escape_id, payload.len() as u16, payload);
        let err = parse_escape_record(&record).unwrap_err();

        assert!(
            matches!(err, ParseError::UnexpectedEnumValue { .. }),
            "escape {escape_id:?}: {err:?}",
        );
    }
}

/// RecordSize does not count ByteCount, because skipping the missing bytes
/// would fail as well.
#[test]
fn truncated_byte_counts_are_rejected() {
    // An escape with data, and one without
    for escape_id in [MetafileEscapes::PASSTHROUGH, MetafileEscapes::BEGIN_PATH]
    {
        for length in [0, 1] {
            let escape_id_bytes = (escape_id as u16).to_le_bytes();
            let payload = [&escape_id_bytes[..], &[0; 2][..length]].concat();
            let record = crate::parser::records::test_helpers::build_record(
                4,
                crate::parser::RecordType::META_ESCAPE as u16,
                &payload,
            );
            let err = parse_escape_record(&record).unwrap_err();

            assert!(
                matches!(err, ParseError::FailedReadBuffer { .. }),
                "escape {escape_id:?} with {length} bytes: {err:?}",
            );
        }
    }
}

/// The dispatcher's lower-byte check surfaces as a `MismatchedField` on
/// `record_function` (low byte). Verifying it once protects every
/// escape variant from accidental dispatcher regressions.
#[test]
fn parse_rejects_record_function_mismatch() {
    // Manually build a record whose record_function lower byte is *not*
    // META_ESCAPE (0x26) so check_lower_byte_matches fires.
    let mut data = Vec::new();
    data.extend_from_slice(&5_u32.to_le_bytes()); // word_count
    data.extend_from_slice(&0x06FF_u16.to_le_bytes()); // wrong record_function
    data.extend_from_slice(&(MetafileEscapes::ABORTDOC as u16).to_le_bytes());
    data.extend_from_slice(&0_u16.to_le_bytes());
    let err = parse_escape_record(&data).unwrap_err();
    assert!(
        matches!(err, ParseError::MismatchedField {
            field: "record_function (low byte)",
            ..
        },),
        "expected lower-byte MismatchedField, got {err:?}",
    );
}

/// Size and ByteCount include Size, Version and Points, so they cannot be below
/// 32. The data ends where the smaller one of them does.
#[test]
fn encapsulated_postscript_checks_size() {
    for (byte_count, size, expected) in [
        (34_u16, 0_u32, None),
        (34, 31, None),
        (34, 32, Some(&[][..])),
        (34, 34, Some(&[0xAA, 0xBB])),
        (34, 35, Some(&[0xAA, 0xBB])),
        (34, u32::MAX, Some(&[0xAA, 0xBB])),
        (33, 34, Some(&[0xAA])),
        (32, 34, Some(&[])),
        (31, 34, None),
        (0, 34, None),
        // More than the record has
        (35, 35, None),
        (u16::MAX, u32::MAX, None),
    ] {
        let mut payload = Vec::new();
        payload.extend_from_slice(&size.to_le_bytes());
        payload.extend_from_slice(&[0; 28]); // Version, Points
        payload.extend_from_slice(&[0xAA, 0xBB]);
        let record = build_escape_record(
            MetafileEscapes::ENCAPSULATED_POSTSCRIPT,
            byte_count,
            &payload,
        );
        let actual = parse_escape_record(&record).ok().map(|v| match v {
            META_ESCAPE::ENCAPSULATED_POSTSCRIPT {
                byte_count,
                size,
                data,
                ..
            } => (byte_count, size, data),
            v => panic!("unexpected variant: {v:?}"),
        });

        assert_eq!(
            actual,
            expected.map(|data| (byte_count, size, data.to_vec())),
            "ByteCount {byte_count}, Size {size}",
        );
    }
}

#[test]
fn encapsulated_postscript_reads_three_points() {
    let mut payload = Vec::new();
    payload.extend_from_slice(&36_u32.to_le_bytes()); // Size
    payload.extend_from_slice(&2_u32.to_le_bytes()); // Version
    for coordinate in [1_i32, -2, 3, -4, 5, -6] {
        payload.extend_from_slice(&coordinate.to_le_bytes());
    }
    payload.extend_from_slice(b"%!PS");
    let record = build_escape_record(
        MetafileEscapes::ENCAPSULATED_POSTSCRIPT,
        payload.len() as u16,
        &payload,
    );
    let META_ESCAPE::ENCAPSULATED_POSTSCRIPT { version, points, data, .. } =
        parse_escape_record(&record).unwrap()
    else {
        panic!("unexpected variant");
    };

    assert_eq!(version, 2);
    assert_eq!(points.map(|v| (v.x, v.y)), [(1, -2), (3, -4), (5, -6)]);
    assert_eq!(data, b"%!PS");
}

/// `Start` is the offset of the color table from the beginning of the record,
/// so it cannot be within the 12 bytes from `RecordSize` to `Start`. The color
/// table ends with the record data, whose size, including the `Start` field, is
/// `ByteCount`.
#[test]
fn get_color_table_begins_at_start() {
    for (byte_count, start, expected) in [
        (6_u16, 12_u16, Some(&[1, 2, 3, 4][..])),
        (6, 15, Some(&[4])),
        (6, 16, Some(&[])),
        (6, 17, None),
        // Behind the record data, but within the record
        (5, 16, None),
        (5, 12, Some(&[1, 2, 3])),
        (2, 12, Some(&[])),
        // Within the fields from RecordSize to Start
        (6, 11, None),
        (6, 0, None),
        (1, 11, None),
        (0, 10, None),
        // More than the record has
        (10, 12, None),
        (10, 19, None),
        (u16::MAX, u16::MAX, None),
    ] {
        let mut payload = start.to_le_bytes().to_vec();
        payload.extend_from_slice(&[1, 2, 3, 4]);
        let record = build_escape_record(
            MetafileEscapes::GETCOLORTABLE,
            byte_count,
            &payload,
        );
        let actual = parse_escape_record(&record).ok().map(|v| match v {
            META_ESCAPE::GETCOLORTABLE { color_table_buffer, .. } => {
                color_table_buffer
            }
            v => panic!("unexpected variant: {v:?}"),
        });

        assert_eq!(
            actual.as_deref(),
            expected,
            "ByteCount {byte_count}, Start {start}",
        );
    }
}

/// Drivers can define features of their own, so every value is kept.
#[test]
fn ps_feature_setting_keeps_every_value() {
    use crate::parser::PostScriptFeatureSetting;

    for (feature, expected) in [
        (0, Some(PostScriptFeatureSetting::FEATURESETTING_NUP)),
        (6, Some(PostScriptFeatureSetting::FEATURESETTING_PROTOCOL)),
        (7, None),
        (0x0FFF, None),
        (0x1000, Some(PostScriptFeatureSetting::FEATURESETTING_PRIVATE_BEGIN)),
        (0x1001, None),
        (0x1FFE, None),
        (0x1FFF, Some(PostScriptFeatureSetting::FEATURESETTING_PRIVATE_END)),
        (0x2000, None),
        (-1, None),
        (i32::MIN, None),
    ] {
        let record = build_escape_record(
            MetafileEscapes::GET_PS_FEATURESETTING,
            4,
            &i32::to_le_bytes(feature),
        );
        let META_ESCAPE::GET_PS_FEATURESETTING { feature: actual, .. } =
            parse_escape_record(&record).unwrap()
        else {
            panic!("unexpected variant");
        };

        assert_eq!(actual, feature);
        assert_eq!(
            PostScriptFeatureSetting::from_repr(actual),
            expected,
            "{feature:#X}",
        );
    }
}

/// Size decides about the length of the data, not ByteCount.
#[test]
fn spcl_passthrough2_reads_size_bytes() {
    for (size, expected) in [
        (0_u16, Some(&[][..])),
        (2, Some(&[1, 2])),
        (4, Some(&[1, 2, 3, 4])),
        (5, None),
    ] {
        let mut payload = 7_u32.to_le_bytes().to_vec(); // Reserved
        payload.extend_from_slice(&size.to_le_bytes());
        payload.extend_from_slice(&[1, 2, 3, 4]);
        let record = build_escape_record(
            MetafileEscapes::SPCLPASSTHROUGH2,
            payload.len() as u16,
            &payload,
        );
        let actual = parse_escape_record(&record).ok().map(|v| match v {
            META_ESCAPE::SPCLPASSTHROUGH2 {
                record_size,
                byte_count,
                reserved,
                size,
                raw_data,
                ..
            } => {
                assert_eq!((byte_count, reserved), (10, 7));
                assert_eq!(raw_data.len(), usize::from(size));
                assert_eq!(
                    record_size.consumed_bytes(),
                    16 + usize::from(size),
                );
                raw_data
            }
            v => panic!("unexpected variant: {v:?}"),
        });

        assert_eq!(actual.as_deref(), expected, "Size {size}");
    }
}

/// All of these consist of `ByteCount` bytes of data.
#[test]
fn sized_payload_variants_parse() {
    type Data = fn(META_ESCAPE) -> Vec<u8>;

    macro_rules! data {
        ($variant:ident, $field:ident) => {
            (MetafileEscapes::$variant, |v| match v {
                META_ESCAPE::$variant { $field, .. } => $field,
                v => panic!("unexpected variant: {v:?}"),
            })
        };
    }

    let cases: [(MetafileEscapes, Data); 8] = [
        data!(CHECKJPEGFORMAT, jpeg_buffer),
        data!(CHECKPNGFORMAT, png_buffer),
        data!(PASSTHROUGH, data),
        data!(POSTSCRIPT_DATA, data),
        data!(POSTSCRIPT_IDENTIFY, data),
        data!(POSTSCRIPT_INJECTION, data),
        data!(POSTSCRIPT_PASSTHROUGH, data),
        data!(SETCOLORTABLE, color_table),
    ];

    for (escape_id, data) in cases {
        for (byte_count, expected) in
            [(0, Some(&[][..])), (3, Some(&[1, 2, 3])), (6, None)]
        {
            let record =
                build_escape_record(escape_id, byte_count, &[1, 2, 3, 4]);
            let actual = parse_escape_record(&record).ok().map(data);

            assert_eq!(
                actual.as_deref(),
                expected,
                "{escape_id:?} with ByteCount {byte_count}",
            );
        }
    }
}

/// All functions outside of `GENERIC_FUNCTIONS` have an Escape Record Type of
/// their own. `META_ESCAPE_ENHANCED_METAFILE` has one as well, but without any
/// data it does not hold an EMF.
#[test]
fn functions_without_a_layout_are_generic() {
    use strum::IntoEnumIterator;

    let actual = MetafileEscapes::iter()
        .filter(|v| {
            matches!(
                parse_escape_record(&build_escape_record(*v, 0, &[])),
                Ok(META_ESCAPE::GENERIC { .. }),
            )
        })
        .collect::<Vec<_>>();

    assert_eq!(actual, GENERIC_FUNCTIONS);
}

/// MS-WMF requires a function that MetafileEscapes defines.
#[test]
fn undefined_functions_are_rejected() {
    for function in [0x0000_u16, 0x0024, 0x101B, u16::MAX] {
        let record = crate::parser::records::test_helpers::build_record(
            5,
            crate::parser::RecordType::META_ESCAPE as u16,
            // EscapeFunction and ByteCount
            &[function.to_le_bytes(), [0; 2]].concat(),
        );
        let err = parse_escape_record(&record).unwrap_err();

        assert!(
            matches!(err, ParseError::UnexpectedEnumValue { .. }),
            "function {function:#06X}: {err:?}",
        );
    }
}

#[test]
fn generic_escapes_keep_their_data() {
    for escape_id in GENERIC_FUNCTIONS {
        for (byte_count, expected) in [
            (0, Some(&[][..])),
            (3, Some(&[1, 2, 3])),
            (6, Some(&[1, 2, 3, 4, 5, 6])),
            // More than the record has
            (7, None),
        ] {
            let record =
                build_escape_record(escape_id, byte_count, &[1, 2, 3, 4, 5, 6]);
            let (record_size, record_function, mut reader) =
                parse_record_header(&record);
            let actual = match META_ESCAPE::parse(
                &mut reader,
                record_size,
                record_function,
            ) {
                Ok(META_ESCAPE::GENERIC {
                    record_size,
                    record_function,
                    escape_function,
                    byte_count: actual_byte_count,
                    escape_data,
                }) => {
                    assert_eq!(
                        record_size.consumed_bytes(),
                        10 + usize::from(byte_count),
                    );
                    assert_eq!(record_function, 0x0626);
                    assert_eq!(escape_function, escape_id);
                    assert_eq!(actual_byte_count, byte_count);
                    assert_eq!(reader, [], "the rest of the record is read");
                    Some(escape_data)
                }
                Err(ParseError::FailedReadBuffer { .. }) => None,
                v => panic!("{escape_id:?}: unexpected result: {v:?}"),
            };

            assert_eq!(
                actual.as_deref(),
                expected,
                "{escape_id:?} with ByteCount {byte_count}",
            );
        }
    }
}

/// Among the comments of `META_ESCAPE_ENHANCED_METAFILE`, only those that begin
/// with `CommentIdentifier`, which reads `WMFC` as text, hold an EMF.
#[test]
fn comments_without_an_emf_are_generic() {
    let mut other_fixed_fields = enhanced_metafile_fixed_fields(0, 0, 0);
    other_fixed_fields[3] = b'2';

    for (byte_count, payload, expected) in [
        (8, &b"WMF2data"[..], Some(&b"WMF2data"[..])),
        // CommentIdentifier in the wrong byte order
        (8, b"\x43\x46\x4D\x57data", Some(b"\x43\x46\x4D\x57data")),
        (34, &other_fixed_fields, Some(&other_fixed_fields)),
        // Not enough data for the identifier
        (1, b"WMFC", Some(b"W")),
        (3, b"WMFC", Some(b"WMF")),
        // The identifier without the other fixed fields
        (4, b"WMFC", None),
        // More than the record has
        (4, b"WM", None),
        (9, b"WMF2data", None),
    ] {
        let record = build_escape_record(
            MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
            byte_count,
            payload,
        );
        let actual = match parse_escape_record(&record) {
            Ok(META_ESCAPE::GENERIC { escape_data, .. }) => Some(escape_data),
            Err(ParseError::FailedReadBuffer { .. }) => None,
            v => panic!("ByteCount {byte_count}: unexpected result: {v:?}"),
        };

        assert_eq!(
            actual.as_deref(),
            expected,
            "{payload:?} with ByteCount {byte_count}",
        );
    }
}

/// An EMF can be divided into parts, one per record. Each record holds
/// `CurrentRecordSize` bytes, whether `ByteCount` includes the size of its part
/// or that of the whole EMF.
#[test]
fn enhanced_metafile_reads_its_part() {
    struct TestCase {
        desc: &'static str,
        byte_count: u16,
        /// CurrentRecordSize, RemainingBytes and EnhancedMetafileDataSize
        sizes: [u32; 3],
        data: &'static [u8],
        /// The size of the data, or what is rejected
        expected: Result<usize, &'static str>,
    }

    const LIMIT_ERROR_FIELD: &str = "current_record_size";
    const BYTE_COUNT_ERROR_FIELD: &str =
        "34 + current_record_size (vs byte_count)";

    let cases = [
        TestCase {
            desc: "Whole EMF",
            byte_count: 38,
            sizes: [4, 0, 4],
            data: &[1, 2, 3, 4],
            expected: Ok(4),
        },
        TestCase {
            desc: "First part, ByteCount includes the part",
            byte_count: 38,
            sizes: [4, 6, 10],
            data: &[1, 2, 3, 4],
            expected: Ok(4),
        },
        TestCase {
            desc: "First part, ByteCount includes the whole EMF",
            byte_count: 44,
            sizes: [4, 6, 10],
            data: &[1, 2, 3, 4],
            expected: Ok(4),
        },
        TestCase {
            desc: "Middle part",
            byte_count: 38,
            sizes: [4, 2, 10],
            data: &[5, 6, 7, 8],
            expected: Ok(4),
        },
        TestCase {
            desc: "Last part, ByteCount includes the part",
            byte_count: 36,
            sizes: [2, 0, 10],
            data: &[9, 10],
            expected: Ok(2),
        },
        TestCase {
            desc: "Last part, ByteCount includes the whole EMF",
            byte_count: 44,
            sizes: [2, 0, 10],
            data: &[9, 10],
            expected: Ok(2),
        },
        TestCase {
            desc: "Bytes behind the part",
            byte_count: 38,
            sizes: [2, 0, 2],
            data: &[9, 10, 0xEE, 0xEE],
            expected: Ok(2),
        },
        TestCase {
            desc: "No data",
            byte_count: 34,
            sizes: [0, 0, 0],
            data: &[],
            expected: Ok(0),
        },
        TestCase {
            desc: "Largest part, of an EMF whose size does not fit into \
                   ByteCount",
            byte_count: 34 + 8192,
            sizes: [8192, u32::MAX - 8192, u32::MAX],
            data: &[7; 8192],
            expected: Ok(8192),
        },
        TestCase {
            desc: "Part that is too large",
            byte_count: 34 + 8193,
            sizes: [8193, 0, 8193],
            data: &[7; 8193],
            expected: Err(LIMIT_ERROR_FIELD),
        },
        TestCase {
            desc: "Largest value of CurrentRecordSize",
            byte_count: 34,
            sizes: [u32::MAX, 0, 0],
            data: &[],
            expected: Err(LIMIT_ERROR_FIELD),
        },
        TestCase {
            desc: "ByteCount is too small for the part",
            byte_count: 37,
            sizes: [4, 0, 4],
            data: &[1, 2, 3, 4],
            expected: Err(BYTE_COUNT_ERROR_FIELD),
        },
        TestCase {
            desc: "ByteCount is too small for the fixed fields",
            byte_count: 33,
            sizes: [0, 0, 0],
            data: &[],
            expected: Err(BYTE_COUNT_ERROR_FIELD),
        },
        TestCase {
            desc: "Part is longer than the rest of the record",
            byte_count: 40,
            sizes: [6, 0, 6],
            data: &[1, 2, 3, 4],
            expected: Err("end of the record"),
        },
    ];

    for case in cases {
        let mut payload = enhanced_metafile_fixed_fields(
            case.sizes[0],
            case.sizes[1],
            case.sizes[2],
        );
        payload.extend_from_slice(case.data);
        let record = build_escape_record(
            MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
            case.byte_count,
            &payload,
        );
        let actual = match parse_escape_record(&record) {
            Ok(META_ESCAPE::META_ESCAPE_ENHANCED_METAFILE {
                current_record_size,
                remaining_bytes,
                enhanced_metafile_data_size,
                enhanced_metafile_data,
                ..
            }) => {
                assert_eq!(
                    [
                        current_record_size,
                        remaining_bytes,
                        enhanced_metafile_data_size,
                    ],
                    case.sizes,
                    "{}",
                    case.desc,
                );
                Ok(enhanced_metafile_data)
            }
            Err(ParseError::FailedReadBuffer { .. }) => {
                Err("end of the record")
            }
            Err(ParseError::FieldOutOfRange { field, .. }) => Err(field),
            v => panic!("{}: unexpected result: {v:?}", case.desc),
        };

        assert_eq!(
            actual.as_deref().map_err(|v| *v),
            case.expected.map(|size| &case.data[..size]),
            "{}",
            case.desc,
        );
    }
}

#[test]
fn enhanced_metafile_keeps_its_fields() {
    let mut payload = enhanced_metafile_fixed_fields(4, 0, 4);
    payload[12..14].copy_from_slice(&0x1234_u16.to_le_bytes());
    payload[18..22].copy_from_slice(&0x5678_9ABC_u32.to_le_bytes());
    payload.extend_from_slice(&[1, 2, 3, 4]);
    let data = build_escape_record(
        MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
        38,
        &payload,
    );

    let META_ESCAPE::META_ESCAPE_ENHANCED_METAFILE {
        record_function,
        byte_count,
        comment_identifier,
        comment_type,
        checksum,
        flags,
        comment_record_count,
        ..
    } = parse_escape_record(&data).unwrap()
    else {
        panic!("unexpected variant");
    };

    assert_eq!(record_function, 0x0626);
    assert_eq!(byte_count, 38);
    assert_eq!(comment_identifier, 0x4346_4D57);
    assert_eq!(comment_type, 1);
    assert_eq!(checksum, 0x1234);
    assert_eq!(flags, 0);
    assert_eq!(comment_record_count, 0x5678_9ABC);
}

/// Windows does not check `Version`.
#[test]
fn enhanced_metafile_accepts_any_version() {
    let mut payload = enhanced_metafile_fixed_fields(0, 0, 0);

    for expected in [0, 0x0001_0000, 0x0001_0001, u32::MAX] {
        payload[8..12].copy_from_slice(&expected.to_le_bytes());
        let record = build_escape_record(
            MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
            payload.len() as u16,
            &payload,
        );
        let META_ESCAPE::META_ESCAPE_ENHANCED_METAFILE { version, .. } =
            parse_escape_record(&record).unwrap()
        else {
            panic!("unexpected variant");
        };

        assert_eq!(version, expected);
    }
}

#[test]
fn debug_output_shows_every_field() {
    for (escape_id, payload, expected) in [
        (
            MetafileEscapes::ABORTDOC,
            &[][..],
            "ABORTDOC { record_size: RecordSize(size: 0x00000005, \
             consumed_bytes: 10), record_function: 1574, byte_count: 0 }",
        ),
        (
            MetafileEscapes::CLIP_TO_PATH,
            &[1, 0, 2, 0],
            "CLIP_TO_PATH { record_size: RecordSize(size: 0x00000007, \
             consumed_bytes: 14), record_function: 1574, byte_count: 4, \
             clip_function: CLIP_RESTORE, reserved1: 2 }",
        ),
        (
            MetafileEscapes::DRAWPATTERNRECT,
            &[1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 5, 0, 6, 0],
            "DRAWPATTERNRECT { record_size: RecordSize(size: 0x0000000F, \
             consumed_bytes: 30), record_function: 1574, byte_count: 20, \
             position: PointL { x: 1, y: 2 }, size: PointL { x: 3, y: 4 }, \
             style: 5, pattern: 6 }",
        ),
        (
            MetafileEscapes::EPSPRINTING,
            &[3, 0],
            "EPSPRINTING { record_size: RecordSize(size: 0x00000006, \
             consumed_bytes: 12), record_function: 1574, byte_count: 2, \
             set_eps_printing: 3 }",
        ),
        (
            MetafileEscapes::GET_PS_FEATURESETTING,
            &[2, 0, 0, 0],
            "GET_PS_FEATURESETTING { record_size: RecordSize(size: \
             0x00000007, consumed_bytes: 14), record_function: 1574, \
             byte_count: 4, feature: 2 }",
        ),
        (
            MetafileEscapes::PASSTHROUGH,
            &[7, 8, 9, 10],
            "PASSTHROUGH { record_size: RecordSize(size: 0x00000007, \
             consumed_bytes: 14), record_function: 1574, byte_count: 4, data: \
             \"[u8; 4]\" }",
        ),
        (
            MetafileEscapes::QUERYESCSUPPORT,
            &[2, 0],
            "QUERYESCSUPPORT { record_size: RecordSize(size: 0x00000006, \
             consumed_bytes: 12), record_function: 1574, byte_count: 2, \
             query: ABORTDOC }",
        ),
        (
            MetafileEscapes::SETCOPYCOUNT,
            &[5, 0],
            "SETCOPYCOUNT { record_size: RecordSize(size: 0x00000006, \
             consumed_bytes: 12), record_function: 1574, byte_count: 2, \
             copy_count: 5 }",
        ),
        (
            MetafileEscapes::SETLINECAP,
            &[2, 0, 0, 0],
            "SETLINECAP { record_size: RecordSize(size: 0x00000007, \
             consumed_bytes: 14), record_function: 1574, byte_count: 4, cap: \
             PostScriptSquareCap }",
        ),
        (
            MetafileEscapes::SETLINEJOIN,
            &[2, 0, 0, 0],
            "SETLINEJOIN { record_size: RecordSize(size: 0x00000007, \
             consumed_bytes: 14), record_function: 1574, byte_count: 4, join: \
             PostScriptBevelJoin }",
        ),
        (
            MetafileEscapes::SETMITERLIMIT,
            &[10, 0, 0, 0],
            "SETMITERLIMIT { record_size: RecordSize(size: 0x00000007, \
             consumed_bytes: 14), record_function: 1574, byte_count: 4, \
             miter_limit: 10 }",
        ),
        (
            MetafileEscapes::SPCLPASSTHROUGH2,
            &[5, 0, 0, 0, 2, 0, 8, 9],
            "SPCLPASSTHROUGH2 { record_size: RecordSize(size: 0x00000009, \
             consumed_bytes: 18), record_function: 1574, byte_count: 8, \
             reserved: 5, size: 2, raw_data: \"[u8; 2]\" }",
        ),
    ] {
        let data =
            build_escape_record(escape_id, payload.len() as u16, payload);
        let record = parse_escape_record(&data).unwrap();

        assert_eq!(format!("{record:?}"), expected);
    }
}

#[test]
fn debug_output_names_escapes_without_a_payload() {
    for (escape_id, name) in [
        (MetafileEscapes::ABORTDOC, "ABORTDOC"),
        (MetafileEscapes::BEGIN_PATH, "BEGIN_PATH"),
        (MetafileEscapes::CLOSECHANNEL, "CLOSECHANNEL"),
        (MetafileEscapes::DOWNLOADFACE, "DOWNLOADFACE"),
        (MetafileEscapes::DOWNLOADHEADER, "DOWNLOADHEADER"),
        (MetafileEscapes::ENDDOC, "ENDDOC"),
        (MetafileEscapes::END_PATH, "END_PATH"),
        (MetafileEscapes::EXTTEXTOUT, "EXTTEXTOUT"),
        (MetafileEscapes::GETDEVICEUNITS, "GETDEVICEUNITS"),
        (MetafileEscapes::GETEXTENDEDTEXTMETRICS, "GETEXTENDEDTEXTMETRICS"),
        (MetafileEscapes::GETFACENAME, "GETFACENAME"),
        (MetafileEscapes::GETPAIRKERNTABLE, "GETPAIRKERNTABLE"),
        (MetafileEscapes::GETPHYSPAGESIZE, "GETPHYSPAGESIZE"),
        (MetafileEscapes::GETPRINTINGOFFSET, "GETPRINTINGOFFSET"),
        (MetafileEscapes::GETSCALINGFACTOR, "GETSCALINGFACTOR"),
        (MetafileEscapes::METAFILE_DRIVER, "METAFILE_DRIVER"),
        (MetafileEscapes::NEWFRAME, "NEWFRAME"),
        (MetafileEscapes::NEXTBAND, "NEXTBAND"),
        (MetafileEscapes::OPENCHANNEL, "OPENCHANNEL"),
        (MetafileEscapes::POSTSCRIPT_IGNORE, "POSTSCRIPT_IGNORE"),
        (MetafileEscapes::QUERYDIBSUPPORT, "QUERYDIBSUPPORT"),
    ] {
        let data = build_escape_record(escape_id, 0, &[]);
        let record = parse_escape_record(&data).unwrap();

        assert_eq!(
            format!("{record:?}"),
            format!(
                "{name} {{ record_size: RecordSize(size: 0x00000005, \
                 consumed_bytes: 10), record_function: 1574, byte_count: 0 }}",
            ),
        );
    }
}

/// The data can have 64 KiB. Showing its bytes would take several characters
/// for each of them.
#[test]
fn debug_output_does_not_grow_with_the_data() {
    // Returns the fields between ByteCount and `len` bytes of data.
    type Fields = fn(u16) -> Vec<u8>;

    let cases: [(MetafileEscapes, Fields); 14] = [
        (MetafileEscapes::CHECKJPEGFORMAT, |_| vec![]),
        (MetafileEscapes::CHECKPNGFORMAT, |_| vec![]),
        (MetafileEscapes::ENCAPSULATED_POSTSCRIPT, |len| {
            [&u32::from(len + 32).to_le_bytes()[..], &[0; 28]].concat()
        }),
        (MetafileEscapes::GETCOLORTABLE, |_| vec![12, 0]),
        (MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE, |len| {
            enhanced_metafile_fixed_fields(len.into(), 0, len.into())
        }),
        (MetafileEscapes::PASSTHROUGH, |_| vec![]),
        (MetafileEscapes::POSTSCRIPT_DATA, |_| vec![]),
        (MetafileEscapes::POSTSCRIPT_IDENTIFY, |_| vec![]),
        (MetafileEscapes::POSTSCRIPT_INJECTION, |_| vec![]),
        (MetafileEscapes::POSTSCRIPT_PASSTHROUGH, |_| vec![]),
        (MetafileEscapes::SETCOLORTABLE, |_| vec![]),
        // Results in `META_ESCAPE::GENERIC`
        (MetafileEscapes::SETPENWIDTH, |_| vec![]),
        (MetafileEscapes::SPCLPASSTHROUGH2, |len| {
            [&[0; 4][..], &len.to_le_bytes()].concat()
        }),
        (MetafileEscapes::STARTDOC, |_| vec![]),
    ];

    for (escape_id, fields) in cases {
        let debug = |len: u16| {
            let mut payload = fields(len);
            payload.resize(payload.len() + usize::from(len), 0xAB);
            let data =
                build_escape_record(escape_id, payload.len() as u16, &payload);
            let record = parse_escape_record(&data).unwrap();

            format!("{record:?}")
        };
        // Every number in the output has as many digits for both sizes.
        let (short, long) = (debug(200), debug(250));

        assert!(short.contains("[u8; 200]"), "{escape_id:?}: {short}");
        assert!(long.contains("[u8; 250]"), "{escape_id:?}: {long}");
        assert_eq!(short.len(), long.len(), "{escape_id:?}");
        assert!(!short.contains("171"), "{escape_id:?}: {short}");
    }
}
