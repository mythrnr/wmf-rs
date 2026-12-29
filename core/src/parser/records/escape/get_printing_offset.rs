impl crate::parser::META_ESCAPE {
    pub(crate) fn parse_as_GETPRINTINGOFFSET<R: crate::Read>(
        buf: &mut R,
        mut record_size: crate::parser::RecordSize,
        record_function: u16,
    ) -> Result<Self, crate::parser::ParseError> {
        let byte_count = Self::read_empty_payload(buf, &mut record_size)?;

        Ok(Self::GETPRINTINGOFFSET { record_size, record_function, byte_count })
    }
}
