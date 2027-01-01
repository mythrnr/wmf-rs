//! Implementation of the definitions in Section 2.3.2 of the WMF
//! specifications.

mod eof;
mod header;
mod placeable;

pub use self::{eof::*, header::*, placeable::*};

#[derive(Clone, Debug)]
pub enum MetafileHeader {
    StartsWithHeader(crate::parser::META_HEADER),
    StartsWithPlaceable(
        crate::parser::META_PLACEABLE,
        crate::parser::META_HEADER,
    ),
}

impl MetafileHeader {
    /// Parses the metafile header that prefixes every WMF stream.
    ///
    /// Unlike record-level `parse` methods, this entry point is invoked
    /// before any `RecordSize` exists, so it returns the consumed byte
    /// count directly instead of mutating a `RecordSize` tracker.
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
        let mut key: u32 = read_field(buf, &mut consumed_bytes)?;

        let placeable = if key == crate::parser::META_PLACEABLE::KEY {
            let v = read_with(buf, &mut consumed_bytes, |b| {
                crate::parser::META_PLACEABLE::parse(b, key)
            })?;
            key = read_field(buf, &mut consumed_bytes)?;

            Some(v)
        } else {
            None
        };

        let header = read_with(buf, &mut consumed_bytes, |b| {
            crate::parser::META_HEADER::parse(b, key)
        })?;

