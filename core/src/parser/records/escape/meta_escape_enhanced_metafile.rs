impl crate::parser::META_ESCAPE {
    pub(crate) fn parse_as_META_ESCAPE_ENHANCED_METAFILE<R: crate::Read>(
        buf: &mut R,
        mut record_size: crate::parser::RecordSize,
        record_function: u16,
    ) -> Result<Self, crate::parser::ParseError> {
        use crate::parser::{
            MetafileEscapes,
            records::{read_bytes_field, read_field},
        };

        const COMMENT_IDENTIFIER: u32 = 0x4346_4D57;
        /// The size of the fields from CommentIdentifier to
        /// EnhancedMetafileDataSize, which ByteCount includes.
        const FIXED_FIELDS_SIZE: u32 = 34;
        const MAX_CURRENT_RECORD_SIZE: u32 = 8192;

        let byte_count: u16 = read_field(buf, &mut record_size)?;
        let data_size = usize::from(byte_count);
        let identifier = if data_size >= size_of_val(&COMMENT_IDENTIFIER) {
            Some(crate::parser::records::read_array(buf, &mut record_size)?)
        } else {
            None
        };

        // Applications also store comments of their own with this escape
        // function. Only the identifier tells whether the rest is laid out for
        // an EMF.
        if identifier != Some(COMMENT_IDENTIFIER.to_le_bytes()) {
            let mut escape_data =
                identifier.map(crate::imports::Vec::from).unwrap_or_default();
            escape_data.extend(read_bytes_field(
                buf,
                &mut record_size,
                data_size - escape_data.len(),
            )?);

            crate::parser::records::consume_remaining_bytes(buf, record_size)?;

            return Ok(Self::GENERIC {
                record_size,
                record_function,
                escape_function: MetafileEscapes::META_ESCAPE_ENHANCED_METAFILE,
                byte_count,
                escape_data,
            });
        }

        let comment_type: u32 = read_field(buf, &mut record_size)?;
        let version: u32 = read_field(buf, &mut record_size)?;
        let checksum: u16 = read_field(buf, &mut record_size)?;
        let flags: u32 = read_field(buf, &mut record_size)?;
        let comment_record_count: u32 = read_field(buf, &mut record_size)?;
        let current_record_size: u32 = read_field(buf, &mut record_size)?;
        let remaining_bytes: u32 = read_field(buf, &mut record_size)?;
        let enhanced_metafile_data_size: u32 =
            read_field(buf, &mut record_size)?;

        crate::parser::ParseError::expect_eq(
            "comment_type",
            comment_type,
            0x0000_0001_u32,
        )?;
        crate::parser::ParseError::expect_eq("flags", flags, 0x0000_0000_u32)?;
        crate::parser::ParseError::expect_le(
            "current_record_size",
            current_record_size,
            MAX_CURRENT_RECORD_SIZE,
        )?;
        // MS-WMF defines ByteCount with the size of the whole EMF. Files with
        // a divided EMF can have the size of the part in the record instead,
        // which is never larger, so this accepts both.
        crate::parser::ParseError::expect_le(
            "34 + current_record_size (vs byte_count)",
            FIXED_FIELDS_SIZE + current_record_size,
            u32::from(byte_count),
        )?;

        let enhanced_metafile_data = read_bytes_field(
            buf,
            &mut record_size,
            current_record_size as usize,
        )?;

        crate::parser::records::consume_remaining_bytes(buf, record_size)?;

        Ok(Self::META_ESCAPE_ENHANCED_METAFILE {
            record_size,
            record_function,
            byte_count,
            comment_identifier: COMMENT_IDENTIFIER,
            comment_type,
            version,
            checksum,
            flags,
            comment_record_count,
            current_record_size,
            remaining_bytes,
            enhanced_metafile_data_size,
            enhanced_metafile_data,
        })
    }
}
