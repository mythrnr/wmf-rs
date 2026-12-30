//! Implementation of the definitions in Section 2.1 of the WMF specifications.

mod enums;
mod flags;

pub use self::{enums::*, flags::*};

#[rustfmt::skip]
macro_rules! impl_parser {
    ($t:ident, $raw:ty) => {
        impl $t {
            #[cfg_attr(feature = "tracing", ::tracing::instrument(
                level = tracing::Level::TRACE,
                skip_all,
                err(level = tracing::Level::ERROR, Display),
            ))]
            pub fn parse<R: $crate::Read>(
                buf: &mut R,
            ) -> Result<(Self, usize), $crate::parser::ParseError> {
                let (value, consumed_bytes): ($raw, _) =
                    <$raw as $crate::parser::ReadLeField>::read_le(buf)?;
                let Some(v) = Self::from_repr(value) else {
                    return Err($crate::parser::ParseError::UnexpectedEnumValue {
                        cause: ::alloc::format!(
                            ::core::concat!(
                                "unexpected value as ",
                                ::core::stringify!($t),
                                ": {:#0width$X}",
                            ),
                            value,
                            width = $crate::parser::ParseError::hex_width(
                                $crate::parser::ParseError::bits_of::<$raw>(),
                            ),
                        )
                        .into(),
                    });
                };

                Ok((v, consumed_bytes))
            }
        }
    };
}

use impl_parser;

/// For values that nothing is drawn with, so that an unknown one does not make
/// the whole file unreadable.
macro_rules! impl_parser_with_default {
    ($t:ident, $raw:ty) => {
        impl $t {
            /// Like `parse`, but returns `default` for an unknown value.
            pub(crate) fn parse_or<R: $crate::Read>(
                buf: &mut R,
                default: Self,
            ) -> Result<(Self, usize), $crate::parser::ParseError> {
                let (value, consumed_bytes): ($raw, _) =
                    <$raw as $crate::parser::ReadLeField>::read_le(buf)?;
                let v = Self::from_repr(value).unwrap_or_else(|| {
                    debug!(
                        %value,
                        ?default,
                        ::core::concat!(
                            "undefined ",
                            ::core::stringify!($t),
                            " value, falling back to the default",
                        ),
                    );

                    default
                });

                Ok((v, consumed_bytes))
            }
        }
    };
}

use impl_parser_with_default;

#[cfg(test)]
mod tests {
    use crate::imports::*;

    #[test]
    fn unknown_values_are_shown_with_all_digits() {
        let bytes = [0xAB_u8, 0, 0, 0];

        for (error, value) in [
            (
                crate::parser::CharacterSet::parse(&mut &bytes[..]).err(),
                "CharacterSet: 0xAB",
            ),
            (
                crate::parser::MapMode::parse(&mut &bytes[..]).err(),
                "MapMode: 0x00AB",
            ),
            (
                crate::parser::Compression::parse(&mut &bytes[..]).err(),
                "Compression: 0x000000AB",
            ),
            (
                crate::parser::PostScriptCap::parse(&mut &bytes[..]).err(),
                "PostScriptCap: 0x000000AB",
            ),
        ] {
            let message = error.expect("value must be unknown").to_string();

            assert!(
                message.ends_with(&format!("unexpected value as {value}")),
                "{message}",
            );
        }
    }
}
