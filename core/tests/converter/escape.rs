const META_ESCAPE: u16 = 0x0626;
const NEWFRAME: i16 = 0x0001;

/// Counts the escape records that it is given.
struct CountEscapes(usize);

impl wmf_core::converter::Player for CountEscapes {
    fn escape(
        self,
        _record_number: usize,
        _record: wmf_core::parser::META_ESCAPE,
    ) -> Result<Self, wmf_core::converter::PlayError> {
        Ok(Self(self.0 + 1))
    }

    fn generate(self) -> Result<Vec<u8>, wmf_core::converter::PlayError> {
        Ok(self.0.to_string().into_bytes())
    }

    fn header(
        self,
        _record_number: usize,
        _header: wmf_core::parser::MetafileHeader,
    ) -> Result<Self, wmf_core::converter::PlayError> {
        Ok(self)
    }
}

/// An escape record without the mandatory EscapeFunction field.
fn malformed() -> Vec<u8> {
    super::record(META_ESCAPE, &[])
}

fn valid() -> Vec<u8> {
    // EscapeFunction, ByteCount
    super::record(META_ESCAPE, &[NEWFRAME, 0])
}

#[test]
fn malformed_escapes_are_skipped() {
    struct TestCase {
        desc: &'static str,
        malformed: usize,
        expected_escapes: &'static str,
    }

    let cases = [
        TestCase {
            desc: "No malformed record",
            malformed: 0,
            expected_escapes: "2",
        },
        TestCase {
            desc: "As many as are tolerated",
            malformed: 999,
            expected_escapes: "2",
        },
        TestCase {
            desc: "Later escapes are ignored after too many",
            malformed: 1000,
            expected_escapes: "1",
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let mut records = vec![valid()];
        records.extend(vec![malformed(); case.malformed]);
        records.push(valid());

        let data = super::wmf(0, &records);
        let output =
            wmf_core::converter::convert(data.as_slice(), CountEscapes(0))
                .unwrap_or_else(|err| {
                    panic!("case {i}: {}: conversion failed: {err}", case.desc)
                });

        assert_eq!(
            String::from_utf8(output).unwrap(),
            case.expected_escapes,
            "case {i}: {}",
            case.desc,
        );
    }
}

#[cfg(all(feature = "svg", feature = "tracing"))]
#[test]
fn malformed_escapes_do_not_flood_the_log() {
    let convert = |malformed_records: usize| {
        let mut records = vec![malformed(); malformed_records];
        records.extend([
            super::create_brush(super::RED),
            super::select(0),
            super::draw(),
        ]);
        let data = super::wmf(1, &records);
        let (result, events) = crate::log_events::count(|| {
            wmf_core::converter::convert_to_svg(data.as_slice())
        });
        let svg = result.expect("conversion failed");

        assert_eq!(super::rect_attributes(&svg, "fill"), ["#FF0000"]);
        events
    };

    assert!(convert(1) > 0, "a malformed record is reported");
    assert_eq!(convert(2000), convert(20_000));
}

/// Once escapes are ignored, their content is still skipped.
#[test]
fn ignored_escapes_are_skipped() {
    struct TestCase {
        desc: &'static str,
        last: Vec<u8>,
        expected: Result<&'static str, &'static str>,
    }

    let convert = |last: Vec<u8>| {
        let mut records = vec![malformed(); 1000];
        records.push(last);
        records.push(valid());
        let data = super::wmf(0, &records);

        wmf_core::converter::convert(data.as_slice(), CountEscapes(0))
            .map(|output| String::from_utf8(output).unwrap())
            .map_err(|err| err.to_string())
    };
    // Longer than the chunks in which it is read
    let long = super::record(META_ESCAPE, &[0; 5000]);
    let mut beyond_the_end = long.clone();
    beyond_the_end[..4].copy_from_slice(&50_000_u32.to_le_bytes());

    let cases = [
        TestCase {
            desc: "Record without any content",
            last: super::record(META_ESCAPE, &[]),
            expected: Ok("0"),
        },
        TestCase {
            desc: "Record that is longer than a chunk",
            last: long,
            expected: Ok("0"),
        },
        TestCase {
            desc: "Record that is longer than the file",
            last: beyond_the_end,
            expected: Err("parse error: failed to read buffer: failed to \
                           read buffer: expected 4096 bytes read, but the \
                           data ended early (unexpected end of record or \
                           stream)"),
        },
    ];

    for (i, case) in cases.into_iter().enumerate() {
        let actual = convert(case.last);

        assert_eq!(
            actual.as_deref().map_err(String::as_str),
            case.expected,
            "case {i}: {}",
            case.desc,
        );
    }
}
