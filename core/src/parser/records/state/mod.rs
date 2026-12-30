//! Implementation of the definitions in Section 2.3.5 of the WMF
//! specifications.

mod animate_palette;
mod exclude_clip_rect;
mod intersect_clip_rect;
mod move_to;
mod offset_clip_rgn;
mod offset_viewport_org;
mod offset_window_org;
mod realize_palette;
mod resize_palette;
mod restore_dc;
mod save_dc;
mod scale_viewport_ext;
mod scale_window_ext;
mod set_bk_color;
mod set_bk_mode;
mod set_layout;
mod set_map_mode;
mod set_mapper_flags;
mod set_pal_entries;
mod set_polyfill_mode;
mod set_relabs;
mod set_rop2;
mod set_stretch_blt_mode;
mod set_text_align;
mod set_text_char_extra;
mod set_text_color;
mod set_text_justification;
mod set_viewport_ext;
mod set_viewport_org;
mod set_window_ext;
mod set_window_org;

pub use self::{
    animate_palette::*, exclude_clip_rect::*, intersect_clip_rect::*,
    move_to::*, offset_clip_rgn::*, offset_viewport_org::*,
    offset_window_org::*, realize_palette::*, resize_palette::*, restore_dc::*,
    save_dc::*, scale_viewport_ext::*, scale_window_ext::*, set_bk_color::*,
    set_bk_mode::*, set_layout::*, set_map_mode::*, set_mapper_flags::*,
    set_pal_entries::*, set_polyfill_mode::*, set_relabs::*, set_rop2::*,
    set_stretch_blt_mode::*, set_text_align::*, set_text_char_extra::*,
    set_text_color::*, set_text_justification::*, set_viewport_ext::*,
    set_viewport_org::*, set_window_ext::*, set_window_org::*,
};

/// Reads the Reserved field behind a mode of 2 bytes, which some versions of
/// Windows do not write.
fn read_optional_reserved<R: crate::Read>(
    buf: &mut R,
    record_size: &mut crate::parser::RecordSize,
) -> Result<Option<[u8; 2]>, crate::parser::ParseError> {
    /// The mode has one WORD.
    const WORDS_WITHOUT_RESERVED: u32 =
        crate::parser::RecordSize::HEADER_WORDS + 1;

    if u32::from(*record_size) <= WORDS_WITHOUT_RESERVED {
        return Ok(None);
    }

    crate::parser::records::read_array(buf, record_size).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::records::test_helpers::{
        build_record, parse_record_header,
    };

    /// Some versions of Windows leave out the Reserved field.
    #[test]
    fn reserved_is_optional() {
        type Parse = fn(&[u8]) -> Option<Option<[u8; 2]>>;

        macro_rules! parse {
            ($t:ident) => {
                (stringify!($t), crate::parser::RecordType::$t, |data| {
                    let (rs, rf, mut reader) = parse_record_header(data);
                    let record = $t::parse(&mut reader, rs, rf).ok()?;
                    assert!(reader.is_empty(), stringify!($t));
                    Some(record.reserved)
                })
            };
        }

        let records: [(&str, crate::parser::RecordType, Parse); 5] = [
            parse!(META_SETBKMODE),
            parse!(META_SETPOLYFILLMODE),
            parse!(META_SETROP2),
            parse!(META_SETSTRETCHBLTMODE),
            parse!(META_SETTEXTALIGN),
        ];

        for (name, record_type, parse) in records {
            for (words, payload, expected) in [
                (4, &[1, 0][..], Some(None)),
                (5, &[1, 0, 7, 8], Some(Some([7, 8]))),
                (6, &[1, 0, 7, 8, 9, 9], Some(Some([7, 8]))),
                (5, &[1, 0, 7], None),
            ] {
                let data = build_record(words, record_type as u16, payload);

                assert_eq!(parse(&data), expected, "{name}: {payload:?}");
            }
        }
    }

    #[test]
    fn layout_has_a_reserved_field() {
        for (payload, expected) in
            [(&[1, 0, 7, 8][..], Some([7, 8])), (&[1, 0, 7], None)]
        {
            let data = build_record(
                5,
                crate::parser::RecordType::META_SETLAYOUT as u16,
                payload,
            );
            let (rs, rf, mut reader) = parse_record_header(&data);
            let actual = META_SETLAYOUT::parse(&mut reader, rs, rf)
                .ok()
                .map(|record| record.reserved);

            assert_eq!(actual, expected, "{payload:?}");
        }
    }
}
