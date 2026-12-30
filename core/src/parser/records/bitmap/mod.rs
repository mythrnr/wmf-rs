//! Implementation of the definitions in Section 2.3.1 of the WMF
//! specifications.

mod bit_blt;
mod dib_bit_blt;
mod dib_stretch_blt;
mod set_dib_to_dev;
mod stretch_blt;
mod stretch_dib;

pub use self::{
    bit_blt::*, dib_bit_blt::*, dib_stretch_blt::*, set_dib_to_dev::*,
    stretch_blt::*, stretch_dib::*,
};

/// Reads the Reserved field of a record that can leave out its bitmap, which
/// only exists without one. Returns `None` if the record contains a bitmap.
///
/// Without a bitmap, the record has the size that the upper byte of its
/// RecordFunction gives.
fn read_reserved_without_bitmap<R: crate::Read>(
    buf: &mut R,
    record_size: &mut crate::parser::RecordSize,
    record_function: u16,
) -> Result<Option<[u8; 2]>, crate::parser::ParseError> {
    let words_without_bitmap = u32::from(record_function >> 8)
        + crate::parser::RecordSize::HEADER_WORDS;

    if u32::from(*record_size) == words_without_bitmap {
        crate::parser::records::read_array(buf, record_size).map(Some)
    } else {
        Ok(None)
    }
}

/// Parses the bitmap of a record that has no ColorUsage field: its color table
/// always contains RGB values.
fn parse_dib_without_color_usage<R: crate::Read>(
    buf: &mut R,
) -> Result<
    (crate::parser::DeviceIndependentBitmap, usize),
    crate::parser::ParseError,
> {
    crate::parser::DeviceIndependentBitmap::parse_with_color_usage(
        buf,
        crate::parser::ColorUsage::DIB_RGB_COLORS,
    )
}
