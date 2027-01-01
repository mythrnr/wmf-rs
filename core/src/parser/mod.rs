mod constants;
mod objects;
mod records;

pub use self::{constants::*, objects::*, records::*};

#[derive(Clone, Debug, snafu::prelude::Snafu)]
pub enum ParseError {
    #[snafu(display("failed to read buffer: {cause}"))]
    FailedReadBuffer { cause: ReadError },
    /// A field that the specification requires to be non-negative
    /// carried a negative value (e.g. signed length / count fields).
    /// Negative values lose their bit-width meaning when widened to
    /// `i64`, so this variant displays decimal rather than hex.
    #[snafu(display("field `{field}` must be non-negative: actual {actual}"))]
    FieldNegative { field: &'static str, actual: i64 },
    /// A field exceeded its allowed maximum, either by specification or
    /// by an internal sanity bound. `width_bits` controls the hex
    /// display width as for `MismatchedField`.
    #[snafu(display(
        "field `{field}` out of range: actual {actual:#0w$x}, max \
         {max:#0w$x}",
        w = ParseError::hex_width(*width_bits),
    ))]
    FieldOutOfRange {
        field: &'static str,
        actual: u64,
        max: u64,
        width_bits: u8,
    },
    /// A fixed-value field carried a value other than the one the
    /// specification mandates (e.g. magic numbers, reserved markers).
    /// `width_bits` records the source field width (8/16/32/64) so the
    /// hex display shows the leading zeros.
    #[snafu(display(
        "field `{field}` mismatched: actual {actual:#0w$x}, expected \
         {expected:#0w$x}",
        w = ParseError::hex_width(*width_bits),
    ))]
    MismatchedField {
        field: &'static str,
        actual: u64,
        expected: u64,
        width_bits: u8,
    },
    /// `cause` is a `Cow<'static, str>` so call sites can pass a
    /// `&'static str` literal without allocating, and still fall
    /// back to a formatted `String` when the message embeds runtime
    /// values.
    #[snafu(display("not supported: {cause}"))]
    NotSupported { cause: crate::imports::Cow<'static, str> },
    #[snafu(display("unexpected enum value: {cause}"))]
    UnexpectedEnumValue { cause: crate::imports::Cow<'static, str> },
    #[snafu(display("unexpected bytes pattern: {cause}"))]
    UnexpectedPattern { cause: crate::imports::Cow<'static, str> },
}

impl ParseError {
    /// Returns `Ok(())` if `actual == expected`, otherwise produces
    /// `MismatchedField` carrying the field name, both values, and the
    /// source bit width so the diagnostic display can pad the hex values
    /// with zeros.
    ///
    /// Generic over `T` so callers pass the field through directly
    /// (`expect_eq("byte_count", byte_count, 0x0004)`); `size_of::<T>()`
    /// then yields the bit width without an extra argument.
    fn expect_eq<T>(
        field: &'static str,
        actual: T,
        expected: T,
    ) -> Result<(), Self>
    where
        T: Copy + PartialEq + Into<u64>,
    {
        if actual == expected {
            Ok(())
        } else {
            Err(Self::MismatchedField {
                field,
                actual: actual.into(),
                expected: expected.into(),
                width_bits: Self::bits_of::<T>(),
            })
        }
    }

    /// Returns `Ok(())` if `actual <= max`, otherwise produces
    /// `FieldOutOfRange`. Used for spec-defined upper bounds and our
    /// own DoS guards alike. Generic over `T` for the same reason as
    /// `expect_eq`.
    fn expect_le<T>(field: &'static str, actual: T, max: T) -> Result<(), Self>
    where
        T: Copy + PartialOrd + Into<u64>,
    {
        if actual <= max {
            Ok(())
        } else {
            Err(Self::FieldOutOfRange {
                field,
                actual: actual.into(),
                max: max.into(),
                width_bits: Self::bits_of::<T>(),
            })
        }
    }

    /// Returns `Ok(())` if `actual >= 0`, otherwise produces
    /// `FieldNegative`. Centralizes the recurring "signed length /
    /// count must be non-negative" check. Accepts any signed integer
    /// that widens to `i64`.
    fn expect_non_negative<T>(
        field: &'static str,
        actual: T,
    ) -> Result<(), Self>
    where
        T: Copy + PartialOrd + Default + Into<i64>,
    {
        if actual >= T::default() {
            Ok(())
        } else {
            Err(Self::FieldNegative { field, actual: actual.into() })
        }
    }
}

impl ParseError {
    /// Returns the bit width of `T` (8/16/32/64). Used to thread the source
    /// integer width through to the structured `ParseError` variants so
    /// their `Display` can emit hex with the appropriate zero padding.
    const fn bits_of<T>() -> u8 {
        (core::mem::size_of::<T>() * u8::BITS as usize) as u8
    }

    /// Maps a bit width (8/16/32/64) to the formatter `width` argument
    /// expected by `{:#0w$x}`. The `#` flag emits the `0x` prefix and the
    /// `0` flag pads with zeros, so the total width includes those two
    /// prefix characters and the underlying hex digits.
    const fn hex_width(width_bits: u8) -> usize {
        (width_bits as usize) / 4 + 2
    }
}

impl From<ReadError> for ParseError {
    fn from(err: ReadError) -> Self {
        Self::FailedReadBuffer { cause: err }
    }
}

#[derive(Clone, Debug, snafu::prelude::Snafu)]
#[snafu(display("failed to read buffer: {cause}"))]
pub struct ReadError {
    cause: crate::imports::String,
}

impl ReadError {
    pub fn new(err: impl core::fmt::Display) -> Self {
        use crate::imports::ToString;

        Self { cause: err.to_string() }
    }
}

/// The largest number of bytes that are read at once.
const READ_CHUNK_SIZE: usize = 4096;

#[inline]
fn read<R: crate::Read, const N: usize>(
    buf: &mut R,
) -> Result<([u8; N], usize), ReadError> {
    let mut buffer = [0u8; N];

    read_exact(buf, &mut buffer)?;

    Ok((buffer, N))
}

pub(crate) fn read_variable<R: crate::Read>(
    buf: &mut R,
    len: usize,
) -> Result<(crate::imports::Vec<u8>, usize), ReadError> {
    use crate::imports::Vec;

    // For small payloads `vec![0u8; len]` is the cheapest path: one
    // allocation, one memset, one `read`. For larger payloads (e.g.
    // multi-MB DIB pixel data) the up-front zero-fill becomes a
    // measurable second pass over memory, so we switch over to
    // reading through a stack scratch buffer and `extend_from_slice`
    // into a Vec that started life uninitialized — staying entirely
    // within safe Rust.
    // `len` usually comes from the file and can claim gigabytes that never
    // follow, so only this much is reserved before any data has been read.
    const MAX_INITIAL_CAPACITY: usize = 64 * 1024;

    if len == 0 {
        return Ok((Vec::new(), 0));
    }

    if len <= READ_CHUNK_SIZE {
        let mut buffer = vec![0u8; len];
        read_exact(buf, &mut buffer)?;
        return Ok((buffer, len));
    }

    let mut buffer = Vec::with_capacity(len.min(MAX_INITIAL_CAPACITY));
    let mut scratch = [0u8; READ_CHUNK_SIZE];
    let mut remaining = len;
    while remaining > 0 {
        let to_read = remaining.min(scratch.len());
        read_exact(buf, &mut scratch[..to_read])?;
        buffer.extend_from_slice(&scratch[..to_read]);
        remaining -= to_read;
    }

    Ok((buffer, len))
}

/// Reads exactly `buffer.len()` bytes from `buf`.
///
/// Defers to `embedded_io::Read::read_exact`, which already loops
/// over short reads and surfaces an `UnexpectedEof` variant — and
/// which a `Read` impl can override with a more efficient bulk
/// read.
fn read_exact<R: crate::Read>(
    buf: &mut R,
    buffer: &mut [u8],
) -> Result<(), ReadError> {
    let total = buffer.len();
    buf.read_exact(buffer).map_err(|err| match err {
        embedded_io::ReadExactError::UnexpectedEof => {
            ReadError::new(format_args!(
                "expected {total} bytes read, but the data ended early \
                 (unexpected end of record or stream)"
            ))
        }
        embedded_io::ReadExactError::Other(inner) => {
            ReadError::new(format_args!("{inner:?}"))
        }
    })
}

/// Type-driven dispatch for little-endian fixed-width integer reads.
///
/// Lets generic helpers (e.g. `records::read_field`) pick the right
/// integer width based on the requested type, while keeping the byte-count
/// returned by each impl bound to the type that produced it.
pub(crate) trait ReadLeField: Sized {
    fn read_le<R: crate::Read>(buf: &mut R)
    -> Result<(Self, usize), ReadError>;
}

impl ReadLeField for i8 {
    #[inline]
    fn read_le<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), ReadError> {
        let (bytes, c) = read::<R, 1>(buf)?;
        Ok((i8::from_le_bytes(bytes), c))
    }
}

impl ReadLeField for i16 {
    #[inline]
    fn read_le<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), ReadError> {
        let (bytes, c) = read::<R, 2>(buf)?;
        Ok((i16::from_le_bytes(bytes), c))
    }
}

impl ReadLeField for i32 {
    #[inline]
    fn read_le<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), ReadError> {
        let (bytes, c) = read::<R, 4>(buf)?;
        Ok((i32::from_le_bytes(bytes), c))
    }
}

