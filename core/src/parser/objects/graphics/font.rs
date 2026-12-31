use crate::{imports::*, parser::ClipPrecision};

/// The Font object specifies the attributes of a logical font.
#[derive(Clone, Debug)]
pub struct Font {
    /// Height (2 bytes): A 16-bit signed integer that specifies the height, in
    /// logical units, of the font's character cell. The character height is
    /// computed as the character cell height minus the internal leading.
    ///
    /// For all height comparisons, the font mapper SHOULD find the largest
    /// physical font that does not exceed the requested size.
    ///
    /// All Windows versions: mapping the logical font size to the available
    /// physical fonts occurs the first time the logical font needs to be used
    /// in a drawing operation. For the MM_TEXT mapping mode, the following
    /// formula can be used to compute the height of a font with a specified
    /// point size.
    ///
    /// ```text
    /// Height = -MulDiv(PointSize, GetDeviceCaps(hDC, LOGPIXELSY), 72);
    /// ```
    pub height: i16,
    /// Width (2 bytes): A 16-bit signed integer that defines the average
    /// width, in logical units, of characters in the font. If Width is 0x0000,
    /// the aspect ratio of the device SHOULD be matched against the
    /// digitization aspect ratio of the available fonts to find the closest
    /// match, determined by the absolute value of the difference.
    pub width: i16,
    /// Escapement (2 bytes): A 16-bit signed integer that defines the angle,
    /// in tenths of degrees, between the escapement vector and the x-axis of
    /// the device. The escapement vector is parallel to the base line of a row
    /// of text.
    pub escapement: i16,
    /// Orientation (2 bytes): A 16-bit signed integer that defines the angle,
    /// in tenths of degrees, between each character's base line and the x-axis
    /// of the device.
    pub orientation: i16,
    /// Weight (2 bytes): A 16-bit signed integer that defines the weight of
    /// the font in the range 0 through 1000. For example, 400 is normal and
    /// 700 is bold. If this value is 0x0000, a default weight SHOULD be used.
    pub weight: i16,
    /// Italic (1 byte): An 8-bit Boolean value that specifies the italic
    /// attribute of the font.
    pub italic: bool,
    /// Underline (1 byte): An 8-bit Boolean value that specifies the underline
    /// attribute of the font.
    pub underline: bool,
    /// StrikeOut (1 byte): An 8-bit Boolean value that specifies the strikeout
    /// attribute of the font.
    pub strike_out: bool,
    /// CharSet (1 byte): An 8-bit unsigned integer that defines the character
    /// set. It SHOULD be set to a value in the CharacterSet Enumeration.
    ///
    /// The DEFAULT_CHARSET value MAY be used to allow the name and size of a
    /// font to fully describe the logical font. If the specified font name
    /// does not exist, a font in another character set MAY be substituted. The
    /// DEFAULT_CHARSET value is set to a value based on the current system
    /// locale. For example, when the system locale is United States, it is set
    /// to ANSI_CHARSET.
    ///
    /// If a typeface name in the FaceName field is specified, the CharSet
    /// value MUST match the character set of that typeface.
    ///
    /// For the facename "Symbol", this is SYMBOL_CHARSET whatever the file
    /// says. For any other that contains "symbol", apart from "Segoe UI
    /// Symbol", it is SYMBOL_CHARSET if the file says DEFAULT_CHARSET. The
    /// case of the names does not matter.
    pub charset: crate::parser::CharacterSet,
    /// OutPrecision (1 byte): An 8-bit unsigned integer that defines the
    /// output precision. The output precision defines how closely the output
    /// matches the requested font height, width, character orientation,
    /// escapement, pitch, and font type. It MUST be one of the values from the
    /// OutPrecision Enumeration.
    ///
    /// Applications can use the OUT_DEVICE_PRECIS, OUT_RASTER_PRECIS,
    /// OUT_TT_PRECIS, and OUT_PS_ONLY_PRECIS values to control how the font
    /// mapper selects a font when the operating system contains more than one
    /// font with a specified name. For example, if an operating system
    /// contains a font named "Symbol" in raster and TrueType forms, specifying
    /// OUT_TT_PRECIS forces the font mapper to select the TrueType version.
    /// Specifying OUT_TT_ONLY_PRECIS forces the font mapper to select a
    /// TrueType font, even if it substitutes a TrueType font of another name.
    pub out_precision: crate::parser::OutPrecision,
    /// ClipPrecision (1 byte): An 8-bit unsigned integer that defines the
    /// clipping precision. The clipping precision defines how to clip
    /// characters that are partially outside the clipping region. It MUST be a
    /// combination of one or more of the bit settings in the ClipPrecision
    /// Flags.
    ///
    /// CLIP_DEFAULT_PRECIS has no bit of its own, so it is only in the set if
    /// no other flag is. Undefined bits are dropped.
    pub clip_precision: BTreeSet<ClipPrecision>,
    /// Quality (1 byte): An 8-bit unsigned integer that defines the output
    /// quality. The output quality defines how carefully to attempt to match
    /// the logical font attributes to those of an actual physical font. It
    /// MUST be one of the values in the FontQuality Enumeration.
    pub quality: crate::parser::FontQuality,
    /// PitchAndFamily (1 byte): A PitchAndFamily Object that defines the pitch
    /// and the family of the font. Font families specify the look of fonts in
    /// a general way and are intended for specifying fonts when the exact
    /// typeface wanted is not available.
    pub pitch_and_family: crate::parser::PitchAndFamily,
    /// Facename (32 bytes): A null-terminated string of up to 32 8-bit Latin-1
    /// [ISO/IEC-8859-1] ANSI characters that specifies the typeface name of
    /// the font. Any characters following the terminating null are ignored.
    pub facename: String,
    /// Fallback facename: The facename interpreted according to the
    /// specified charset, if the result is another name without replaced
    /// characters. SYMBOL_CHARSET is not applied to names. With that charset,
    /// this is "Symbol" for any other facename that contains "symbol", and
    /// empty for the rest. This is an extra field to help with font matching.
    pub fallback_facename: Vec<String>,
}

