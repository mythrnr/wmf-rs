use crate::{
    imports::*,
    parser::{
        BitmapInfoHeader, BitmapInfoHeaderInfo, ColorRef, Colors, HatchStyle,
        RGBQuad,
    },
};

#[derive(Clone)]
pub struct Bitmap(Vec<u8>);

impl Bitmap {
    /// Wraps a DIB in a BMP file.
    ///
    /// Indexed colors are kept, because expanding them would make a bitmap up
    /// to 24 times larger.
    fn from_parts(
        header_info: &BitmapInfoHeader,
        colors: &Colors,
        data: &[u8],
    ) -> Self {
        const FILE_HEADER_SIZE: u32 = 14;
        const FILE_SIGNATURE: &[u8] = b"BM";

        // The table never has more entries than the bit count allows, but a
        // reader could take a larger value from the file literally.
        let max_colors = header_info.color_used();
        // Not the HeaderSize of the file, which can be smaller. The fields that
        // it lacks are written, too.
        let header_size = match header_info {
            BitmapInfoHeader::Core(_) => {
                crate::parser::BitmapInfoHeaderCore::HEADER_SIZE
            }
            BitmapInfoHeader::Info(_) => BitmapInfoHeaderInfo::HEADER_SIZE,
            BitmapInfoHeader::V4(_) => {
                crate::parser::BitmapInfoHeaderV4::HEADER_SIZE
            }
            BitmapInfoHeader::V5(_) => {
                crate::parser::BitmapInfoHeaderV5::HEADER_SIZE
            }
        };
        let mut header_and_colors = header_size.to_le_bytes().to_vec();

        match header_info {
            BitmapInfoHeader::Core(crate::parser::BitmapInfoHeaderCore {
                header_size: _,
                width,
                height,
                planes,
                bit_count,
            }) => {
                header_and_colors.extend(width.to_le_bytes());
                header_and_colors.extend(height.to_le_bytes());
                header_and_colors.extend(planes.to_le_bytes());
                header_and_colors.extend(u16::from(*bit_count).to_le_bytes());
            }
            BitmapInfoHeader::Info(header) => {
                Self::extend_info(&mut header_and_colors, header, max_colors);
            }
            BitmapInfoHeader::V4(header) => {
                Self::extend_v4(&mut header_and_colors, header, max_colors);
            }
            BitmapInfoHeader::V5(header) => {
                Self::extend_v5(&mut header_and_colors, header, max_colors);
            }
        }

        match colors {
            Colors::RGBQuad(values) => header_and_colors.extend(
                values
                    .iter()
                    .flat_map(|v| [v.blue, v.green, v.red, v.reserved]),
            ),
            Colors::RGBTriple(values) => header_and_colors
                .extend(values.iter().flat_map(|v| [v.blue, v.green, v.red])),
            Colors::Null | Colors::PaletteIndices(_) => {}
        }

        let header_and_colors_len =
            u32::try_from(header_and_colors.len()).expect("should be as u32");
        let data_len = u32::try_from(data.len()).expect("should be as u32");
        let data_offset = FILE_HEADER_SIZE + header_and_colors_len;
        let file_size = data_offset + data_len;

        let mut file = Vec::with_capacity(file_size as usize);
        file.extend(FILE_SIGNATURE);
        file.extend(file_size.to_le_bytes());
        file.extend(0u32.to_le_bytes());
        file.extend(data_offset.to_le_bytes());
        file.extend(header_and_colors);
        file.extend(data);

        Self(file)
    }
}

impl Bitmap {
    /// Wraps a Bitmap16 in a BMP file. `colors` is its color table, which
    /// defaults to the colors that are known without a device context.
    pub(crate) fn from_bitmap16(
        bitmap: &crate::parser::Bitmap16,
        colors: Option<&BitmapColors>,
    ) -> Result<Self, crate::parser::ParseError> {
        let header_info = bitmap.try_into()?;
        let colors = colors.map(|colors| colors.to_color_table(&header_info));

        Ok(Self::from_dib(&bitmap.to_dib(colors)?, None))
    }

    /// Wraps a DIB in a BMP file, with `colors` as its color table if they are
    /// given.
    pub(crate) fn from_dib(
        dib: &crate::parser::DeviceIndependentBitmap,
        colors: Option<&BitmapColors>,
    ) -> Self {
        let header_info = &dib.dib_header_info;
        let data = &dib.bitmap_buffer.a_data;

        match colors {
            Some(colors) => Self::from_parts(
                header_info,
                &colors.to_color_table(header_info),
                data,
            ),
            None => Self::from_parts(header_info, &dib.colors, data),
        }
    }
}

impl core::fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("Bitmap")
            .field(&crate::parser::DebugSize(self.0.len()))
            .finish()
    }
}