impl ReadLeField for u8 {
    #[inline]
    fn read_le<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), ReadError> {
        let (bytes, c) = read::<R, 1>(buf)?;
        Ok((u8::from_le_bytes(bytes), c))
    }
}

impl ReadLeField for u16 {
    #[inline]
    fn read_le<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), ReadError> {
        let (bytes, c) = read::<R, 2>(buf)?;
        Ok((u16::from_le_bytes(bytes), c))
    }
}

impl ReadLeField for u32 {
    #[inline]
    fn read_le<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), ReadError> {
        let (bytes, c) = read::<R, 4>(buf)?;
        Ok((u32::from_le_bytes(bytes), c))
    }
}

/// Convert a byte slice to a UTF-8 string based on the specified character set.
///
/// If `SYMBOL_CHARSET` is specified, the function uses the symbol charset table
/// for conversion. Otherwise, it decodes using the provided encoding and
/// removes any null ( `\0` ) characters from the result. Bytes that are invalid
/// in the encoding are replaced with U+FFFD, so that they do not make the whole
/// file unreadable.
fn bytes_into_utf8(
    bytes: &[u8],
    charset: crate::parser::CharacterSet,
) -> crate::imports::String {
    if charset == crate::parser::CharacterSet::SYMBOL_CHARSET {
        // The symbol-charset lookup table never maps to `\0`, so a second
        // pass to strip null characters would be a no-op allocation.
        return bytes
            .iter()
            .filter_map(|&v| map_symbol_charset(v))
            .collect::<crate::imports::String>();
    }

    match charset {
        crate::parser::CharacterSet::JOHAB_CHARSET => {
            return johab_into_utf8(bytes);
        }
        crate::parser::CharacterSet::OEM_CHARSET => {
            return bytes
                .iter()
                .filter(|&&v| v != 0)
                .map(|&v| map_oem_charset(v))
                .collect::<crate::imports::String>();
        }
        _ => {}
    }

    let encoding: &'static encoding_rs::Encoding = charset.into();
    // The charset of the font decides, even if the text begins like a byte
    // order mark.
    let (cow, had_errors) = encoding.decode_without_bom_handling(bytes);

    if had_errors {
        debug!(?charset, "replaced bytes that are invalid in the charset");
    }

    // Avoid the unconditional `cow.replace('\0', "")` allocation
    // when the decoded text contains no NUL bytes (the common case
    // for well-formed inputs); otherwise strip them in-place.
    if cow.contains('\0') {
        let mut owned = cow.into_owned();
        owned.retain(|c| c != '\0');
        owned
    } else {
        cow.into_owned()
    }
}

