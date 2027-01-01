use crate::imports::*;

/// The LogColorSpaceW Object specifies a logical color space, which can be
/// defined by a color profile file with a name consisting of Unicode 16-bit
/// characters.
#[derive(Clone, Debug)]
pub struct LogColorSpaceW {
    /// A 32-bit unsigned integer that specifies the signature of color space
    /// objects. This MUST be set to the value 0x50534F43, which is the ASCII
    /// encoding of the string "PSOC".
    pub signature: u32,
    /// Version (4 bytes): A 32-bit unsigned integer that defines a version
    /// number; it MUST be 0x00000400.
    pub version: u32,
    /// Size (4 bytes): A 32-bit unsigned integer that defines the size of this
    /// object, in bytes.
    pub size: u32,
    /// ColorSpaceType (4 bytes): A 32-bit signed integer that specifies the
    /// color space type. It MUST be defined in the LogicalColorSpace
    /// Enumeration. If this value is LCS_sRGB or LCS_WINDOWS_COLOR_SPACE, the
    /// sRGB color space MUST be used.
    pub color_space_type: crate::parser::LogicalColorSpace,
    /// Intent (4 bytes): A 32-bit signed integer that defines the gamut
    /// mapping intent. It MUST be defined in the GamutMappingIntent
    /// Enumeration.
    pub intent: crate::parser::GamutMappingIntent,
    /// Endpoints (36 bytes): A CIEXYZTriple Object that defines the CIE
    /// chromaticity x, y, and z coordinates of the three colors that
    /// correspond to the RGB endpoints for the logical color space associated
    /// with the bitmap. If the ColorSpaceType field does not specify
    /// LCS_CALIBRATED_RGB, this field MUST be ignored.
    pub endpoints: crate::parser::CIEXYZTriple,
    /// GammaRed (4 bytes): A 32-bit fixed point value that defines the toned
    /// response curve for red. If the ColorSpaceType field does not specify
    /// LCS_CALIBRATED_RGB, this field MUST be ignored.
    pub gamma_red: u32,
    /// A 32-bit fixed point value that defines the toned response curve for
    /// green. If the ColorSpaceType field does not specify LCS_CALIBRATED_RGB,
    /// this field MUST be ignored.
    pub gamma_green: u32,
    /// GammaBlue (4 bytes): A 32-bit fixed point value that defines the toned
    /// response curve for blue. If the ColorSpaceType field does not specify
    /// LCS_CALIBRATED_RGB, this field MUST be ignored.
    pub gamma_blue: u32,
    /// Filename (520 bytes): An optional, null-terminated Unicode UTF16-LE
    /// character string, which specifies the name of a file that contains a
    /// color profile. If a file name is specified, and the ColorSpaceType
    /// field is set to LCS_CALIBRATED_RGB, the other fields of this structure
    /// SHOULD be ignored.
    pub filename: Option<String>,
}

impl LogColorSpaceW {
    /// The size of the Filename field in bytes.
    const FILENAME_SIZE: usize = 520;
    const UTF16_UNIT_SIZE: usize = size_of::<u16>();

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip_all,
        err(level = tracing::Level::ERROR, Display),
    ))]
    pub fn parse<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        let mut consumed_bytes: usize = 0;
        let crate::parser::LogColorSpacePrefix {
            signature,
            version,
            size,
            color_space_type,
            intent,
            endpoints,
            gamma_red,
            gamma_green,
            gamma_blue,
        } = crate::parser::records::read_with(
            buf,
            &mut consumed_bytes,
            crate::parser::LogColorSpacePrefix::parse,
        )?;

        let filename = if crate::parser::LogColorSpacePrefix::is_followed_by(
            size,
            consumed_bytes,
            Self::FILENAME_SIZE,
        ) {
            let bytes: [u8; Self::FILENAME_SIZE] =
                crate::parser::records::read_array(buf, &mut consumed_bytes)?;
            let len = bytes
                .chunks_exact(Self::UTF16_UNIT_SIZE)
                .position(|c| c == [0, 0])
                .map_or(bytes.len(), |pos| pos * Self::UTF16_UNIT_SIZE);

            Some(Self::utf16le_bytes_to_string(&bytes[..len])?)
        } else {
            None
        };

        Ok((
            Self {
                signature,
                version,
                size,
                color_space_type,
                intent,
                endpoints,
                gamma_red,
                gamma_green,
                gamma_blue,
                filename,
            },
            consumed_bytes,
        ))
    }
}

