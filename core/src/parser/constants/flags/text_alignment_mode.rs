/// TextAlignmentMode Flags specify the relationship between a reference point
/// and a bounding rectangle, for text alignment. These flags can be combined to
/// specify multiple options, with the restriction that only one flag can be
/// chosen that alters the drawing position in the playback device context.
///
/// Horizontal text alignment is performed when the font has a horizontal
/// default baseline.
#[derive(
    Clone,
    Copy,
    Debug,
    Eq,
    Ord,
    PartialEq,
    PartialOrd,
    strum::FromRepr,
    strum::EnumIter,
)]
#[repr(u16)]
pub enum TextAlignmentMode {
    /// This value 0x0000 has multiple meanings:
    /// - The drawing position in the playback device context MUST NOT be
    ///   updated after each text output call. The reference point MUST be
    ///   passed to the text output function `TA_NOUPDATECP = 0x0000`.
    /// - The reference point MUST be on the left edge of the bounding rectangle
    ///   `TA_LEFT = 0x0000`.
    /// - The reference point MUST be on the top edge of the bounding rectangle
    ///   `TA_TOP = 0x0000`.
    TA_LEFT = 0x0000,
    /// The drawing position in the playback device context MUST be updated
    /// after each text output call. It MUST be used as the reference point.
    TA_UPDATECP = 0x0001,
    /// The reference point MUST be on the right edge of the bounding
    /// rectangle.
    TA_RIGHT = 0x0002,
    /// The reference point MUST be aligned horizontally with the center of the
    /// bounding rectangle.
    TA_CENTER = 0x0006,
    /// The reference point MUST be on the bottom edge of the bounding
    /// rectangle.
    TA_BOTTOM = 0x0008,
    /// The reference point MUST be on the baseline of the text.
    TA_BASELINE = 0x0018,
    /// The text MUST be laid out in right-to-left reading order, instead of
    /// the default left-to-right order. This SHOULD be applied only when the
    /// font that is defined in the playback device context is either Hebrew or
    /// Arabic. (Windows NT 3.1, Windows NT 3.5, and Windows NT 3.51: This
    /// function is not supported.)
    TA_RTLREADING = 0x0100,
}

crate::parser::constants::impl_parser!(TextAlignmentMode, u16);

#[cfg(test)]
mod tests {
    #[test]
    fn parse_reads_a_single_flag() {
        for (value, expected) in [
            (0x0000_u16, Some(super::TextAlignmentMode::TA_LEFT)),
            (0x0001, Some(super::TextAlignmentMode::TA_UPDATECP)),
            (0x0002, Some(super::TextAlignmentMode::TA_RIGHT)),
            (0x0006, Some(super::TextAlignmentMode::TA_CENTER)),
            (0x0008, Some(super::TextAlignmentMode::TA_BOTTOM)),
            (0x0018, Some(super::TextAlignmentMode::TA_BASELINE)),
            (0x0100, Some(super::TextAlignmentMode::TA_RTLREADING)),
            (0x0106, None),
            (0x0200, None),
        ] {
            let actual =
                super::TextAlignmentMode::parse(&mut &value.to_le_bytes()[..])
                    .ok()
                    .map(|(flag, _)| flag);

            assert_eq!(actual, expected, "{value:#06X}");
        }
    }
}