/// Decodes text in the Johab encoding (code page 1361), which no library here
/// supports. Its Korean characters are replaced, so that the rest of the text
/// and of the file can still be read.
fn johab_into_utf8(bytes: &[u8]) -> crate::imports::String {
    let mut decoded = crate::imports::String::with_capacity(bytes.len());
    let mut rest = bytes.iter();

    while let Some(&byte) = rest.next() {
        if byte.is_ascii() {
            if byte != 0 {
                decoded.push(char::from(byte));
            }
        } else {
            rest.next();
            decoded.push(char::REPLACEMENT_CHARACTER);
        }
    }

    decoded
}

/// Map a single byte of the OEM charset to a UTF-8 character. Which code page
/// that is depends on the system that wrote the file. This is the one of the
/// United States, code page 437.
const fn map_oem_charset(byte: u8) -> char {
    // via: https://en.wikipedia.org/wiki/Code_page_437
    #[rustfmt::skip]
    const UPPER_HALF: [char; 128] = [
        'Ç', 'ü', 'é', 'â', 'ä', 'à', 'å', 'ç', 'ê', 'ë', 'è', 'ï', 'î', 'ì', 'Ä', 'Å',
        'É', 'æ', 'Æ', 'ô', 'ö', 'ò', 'û', 'ù', 'ÿ', 'Ö', 'Ü', '¢', '£', '¥', '₧', 'ƒ',
        'á', 'í', 'ó', 'ú', 'ñ', 'Ñ', 'ª', 'º', '¿', '⌐', '¬', '½', '¼', '¡', '«', '»',
        '░', '▒', '▓', '│', '┤', '╡', '╢', '╖', '╕', '╣', '║', '╗', '╝', '╜', '╛', '┐',
        '└', '┴', '┬', '├', '─', '┼', '╞', '╟', '╚', '╔', '╩', '╦', '╠', '═', '╬', '╧',
        '╨', '╤', '╥', '╙', '╘', '╒', '╓', '╫', '╪', '┘', '┌', '█', '▄', '▌', '▐', '▀',
        'α', 'ß', 'Γ', 'π', 'Σ', 'σ', 'µ', 'τ', 'Φ', 'Θ', 'Ω', 'δ', '∞', 'φ', 'ε', '∩',
        '≡', '±', '≥', '≤', '⌠', '⌡', '÷', '≈', '°', '∙', '·', '√', 'ⁿ', '²', '■', '\u{A0}',
    ];

    if byte.is_ascii() {
        byte as char
    } else {
        UPPER_HALF[(byte - 0x80) as usize]
    }
}

