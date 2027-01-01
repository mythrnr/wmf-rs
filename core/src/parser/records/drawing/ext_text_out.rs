/// The META_EXTTEXTOUT Record outputs text by using the font, background color,
/// and text color that are defined in the playback device context. Optionally,
/// dimensions can be provided for clipping, opaquing, or both.
#[derive(Clone, Debug)]
pub struct META_EXTTEXTOUT {
    /// RecordSize (4 bytes): A 32-bit unsigned integer that defines the number
    /// of WORD structures, defined in [MS-DTYP] section 2.2.61, in the WMF
    /// record.
    pub record_size: crate::parser::RecordSize,
    /// RecordFunction (2 bytes): A 16-bit unsigned integer that defines this
    /// WMF record type. The lower byte MUST match the lower byte of the
    /// RecordType Enumeration table value META_EXTTEXTOUT.
    pub record_function: u16,
    /// Y (2 bytes): A 16-bit signed integer that defines the y-coordinate, in
    /// logical units, where the text string is to be located.
    pub y: i16,
    /// X (2 bytes): A 16-bit signed integer that defines the x-coordinate, in
    /// logical units, where the text string is to be located.
    pub x: i16,
    /// StringLength (2 bytes): A 16-bit signed integer that defines the length
    /// of the string.
    pub string_length: i16,
    /// fwOpts (2 bytes): A 16-bit unsigned integer that defines the use of the
    /// application-defined rectangle. This member can be a combination of one
    /// or more values in the ExtTextOutOptions Flags.
    pub fw_opts: crate::imports::BTreeSet<crate::parser::ExtTextOutOptions>,
    /// Rectangle (8 bytes): An optional 8-byte Rect Object. When either
    /// ETO_CLIPPED, ETO_OPAQUE, or both are specified, the rectangle defines
    /// the dimensions, in logical coordinates, used for clipping, opaquing, or
    /// both. When neither ETO_CLIPPED nor ETO_OPAQUE is specified, the
    /// coordinates in Rectangle are ignored.
    pub rectangle: Option<crate::parser::Rect>,
    /// String (variable): A variable-length string that specifies the text to
    /// be drawn. The string does not need to be null-terminated, because
    /// StringLength specifies the length of the string. If the length is odd,
    /// an extra byte is placed after it so that the following member (optional
    /// Dx) is aligned on a 16-bit boundary. The string will be decoded based
    /// on the font object currently selected into the playback device context.
    /// If a font matching the font object’s specification is not found, the
    /// decoding is undefined. If a matching font is found that matches the
    /// charset specified in the font object, the string should be decoded with
    /// the codepages in the following table.
    pub string: crate::imports::Vec<u8>,
    /// Dx (variable): An optional array of 16-bit signed integers that
    /// indicate the distance between origins of adjacent character cells. For
    /// example, `Dx[i]` logical units separate the origins of character cell
    /// i
    /// and character cell i + 1. If this field is present, there MUST be the
    /// same number of values as there are characters in the string.
    ///
    /// In practice, files have one value per byte of the string, so that the
    /// distance behind a character of two bytes is the sum of two values. The
    /// parser reads as many values as the record holds, but not more than the
    /// string has bytes.
    pub dx: crate::imports::Vec<i16>,
}

impl META_EXTTEXTOUT {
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
        use strum::IntoEnumIterator;

        use crate::parser::records::{read_bytes_field, read_field, read_with};

        crate::parser::records::check_lower_byte_matches(
            record_function,
            crate::parser::RecordType::META_EXTTEXTOUT,
        )?;

        let y = read_field(buf, &mut record_size)?;
        let x = read_field(buf, &mut record_size)?;
        let string_length = read_field(buf, &mut record_size)?;

        let fw_opts = {
            let value: u16 = read_field(buf, &mut record_size)?;
            let mut fw_opts = crate::imports::BTreeSet::new();

            for v in crate::parser::ExtTextOutOptions::iter() {
                if value & (v as u16) == v as u16 {
                    fw_opts.insert(v);
                }
            }

            fw_opts
        };

        let rectangle = if fw_opts
            .contains(&crate::parser::ExtTextOutOptions::ETO_OPAQUE)
            || fw_opts.contains(&crate::parser::ExtTextOutOptions::ETO_CLIPPED)
        {
            Some(read_with(buf, &mut record_size, crate::parser::Rect::parse)?)
        } else {
            None
        };

        crate::parser::ParseError::expect_non_negative(
            "string_length",
            string_length,
        )?;

        let string =
            read_bytes_field(buf, &mut record_size, string_length as usize)?;

        if string_length % 2 != 0 {
            crate::parser::records::discard_bytes(buf, &mut record_size, 1)?;
        }

        let mut dx = vec![];

        // MS-WMF asks for one entry per character, but in practice, files have
        // one per byte of the string. Neither number exceeds string_length,
        // so read what the record holds up to that limit. It avoids excessive
        // allocation from corrupted record sizes.
        if record_size.remaining() {
            let dx_count = core::cmp::min(
                record_size.remaining_bytes() / 2,
                string_length as usize,
            );
            dx.reserve_exact(dx_count);

            for _ in 0..dx_count {
                let v = read_field(buf, &mut record_size)?;
                dx.push(v);
            }
        }

