impl crate::parser::META_ESCAPE {
    pub(crate) fn parse_as_GETCOLORTABLE<R: crate::Read>(
        buf: &mut R,
        mut record_size: crate::parser::RecordSize,
        record_function: u16,
    ) -> Result<Self, crate::parser::ParseError> {
        use crate::parser::records::{
            discard_bytes, read_bytes_field, read_field,
        };

        let byte_count: u16 = read_field(buf, &mut record_size)?;
        // ByteCount does not include the fields up to itself.
        let data_start = record_size.consumed_bytes();
        let start: u16 = read_field(buf, &mut record_size)?;
        let min_start = record_size.consumed_bytes();

        let color_table_end = data_start + usize::from(byte_count);

        crate::parser::ParseError::expect_le(
            "start (vs end of the record data)",
            u32::from(start),
            color_table_end as u32,
        )?;

        let Some(undefined_space_size) =
            usize::from(start).checked_sub(min_start)
        else {
            return Err(crate::parser::ParseError::UnexpectedPattern {
                cause: format!(
                    "The start field must be at least {min_start}, got {start}",
                )
                .into(),
            });
        };

        discard_bytes(buf, &mut record_size, undefined_space_size)?;

        let color_table_buffer = read_bytes_field(
            buf,
            &mut record_size,
            color_table_end - usize::from(start),
        )?;

        crate::parser::records::consume_remaining_bytes(buf, record_size)?;

        Ok(Self::GETCOLORTABLE {
            record_size,
            record_function,
            byte_count,
            start,
            color_table_buffer,
        })
    }
}