impl Bitmap {
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }

    /// Writes the fields behind HeaderSize.
    fn extend_info(
        bytes: &mut Vec<u8>,
        header: &BitmapInfoHeaderInfo,
        max_colors: u32,
    ) {
        let BitmapInfoHeaderInfo {
            header_size: _,
            width,
            height,
            planes,
            bit_count,
            compression,
            image_size,
            x_pels_per_meter,
            y_pels_per_meter,
            color_used,
            color_important,
        } = header;

        bytes.extend(width.to_le_bytes());
        bytes.extend(height.to_le_bytes());
        bytes.extend(planes.to_le_bytes());
        bytes.extend(u16::from(*bit_count).to_le_bytes());
        bytes.extend((*compression as u32).to_le_bytes());
        bytes.extend(image_size.to_le_bytes());
        bytes.extend(x_pels_per_meter.to_le_bytes());
        bytes.extend(y_pels_per_meter.to_le_bytes());
        bytes.extend((*color_used).min(max_colors).to_le_bytes());
        bytes.extend(color_important.to_le_bytes());
    }

    fn extend_v4(
        bytes: &mut Vec<u8>,
        header: &crate::parser::BitmapInfoHeaderV4,
        max_colors: u32,
    ) {
        let crate::parser::BitmapInfoHeaderV4 {
            header_size,
            width,
            height,
            planes,
            bit_count,
            compression,
            image_size,
            x_pels_per_meter,
            y_pels_per_meter,
            color_used,
            color_important,
            red_mask,
            green_mask,
            blue_mask,
            alpha_mask,
            color_space_type,
            endpoints,
            gamma_red,
            gamma_green,
            gamma_blue,
        } = header;

        Self::extend_info(
            bytes,
            &BitmapInfoHeaderInfo {
                header_size: *header_size,
                width: *width,
                height: *height,
                planes: *planes,
                bit_count: *bit_count,
                compression: *compression,
                image_size: *image_size,
                x_pels_per_meter: *x_pels_per_meter,
                y_pels_per_meter: *y_pels_per_meter,
                color_used: *color_used,
                color_important: *color_important,
            },
            max_colors,
        );

        bytes.extend(red_mask.to_le_bytes());
        bytes.extend(green_mask.to_le_bytes());
        bytes.extend(blue_mask.to_le_bytes());
        bytes.extend(alpha_mask.to_le_bytes());
        bytes.extend(
            if Self::has_profile(*color_space_type) {
                crate::parser::LogicalColorSpace::LCS_sRGB as u32
            } else {
                *color_space_type as u32
            }
            .to_le_bytes(),
        );

        for endpoint in [&endpoints.red, &endpoints.green, &endpoints.blue] {
            bytes.extend(endpoint.x.to_le_bytes());
            bytes.extend(endpoint.y.to_le_bytes());
            bytes.extend(endpoint.z.to_le_bytes());
        }

        bytes.extend(gamma_red.to_le_bytes());
        bytes.extend(gamma_green.to_le_bytes());
        bytes.extend(gamma_blue.to_le_bytes());
    }

    fn extend_v5(
        bytes: &mut Vec<u8>,
        header: &crate::parser::BitmapInfoHeaderV5,
        max_colors: u32,
    ) {
        let crate::parser::BitmapInfoHeaderV5 {
            header_size,
            width,
            height,
            planes,
            bit_count,
            compression,
            image_size,
            x_pels_per_meter,
            y_pels_per_meter,
            color_used,
            color_important,
            red_mask,
            green_mask,
            blue_mask,
            alpha_mask,
            color_space_type,
            endpoints,
            gamma_red,
            gamma_green,
            gamma_blue,
            intent,
            profile_data,
            profile_size,
            reserved,
        } = header;

        Self::extend_v4(
            bytes,
            &crate::parser::BitmapInfoHeaderV4 {
                header_size: *header_size,
                width: *width,
                height: *height,
                planes: *planes,
                bit_count: *bit_count,
                compression: *compression,
                image_size: *image_size,
                x_pels_per_meter: *x_pels_per_meter,
                y_pels_per_meter: *y_pels_per_meter,
                color_used: *color_used,
                color_important: *color_important,
                red_mask: *red_mask,
                green_mask: *green_mask,
                blue_mask: *blue_mask,
                alpha_mask: *alpha_mask,
                color_space_type: *color_space_type,
                endpoints: endpoints.clone(),
                gamma_red: *gamma_red,
                gamma_green: *gamma_green,
                gamma_blue: *gamma_blue,
            },
            max_colors,
        );

        let (profile_data, profile_size) =
            if Self::has_profile(*color_space_type) {
                (0, 0)
            } else {
                (*profile_data, *profile_size)
            };

        bytes.extend((*intent as u32).to_le_bytes());
        bytes.extend(profile_data.to_le_bytes());
        bytes.extend(profile_size.to_le_bytes());
        bytes.extend(reserved.to_le_bytes());
    }

    /// Returns whether a color profile defines the colors. The parser does not
    /// read the profile, so a BMP that refers to it would be broken.
    fn has_profile(color_space_type: crate::parser::LogicalColorSpace) -> bool {
        matches!(
            color_space_type,
            crate::parser::LogicalColorSpace::LCS_PROFILE_LINKED
                | crate::parser::LogicalColorSpace::LCS_PROFILE_EMBEDDED
        )
    }
}