impl Font {
    /// The largest size of the Facename field in bytes.
    pub(crate) const FACENAME_SIZE: usize = 32;

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip_all,
        err(level = tracing::Level::ERROR, Display),
    ))]
    pub fn parse<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        use crate::parser::records::{read_field, read_with};

        let mut consumed_bytes: usize = 0;
        let height = read_field(buf, &mut consumed_bytes)?;
        let width = read_field(buf, &mut consumed_bytes)?;
        let escapement = read_field(buf, &mut consumed_bytes)?;
        let orientation = read_field(buf, &mut consumed_bytes)?;
        let weight = read_field(buf, &mut consumed_bytes)?;
        let italic = Self::read_bool(buf, &mut consumed_bytes)?;
        let underline = Self::read_bool(buf, &mut consumed_bytes)?;
        let strike_out = Self::read_bool(buf, &mut consumed_bytes)?;
        let charset = read_with(buf, &mut consumed_bytes, |b| {
            crate::parser::CharacterSet::parse_or(
                b,
                crate::parser::CharacterSet::DEFAULT_CHARSET,
            )
        })?;
        let out_precision = read_with(buf, &mut consumed_bytes, |b| {
            crate::parser::OutPrecision::parse_or(
                b,
                crate::parser::OutPrecision::OUT_DEFAULT_PRECIS,
            )
        })?;
        let clip_precision =
            Self::read_clip_precision(buf, &mut consumed_bytes)?;
        let quality = read_with(buf, &mut consumed_bytes, |b| {
            crate::parser::FontQuality::parse_or(
                b,
                crate::parser::FontQuality::DEFAULT_QUALITY,
            )
        })?;
        let pitch_and_family = read_with(
            buf,
            &mut consumed_bytes,
            crate::parser::PitchAndFamily::parse,
        )?;

        let mut field = [0; Self::FACENAME_SIZE];
        let bytes = Self::read_facename(buf, &mut consumed_bytes, &mut field)?;
        let facename =
            crate::parser::bytes_into_utf8(bytes, Self::FACENAME_CHARSET);
        let charset = Self::text_charset(&facename, charset);
        let fallback_facename =
            Self::fallback_facename(bytes, &facename, charset);

        Ok((
            Self {
                height,
                width,
                escapement,
                orientation,
                weight,
                italic,
                underline,
                strike_out,
                charset,
                out_precision,
                clip_precision,
                quality,
                pitch_and_family,
                facename,
                fallback_facename,
            },
            consumed_bytes,
        ))
    }
}

