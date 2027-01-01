/// The META_CREATEFONTINDIRECT Record creates a Font Object.
#[derive(Clone, Debug)]
pub struct META_CREATEFONTINDIRECT {
    /// RecordSize (4 bytes): A 32-bit unsigned integer that defines the number
    /// of WORD structures, defined in [MS-DTYP] section 2.2.61, in the WMF
    /// record.
    pub record_size: crate::parser::RecordSize,
    /// RecordFunction (2 bytes): A 16-bit unsigned integer that defines this
    /// WMF record type. The lower byte MUST match the lower byte of the
    /// RecordType Enumeration table value META_CREATEFONTINDIRECT.
    pub record_function: u16,
    /// Font (variable): Font Object data that defines the font to create.
    pub font: crate::parser::Font,
}

impl META_CREATEFONTINDIRECT {
    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip_all,
        fields(
            %record_size,
            record_function = %crate::parser::HexU16(record_function),
        ),
        err(level = tracing::Level::ERROR, Display),
    ))]
    pub fn parse<R: crate::Read>(
        buf: &mut R,
        mut record_size: crate::parser::RecordSize,
        record_function: u16,
    ) -> Result<Self, crate::parser::ParseError> {
        // The spec defines facename as a fixed 32-byte field, but
        // real-world WMF files often have shorter records where the
        // facename occupies only the remaining bytes. So only the fields
        // before it are required.
        const FONT_HEADER_SIZE: usize = 18;
        const FONT_MAX_SIZE: usize =
            FONT_HEADER_SIZE + crate::parser::Font::FACENAME_SIZE;
        /// Guards against corrupted record sizes.
        const MAX_SKIPPED_BYTES: usize = FONT_MAX_SIZE;

        crate::parser::records::check_lower_byte_matches(
            record_function,
            crate::parser::RecordType::META_CREATEFONTINDIRECT,
        )?;

        let remaining = record_size.remaining_bytes();

        if remaining < FONT_HEADER_SIZE {
            return Err(crate::parser::ParseError::UnexpectedPattern {
                cause: format!(
                    "remaining bytes ({remaining}) is too small for Font \
                     (minimum {FONT_HEADER_SIZE} bytes)",
                )
                .into(),
            });
        }

        // The bounded buffer prevents Font::parse from consuming bytes beyond
        // the record boundary.
        let read_len = core::cmp::min(remaining, FONT_MAX_SIZE);
        let mut font_bytes = [0u8; FONT_MAX_SIZE];
        crate::parser::records::read_with(buf, &mut record_size, |b| {
            crate::parser::read_exact(b, &mut font_bytes[..read_len])?;
            Ok(((), read_len))
        })?;

        let mut bounded = &font_bytes[..read_len];
        let (font, _) = crate::parser::Font::parse(&mut bounded)?;

        // Only skip remaining bytes when record_size is reasonable.
        // Corrupted records may declare a huge size; attempting to
        // skip would fail or consume unrelated data.
        if record_size.remaining_bytes() <= MAX_SKIPPED_BYTES {
            crate::parser::records::consume_remaining_bytes(buf, record_size)?;
        }

        Ok(Self { record_size, record_function, font })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::records::test_helpers::parse_record_header;

    /// The size of the record decides how much of the font is read and
    /// whether the rest is skipped.
    #[test]
    fn parse_respects_record_size() {
        use crate::imports::ToOwned;

        // (bytes in the record, facename, bytes left in the stream)
        for (len, expected) in [
            (16, None),
            (18, Some((crate::imports::String::new(), 0))),
            (20, Some(("AA".to_owned(), 0))),
            (50, Some(("A".repeat(32), 0))),
            (52, Some(("A".repeat(32), 0))),
            (100, Some(("A".repeat(32), 0))),
            (102, Some(("A".repeat(32), 52))),
        ] {
            let mut payload = vec![0; 18];
            payload.resize(len.max(18), b'A');
            payload.truncate(len);
            let data = crate::parser::records::test_helpers::build_record(
                3 + (len / 2) as u32,
                crate::parser::RecordType::META_CREATEFONTINDIRECT as u16,
                &payload,
            );
            let (rs, rf, mut reader) = parse_record_header(&data);
            let actual = META_CREATEFONTINDIRECT::parse(&mut reader, rs, rf)
                .ok()
                .map(|record| (record.font.facename, reader.len()));

            assert_eq!(actual, expected, "{len} bytes");
        }
    }

    #[test]
    fn parse_truncated() {
        let data = crate::parser::records::test_helpers::build_record(
            3 + 25,
            crate::parser::RecordType::META_CREATEFONTINDIRECT as u16,
            &[0; 49],
        );
        let (rs, rf, mut reader) = parse_record_header(&data);
        let err =
            META_CREATEFONTINDIRECT::parse(&mut reader, rs, rf).unwrap_err();

        assert!(matches!(
            err,
            crate::parser::ParseError::FailedReadBuffer { .. }
        ));
    }
}