        Ok(if let Some(placeable) = placeable {
            (Self::StartsWithPlaceable(placeable, header), consumed_bytes)
        } else {
            (Self::StartsWithHeader(header), consumed_bytes)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asserts that `header` has `size` bytes, that all of them are needed, and
    /// that no others are read.
    fn assert_consumes_all(header: &[u8], size: usize) {
        let mut data = header.to_vec();
        data.push(0xEE);
        let mut reader = &data[..];
        let (_, consumed) = MetafileHeader::parse(&mut reader).unwrap();

        assert_eq!(consumed, size);
        assert_eq!(reader, [0xEE]);

        for len in 0..size {
            assert!(
                matches!(
                    MetafileHeader::parse(&mut &header[..len]),
                    Err(crate::parser::ParseError::FailedReadBuffer { .. }),
                ),
                "{len} bytes",
            );
        }
    }

    #[test]
    fn parse_with_placeable() {
        let mut data = crate::imports::Vec::new();
        data.extend_from_slice(&0x9AC6CDD7_u32.to_le_bytes());
        data.extend_from_slice(&0_u16.to_le_bytes());
        data.extend_from_slice(&0_i16.to_le_bytes());
        data.extend_from_slice(&0_i16.to_le_bytes());
        data.extend_from_slice(&1024_i16.to_le_bytes());
        data.extend_from_slice(&768_i16.to_le_bytes());
        data.extend_from_slice(&1440_u16.to_le_bytes());
        data.extend_from_slice(&0_u32.to_le_bytes());
        data.extend_from_slice(&[0u8; 2]);
        // META_HEADER
        data.extend_from_slice(&0x0001_u16.to_le_bytes());
        data.extend_from_slice(&9_u16.to_le_bytes());
        data.extend_from_slice(&0x0300_u16.to_le_bytes());
        data.extend_from_slice(&100_u16.to_le_bytes());
        data.extend_from_slice(&0_u16.to_le_bytes());
        data.extend_from_slice(&5_u16.to_le_bytes());
        data.extend_from_slice(&50_u32.to_le_bytes());
        data.extend_from_slice(&0_u16.to_le_bytes());

        assert_consumes_all(&data, 40);

        let (header, _) = MetafileHeader::parse(&mut &data[..]).unwrap();
        match header {
            MetafileHeader::StartsWithPlaceable(placeable, header) => {
                assert_eq!(placeable.key, 0x9AC6CDD7);
                assert_eq!(placeable.bounding_box.right, 1024);
                assert_eq!(header.number_of_objects, 5);
            }
            MetafileHeader::StartsWithHeader(_) => {
                panic!("expected StartsWithPlaceable");
            }
        }
    }

    #[test]
    fn parse_without_placeable() {
        let mut data = crate::imports::Vec::new();
        data.extend_from_slice(&0x0001_u16.to_le_bytes());
        data.extend_from_slice(&9_u16.to_le_bytes());
        data.extend_from_slice(&0x0300_u16.to_le_bytes());
        data.extend_from_slice(&50_u16.to_le_bytes());
        data.extend_from_slice(&0_u16.to_le_bytes());
        data.extend_from_slice(&3_u16.to_le_bytes());
        data.extend_from_slice(&20_u32.to_le_bytes());
        data.extend_from_slice(&0_u16.to_le_bytes());

        assert_consumes_all(&data, 18);

        let (header, _) = MetafileHeader::parse(&mut &data[..]).unwrap();
        match header {
            MetafileHeader::StartsWithHeader(header) => {
                assert_eq!(header.number_of_objects, 3);
            }
            MetafileHeader::StartsWithPlaceable(..) => {
                panic!("expected StartsWithHeader");
            }
        }
    }

    /// Both fields are read from the same bytes as the key of a placeable
    /// header.
    #[test]
    fn parse_keeps_type_and_header_size() {
        use crate::parser::MetafileType::{DISKMETAFILE, MEMORYMETAFILE};

        for expected in [MEMORYMETAFILE, DISKMETAFILE] {
            let data: crate::imports::Vec<u8> =
                [expected as u16, 9, 0x0300, 50, 0, 3, 20, 0, 0]
                    .iter()
                    .flat_map(|v| v.to_le_bytes())
                    .collect();
            let (header, _) = MetafileHeader::parse(&mut &data[..]).unwrap();
            let MetafileHeader::StartsWithHeader(header) = header else {
                panic!("expected StartsWithHeader, got {header:?}");
            };

            assert_eq!(header.typ, expected);
            assert_eq!(header.header_size, 9);
        }
    }

    #[test]
    fn parse_keeps_version_and_sizes() {
        use crate::parser::MetafileVersion::{METAVERSION100, METAVERSION300};

        for expected in [METAVERSION100, METAVERSION300] {
            let data: crate::imports::Vec<u8> =
                [0x0001, 9, expected as u16, 50, 60, 3, 0x1234, 0x5678, 0]
                    .iter()
                    .flat_map(|v| v.to_le_bytes())
                    .collect();
            let (header, _) = MetafileHeader::parse(&mut &data[..]).unwrap();
            let MetafileHeader::StartsWithHeader(header) = header else {
                panic!("expected StartsWithHeader, got {header:?}");
            };

            assert_eq!(header.version, expected);
            assert_eq!(header.size_low, 50);
            assert_eq!(header.size_high, 60);
            assert_eq!(header.max_record, 0x5678_1234);
        }
    }

    #[test]
    fn parse_keeps_number_of_members() {
        for expected in [0, 1, u16::MAX] {
            let data: crate::imports::Vec<u8> =
                [0x0001, 9, 0x0300, 50, 0, 3, 20, 0, expected]
                    .iter()
                    .flat_map(|v| v.to_le_bytes())
                    .collect();
            let (header, _) = MetafileHeader::parse(&mut &data[..]).unwrap();
            let MetafileHeader::StartsWithHeader(header) = header else {
                panic!("expected StartsWithHeader, got {header:?}");
            };

            assert_eq!(header.number_of_members, expected);
        }
    }

    #[test]
    fn parse_rejects_invalid_data() {
        for (desc, data) in [
            ("no data", &[][..]),
            (
                "undefined version",
                &[0x0001_u16, 9, 0x0200, 50, 0, 3, 20, 0, 0][..],
            ),
            ("NumberOfMembers is missing", &[
                0x0001, 9, 0x0300, 50, 0, 3, 20, 0,
            ]),
        ] {
            let data: crate::imports::Vec<u8> =
                data.iter().flat_map(|v| v.to_le_bytes()).collect();

            assert!(MetafileHeader::parse(&mut &data[..]).is_err(), "{desc}");
        }
    }
}