        crate::parser::records::consume_remaining_bytes(buf, record_size)?;

        Ok(Self {
            record_size,
            record_function,
            y,
            x,
            string_length,
            fw_opts,
            rectangle,
            string,
            dx,
        })
    }
}

impl META_EXTTEXTOUT {
    /// Converts the string to UTF-8 using the specified character set.
    ///
    /// # Arguments
    ///
    /// - `charset` - The character set to use for conversion.
    ///
    /// # Returns
    ///
    /// A UTF-8 string, in which bytes that are invalid in the character set
    /// are replaced with U+FFFD. This does not fail.
    pub fn into_utf8(
        &self,
        charset: crate::parser::CharacterSet,
    ) -> Result<crate::imports::String, crate::parser::ParseError> {
        Ok(crate::parser::bytes_into_utf8(&self.string, charset))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::records::test_helpers::*;

    #[test]
    fn parse_negative_string_length() {
        let mut payload = crate::imports::Vec::new();
        payload.extend_from_slice(&50_i16.to_le_bytes());
        payload.extend_from_slice(&100_i16.to_le_bytes());
        payload.extend_from_slice(&(-1_i16).to_le_bytes());
        payload.extend_from_slice(&0_u16.to_le_bytes());
        let data = build_record(
            7,
            crate::parser::RecordType::META_EXTTEXTOUT as u16,
            &payload,
        );
        let (rs, rf, mut reader) = parse_record_header(&data);
        assert!(META_EXTTEXTOUT::parse(&mut reader, rs, rf).is_err());
    }

    #[test]
    fn parse_optional_fields() {
        const ETO_CLIPPED: u16 = 0x0004;

        for (words, fw_opts, rectangle, string, dx) in [
            (8, 0, &[][..], &b"AB"[..], &[][..]),
            (14, ETO_CLIPPED, &[0_i16, 0, 200, 100], b"AB", &[10_i16, 20]),
            // 4 characters of one byte and 2 of two bytes in Big5, with one
            // entry in Dx for each character
            (17, 0, &[], &[84, 101, 115, 116, 180, 250, 184, 213], &[
                24, 24, 24, 24, 48, 48,
            ]),
        ] {
            let string_length = i16::try_from(string.len()).unwrap();
            let mut payload = crate::imports::Vec::new();
            payload.extend_from_slice(&50_i16.to_le_bytes()); // y
            payload.extend_from_slice(&100_i16.to_le_bytes()); // x
            payload.extend_from_slice(&string_length.to_le_bytes());
            payload.extend_from_slice(&fw_opts.to_le_bytes());
            for v in rectangle {
                payload.extend_from_slice(&v.to_le_bytes());
            }
            payload.extend_from_slice(string);
            for v in dx {
                payload.extend_from_slice(&v.to_le_bytes());
            }
            let data = build_record(
                words,
                crate::parser::RecordType::META_EXTTEXTOUT as u16,
                &payload,
            );
            let (rs, rf, mut reader) = parse_record_header(&data);
            let record = META_EXTTEXTOUT::parse(&mut reader, rs, rf).unwrap();

            assert_eq!(record.x, 100);
            assert_eq!(record.y, 50);
            assert_eq!(record.string_length, string_length);
            assert_eq!(record.rectangle.is_some(), !rectangle.is_empty());
            assert_eq!(record.string, string);
            assert_eq!(record.dx, dx);
        }
    }

    #[test]
    fn parse_reads_options_and_padding() {
        use crate::parser::ExtTextOutOptions as Opts;

        // (fwOpts, options, whether the record has a rectangle)
        for (value, options, has_rectangle) in [
            (0x0000_u16, &[][..], false),
            (0x0002, &[Opts::ETO_OPAQUE], true),
            (0x0004, &[Opts::ETO_CLIPPED], true),
            (0x0010, &[Opts::ETO_GLYPH_INDEX], false),
            (0x0080, &[Opts::ETO_RTLREADING], false),
            (0x0400, &[Opts::ETO_NUMERICSLOCAL], false),
            (0x0800, &[Opts::ETO_NUMERICSLATIN], false),
            (0x2000, &[Opts::ETO_PDY], false),
            (0x0009, &[], false),
            (0x2002, &[Opts::ETO_OPAQUE, Opts::ETO_PDY], true),
        ] {
            let mut payload = vec![0; 4]; // Y, X
            payload.extend_from_slice(&3_i16.to_le_bytes());
            payload.extend_from_slice(&value.to_le_bytes());
            if has_rectangle {
                payload.extend_from_slice(&[0; 8]);
            }
            payload.extend_from_slice(b"abc\xEE");
            payload.extend_from_slice(&5_i16.to_le_bytes());
            let data = build_record(
                3 + (payload.len() / 2) as u32,
                crate::parser::RecordType::META_EXTTEXTOUT as u16,
                &payload,
            );
            let (rs, rf, mut reader) = parse_record_header(&data);
            let record = META_EXTTEXTOUT::parse(&mut reader, rs, rf).unwrap();

            assert!(record.fw_opts.iter().eq(options), "{value:#06X}");
            assert_eq!(record.rectangle.is_some(), has_rectangle);
            assert_eq!(record.string, b"abc");
            assert_eq!(record.dx, [5]);
        }
    }
}