/// Palette indices become black, because the palette is not known.
impl From<crate::parser::DeviceIndependentBitmap> for Bitmap {
    fn from(dib: crate::parser::DeviceIndependentBitmap) -> Self {
        Self::from(&dib)
    }
}

/// Palette indices become black, because the palette is not known.
impl From<&crate::parser::DeviceIndependentBitmap> for Bitmap {
    fn from(dib: &crate::parser::DeviceIndependentBitmap) -> Self {
        Self::from_dib(dib, BitmapColors::from_dib(dib, None).as_ref())
    }
}

/// Fails for the same bitmaps as the conversion into a
/// `DeviceIndependentBitmap`, and uses the same colors.
impl TryFrom<&crate::parser::Bitmap16> for Bitmap {
    type Error = crate::parser::ParseError;

    fn try_from(v: &crate::parser::Bitmap16) -> Result<Self, Self::Error> {
        Self::from_bitmap16(v, None)
    }
}

impl From<(ColorRef, HatchStyle)> for Bitmap {
    fn from((color_ref, brush_hatch): (ColorRef, HatchStyle)) -> Self {
        const WIDTH: u8 = 10;
        const HEIGHT: u8 = 10;
        // BMP rows must be aligned to 4-byte boundaries.
        // 10 pixels * 8 bits = 80 bits → ceil(80/32)*4 = 12 bytes
        const ROW_BYTES: usize = 12;
        const ROW_PADDING: usize = ROW_BYTES - WIDTH as usize;

        let mut a_data = Vec::with_capacity(ROW_BYTES * usize::from(HEIGHT));

        for i in 0..HEIGHT {
            for j in 0..WIDTH {
                let is_falling = i + j == WIDTH - 1;
                let is_rising = i == j;
                let is_drawn = match brush_hatch {
                    HatchStyle::HS_HORIZONTAL => i == 0,
                    HatchStyle::HS_VERTICAL => j == 0,
                    HatchStyle::HS_FDIAGONAL => is_falling,
                    HatchStyle::HS_BDIAGONAL => is_rising,
                    HatchStyle::HS_CROSS => i == 0 || j == 0,
                    HatchStyle::HS_DIAGCROSS => is_falling || is_rising,
                };

                a_data.push(u8::from(is_drawn));
            }

            a_data.extend([0u8; ROW_PADDING]);
        }

        crate::parser::DeviceIndependentBitmap {
            dib_header_info: BitmapInfoHeader::Info(BitmapInfoHeaderInfo {
                header_size: BitmapInfoHeaderInfo::HEADER_SIZE,
                width: i32::from(WIDTH),
                height: i32::from(HEIGHT),
                planes: 1,
                bit_count: crate::parser::BitCount::BI_BITCOUNT_3,
                compression: crate::parser::Compression::BI_RGB,
                image_size: 0,
                x_pels_per_meter: 0,
                y_pels_per_meter: 0,
                color_used: 2,
                color_important: 2,
            }),
            colors: Colors::RGBQuad(vec![
                RGBQuad { blue: 0, green: 0, red: 0, reserved: 0 },
                RGBQuad {
                    blue: color_ref.blue,
                    green: color_ref.green,
                    red: color_ref.red,
                    reserved: 0,
                },
            ]),
            bitmap_buffer: crate::parser::BitmapBuffer { a_data },
        }
        .into()
    }
}

/// The colors that a bitmap takes from a device context, as red, green and
/// blue. An index has no color if the palette has no entry for it, or one
/// without a color.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct BitmapColors(Vec<Option<[u8; 3]>>);

impl BitmapColors {
    /// Returns `None` if the pixels of `bitmap` do not refer to
    /// `context_colors`, if they refer to a palette and none is selected, or if
    /// a DIB cannot have the size or the depth of `bitmap`.
    #[cfg(feature = "svg")]
    pub fn from_bitmap16(
        bitmap: &crate::parser::Bitmap16,
        context_colors: &ContextColors,
    ) -> Option<Self> {
        let header_info = BitmapInfoHeader::try_from(bitmap).ok()?;
        let colors = match header_info.bit_count() {
            crate::parser::BitCount::BI_BITCOUNT_1 => {
                crate::parser::Bitmap16::monochrome_colors(
                    &context_colors.text,
                    &context_colors.background,
                )
                .map(Some)
                .to_vec()
            }
            crate::parser::BitCount::BI_BITCOUNT_3 => {
                let palette = context_colors.palette.as_ref()?;

                (0..=0xFF).map(|index| palette.color(index)).collect()
            }
            _ => return None,
        };

        Some(Self(colors))
    }