impl LogColorSpaceW {
    /// Convert UTF16-LE bytes to String. `bytes` must have an even length.
    fn utf16le_bytes_to_string(
        bytes: &[u8],
    ) -> Result<String, crate::parser::ParseError> {
        let units = bytes
            .chunks_exact(Self::UTF16_UNIT_SIZE)
            .map(|b| u16::from_le_bytes([b[0], b[1]]));

        char::decode_utf16(units).collect::<Result<_, _>>().map_err(|_| {
            crate::parser::ParseError::UnexpectedPattern {
                cause: "invalid utf-16: lone surrogate found".into(),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_payload(size: u32) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(&0x5053_4F43_u32.to_le_bytes()); // signature
        data.extend_from_slice(&0x0000_0400_u32.to_le_bytes()); // version
        data.extend_from_slice(&size.to_le_bytes());
        data.extend_from_slice(&0x0000_0000_u32.to_le_bytes()); // LCS_CALIBRATED_RGB
        data.extend_from_slice(&0x0000_0001_u32.to_le_bytes()); // LCS_GM_BUSINESS
        data.extend_from_slice(&[0u8; 36]); // CIEXYZTriple
        data.extend_from_slice(&0_u32.to_le_bytes());
        data.extend_from_slice(&0_u32.to_le_bytes());
        data.extend_from_slice(&0_u32.to_le_bytes());
        data
    }

    /// Same fixed prefix as `LogColorSpace`; the wide filename buffer
    /// is twice as long (UTF-16 LE, 260 chars * 2 bytes = 520).
    const FIXED_PREFIX: u32 = 68;
    const FILENAME_SIZE: u32 = 520;

    #[test]
    fn parse_rejects_invalid_version() {
        let mut data = build_payload(FIXED_PREFIX);
        data[4..8].copy_from_slice(&0xDEAD_BEEF_u32.to_le_bytes());
        let mut reader = &data[..];
        let err = LogColorSpaceW::parse(&mut reader).unwrap_err();
        assert!(matches!(err, crate::parser::ParseError::MismatchedField {
            field: "version",
            ..
        },));
    }

    #[test]
    fn parse_accepts_every_color_space() {
        use strum::IntoEnumIterator;

        let mut data = build_payload(FIXED_PREFIX);

        for color_space in crate::parser::LogicalColorSpace::iter() {
            data[12..16].copy_from_slice(&(color_space as u32).to_le_bytes());

            let (lcs, _) = LogColorSpaceW::parse(&mut &data[..]).unwrap();

            assert_eq!(lcs.color_space_type, color_space);
        }
    }

    #[test]
    fn parse_decodes_filename() {
        const LEN: usize = FILENAME_SIZE as usize;

        let encode = |s: &str| {
            let mut bytes: Vec<u8> =
                s.encode_utf16().flat_map(u16::to_le_bytes).collect();
            bytes.resize(LEN, 0);
            bytes
        };
        let long = "\u{3042}".repeat(LEN / 2);

        // (Size, bytes of the filename, filename)
        for (size, bytes, expected) in [
            (FIXED_PREFIX, vec![], Some(None)),
            (
                FIXED_PREFIX + FILENAME_SIZE,
                vec![0; LEN],
                Some(Some(String::new())),
            ),
            (FIXED_PREFIX + FILENAME_SIZE - 1, encode("a"), Some(None)),
            (
                FIXED_PREFIX + FILENAME_SIZE,
                encode("a.icm\0b"),
                Some(Some("a.icm".to_owned())),
            ),
            (FIXED_PREFIX + FILENAME_SIZE + 1, encode(&long), Some(Some(long))),
            // An unpaired surrogate
            (FIXED_PREFIX + FILENAME_SIZE, vec![0xD8; LEN], None),
        ] {
            let mut data = build_payload(size);
            data.extend_from_slice(&bytes);
            let actual = LogColorSpaceW::parse(&mut &data[..])
                .ok()
                .map(|(lcs, _)| lcs.filename);

            assert_eq!(actual, expected, "Size {size}");
        }
    }
}
