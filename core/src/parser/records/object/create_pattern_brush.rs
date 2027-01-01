/// The META_CREATEPATTERNBRUSH Record creates a brush object with a pattern
/// specified by a bitmap. (The META_CREATEPATTERNBRUSH record type is
/// deprecated. No version of Windows emits this record. Playback implementation
/// of this record in Windows is intended solely for compatibility purposes so
/// that Windows metafiles containing this record can be rendered.)
#[derive(Clone)]
pub struct META_CREATEPATTERNBRUSH {
    /// RecordSize (4 bytes): A 32-bit unsigned integer that defines the number
    /// of WORD structures, defined in [MS-DTYP] section 2.2.61, in the WMF
    /// record.
    pub record_size: crate::parser::RecordSize,
    /// RecordFunction (2 bytes): A 16-bit unsigned integer that defines this
    /// WMF record type. The lower byte MUST match the lower byte of the
    /// RecordType Enumeration table value META_CREATEPATTERNBRUSH.
    pub record_function: u16,
    /// Bitmap16 (14 bytes): A partial Bitmap16 Object, which defines
    /// parameters for the bitmap that specifies the pattern for the brush.
    pub bitmap16: crate::parser::Bitmap16,
    /// Reserved (18 bytes): This field MUST be ignored.
    pub reserved: [u8; 18],
    /// Pattern (variable): A variable-length array of bytes that defines the
    /// bitmap pixel data that composes the brush pattern. The length of this
    /// field, in bytes, can be computed from bitmap parameters as follows.
    ///
    /// ```text
    /// (((Width * BitsPixel + 15) >> 4) << 1) * Height
    /// ```
    pub pattern: crate::imports::Vec<u8>,
}

impl META_CREATEPATTERNBRUSH {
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
        use crate::parser::records::{read_array, read_bytes_field};

        const BITMAP16_FIELD_SIZE: usize = 14;

        crate::parser::records::check_lower_byte_matches(
            record_function,
            crate::parser::RecordType::META_CREATEPATTERNBRUSH,
        )?;

        let bitmap16_start = record_size.consumed_bytes();
        let bitmap16 = crate::parser::records::read_with(
            buf,
            &mut record_size,
            crate::parser::Bitmap16::parse_without_bits,
        )?;
        let bitmap16_bytes = record_size.consumed_bytes() - bitmap16_start;
        crate::parser::records::discard_bytes(
            buf,
            &mut record_size,
            BITMAP16_FIELD_SIZE - bitmap16_bytes,
        )?;
        let reserved = read_array(buf, &mut record_size)?;

        let pattern =
            read_bytes_field(buf, &mut record_size, bitmap16.calc_length())?;

        crate::parser::records::consume_remaining_bytes(buf, record_size)?;

        Ok(Self { record_size, record_function, bitmap16, reserved, pattern })
    }
}

impl core::fmt::Debug for META_CREATEPATTERNBRUSH {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("META_CREATEPATTERNBRUSH")
            .field("record_size", &self.record_size)
            .field("record_function", &self.record_function)
            .field("bitmap16", &self.bitmap16)
            .field("reserved", &self.reserved)
            .field("pattern", &crate::parser::DebugSize(self.pattern.len()))
            .finish()
    }
}

impl META_CREATEPATTERNBRUSH {
    pub fn create_brush(&self) -> crate::parser::Brush {
        let mut brush_hatch = self.bitmap16.clone();
        brush_hatch.bits.clone_from(&self.pattern);

        crate::parser::Brush::Pattern { brush_hatch }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::records::test_helpers::parse_record_header;

    /// 2x1 pixels with 8 bits each, followed by a word that is not used.
    fn payload() -> crate::imports::Vec<u8> {
        let mut data = crate::imports::Vec::new();
        for value in [0_i16, 2, 1, 2] {
            data.extend_from_slice(&value.to_le_bytes());
        }
        data.extend_from_slice(&[1, 8]); // Planes, BitsPixel
        data.extend_from_slice(&[0xEE; 4]); // Rest of the Bitmap16
        data.extend_from_slice(&[0xDD; 18]); // Reserved
        data.extend_from_slice(&[1, 2]); // Pattern
        data.extend_from_slice(&[0xCC; 2]);
        data
    }

    #[test]
    fn parse_skips_unused_bytes() {
        let data = crate::parser::records::test_helpers::build_record(
            3 + 18,
            crate::parser::RecordType::META_CREATEPATTERNBRUSH as u16,
            &payload(),
        );
        let (rs, rf, mut reader) = parse_record_header(&data);
        let record =
            META_CREATEPATTERNBRUSH::parse(&mut reader, rs, rf).unwrap();

        assert_eq!(record.reserved, [0xDD; 18]);
        assert_eq!(record.pattern, [1, 2]);
        assert_eq!(record.record_size.consumed_bytes(), 40);
        assert!(reader.is_empty());
    }

    #[test]
    fn parse_truncated() {
        let payload = payload();

        // Ends in the fields of the Bitmap16, in the bytes that are skipped, in
        // Reserved and in Pattern.
        for len in [8, 12, 20, 33] {
            let data = crate::parser::records::test_helpers::build_record(
                3 + 18,
                crate::parser::RecordType::META_CREATEPATTERNBRUSH as u16,
                &payload[..len],
            );
            let (rs, rf, mut reader) = parse_record_header(&data);
            let err = META_CREATEPATTERNBRUSH::parse(&mut reader, rs, rf)
                .unwrap_err();

            assert!(
                matches!(
                    err,
                    crate::parser::ParseError::FailedReadBuffer { .. }
                ),
                "{len} bytes: {err:?}",
            );
        }
    }
}
