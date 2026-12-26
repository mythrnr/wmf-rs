use super::{
    META_CREATEREGION, META_DIBCREATEPATTERNBRUSH, NullPlayer, wmf_header,
};

/// Provides `start` and then `filler` again and again, like a sender that
/// never stops, and counts what is read.
struct EndlessReader<'a> {
    bytes_read: &'a mut usize,
    filler: u8,
    start: Vec<u8>,
}

impl embedded_io::ErrorType for EndlessReader<'_> {
    type Error = core::convert::Infallible;
}

impl embedded_io::Read for EndlessReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        for byte in buf.iter_mut() {
            *byte = self
                .start
                .get(*self.bytes_read)
                .copied()
                .unwrap_or(self.filler);
            *self.bytes_read += 1;
        }

        Ok(buf.len())
    }
}

/// The contents of a record can claim more than the record has room for. That
/// must not make the parser read, and hold, what comes after the record.
#[test]
fn nothing_is_read_beyond_the_record() {
    struct TestCase {
        desc: &'static str,
        function: u16,
        params: Vec<u8>,
        filler: u8,
    }

    let cases = [
        TestCase {
            desc: "Region with more scans",
            function: META_CREATEREGION,
            params: {
                let mut params = vec![0; 2]; // nextInChain
                params.extend(6_i16.to_le_bytes()); // ObjectType
                params.extend([0; 6]); // ObjectCount, RegionSize
                params.extend(10_i16.to_le_bytes()); // ScanCount
                params.extend([0; 10]); // maxScan, BoundingRectangle
                params
            },
            // Count, Count2 and the coordinates of every scan are 0x7E7E.
            filler: 0x7E,
        },
        TestCase {
            desc: "Bitmap with more pixels",
            function: META_DIBCREATEPATTERNBRUSH,
            params: {
                let mut params = Vec::new();
                params.extend(3_u16.to_le_bytes()); // BS_PATTERN
                params.extend(0_u16.to_le_bytes()); // DIB_RGB_COLORS
                params.extend(12_u32.to_le_bytes()); // BitmapCoreHeader
                params.extend(1000_u16.to_le_bytes()); // Width
                params.extend(1000_u16.to_le_bytes()); // Height
                params.extend(1_u16.to_le_bytes()); // Planes
                params.extend(24_u16.to_le_bytes()); // BitCount
                params
            },
            filler: 0,
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        // Leaves room for a few of the claimed bytes.
        let bytes = 6 + case.params.len() + 20;
        let mut start = wmf_header();
        let expected = start.len() + bytes;
        start.extend(u32::try_from(bytes / 2).unwrap().to_le_bytes());
        start.extend(case.function.to_le_bytes());
        start.extend(&case.params);

        let mut bytes_read = 0;
        let reader = EndlessReader {
            bytes_read: &mut bytes_read,
            filler: case.filler,
            start,
        };
        let result = wmf_core::converter::convert(reader, NullPlayer);

        assert!(result.is_err(), "case {i}: {}", case.desc);
        assert!(
            bytes_read <= expected,
            "case {i}: {}: read {bytes_read} bytes instead of {expected}",
            case.desc,
        );
    }
}
