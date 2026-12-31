impl crate::parser::META_ESCAPE {
    pub(crate) fn parse_as_GENERIC<R: crate::Read>(
        buf: &mut R,
        mut record_size: crate::parser::RecordSize,
        record_function: u16,
        escape_function: crate::parser::MetafileEscapes,
    ) -> Result<Self, crate::parser::ParseError> {
        let (byte_count, escape_data) =
            Self::read_sized_payload(buf, &mut record_size)?;

        Ok(Self::GENERIC {
            record_size,
            record_function,
            escape_function,
            byte_count,
            escape_data,
        })
    }
}
