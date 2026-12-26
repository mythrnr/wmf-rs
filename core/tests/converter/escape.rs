use wmf_core::{converter::PlayError, parser::META_ESCAPE};

use super::{RED, create_brush, draw, record, rect_attributes, select, wmf};

const META_ESCAPE_FUNCTION: u16 = 0x0626;
const NEWFRAME: i16 = 0x0001;

/// Counts the escape records that it is given.
struct CountEscapes(usize);

impl wmf_core::converter::Player for CountEscapes {
    fn escape(
        self,
        _record_number: usize,
        _record: META_ESCAPE,
    ) -> Result<Self, PlayError> {
        Ok(Self(self.0 + 1))
    }

    fn generate(self) -> Result<Vec<u8>, PlayError> {
        Ok(self.0.to_string().into_bytes())
    }

    fn header(
        self,
        _record_number: usize,
        _header: wmf_core::parser::MetafileHeader,
    ) -> Result<Self, PlayError> {
        Ok(self)
    }
}

/// An escape record without the mandatory EscapeFunction field.
fn malformed() -> Vec<u8> {
    record(META_ESCAPE_FUNCTION, &[])
}

fn valid() -> Vec<u8> {
    // EscapeFunction, ByteCount
    record(META_ESCAPE_FUNCTION, &[NEWFRAME, 0])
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

        let data = wmf(0, &records);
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

#[test]
fn malformed_escapes_do_not_flood_the_log() {
    let convert = |malformed_records: usize| {
        let mut records = vec![malformed(); malformed_records];
        records.extend([create_brush(RED), select(0), draw()]);
        let data = wmf(1, &records);
        let (result, events) = crate::log_events::count(|| {
            wmf_core::converter::convert_to_svg(data.as_slice())
        });
        let svg = result.expect("conversion failed");

        assert_eq!(rect_attributes(&svg, "fill"), ["#FF0000"]);
        events
    };

    assert!(convert(1) > 0, "a malformed record is reported");
    assert_eq!(convert(2000), convert(20_000));
}
