/// The META_SETBKCOLOR Record sets the background color in the playback device
/// context to a specified color, or to the nearest physical color if the device
/// cannot represent the specified color.
#[derive(Clone, Debug)]
pub struct META_SETBKCOLOR {
    /// RecordSize (4 bytes): A 32-bit unsigned integer that defines the number
    /// of WORD structures, defined in [MS-DTYP] section 2.2.61, in the WMF
    /// record.
    pub record_size: crate::parser::RecordSize,
    /// RecordFunction (2 bytes): A 16-bit unsigned integer that defines this
    /// WMF record type. The lower byte MUST match the lower byte of the
    /// RecordType Enumeration table value META_SETBKCOLOR.
    pub record_function: u16,
    /// ColorRef (4 bytes): A 32-bit ColorRef Object that defines the color
    /// value.
    pub color_ref: crate::parser::ColorRef,
}

impl META_SETBKCOLOR {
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
        use crate::parser::records::read_with;

        crate::parser::records::check_lower_byte_matches(
            record_function,
            crate::parser::RecordType::META_SETBKCOLOR,
        )?;

        let color_ref =
            read_with(buf, &mut record_size, crate::parser::ColorRef::parse)?;

        crate::parser::records::consume_remaining_bytes(buf, record_size)?;

        Ok(Self { record_size, record_function, color_ref })
    }
}
