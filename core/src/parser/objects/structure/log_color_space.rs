use crate::imports::*;

/// The LogColorSpace Object specifies a logical color space for the playback
/// device context, which can be the name of a color profile in ASCII
/// characters.
#[derive(Clone, Debug)]
pub struct LogColorSpace {
    /// Signature (4 bytes): A 32-bit unsigned integer that specifies the
    /// signature of color space objects; it MUST be set to the value
    /// 0x50534F43, which is the ASCII encoding of the string "PSOC".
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
    /// GammaGreen (4 bytes): A 32-bit fixed point value that defines the toned
    /// response curve for green. If the ColorSpaceType field does not specify
    /// LCS_CALIBRATED_RGB, this field MUST be ignored.
    pub gamma_green: u32,
    /// GammaBlue (4 bytes): A 32-bit fixed point value that defines the toned
    /// response curve for blue. If the ColorSpaceType field does not specify
    /// LCS_CALIBRATED_RGB, this field MUST be ignored.
    pub gamma_blue: u32,
    /// Filename (260 bytes): An optional, ASCII character string that
    /// specifies the name of a file that contains a color profile. If a file
    /// name is specified, and the ColorSpaceType field is set to
    /// LCS_CALIBRATED_RGB, the other fields of this structure SHOULD be
    /// ignored.
    pub filename: Option<String>,
}

impl LogColorSpace {
    /// The size of the Filename field in bytes.
    const FILENAME_SIZE: usize = 260;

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

            let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());

            Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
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

/// The fields that LogColorSpace and LogColorSpaceW begin with.
pub(crate) struct LogColorSpacePrefix {
    pub signature: u32,
    pub version: u32,
    pub size: u32,
    pub color_space_type: crate::parser::LogicalColorSpace,
    pub intent: crate::parser::GamutMappingIntent,
    pub endpoints: crate::parser::CIEXYZTriple,
    pub gamma_red: u32,
    pub gamma_green: u32,
    pub gamma_blue: u32,
}

impl LogColorSpacePrefix {
    pub(crate) fn parse<R: crate::Read>(
        buf: &mut R,
    ) -> Result<(Self, usize), crate::parser::ParseError> {
        use crate::parser::records::{read_field, read_with};

        let mut consumed_bytes: usize = 0;
        let signature = read_field(buf, &mut consumed_bytes)?;
        let version = read_field(buf, &mut consumed_bytes)?;
        let size = read_field(buf, &mut consumed_bytes)?;
        let color_space_type = read_with(
            buf,
            &mut consumed_bytes,
            crate::parser::LogicalColorSpace::parse,
        )?;
        let intent = read_with(buf, &mut consumed_bytes, |b| {
            crate::parser::GamutMappingIntent::parse_or(
                b,
                crate::parser::GamutMappingIntent::LCS_GM_IMAGES,
            )
        })?;
        let endpoints = read_with(
            buf,
            &mut consumed_bytes,
            crate::parser::CIEXYZTriple::parse,
        )?;
        let gamma_red = read_field(buf, &mut consumed_bytes)?;
        let gamma_green = read_field(buf, &mut consumed_bytes)?;
        let gamma_blue = read_field(buf, &mut consumed_bytes)?;

        crate::parser::ParseError::expect_eq(
            "signature",
            signature,
            0x5053_4F43_u32,
        )?;
        crate::parser::ParseError::expect_eq(
            "version",
            version,
            0x0000_0400_u32,
        )?;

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
            },
            consumed_bytes,
        ))
    }
}

impl LogColorSpacePrefix {
    /// Returns whether an object of `size` bytes has a Filename field of
    /// `filename_size` bytes behind the `consumed_bytes` read so far.
    pub(crate) fn is_followed_by(
        size: u32,
        consumed_bytes: usize,
        filename_size: usize,
    ) -> bool {
        (size as usize).saturating_sub(consumed_bytes) >= filename_size
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a synthetic LogColorSpace payload with valid signature
    /// and version. Reused across the success cases below.
    fn build_payload(size: u32) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(&0x5053_4F43_u32.to_le_bytes()); // signature
        data.extend_from_slice(&0x0000_0400_u32.to_le_bytes()); // version
        data.extend_from_slice(&size.to_le_bytes());
        data.extend_from_slice(&0x0000_0000_u32.to_le_bytes()); // LCS_CALIBRATED_RGB
        data.extend_from_slice(&0x0000_0001_u32.to_le_bytes()); // LCS_GM_BUSINESS
        // Endpoints: 9 u32 zeros (CIEXYZTriple).
        data.extend_from_slice(&[0u8; 36]);
        data.extend_from_slice(&0_u32.to_le_bytes()); // gamma_red
        data.extend_from_slice(&0_u32.to_le_bytes()); // gamma_green
        data.extend_from_slice(&0_u32.to_le_bytes()); // gamma_blue
        data
    }

    /// Fixed prefix size is 68 bytes (sig 4 + ver 4 + size 4 +
    /// color_space_type 4 + intent 4 + endpoints 36 + 3 * gamma 4); the
    /// optional 260-byte filename trails it for a total of 328 bytes.
    const FIXED_PREFIX: u32 = 68;
    const FILENAME_SIZE: u32 = 260;

    #[test]
    fn parse_accepts_every_color_space() {
        use strum::IntoEnumIterator;

        let mut data = build_payload(FIXED_PREFIX);

        for color_space in crate::parser::LogicalColorSpace::iter() {
            data[12..16].copy_from_slice(&(color_space as u32).to_le_bytes());

            let (lcs, _) = LogColorSpace::parse(&mut &data[..]).unwrap();

            assert_eq!(lcs.color_space_type, color_space);
        }
    }

    #[test]
    fn parse_decodes_filename() {
        const LEN: usize = FILENAME_SIZE as usize;

        // (Size, bytes of the filename, filename)
        for (size, bytes, expected) in [
            (FIXED_PREFIX, vec![], None),
            (FIXED_PREFIX + FILENAME_SIZE, vec![0; LEN], Some(String::new())),
            (FIXED_PREFIX + FILENAME_SIZE - 1, vec![b'a'; LEN], None),
            (
                FIXED_PREFIX + FILENAME_SIZE,
                vec![b'a'; LEN],
                Some("a".repeat(LEN)),
            ),
            (
                FIXED_PREFIX + FILENAME_SIZE + 1,
                [&b"a.icm\0b"[..], &[0; LEN - 7]].concat(),
                Some("a.icm".to_owned()),
            ),
            (
                FIXED_PREFIX + FILENAME_SIZE,
                [&b"a\xFF"[..], &[0; LEN - 2]].concat(),
                Some("a\u{FFFD}".to_owned()),
            ),
        ] {
            let mut data = build_payload(size);
            data.extend_from_slice(&bytes);
            let mut reader = &data[..];
            let (lcs, _) = LogColorSpace::parse(&mut reader).unwrap();

            assert_eq!(lcs.signature, 0x5053_4F43);
            assert_eq!(lcs.version, 0x0000_0400);
            assert_eq!(lcs.filename, expected, "Size {size}");
        }
    }

    #[test]
    fn parse_rejects_invalid_signature() {
        let mut data = build_payload(FIXED_PREFIX);
        data[..4].copy_from_slice(&0xDEAD_BEEF_u32.to_le_bytes()); // bad sig
        let mut reader = &data[..];
        let err = LogColorSpace::parse(&mut reader).unwrap_err();
        assert!(matches!(err, crate::parser::ParseError::MismatchedField {
            field: "signature",
            ..
        },));
    }
}
