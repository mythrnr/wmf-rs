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
        records::test_helpers::{build_escape_record, parse_escape_record},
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

/// Function pointer type used by the empty-payload coverage table.
/// Hoisted to a `type` alias so clippy's `type_complexity` lint is
/// happy without an `allow` attribute.
type Check = fn(&META_ESCAPE) -> bool;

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
    let enhanced_metafile = enhanced_metafile_payload(0x4346_4D57);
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
            |v| matches!(v, META_ESCAPE::META_ESCAPE_ENHANCED_METAFILE { .. }),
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
    type ErrorCheck = fn(&ParseError) -> bool;

    let cases: &[(MetafileEscapes, &[u8], ErrorCheck)] = &[
        // Reserved1 is not zero.
        (MetafileEscapes::CLIP_TO_PATH, &[0, 0, 1, 0], |v| {
            matches!(v, ParseError::MismatchedField { field: "reserved1", .. })
        }),
        // ByteCount must be below 260.
        (MetafileEscapes::STARTDOC, &[0x41; 300], |v| {
            matches!(v, ParseError::FieldOutOfRange { field: "byte_count", .. })
        }),
        (
            MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
            &enhanced_metafile_payload(0xDEAD_BEEF),
            |v| {
                matches!(v, ParseError::MismatchedField {
                    field: "comment_identifier",
                    ..
                })
            },
        ),
    ];

    for (escape_id, payload, check) in cases {
        let data =
            build_escape_record(*escape_id, payload.len() as u16, payload);
        let err = parse_escape_record(&data).unwrap_err();

        assert!(check(&err), "escape {escape_id:?}: unexpected error {err:?}");
    }
}

/// Builds the 34-byte header of `META_ESCAPE_ENHANCED_METAFILE` without any
/// EMF data behind it.
fn enhanced_metafile_payload(comment_identifier: u32) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&comment_identifier.to_le_bytes());
    payload.extend_from_slice(&0x0000_0001_u32.to_le_bytes()); // CommentType
    payload.extend_from_slice(&0x0001_0000_u32.to_le_bytes()); // Version
    payload.extend_from_slice(&0_u16.to_le_bytes()); // Checksum
    payload.extend_from_slice(&0_u32.to_le_bytes()); // Flags
    payload.extend_from_slice(&1_u32.to_le_bytes()); // CommentRecordCount
    payload.extend_from_slice(&0_u32.to_le_bytes()); // CurrentRecordSize
    payload.extend_from_slice(&0_u32.to_le_bytes()); // RemainingBytes
    payload.extend_from_slice(&0_u32.to_le_bytes()); // EnhancedMetafileDataSize
    payload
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

/// Size includes Size, Version and Points, so it cannot be below 16.
#[test]
fn encapsulated_postscript_checks_size() {
    for (size, data, is_ok) in [
        (0_u32, &[][..], false),
        (15, &[], false),
        (16, &[], true),
        (18, &[0xAA, 0xBB], true),
        (19, &[0xAA, 0xBB], false),
    ] {
        let mut payload = Vec::new();
        payload.extend_from_slice(&size.to_le_bytes());
        payload.extend_from_slice(&[0; 12]); // Version, Points
        payload.extend_from_slice(data);
        let record = build_escape_record(
            MetafileEscapes::ENCAPSULATED_POSTSCRIPT,
            payload.len() as u16,
            &payload,
        );

        assert_eq!(
            parse_escape_record(&record).is_ok(),
            is_ok,
            "size {size} with {} bytes of data",
            data.len(),
        );
    }
}

/// The color table begins `Start` bytes behind the `Start` field.
#[test]
fn get_color_table_skips_to_start() {
    for (byte_count, start, expected) in [
        (4_u16, 0_u16, Some(&[1, 2, 3, 4][..])),
        (4, 3, Some(&[4])),
        (4, 4, Some(&[])),
        (4, 5, None),
        // More than the record has
        (8, 7, None),
        (8, 1, None),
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

/// The size of the EMF data must match `ByteCount`, and must not overflow.
#[test]
fn enhanced_metafile_checks_data_size() {
    for (byte_count, data_size, expected) in [
        (34_u16, 0_u32, None),
        (36, 2, None),
        (36, 1, Some("byte_count mismatch")),
        (33, u32::MAX, Some("enhanced_metafile_data_size")),
        (33, u32::MAX - 33, Some("enhanced_metafile_data_size")),
        (33, u32::MAX - 34, Some("byte_count mismatch")),
    ] {
        let mut payload = Vec::new();
        payload.extend_from_slice(&0x4346_4D57_u32.to_le_bytes());
        payload.extend_from_slice(&1_u32.to_le_bytes());
        payload.extend_from_slice(&0x0001_0000_u32.to_le_bytes());
        payload.extend_from_slice(&[0; 18]); // Checksum to RemainingBytes
        payload.extend_from_slice(&data_size.to_le_bytes());
        payload.extend_from_slice(&[1, 2]);
        let record = build_escape_record(
            MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
            byte_count,
            &payload,
        );
        let actual = parse_escape_record(&record).err().map(|e| match e {
            ParseError::MismatchedField { field: "byte_count", .. } => {
                "byte_count mismatch"
            }
            ParseError::FieldOutOfRange {
                field, max, width_bits: 32, ..
            } if max == u64::from(u32::MAX - 34) => field,
            e => panic!("unexpected error: {e}"),
        });

        assert_eq!(actual, expected, "ByteCount {byte_count}, {data_size}");
    }
}