impl Font {
    /// The facename is Latin-1, whatever the character set of the font.
    const FACENAME_CHARSET: crate::parser::CharacterSet =
        crate::parser::CharacterSet::ANSI_CHARSET;
    const SYMBOL: &str = "Symbol";

    /// Returns true when `s` contains the substring "symbol" under
    /// ASCII case folding, without allocating an intermediate
    /// lowercased copy.
    fn contains_symbol(s: &str) -> bool {
        let bytes = s.as_bytes();
        let needle = Self::SYMBOL.as_bytes();
        if bytes.len() < needle.len() {
            return false;
        }
        bytes.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle))
    }

    /// Returns the names to look for if there is no font named `facename`.
    /// `bytes` is the facename as it is in the file.
    fn fallback_facename(
        bytes: &[u8],
        facename: &str,
        charset: crate::parser::CharacterSet,
    ) -> Vec<String> {
        // SYMBOL_CHARSET is only meant for the texts in the font. Its name
        // consists of Latin letters.
        if charset == crate::parser::CharacterSet::SYMBOL_CHARSET {
            return if Self::contains_symbol(facename)
                && !facename.eq_ignore_ascii_case(Self::SYMBOL)
            {
                vec![Self::SYMBOL.to_owned()]
            } else {
                vec![]
            };
        }

        // Some other character sets are decoded like FACENAME_CHARSET.
        if <&encoding_rs::Encoding>::from(charset)
            == <&encoding_rs::Encoding>::from(Self::FACENAME_CHARSET)
        {
            return vec![];
        }

        let decoded = crate::parser::bytes_into_utf8(bytes, charset);

        // No font has a name with replaced characters.
        if decoded == facename || decoded.contains(char::REPLACEMENT_CHARACTER)
        {
            vec![]
        } else {
            vec![decoded]
        }
    }

    /// Reads an 8-bit Boolean value, which only 0x01 sets.
    fn read_bool<R: crate::Read>(
        buf: &mut R,
        consumed_bytes: &mut usize,
    ) -> Result<bool, crate::parser::ParseError> {
        let v: u8 = crate::parser::records::read_field(buf, consumed_bytes)?;

        Ok(v == 0x01)
    }

    /// Reads the combined ClipPrecision Flags. Undefined bits are no error,
    /// because nothing is drawn with the flags and an error would make the
    /// whole file unreadable.
    fn read_clip_precision<R: crate::Read>(
        buf: &mut R,
        consumed_bytes: &mut usize,
    ) -> Result<BTreeSet<ClipPrecision>, crate::parser::ParseError> {
        use strum::IntoEnumIterator;

        let value: u8 =
            crate::parser::records::read_field(buf, consumed_bytes)?;
        let mut flags = ClipPrecision::iter()
            .filter(|flag| value & (*flag as u8) != 0)
            .collect::<BTreeSet<_>>();
        let undefined_bits =
            flags.iter().fold(value, |bits, flag| bits & !(*flag as u8));

        if undefined_bits != 0 {
            debug!(
                undefined_bits = %format_args!("{undefined_bits:#04X}"),
                "undefined ClipPrecision Flags are dropped",
            );
        }

        if flags.is_empty() {
            flags.insert(ClipPrecision::CLIP_DEFAULT_PRECIS);
        }

        Ok(flags)
    }

    /// Reads the Facename field into `field` and returns the bytes before its
    /// terminating null, or all of them if there is none.
    ///
    /// The specification defines a field of 32 bytes, but the records of real
    /// files can end earlier.
    fn read_facename<'a, R: crate::Read>(
        buf: &mut R,
        consumed_bytes: &mut usize,
        field: &'a mut [u8; Self::FACENAME_SIZE],
    ) -> Result<&'a [u8], crate::parser::ParseError> {
        let mut len = 0;

        while len < field.len() {
            let c = buf.read(&mut field[len..]).map_err(|err| {
                crate::parser::ReadError::new(format_args!("{err:?}"))
            })?;

            if c == 0 {
                break;
            }

            len += c;
        }

        *consumed_bytes += len;

        let end = field[..len].iter().position(|&b| b == 0).unwrap_or(len);

        Ok(&field[..end])
    }

    /// Returns the character set of the texts in the font `facename`.
    fn text_charset(
        facename: &str,
        charset: crate::parser::CharacterSet,
    ) -> crate::parser::CharacterSet {
        /// A Unicode font, which has Latin letters as well
        const SEGOE_UI_SYMBOL: &str = "Segoe UI Symbol";

        // "Symbol" has no Latin letters, so any other character set is wrong.
        // DEFAULT_CHARSET leaves the choice to the font, of which only the
        // name is known.
        let is_overridden = facename.eq_ignore_ascii_case(Self::SYMBOL)
            || (charset == crate::parser::CharacterSet::DEFAULT_CHARSET
                && Self::contains_symbol(facename)
                && !facename.eq_ignore_ascii_case(SEGOE_UI_SYMBOL));

        if is_overridden {
            crate::parser::CharacterSet::SYMBOL_CHARSET
        } else {
            charset
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a 50-byte Font payload (18 byte header + 32 byte facename).
    fn build_font(facename: &[u8]) -> Vec<u8> {
        let mut data = Vec::new();
        // 18-byte header: 5 i16 fields + 3 u8 booleans + 5 u8 enums.
        data.extend_from_slice(&12_i16.to_le_bytes()); // height
        data.extend_from_slice(&0_i16.to_le_bytes()); // width
        data.extend_from_slice(&0_i16.to_le_bytes()); // escapement
        data.extend_from_slice(&0_i16.to_le_bytes()); // orientation
        data.extend_from_slice(&400_i16.to_le_bytes()); // weight
        data.push(0); // italic
        data.push(0); // underline
        data.push(0); // strike_out
        data.push(0); // charset (ANSI_CHARSET)
        data.push(0); // out_precision (OUT_DEFAULT_PRECIS)
        data.push(0); // clip_precision (CLIP_DEFAULT_PRECIS)
        data.push(0); // quality (DEFAULT_QUALITY)
        data.push(0); // pitch_and_family (FF_DONTCARE | DEFAULT_PITCH)
        // facename: up to 32 bytes, NUL-terminated.
        let mut name = vec![0u8; 32];
        let len = facename.len().min(31);
        name[..len].copy_from_slice(&facename[..len]);
        data.extend_from_slice(&name);
        data
    }

    /// Returns a single byte at a time, and then `end`.
    struct SlowReader<'a> {
        data: &'a [u8],
        end: Result<usize, embedded_io::ErrorKind>,
    }

    impl embedded_io::ErrorType for SlowReader<'_> {
        type Error = embedded_io::ErrorKind;
    }

    impl crate::Read for SlowReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
            let Some((&first, rest)) = self.data.split_first() else {
                return self.end;
            };

            buf[0] = first;
            self.data = rest;
            Ok(1)
        }
    }

    /// Nothing is drawn with most of these values, and an unknown one must not
    /// make the file unreadable.
    #[test]
    fn unknown_values_fall_back_to_the_default() {
        use crate::parser::{FamilyFont, OutPrecision};

        let mut data = build_font(b"Arial");
        data[13..18].copy_from_slice(&[0xFE, 0x0B, 0x0C, 0x06, 0xF2]);
        let (font, consumed) = Font::parse(&mut &data[..]).unwrap();

        assert_eq!(font.charset, crate::parser::CharacterSet::DEFAULT_CHARSET);
        assert_eq!(font.out_precision, OutPrecision::OUT_DEFAULT_PRECIS);
        assert_eq!(
            font.clip_precision,
            BTreeSet::from([ClipPrecision::CLIP_DEFAULT_PRECIS]),
        );
        assert_eq!(font.quality, crate::parser::FontQuality::DEFAULT_QUALITY);
        assert_eq!(font.pitch_and_family.family, FamilyFont::FF_DONTCARE);
        assert_eq!(font.facename, "Arial");
        assert_eq!(consumed, data.len());
    }

    #[test]
    fn known_values_are_kept() {
        use crate::parser::{FamilyFont, OutPrecision};

        let mut data = build_font(b"Arial");
        data[13..18].copy_from_slice(&[0xA1, 0x04, 0x10, 0x05, 0x22]);
        let (font, _) = Font::parse(&mut &data[..]).unwrap();

        assert_eq!(font.charset, crate::parser::CharacterSet::GREEK_CHARSET);
        assert_eq!(font.out_precision, OutPrecision::OUT_TT_PRECIS);
        assert_eq!(
            font.clip_precision,
            BTreeSet::from([ClipPrecision::CLIP_LH_ANGLES]),
        );
        assert_eq!(font.quality, crate::parser::FontQuality::CLEARTYPE_QUALITY);
        assert_eq!(font.pitch_and_family.family, FamilyFont::FF_SWISS);
    }

    /// Undefined bits are dropped, and the default is only there without any
    /// other flag.
    #[test]
    fn clip_precision_keeps_every_flag() {
        use super::ClipPrecision as Flags;

        let mut data = build_font(b"Arial");

        for (value, expected) in [
            (0x00, &[Flags::CLIP_DEFAULT_PRECIS][..]),
            (0x01, &[Flags::CLIP_CHARACTER_PRECIS]),
            (0x02, &[Flags::CLIP_STROKE_PRECIS]),
            (0x10, &[Flags::CLIP_LH_ANGLES]),
            (0x20, &[Flags::CLIP_TT_ALWAYS]),
            (0x40, &[Flags::CLIP_DFA_DISABLE]),
            (0x80, &[Flags::CLIP_EMBEDDED]),
            (0x12, &[Flags::CLIP_STROKE_PRECIS, Flags::CLIP_LH_ANGLES]),
            (0x90, &[Flags::CLIP_LH_ANGLES, Flags::CLIP_EMBEDDED]),
            (0xF3, &[
                Flags::CLIP_CHARACTER_PRECIS,
                Flags::CLIP_STROKE_PRECIS,
                Flags::CLIP_LH_ANGLES,
                Flags::CLIP_TT_ALWAYS,
                Flags::CLIP_DFA_DISABLE,
                Flags::CLIP_EMBEDDED,
            ]),
            (0x04, &[Flags::CLIP_DEFAULT_PRECIS]),
            (0x08, &[Flags::CLIP_DEFAULT_PRECIS]),
            (0x1C, &[Flags::CLIP_LH_ANGLES]),
        ] {
            data[15] = value;
            let (font, consumed) = Font::parse(&mut &data[..]).unwrap();

            assert!(
                font.clip_precision.iter().eq(expected),
                "{value:#04X}: {:?}",
                font.clip_precision,
            );
            assert_eq!(consumed, data.len(), "{value:#04X}");
        }
    }

    /// Only the facename can be shorter than its field.
    #[test]
    fn parse_requires_the_fields_before_the_facename() {
        let data = build_font(b"Arial");

        for len in 0..18 {
            let err = Font::parse(&mut &data[..len]).unwrap_err();

            assert!(
                matches!(
                    err,
                    crate::parser::ParseError::FailedReadBuffer { .. }
                ),
                "{len} bytes: {err:?}",
            );
        }

        let (font, consumed) = Font::parse(&mut &data[..18]).unwrap();

        assert_eq!(font.facename, "");
        assert_eq!(consumed, 18);
    }

    #[test]
    fn parse_basic_font() {
        let data = build_font(b"Arial");
        let mut reader = &data[..];
        let (font, consumed) = Font::parse(&mut reader).unwrap();
        assert_eq!(font.height, 12);
        assert_eq!(font.weight, 400);
        assert!(!font.italic);
        assert_eq!(font.facename, "Arial");
        assert_eq!(consumed, 50);
    }

    #[test]
    fn parse_reads_every_field_before_the_enumerations() {
        let mut data = build_font(b"Arial");
        for (field, value) in
            data.chunks_exact_mut(2).zip([-12_i16, 34, -56, 78, 900])
        {
            field.copy_from_slice(&value.to_le_bytes());
        }

        for (flags, expected) in [
            ([1, 0, 0], [true, false, false]),
            ([0, 1, 0], [false, true, false]),
            ([0, 0, 1], [false, false, true]),
            ([2, 0xFF, 0], [false; 3]),
        ] {
            data[10..13].copy_from_slice(&flags);
            let (font, _) = Font::parse(&mut &data[..]).unwrap();

            assert_eq!(font.height, -12);
            assert_eq!(font.width, 34);
            assert_eq!(font.escapement, -56);
            assert_eq!(font.orientation, 78);
            assert_eq!(font.weight, 900);
            assert_eq!(
                [font.italic, font.underline, font.strike_out],
                expected,
                "{flags:?}",
            );
        }
    }

    #[test]
    fn symbol_fonts_are_known_by_name_and_charset() {
        use crate::parser::CharacterSet::{
            ANSI_CHARSET, DEFAULT_CHARSET, SYMBOL_CHARSET,
        };

        for (facename, charset, expected, fallback) in [
            ("Symbol", ANSI_CHARSET, SYMBOL_CHARSET, &[][..]),
            ("Symbol", DEFAULT_CHARSET, SYMBOL_CHARSET, &[]),
            ("Symbol", SYMBOL_CHARSET, SYMBOL_CHARSET, &[]),
            ("SYMBOL", ANSI_CHARSET, SYMBOL_CHARSET, &[]),
            ("Euclid Symbol", ANSI_CHARSET, ANSI_CHARSET, &[]),
            ("Euclid Symbol", DEFAULT_CHARSET, SYMBOL_CHARSET, &["Symbol"]),
            ("Euclid Symbol", SYMBOL_CHARSET, SYMBOL_CHARSET, &["Symbol"]),
            ("my symbols", DEFAULT_CHARSET, SYMBOL_CHARSET, &["Symbol"]),
            ("Segoe UI Symbol", ANSI_CHARSET, ANSI_CHARSET, &[]),
            ("Segoe UI Symbol", DEFAULT_CHARSET, DEFAULT_CHARSET, &[]),
            ("segoe ui symbol", DEFAULT_CHARSET, DEFAULT_CHARSET, &[]),
            ("Segoe UI Symbol", SYMBOL_CHARSET, SYMBOL_CHARSET, &["Symbol"]),
            ("Wingdings", DEFAULT_CHARSET, DEFAULT_CHARSET, &[]),
            ("Wingdings", SYMBOL_CHARSET, SYMBOL_CHARSET, &[]),
            ("", SYMBOL_CHARSET, SYMBOL_CHARSET, &[]),
        ] {
            let mut data = build_font(facename.as_bytes());
            data[13] = charset as u8;
            let (font, _) = Font::parse(&mut &data[..]).unwrap();

            assert_eq!(font.facename, facename, "{charset:?}");
            assert_eq!(font.charset, expected, "{facename:?} {charset:?}");
            assert_eq!(
                font.fallback_facename, fallback,
                "{facename:?} {charset:?}",
            );
        }
    }

    /// A reader can return fewer bytes than there are left.
    #[test]
    fn parse_reads_the_facename_in_parts() {
        let long = [b'A'; 40];
        let mut data = build_font(b"");

        for (name, len, expected) in [
            (&b"Arial"[..], 50, "Arial"),
            (b"Arial", 22, "Aria"),
            (b"Arial", 18, ""),
            (b"Arial\0Mono", 50, "Arial"),
            (&long, 58, "A".repeat(32).as_str()),
        ] {
            data.truncate(18);
            data.extend_from_slice(name);
            data.resize(len, 0);
            let mut reader = SlowReader { data: &data, end: Ok(0) };
            let (font, consumed) = Font::parse(&mut reader).unwrap();

            assert_eq!(font.facename, expected, "{len} bytes");
            assert_eq!(consumed, len.min(50), "{expected:?}");
        }
    }

    #[test]
    fn parse_reports_a_failed_read_of_the_facename() {
        let data = build_font(b"Arial");

        for len in [18, 20, 49] {
            let mut reader = SlowReader {
                data: &data[..len],
                end: Err(embedded_io::ErrorKind::TimedOut),
            };
            let err = Font::parse(&mut reader).unwrap_err();

            assert!(
                matches!(
                    err,
                    crate::parser::ParseError::FailedReadBuffer { .. }
                ),
                "{len} bytes: {err:?}",
            );
            assert!(err.to_string().ends_with("TimedOut"), "{err}");
        }
    }

    /// The facename is read as ANSI_CHARSET, and what the charset of the font
    /// makes of it is a fallback if that differs.
    #[test]
    fn fallback_facename_depends_on_charset() {
        use crate::parser::CharacterSet;

        for (charset, bytes, expected) in [
            (CharacterSet::ANSI_CHARSET, &b"\xE1"[..], Some(("á", &[][..]))),
            (CharacterSet::DEFAULT_CHARSET, b"\xE1", Some(("á", &[]))),
            (CharacterSet::MAC_CHARSET, b"\xE1", Some(("á", &[]))),
            (CharacterSet::GREEK_CHARSET, b"\xE1", Some(("á", &["α"]))),
            (CharacterSet::GREEK_CHARSET, b"Arial", Some(("Arial", &[]))),
            // Names are never decoded as symbols.
            (CharacterSet::SYMBOL_CHARSET, b"a", Some(("a", &[]))),
            (
                CharacterSet::SHIFTJIS_CHARSET,
                b"\x82\xA0",
                Some(("‚\u{A0}", &["あ"])),
            ),
            (CharacterSet::OEM_CHARSET, b"\x82", Some(("‚", &["é"]))),
            (CharacterSet::JOHAB_CHARSET, b"\x88\x61", Some(("ˆa", &[]))),
            // The first half of a character of two bytes
            (CharacterSet::SHIFTJIS_CHARSET, b"\x82", Some(("‚", &[]))),
        ] {
            let mut data = build_font(bytes);
            data[13] = charset as u8;

            let actual = Font::parse(&mut &data[..])
                .ok()
                .map(|(font, _)| (font.facename, font.fallback_facename));
            let expected = expected.map(|(facename, fallback)| {
                (
                    facename.to_owned(),
                    fallback.iter().map(|&v| v.to_owned()).collect::<Vec<_>>(),
                )
            });

            assert_eq!(actual, expected, "{charset:?} {bytes:?}");
        }
    }
}
