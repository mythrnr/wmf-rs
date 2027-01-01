impl crate::parser::META_ESCAPE {
    pub(crate) fn parse_as_ENCAPSULATED_POSTSCRIPT<R: crate::Read>(
        buf: &mut R,
        mut record_size: crate::parser::RecordSize,
        record_function: u16,
    ) -> Result<Self, crate::parser::ParseError> {
        use crate::parser::records::{read_bytes_field, read_field, read_with};

        let byte_count: u16 = read_field(buf, &mut record_size)?;
        let size_start = record_size.consumed_bytes();
        let size: u32 = read_field(buf, &mut record_size)?;
        let version: u32 = read_field(buf, &mut record_size)?;
        let points = [
            read_with(buf, &mut record_size, crate::parser::PointL::parse)?,
            read_with(buf, &mut record_size, crate::parser::PointL::parse)?,
            read_with(buf, &mut record_size, crate::parser::PointL::parse)?,
        ];

        // `byte_count` and `size` include the fixed fields. Bytes beyond
        // `byte_count` do not belong to the data, even if `size` includes them.
        let fixed_fields_size = record_size.consumed_bytes() - size_start;
        let (field, total_size) = core::cmp::min_by_key(
            ("byte_count", u32::from(byte_count)),
            ("size", size),
            |(_, value)| *value,
        );
        let Some(data_length) =
            (total_size as usize).checked_sub(fixed_fields_size)
        else {
            return Err(crate::parser::ParseError::UnexpectedPattern {
                cause: format!(
                    "The {field} field must be at least {fixed_fields_size}, \
                     got {total_size}",
                )
                .into(),
            });
        };
        let data = read_bytes_field(buf, &mut record_size, data_length)?;

        crate::parser::records::consume_remaining_bytes(buf, record_size)?;

        Ok(Self::ENCAPSULATED_POSTSCRIPT {
            record_size,
            record_function,
            byte_count,
            size,
            version,
            points,
            data,
        })
    }
}