    /// Returns `None` if the pixels of `dib` do not refer to a palette.
    pub fn from_dib(
        dib: &crate::parser::DeviceIndependentBitmap,
        palette: Option<&SharedPalette>,
    ) -> Option<Self> {
        let header_info = &dib.dib_header_info;

        // Pixels of more than 8 bits hold the color itself.
        if !matches!(
            header_info.bit_count(),
            crate::parser::BitCount::BI_BITCOUNT_1
                | crate::parser::BitCount::BI_BITCOUNT_2
                | crate::parser::BitCount::BI_BITCOUNT_3
        ) {
            return None;
        }

        let color = |index: usize| palette?.color(index);
        let colors = match &dib.colors {
            // The pixels themselves are indices of the palette.
            Colors::Null => {
                (0..header_info.color_used() as usize).map(color).collect()
            }
            Colors::PaletteIndices(indices) => {
                indices.iter().map(|index| color((*index).into())).collect()
            }
            Colors::RGBQuad(_) | Colors::RGBTriple(_) => return None,
        };

        Some(Self(colors))
    }
}

impl BitmapColors {
    /// Returns the color table of a DIB with the given header. Indices without
    /// a color become black.
    fn to_color_table(&self, header_info: &BitmapInfoHeader) -> Colors {
        let colors = self.0.iter().map(|color| color.unwrap_or_default());

        match header_info {
            BitmapInfoHeader::Core(_) => Colors::RGBTriple(
                colors
                    .map(|[red, green, blue]| crate::parser::RGBTriple {
                        blue,
                        green,
                        red,
                    })
                    .collect(),
            ),
            _ => Colors::RGBQuad(
                colors
                    .map(|[red, green, blue]| RGBQuad {
                        blue,
                        green,
                        red,
                        reserved: 0,
                    })
                    .collect(),
            ),
        }
    }

    /// Logs a warning if there is an index without a color.
    #[cfg(feature = "svg")]
    pub fn warn_if_incomplete(
        &self,
        log_limit: &mut crate::converter::log_limit::LogLimit,
    ) {
        if self.0.contains(&None) && log_limit.allow() {
            warn!(
                "a bitmap can use palette indexes without a color, they are \
                 drawn in black",
            );
        }
    }
}

/// The colors of a device context that bitmaps can refer to.
#[cfg(feature = "svg")]
#[derive(Clone, Debug)]
pub struct ContextColors {
    pub background: ColorRef,
    pub palette: Option<Arc<SharedPalette>>,
    pub text: ColorRef,
}

/// The colors of a Palette Object. The bytes of an entry with a color are red,
/// green, blue and 0.
///
/// The object table and the device contexts share a palette, and
/// META_SETPALENTRIES changes it for all of them. The entries are atomic
/// because a `RefCell` would keep `SVGPlayer` from being shared between
/// threads.
#[derive(Debug)]
pub struct SharedPalette(Vec<core::sync::atomic::AtomicU32>);

#[cfg(feature = "svg")]
impl SharedPalette {
    pub fn new(palette: &crate::parser::Palette) -> Self {
        let entries = &palette.a_palette_entries;

        Self(entries.iter().map(|entry| Self::encode(entry).into()).collect())
    }
}

impl SharedPalette {
    /// Stands for an entry without a color.
    #[cfg(feature = "svg")]
    const NO_COLOR: u32 = u32::MAX;

    fn color(&self, index: usize) -> Option<[u8; 3]> {
        let entry =
            self.0.get(index)?.load(core::sync::atomic::Ordering::Relaxed);

        match entry.to_le_bytes() {
            [red, green, blue, 0] => Some([red, green, blue]),
            _ => None,
        }
    }

    #[cfg(feature = "svg")]
    fn encode(entry: &crate::parser::PaletteEntry) -> u32 {
        match entry.values {
            // Holds an index of a hardware palette, which is not known.
            Some(crate::parser::PaletteEntryFlag::PC_EXPLICIT) => {
                Self::NO_COLOR
            }
            _ => u32::from_le_bytes([entry.red, entry.green, entry.blue, 0]),
        }
    }

    /// Replaces the entries from `start` on. A palette keeps its size, so
    /// entries beyond its end are ignored.
    #[cfg(feature = "svg")]
    pub fn set_entries(
        &self,
        start: u16,
        entries: &[crate::parser::PaletteEntry],
    ) {
        for (current, entry) in self.0.iter().skip(start.into()).zip(entries) {
            current.store(
                Self::encode(entry),
                core::sync::atomic::Ordering::Relaxed,
            );
        }
    }
}
