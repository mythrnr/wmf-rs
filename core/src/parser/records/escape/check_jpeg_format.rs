impl crate::parser::META_ESCAPE {
    pub(crate) fn parse_as_CHECKJPEGFORMAT<R: crate::Read>(
        buf: &mut R,
        mut record_size: crate::parser::RecordSize,
        record_function: u16,
    ) -> Result<Self, crate::parser::ParseError> {
        let (byte_count, jpeg_buffer) =
            Self::read_sized_payload(buf, &mut record_size)?;

        Ok(Self::CHECKJPEGFORMAT {
            record_size,
            record_function,
            byte_count,
            jpeg_buffer,
        })
    }
}
