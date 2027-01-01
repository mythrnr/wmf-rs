/// The META_TEXTOUT Record outputs a character string at the specified location
/// by using the font, background color, and text color that are defined in the
/// playback device context.
#[derive(Clone, Debug)]
pub struct META_TEXTOUT {
    /// RecordSize (4 bytes): A 32-bit unsigned integer that defines the number
    /// of WORD structures, defined in [MS-DTYP] section 2.2.61, in the WMF
    /// record.
    pub record_size: crate::parser::RecordSize,
    /// RecordFunction (2 bytes): A 16-bit unsigned integer that defines this
    /// WMF record type. The lower byte MUST match the lower byte of the
    /// RecordType Enumeration table value META_TEXTOUT.
    pub record_function: u16,
    /// StringLength (2 bytes): A 16-bit signed integer that defines the length
    /// of the string, in bytes, pointed to by String.
    pub string_length: i16,
    /// String (variable): The size of this field MUST be a multiple of two. If
    /// StringLength is an odd number, then this field MUST be of a size
    /// greater than or equal to StringLength + 1. A variable-length string
    /// that specifies the text to be drawn. The string does not need to be
    /// null-terminated, because StringLength specifies the length of the
    /// string. The string is written at the location specified by the XStart
    /// and YStart fields.
    pub string: crate::imports::Vec<u8>,
    /// YStart (2 bytes): A 16-bit signed integer that defines the vertical
    /// (y-axis) coordinate, in logical units, of the point where drawing is to
    /// start.
    pub y_start: i16,
    /// XStart (2 bytes): A 16-bit signed integer that defines the horizontal
    /// (x-axis) coordinate, in logical units, of the point where drawing is to
    /// start.
    pub x_start: i16,
}

impl META_TEXTOUT {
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
        use crate::parser::records::{read_bytes_field, read_field};

        crate::parser::records::check_lower_byte_matches(
            record_function,
            crate::parser::RecordType::META_TEXTOUT,
        )?;

        let string_length = read_field(buf, &mut record_size)?;

        crate::parser::ParseError::expect_non_negative(
            "string_length",
            string_length,
        )?;

        // Compute in usize to avoid i16 overflow (e.g. 32767 + 1).
        let padded_length =
            string_length as usize + (string_length as usize % 2);

        let string = read_bytes_field(buf, &mut record_size, padded_length)?;
        let y_start = read_field(buf, &mut record_size)?;
        let x_start = read_field(buf, &mut record_size)?;

        crate::parser::records::consume_remaining_bytes(buf, record_size)?;

        Ok(Self {
            record_size,
            record_function,
            string_length,
            string,
            y_start,
            x_start,
        })
    }
}

impl META_TEXTOUT {
    /// Converts the string to UTF-8 using the specified character set.
    ///
    /// # Arguments
    ///
    /// - `charset` - The character set to use for conversion.
    ///
    /// # Returns
    ///
    /// The first `string_length` bytes as a UTF-8 string, or all bytes if
    /// `string_length` is negative or greater than their number. Bytes that are
    /// invalid in the character set are replaced with U+FFFD. This does not
    /// fail.
    pub fn into_utf8(
        &self,
        charset: crate::parser::CharacterSet,
    ) -> Result<crate::imports::String, crate::parser::ParseError> {
        let string = usize::try_from(self.string_length)
            .ok()
            .and_then(|length| self.string.get(..length))
            .unwrap_or(&self.string);

        Ok(crate::parser::bytes_into_utf8(string, charset))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::records::test_helpers::*;

    #[test]
    fn parse_negative_string_length() {
        let payload = (-1_i16).to_le_bytes();
        let data = build_record(
            4,
            crate::parser::RecordType::META_TEXTOUT as u16,
            &payload,
        );
        let (rs, rf, mut reader) = parse_record_header(&data);
        assert!(META_TEXTOUT::parse(&mut reader, rs, rf).is_err());
    }

    #[test]
    fn parse_string() {
        for (words, string_length, string, y_start, x_start) in [
            (7, 2_i16, &b"Hi"[..], 50_i16, 100_i16),
            // An odd length is followed by padding.
            (8, 3, b"ABC\0", 10, 20),
        ] {
            let mut payload = crate::imports::Vec::new();
            payload.extend_from_slice(&string_length.to_le_bytes());
            payload.extend_from_slice(string);
            payload.extend_from_slice(&y_start.to_le_bytes());
            payload.extend_from_slice(&x_start.to_le_bytes());
            let data = build_record(
                words,
                crate::parser::RecordType::META_TEXTOUT as u16,
                &payload,
            );
            let (rs, rf, mut reader) = parse_record_header(&data);
            let record = META_TEXTOUT::parse(&mut reader, rs, rf).unwrap();

            assert_eq!(record.string_length, string_length);
            assert_eq!(record.string, string);
            assert_eq!(record.y_start, y_start);
            assert_eq!(record.x_start, x_start);
        }
    }

    #[test]
    fn padding_is_not_decoded() {
        for (string_length, string, expected) in [
            (0, &b""[..], ""),
            (2, b"Hi", "Hi"),
            (3, b"ABC\0", "ABC"),
            (3, b"ABC\xEE", "ABC"),
            // `parse` returns no records like these two.
            (-1, b"Hi", "Hi"),
            (3, b"Hi", "Hi"),
        ] {
            let record = META_TEXTOUT {
                record_size: crate::parser::RecordSize::from_raw(0),
                record_function: 0,
                string_length,
                string: string.to_vec(),
                y_start: 0,
                x_start: 0,
            };

            assert_eq!(
                record
                    .into_utf8(crate::parser::CharacterSet::ANSI_CHARSET)
                    .unwrap(),
                expected,
                "{string_length} {string:?}",
            );
        }
    }
}
