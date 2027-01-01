/// The CharacterSet Enumeration defines the possible sets of character glyphs
/// that are defined in fonts for graphics output.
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
#[repr(u8)]
pub enum CharacterSet {
    /// Specifies the English character set.
    ANSI_CHARSET = 0x00000000,
    /// Specifies a character set based on the current system locale; for
    /// example, when the system locale is United States English, the default
    /// character set is ANSI_CHARSET.
    DEFAULT_CHARSET = 0x00000001,
    /// Specifies a character set of symbols.
    SYMBOL_CHARSET = 0x00000002,
    /// Specifies the Apple Macintosh character set.
    MAC_CHARSET = 0x0000004D,
    /// Specifies the Japanese character set.
    SHIFTJIS_CHARSET = 0x00000080,
    /// Also spelled "Hangeul". Specifies the Hangul Korean character set.
    HANGUL_CHARSET = 0x00000081,
    /// Also spelled "Johap". Specifies the Johab Korean character set.
    JOHAB_CHARSET = 0x00000082,
    /// Specifies the "simplified" Chinese character set for People's Republic
    /// of China.
    GB2312_CHARSET = 0x00000086,
    /// Specifies the "traditional" Chinese character set, used mostly in
    /// Taiwan and in the Hong Kong and Macao Special Administrative Regions.
    CHINESEBIG5_CHARSET = 0x00000088,
    /// Specifies the Greek character set.
    GREEK_CHARSET = 0x000000A1,
    /// Specifies the Turkish character set.
    TURKISH_CHARSET = 0x000000A2,
    /// Specifies the Vietnamese character set.
    VIETNAMESE_CHARSET = 0x000000A3,
    /// Specifies the Hebrew character set
    HEBREW_CHARSET = 0x000000B1,
    /// Specifies the Arabic character set
    ARABIC_CHARSET = 0x000000B2,
    /// Specifies the Baltic (Northeastern European) character set
    BALTIC_CHARSET = 0x000000BA,
    /// Specifies the Russian Cyrillic character set.
    RUSSIAN_CHARSET = 0x000000CC,
    /// Specifies the Thai character set.
    THAI_CHARSET = 0x000000DE,
    /// Specifies an Eastern European character set.
    EASTEUROPE_CHARSET = 0x000000EE,
    /// Specifies a mapping to one of the OEM code pages, according to the
    /// current system locale setting.
    OEM_CHARSET = 0x000000FF,
}

crate::parser::constants::impl_parser!(CharacterSet, u8);
crate::parser::constants::impl_parser_with_default!(CharacterSet, u8);

#[cfg(any(feature = "svg", test))]
impl CharacterSet {
    /// Returns where each character of the text that `bytes` are decoded into
    /// begins. Bytes that have no character are left out.
    pub(crate) fn char_offsets(
        self,
        bytes: &[u8],
    ) -> crate::imports::Vec<usize> {
        match self {
            Self::JOHAB_CHARSET => {
                let mut offsets = crate::imports::Vec::new();
                let mut offset = 0;

                while let Some(byte) = bytes.get(offset) {
                    if *byte != 0 {
                        offsets.push(offset);
                    }

                    offset += if byte.is_ascii() { 1 } else { 2 };
                }

                offsets
            }
            Self::OEM_CHARSET => Self::offsets_of(bytes, |byte| byte != 0),
            Self::SYMBOL_CHARSET => Self::offsets_of(bytes, |byte| {
                crate::parser::map_symbol_charset(byte).is_some()
            }),
            _ => self.decoded_char_offsets(bytes),
        }
    }

    /// Like `char_offsets`, for the character sets that `encoding_rs` knows.
    fn decoded_char_offsets(self, bytes: &[u8]) -> crate::imports::Vec<usize> {
        // More than a decoder returns for a single byte.
        const MAX_DECODED_LEN: usize = 32;

        let mut decoder = <&encoding_rs::Encoding>::from(self)
            .new_decoder_without_bom_handling();
        let mut decoded =
            crate::imports::String::with_capacity(MAX_DECODED_LEN);
        let mut offsets = crate::imports::Vec::new();
        let mut start = 0;

        for (i, byte) in bytes.iter().enumerate() {
            let is_last = i + 1 == bytes.len();
            decoded.clear();
            let _ = decoder.decode_to_string(&[*byte], &mut decoded, is_last);

            // `byte` can complete several characters: only the first byte of an
            // invalid one is replaced, and those behind it are decoded again.
            // All but the last of these characters have one byte. Four codes of
            // Big5 are a letter and a combining accent instead: the offset of
            // the accent is within its code, but the accent is not placed on
            // its own.
            for c in decoded.chars() {
                if c != '\0' {
                    offsets.push(start);
                }

                start += 1;
            }

            if !decoded.is_empty() {
                start = i + 1;
            }
        }

        offsets
    }

    /// Like `char_offsets`, for character sets with one byte per character.
    fn offsets_of(
        bytes: &[u8],
        has_char: impl Fn(u8) -> bool,
    ) -> crate::imports::Vec<usize> {
        bytes
            .iter()
            .enumerate()
            .filter(|(_, byte)| has_char(**byte))
            .map(|(offset, _)| offset)
            .collect()
    }
}

impl From<CharacterSet> for &'static encoding_rs::Encoding {
    fn from(v: CharacterSet) -> Self {
        codepage::to_encoding(codepage_for(v))
            .unwrap_or(encoding_rs::REPLACEMENT)
    }
}

/// Returns the Windows code page identifier for `charset`.
///
/// Anything not explicitly mapped (e.g. `DEFAULT_CHARSET`,
/// `MAC_CHARSET`) falls back to 1252.
const fn codepage_for(charset: CharacterSet) -> u16 {
    // via: https://en.wikipedia.org/wiki/Code_page
    match charset {
        CharacterSet::SYMBOL_CHARSET => 42,
        CharacterSet::SHIFTJIS_CHARSET => 932,
        CharacterSet::HANGUL_CHARSET => 949,
        CharacterSet::JOHAB_CHARSET => 1361,
        CharacterSet::GB2312_CHARSET => 936,
        CharacterSet::CHINESEBIG5_CHARSET => 950,
        CharacterSet::GREEK_CHARSET => 1253,
        CharacterSet::TURKISH_CHARSET => 1254,
        CharacterSet::VIETNAMESE_CHARSET => 1258,
        CharacterSet::HEBREW_CHARSET => 1255,
        CharacterSet::ARABIC_CHARSET => 1256,
        CharacterSet::BALTIC_CHARSET => 1257,
        CharacterSet::RUSSIAN_CHARSET => 1251,
        CharacterSet::THAI_CHARSET => 874,
        CharacterSet::EASTEUROPE_CHARSET => 1250,
        CharacterSet::OEM_CHARSET => 437,
        _ => 1252,
    }
}