/// Maps a single byte through the Symbol-typeface table.
///
/// Bytes outside the table return `None`, which `bytes_into_utf8`
/// uses to drop them. The `match` lets the compiler emit a jump
/// table without any runtime `BTreeMap` lookup. A handful of
/// glyphs (e.g. ®, ©, ™) appear at two code points per the
/// Symbol-typeface table; the duplicate arms are kept verbatim
/// for readability rather than collapsed with `|`.
#[allow(clippy::match_same_arms)]
#[rustfmt::skip]
const fn map_symbol_charset(byte: u8) -> Option<char> {
    // via: https://en.wikipedia.org/wiki/Symbol_(typeface)
    match byte {
        // 2x
        0x20 => Some(' '), 0x21 => Some('!'), 0x22 => Some('∀'), 0x23 => Some('#'),
        0x24 => Some('∃'), 0x25 => Some('%'), 0x26 => Some('&'), 0x27 => Some('∍'),
        0x28 => Some('('), 0x29 => Some(')'), 0x2A => Some('*'), 0x2B => Some('+'),
        0x2C => Some(','), 0x2D => Some('-'), 0x2E => Some('.'), 0x2F => Some('/'),
        // 3x
        0x30 => Some('0'), 0x31 => Some('1'), 0x32 => Some('2'), 0x33 => Some('3'),
        0x34 => Some('4'), 0x35 => Some('5'), 0x36 => Some('6'), 0x37 => Some('7'),
        0x38 => Some('8'), 0x39 => Some('9'), 0x3A => Some(':'), 0x3B => Some(';'),
        0x3C => Some('<'), 0x3D => Some('='), 0x3E => Some('>'), 0x3F => Some('?'),
        // 4x
        0x40 => Some('≅'), 0x41 => Some('Α'), 0x42 => Some('Β'), 0x43 => Some('Χ'),
        0x44 => Some('Δ'), 0x45 => Some('Ε'), 0x46 => Some('Φ'), 0x47 => Some('Γ'),
        0x48 => Some('Η'), 0x49 => Some('Ι'), 0x4A => Some('ϑ'), 0x4B => Some('Κ'),
        0x4C => Some('Λ'), 0x4D => Some('Μ'), 0x4E => Some('Ν'), 0x4F => Some('Ο'),
        // 5x
        0x50 => Some('Π'), 0x51 => Some('Θ'), 0x52 => Some('Ρ'), 0x53 => Some('Σ'),
        0x54 => Some('Τ'), 0x55 => Some('Υ'), 0x56 => Some('ς'), 0x57 => Some('Ω'),
        0x58 => Some('Ξ'), 0x59 => Some('Ψ'), 0x5A => Some('Ζ'), 0x5B => Some('['),
        0x5C => Some('∴'), 0x5D => Some(']'), 0x5E => Some('⊥'), 0x5F => Some('_'),
        // 6x
        0x60 => Some('‾'), 0x61 => Some('α'), 0x62 => Some('β'), 0x63 => Some('χ'),
        0x64 => Some('δ'), 0x65 => Some('ε'), 0x66 => Some('φ'), 0x67 => Some('γ'),
        0x68 => Some('η'), 0x69 => Some('ι'), 0x6A => Some('ϕ'), 0x6B => Some('κ'),
        0x6C => Some('λ'), 0x6D => Some('μ'), 0x6E => Some('ν'), 0x6F => Some('ο'),
        // 7x
        0x70 => Some('π'), 0x71 => Some('θ'), 0x72 => Some('ρ'), 0x73 => Some('σ'),
        0x74 => Some('τ'), 0x75 => Some('υ'), 0x76 => Some('ϖ'), 0x77 => Some('ω'),
        0x78 => Some('ξ'), 0x79 => Some('ψ'), 0x7A => Some('ζ'), 0x7B => Some('{'),
        0x7C => Some('|'), 0x7D => Some('}'), 0x7E => Some('~'),
        // Ax
        0xA0 => Some('€'), 0xA1 => Some('ϒ'), 0xA2 => Some('′'), 0xA3 => Some('≤'),
        0xA4 => Some('⁄'), 0xA5 => Some('∞'), 0xA6 => Some('ƒ'), 0xA7 => Some('♣'),
        0xA8 => Some('♦'), 0xA9 => Some('♥'), 0xAA => Some('♠'), 0xAB => Some('↔'),
        0xAC => Some('←'), 0xAD => Some('↑'), 0xAE => Some('→'), 0xAF => Some('↓'),
        // Bx
        0xB0 => Some('°'), 0xB1 => Some('±'), 0xB2 => Some('″'), 0xB3 => Some('≥'),
        0xB4 => Some('×'), 0xB5 => Some('∝'), 0xB6 => Some('∂'), 0xB7 => Some('•'),
        0xB8 => Some('÷'), 0xB9 => Some('≠'), 0xBA => Some('≡'), 0xBB => Some('≈'),
        0xBC => Some('…'), 0xBD => Some('⏐'), 0xBE => Some('⎯'), 0xBF => Some('↵'),
        // Cx
        0xC0 => Some('ℵ'), 0xC1 => Some('ℑ'), 0xC2 => Some('ℜ'), 0xC3 => Some('℘'),
        0xC4 => Some('⊗'), 0xC5 => Some('⊕'), 0xC6 => Some('∅'), 0xC7 => Some('∩'),
        0xC8 => Some('∪'), 0xC9 => Some('⊃'), 0xCA => Some('⊇'), 0xCB => Some('⊄'),
        0xCC => Some('⊂'), 0xCD => Some('⊆'), 0xCE => Some('∈'), 0xCF => Some('∉'),
        // Dx
        0xD0 => Some('∠'), 0xD1 => Some('∇'), 0xD2 => Some('®'), 0xD3 => Some('©'),
        0xD4 => Some('™'), 0xD5 => Some('∏'), 0xD6 => Some('√'), 0xD7 => Some('⋅'),
        0xD8 => Some('¬'), 0xD9 => Some('∧'), 0xDA => Some('∨'), 0xDB => Some('⇔'),
        0xDC => Some('⇐'), 0xDD => Some('⇑'), 0xDE => Some('⇒'), 0xDF => Some('⇓'),
        // Ex
        0xE0 => Some('◊'), 0xE1 => Some('⟨'), 0xE2 => Some('®'), 0xE3 => Some('©'),
        0xE4 => Some('™'), 0xE5 => Some('∑'), 0xE6 => Some('⎛'), 0xE7 => Some('⎜'),
        0xE8 => Some('⎝'), 0xE9 => Some('⎡'), 0xEA => Some('⎢'), 0xEB => Some('⎣'),
        0xEC => Some('⎧'), 0xED => Some('⎨'), 0xEE => Some('⎩'), 0xEF => Some('⎪'),
        // Fx
        0xF1 => Some('⟩'), 0xF2 => Some('∫'), 0xF3 => Some('⌠'), 0xF4 => Some('⎮'),
        0xF5 => Some('⌡'), 0xF6 => Some('⎞'), 0xF7 => Some('⎟'), 0xF8 => Some('⎠'),
        0xF9 => Some('⎤'), 0xFA => Some('⎥'), 0xFB => Some('⎦'), 0xFC => Some('⎫'),
        0xFD => Some('⎬'), 0xFE => Some('⎭'),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::ParseError;

    /// The offsets tell which entries of Dx, one per byte, belong to a
    /// character.
    #[test]
    fn texts_are_decoded_and_know_the_offsets_of_their_characters() {
        use crate::parser::CharacterSet::{
            ANSI_CHARSET, GB2312_CHARSET, GREEK_CHARSET, JOHAB_CHARSET,
            OEM_CHARSET, SHIFTJIS_CHARSET, SYMBOL_CHARSET,
        };

        for (charset, bytes, expected, offsets) in [
            (ANSI_CHARSET, &b""[..], "", &[][..]),
            (ANSI_CHARSET, b"a\xE9", "aé", &[0, 1]),
            // The byte order mark of UTF-8
            (ANSI_CHARSET, b"\xEF\xBB\xBFa", "ï»¿a", &[0, 1, 2, 3]),
            (ANSI_CHARSET, b"\0a\0\0b\0", "ab", &[1, 4]),
            // A character of 4 bytes
            (GB2312_CHARSET, b"a\x81\x30\x81\x30b", "a\u{80}b", &[0, 1, 5]),
            // The beginning of such a character, whose second byte is a digit
            (GB2312_CHARSET, b"\x82\x30ab", "\u{FFFD}0ab", &[0, 1, 2, 3]),
            (GB2312_CHARSET, b"\x82\x30\x82\x61b", "\u{FFFD}0俛b", &[
                0, 1, 2, 4,
            ]),
            (GREEK_CHARSET, b"\xAA\xE1", "\u{FFFD}α", &[0, 1]),
            (JOHAB_CHARSET, b"a\x88\x61b", "a\u{FFFD}b", &[0, 1, 3]),
            (JOHAB_CHARSET, b"\0a\x88\0b", "a\u{FFFD}b", &[1, 2, 4]),
            // A character that lacks its second byte
            (JOHAB_CHARSET, b"a\x88", "a\u{FFFD}", &[0, 1]),
            (OEM_CHARSET, b"a \x82\xC9\xE6\xFE\xFF", "a é╔µ■\u{A0}", &[
                0, 1, 2, 3, 4, 5, 6,
            ]),
            (OEM_CHARSET, b"\0a\0b", "ab", &[1, 3]),
            (SHIFTJIS_CHARSET, b"a\x82\xA0\x82\xA2b", "aあいb", &[
                0, 1, 3, 5,
            ]),
            (SHIFTJIS_CHARSET, b"\x82\xA0\0b", "あb", &[0, 3]),
            // Not valid in the charset
            (SHIFTJIS_CHARSET, b"a\xFFb", "a\u{FFFD}b", &[0, 1, 2]),
            (SHIFTJIS_CHARSET, b"\x82\xFFb", "\u{FFFD}b", &[0, 2]),
            (SHIFTJIS_CHARSET, b"\x82!b", "\u{FFFD}!b", &[0, 1, 2]),
            (SHIFTJIS_CHARSET, b"\x82\0b", "\u{FFFD}b", &[0, 2]),
            (SHIFTJIS_CHARSET, b"a\x82", "a\u{FFFD}", &[0, 1]),
            (SYMBOL_CHARSET, b"ab", "αβ", &[0, 1]),
            (SYMBOL_CHARSET, b"\x80a\0\x81b\xFF", "αβ", &[1, 4]),
        ] {
            let desc = format!("{charset:?} {bytes:?}");

            assert_eq!(
                super::bytes_into_utf8(bytes, charset),
                expected,
                "{desc}"
            );
            assert_eq!(charset.char_offsets(bytes), offsets, "{desc}");
        }
    }

    #[test]
    fn every_character_has_an_offset() {
        use strum::IntoEnumIterator;

        const BYTES: [u8; 9] =
            [0x00, 0x30, 0x61, 0x7F, 0x80, 0x82, 0x88, 0xA0, 0xFF];

        for charset in crate::parser::CharacterSet::iter() {
            for i in 0..BYTES.len().pow(4) {
                let bytes = [0, 1, 2, 3].map(|digit| {
                    BYTES[i / BYTES.len().pow(digit) % BYTES.len()]
                });
                let text = super::bytes_into_utf8(&bytes, charset);
                let offsets = charset.char_offsets(&bytes);

                assert_eq!(
                    offsets.len(),
                    text.chars().count(),
                    "{charset:?} {bytes:?}",
                );

                // The bytes of a character end where the next one begins.
                let ends = offsets.iter().skip(1).copied().chain([bytes.len()]);
                for ((start, end), c) in
                    offsets.iter().zip(ends).zip(text.chars())
                {
                    let part =
                        super::bytes_into_utf8(&bytes[*start..end], charset);

                    assert!(
                        part.chars().eq([c]),
                        "{charset:?} {bytes:?}: {offsets:?}",
                    );
                }
            }
        }
    }

    #[test]
    fn null_characters_are_removed() {
        use crate::parser::CharacterSet;

        for charset in [
            CharacterSet::ANSI_CHARSET,
            CharacterSet::OEM_CHARSET,
            CharacterSet::JOHAB_CHARSET,
        ] {
            let text = super::bytes_into_utf8(b"a\0b\0", charset);

            assert_eq!(text, "ab", "{charset:?}");
        }
    }

    #[test]
    fn expect_eq_passes_on_match() {
        assert!(ParseError::expect_eq("foo", 0x1234_u16, 0x1234_u16).is_ok());
    }

    #[test]
    fn expect_eq_fails_on_mismatch() {
        let err =
            ParseError::expect_eq("foo", 0x1234_u16, 0x5678_u16).unwrap_err();
        match err {
            ParseError::MismatchedField {
                field,
                actual,
                expected,
                width_bits,
            } => {
                assert_eq!(field, "foo");
                assert_eq!(actual, 0x1234);
                assert_eq!(expected, 0x5678);
                assert_eq!(width_bits, 16);
            }
            _ => panic!("unexpected variant"),
        }
    }

    /// Verifies the source bit width flows through to the variant so
    /// the `Display` impl can pad hex to the original zero-extended
    /// width. A u32 source must be tagged 32 bits, not the receiver's
    /// `u64` upper bound.
    #[test]
    fn expect_eq_records_u32_width() {
        let err = ParseError::expect_eq("magic", 0x0_u32, 0x4346_4D57_u32)
            .unwrap_err();
        let ParseError::MismatchedField { width_bits, .. } = err else {
            panic!("unexpected variant");
        };
        assert_eq!(width_bits, 32);
    }

    /// `Display` must zero-pad both operands to the source bit width.
    /// For u16 inputs that means 4 hex digits + the `0x` prefix.
    #[test]
    fn mismatched_field_display_pads_to_source_width() {
        let err = ParseError::expect_eq("byte_count", 0x0_u16, 0x0004_u16)
            .unwrap_err();
        let s = alloc::string::ToString::to_string(&err);
        assert!(
            s.contains("0x0000") && s.contains("0x0004"),
            "expected zero-padded u16 hex, got: {s}"
        );
    }

    #[test]
    fn expect_le_allows_equal() {
        assert!(ParseError::expect_le("bar", 100_u32, 100_u32).is_ok());
    }

    #[test]
    fn expect_le_rejects_overflow() {
        let err = ParseError::expect_le("bar", 101_u32, 100_u32).unwrap_err();
        match err {
            ParseError::FieldOutOfRange { field, actual, max, width_bits } => {
                assert_eq!(field, "bar");
                assert_eq!(actual, 101);
                assert_eq!(max, 100);
                assert_eq!(width_bits, 32);
            }
            _ => panic!("unexpected variant"),
        }
    }

    #[test]
    fn expect_non_negative_passes_on_zero_and_positive() {
        assert!(ParseError::expect_non_negative("n", 0_i16).is_ok());
        assert!(ParseError::expect_non_negative("n", 42_i32).is_ok());
    }

    #[test]
    fn expect_non_negative_rejects_negative() {
        let err = ParseError::expect_non_negative("n", -1_i16).unwrap_err();
        match err {
            ParseError::FieldNegative { field, actual } => {
                assert_eq!(field, "n");
                assert_eq!(actual, -1);
            }
            _ => panic!("unexpected variant"),
        }
    }

    #[test]
    fn read_i16_from_le_bytes_ok() {
        use super::ReadLeField;

        let data = (-1234_i16).to_le_bytes();
        let mut reader = &data[..];
        let (val, consumed) = i16::read_le(&mut reader).unwrap();
        assert_eq!(val, -1234);
        assert_eq!(consumed, 2);
    }

    #[test]
    fn read_u16_from_le_bytes_ok() {
        use super::ReadLeField;

        let data = 0xABCD_u16.to_le_bytes();
        let mut reader = &data[..];
        let (val, consumed) = u16::read_le(&mut reader).unwrap();
        assert_eq!(val, 0xABCD);
        assert_eq!(consumed, 2);
    }

    #[test]
    fn read_u32_from_le_bytes_ok() {
        use super::ReadLeField;

        let data = 0xDEADBEEF_u32.to_le_bytes();
        let mut reader = &data[..];
        let (val, consumed) = u32::read_le(&mut reader).unwrap();
        assert_eq!(val, 0xDEADBEEF);
        assert_eq!(consumed, 4);
    }

    #[test]
    fn read_i32_from_le_bytes_ok() {
        use super::ReadLeField;

        let data = (-99999_i32).to_le_bytes();
        let mut reader = &data[..];
        let (val, consumed) = i32::read_le(&mut reader).unwrap();
        assert_eq!(val, -99999);
        assert_eq!(consumed, 4);
    }

    #[test]
    fn read_u8_from_le_bytes_ok() {
        use super::ReadLeField;

        let data = [0xFF];
        let mut reader = &data[..];
        let (val, consumed) = u8::read_le(&mut reader).unwrap();
        assert_eq!(val, 0xFF);
        assert_eq!(consumed, 1);
    }

    #[test]
    fn read_variable_reads_all_or_fails() {
        for (data, len, expected) in [
            (&[1_u8, 2, 3, 4, 5][..], 5, Some(&[1_u8, 2, 3, 4, 5][..])),
            (&[], 0, Some(&[])),
            (&[1, 2, 3], 5, None),
            (&[0; 3], 10, None),
        ] {
            let actual = super::read_variable(&mut &data[..], len).ok();
            let expected = expected.map(|v| (v.to_vec(), len));

            assert_eq!(actual, expected, "{len} bytes of {data:?}");
        }
    }

    #[test]
    fn read_fixed_exact_boundary() {
        let data = [0xAA, 0xBB];
        let mut reader = &data[..];
        let (bytes, consumed) = super::read::<&[u8], 2>(&mut reader).unwrap();
        assert_eq!(bytes, [0xAA, 0xBB]);
        assert_eq!(consumed, 2);
    }

    #[test]
    fn read_fixed_empty_buffer() {
        let mut reader: &[u8] = &[];
        assert!(super::read::<&[u8], 2>(&mut reader).is_err());
    }

    #[test]
    fn read_u16_from_empty_buffer() {
        use super::ReadLeField;

        let mut reader: &[u8] = &[];
        assert!(u16::read_le(&mut reader).is_err());
    }

    #[test]
    fn read_u32_from_short_buffer() {
        use super::ReadLeField;

        let data = [0u8; 2];
        let mut reader = &data[..];
        assert!(u32::read_le(&mut reader).is_err());
    }

    #[test]
    fn read_errors_tell_the_cause() {
        use crate::imports::ToString;

        struct BrokenReader;

        impl embedded_io::ErrorType for BrokenReader {
            type Error = embedded_io::ErrorKind;
        }

        impl crate::Read for BrokenReader {
            fn read(&mut self, _: &mut [u8]) -> Result<usize, Self::Error> {
                Err(embedded_io::ErrorKind::TimedOut)
            }
        }

        assert_eq!(
            super::read::<_, 4>(&mut &[0; 3][..]).unwrap_err().to_string(),
            "failed to read buffer: expected 4 bytes read, but the data ended \
             early (unexpected end of record or stream)",
        );
        assert_eq!(
            super::read::<_, 4>(&mut BrokenReader).unwrap_err().to_string(),
            "failed to read buffer: TimedOut",
        );
    }
}
