mod bitmap;
mod log_limit;
mod player;

pub use self::{bitmap::Bitmap, player::*};
use crate::{
    imports::*,
    parser::{
        META_ARC, META_BITBLT, META_CHORD, META_CREATEBRUSHINDIRECT,
        META_DIBCREATEPATTERNBRUSH, META_ELLIPSE, META_EOF, META_LINETO,
        META_MOVETO, META_PATBLT, META_PIE, META_POLYGON, META_SAVEDC,
        META_SETROP2, META_SETTEXTJUSTIFICATION, META_TEXTOUT, RecordType,
    },
};

#[cfg(feature = "svg")]
mod graphics_object;

#[cfg(feature = "svg")]
mod svg;

#[cfg(feature = "svg")]
pub use self::svg::*;
#[cfg(feature = "svg")]
use self::{
    bitmap::{BitmapColors, ContextColors, SharedPalette},
    graphics_object::*,
};

#[derive(Clone, Debug, snafu::prelude::Snafu)]
pub enum ConvertError {
    #[snafu(display("parse error: {source}"))]
    ParseError { source: crate::parser::ParseError },
    #[snafu(display("play error: {source}"))]
    PlayError { source: crate::converter::PlayError },
}

impl From<crate::parser::ParseError> for ConvertError {
    fn from(source: crate::parser::ParseError) -> Self {
        Self::ParseError { source }
    }
}

impl From<crate::converter::PlayError> for ConvertError {
    fn from(source: crate::converter::PlayError) -> Self {
        Self::PlayError { source }
    }
}

/// Parses the WMF records in `buffer` and renders them with `player`,
/// returning the bytes produced by [`Player::generate`].
///
/// This is the primary entry point of the crate. A conversion consumes
/// both the buffer and the player, so there is no state worth holding
/// between calls; this function replaces the
/// [`WMFConverter::new`] + [`WMFConverter::run`] two-step dance for the
/// common one-shot case.
///
/// Records of an unknown type are skipped, and `player` does not see them.
///
/// The size of a record is limited, but not the number of records. A caller
/// that streams untrusted data has to limit its total length.
#[cfg_attr(
    feature = "svg",
    doc = "",
    doc = "When the `svg` feature is enabled, [`convert_to_svg`] is a \
           shorthand that renders with the built-in SVG player."
)]
pub fn convert<B, P>(buffer: B, player: P) -> Result<Vec<u8>, ConvertError>
where
    B: crate::Read,
    P: crate::converter::Player,
{
    WMFConverter::new(buffer, player).run()
}

/// Ends where the record ends.
///
/// The parsers compare what they have read with the size of the record only
/// after they have read it. Counts inside a record can claim gigabytes, which
/// a reader over a stream might deliver.
struct RecordReader<'a, R> {
    buf: &'a mut R,
    remaining_bytes: usize,
}

impl<'a, R> RecordReader<'a, R> {
    /// Provides what is left of the record of `record_size`.
    fn new(buf: &'a mut R, record_size: crate::parser::RecordSize) -> Self {
        Self { buf, remaining_bytes: record_size.remaining_bytes() }
    }
}

impl<R: crate::Read> embedded_io::ErrorType for RecordReader<'_, R> {
    type Error = R::Error;
}

impl<R: crate::Read> crate::Read for RecordReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        let len = buf.len().min(self.remaining_bytes);
        if len == 0 {
            return Ok(0);
        }

        let read = self.buf.read(&mut buf[..len])?;
        self.remaining_bytes = self.remaining_bytes.saturating_sub(read);

        Ok(read)
    }
}

pub struct WMFConverter<B, P> {
    buffer: B,
    player: P,
}

impl<B, P> WMFConverter<B, P> {
    pub fn new(buffer: B, player: P) -> Self {
        Self { buffer, player }
    }
}

impl<B, P> WMFConverter<B, P>
where
    B: crate::Read,
    P: crate::converter::Player,
{
    /// Each malformed META_ESCAPE record is logged, and the smallest one has 6
    /// bytes, so without a limit a file could flood the log.
    const MAX_MALFORMED_ESCAPES: usize = 1000;

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip_all,
        err(level = tracing::Level::ERROR, Display),
    ))]
    pub fn run(self) -> Result<Vec<u8>, ConvertError> {
        let Self { mut buffer, mut player } = self;
        let buf = &mut buffer;

        let (header, _) = crate::parser::MetafileHeader::parse(buf)?;
        let mut log_limit = crate::converter::log_limit::LogLimit::default();
        let mut malformed_escapes = 0;
        let mut record_number = 0;

        debug!(%record_number, ?header);
        player = player.header(record_number, header)?;

        loop {
            record_number += 1;

            let mut record_size = crate::parser::RecordSize::parse(buf)?;
            let record_function: u16 =
                crate::parser::read_field(buf, &mut record_size)?;

            let buf = &mut RecordReader::new(buf, record_size);

            let Some(record_type) =
                RecordType::from_record_function(record_function)
            else {
                if log_limit.allow() {
                    warn!(
                        %record_number,
                        record_function =
                            %crate::parser::HexU16(record_function),
                        "unknown record type, skipping the record",
                    );
                }

                crate::parser::consume_remaining_bytes(buf, record_size)?;
                continue;
            };

            match record_type {
                RecordType::META_BITBLT => {
                    let record =
                        META_BITBLT::parse(buf, record_size, record_function)?;

                    debug!(%record_number, ?record);
                    player = player.bit_blt(record_number, record)?;
                }
                RecordType::META_DIBBITBLT => {
                    let record = crate::parser::META_DIBBITBLT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.device_independent_bitmap_bit_blt(
                        record_number,
                        record,
                    )?;
                }
                RecordType::META_DIBSTRETCHBLT => {
                    let record = crate::parser::META_DIBSTRETCHBLT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.device_independent_bitmap_stretch_blt(
                        record_number,
                        record,
                    )?;
                }
                RecordType::META_SETDIBTODEV => {
                    let record = crate::parser::META_SETDIBTODEV::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_device_independent_bitmap_to_dev(
                        record_number,
                        record,
                    )?;
                }
                RecordType::META_STRETCHBLT => {
                    let record = crate::parser::META_STRETCHBLT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.stretch_blt(record_number, record)?;
                }
                RecordType::META_STRETCHDIB => {
                    let record = crate::parser::META_STRETCHDIB::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.stretch_device_independent_bitmap(
                        record_number,
                        record,
                    )?;
                }
                RecordType::META_EOF => {
                    let record =
                        META_EOF::parse(buf, record_size, record_function)?;

                    debug!(%record_number, ?record);
                    player = player.eof(record_number, record)?;
                    break;
                }
                RecordType::META_ARC => {
                    let record =
                        META_ARC::parse(buf, record_size, record_function)?;

                    debug!(%record_number, ?record);
                    player = player.arc(record_number, record)?;
                }
                RecordType::META_CHORD => {
                    let record =
                        META_CHORD::parse(buf, record_size, record_function)?;

                    debug!(%record_number, ?record);
                    player = player.chord(record_number, record)?;
                }
                RecordType::META_ELLIPSE => {
                    let record =
                        META_ELLIPSE::parse(buf, record_size, record_function)?;

                    debug!(%record_number, ?record);
                    player = player.ellipse(record_number, record)?;
                }
                RecordType::META_EXTFLOODFILL => {
                    let record = crate::parser::META_EXTFLOODFILL::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.ext_flood_fill(record_number, record)?;
                }
                RecordType::META_EXTTEXTOUT => {
                    let record = crate::parser::META_EXTTEXTOUT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.ext_text_out(record_number, record)?;
                }
                RecordType::META_FILLREGION => {
                    let record = crate::parser::META_FILLREGION::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.fill_region(record_number, record)?;
                }
                RecordType::META_FLOODFILL => {
                    let record = crate::parser::META_FLOODFILL::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.flood_fill(record_number, record)?;
                }
                RecordType::META_FRAMEREGION => {
                    let record = crate::parser::META_FRAMEREGION::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.frame_region(record_number, record)?;
                }
                RecordType::META_INVERTREGION => {
                    let record = crate::parser::META_INVERTREGION::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.invert_region(record_number, record)?;
                }
                RecordType::META_LINETO => {
                    let record =
                        META_LINETO::parse(buf, record_size, record_function)?;

                    debug!(%record_number, ?record);
                    player = player.line_to(record_number, record)?;
                }
                RecordType::META_PAINTREGION => {
                    let record = crate::parser::META_PAINTREGION::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.paint_region(record_number, record)?;
                }
                RecordType::META_PATBLT => {
                    let record =
                        META_PATBLT::parse(buf, record_size, record_function)?;

                    debug!(%record_number, ?record);
                    player = player.pat_blt(record_number, record)?;
                }
                RecordType::META_PIE => {
                    let record =
                        META_PIE::parse(buf, record_size, record_function)?;

                    debug!(%record_number, ?record);
                    player = player.pie(record_number, record)?;
                }
                RecordType::META_POLYLINE => {
                    let record = crate::parser::META_POLYLINE::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.polyline(record_number, record)?;
                }
                RecordType::META_POLYGON => {
                    let record =
                        META_POLYGON::parse(buf, record_size, record_function)?;

                    debug!(%record_number, ?record);
                    player = player.polygon(record_number, record)?;
                }
                RecordType::META_POLYPOLYGON => {
                    let record = crate::parser::META_POLYPOLYGON::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.poly_polygon(record_number, record)?;
                }
                RecordType::META_RECTANGLE => {
                    let record = crate::parser::META_RECTANGLE::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.rectangle(record_number, record)?;
                }
                RecordType::META_ROUNDRECT => {
                    let record = crate::parser::META_ROUNDRECT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.round_rect(record_number, record)?;
                }
                RecordType::META_SETPIXEL => {
                    let record = crate::parser::META_SETPIXEL::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_pixel(record_number, record)?;
                }
                RecordType::META_TEXTOUT => {
                    let record =
                        META_TEXTOUT::parse(buf, record_size, record_function)?;

                    debug!(%record_number, ?record);
                    player = player.text_out(record_number, record)?;
                }
                RecordType::META_CREATEBRUSHINDIRECT => {
                    let record = META_CREATEBRUSHINDIRECT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.create_brush_indirect(record_number, record)?;
                }
                RecordType::META_CREATEFONTINDIRECT => {
                    let record = crate::parser::META_CREATEFONTINDIRECT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.create_font_indirect(record_number, record)?;
                }
                RecordType::META_CREATEPALETTE => {
                    let record = crate::parser::META_CREATEPALETTE::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.create_palette(record_number, record)?;
                }
                RecordType::META_CREATEPATTERNBRUSH => {
                    let record = crate::parser::META_CREATEPATTERNBRUSH::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.create_pattern_brush(record_number, record)?;
                }
                RecordType::META_CREATEPENINDIRECT => {
                    let record = crate::parser::META_CREATEPENINDIRECT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.create_pen_indirect(record_number, record)?;
                }
                RecordType::META_CREATEREGION => {
                    let record = crate::parser::META_CREATEREGION::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.create_region(record_number, record)?;
                }
                RecordType::META_DELETEOBJECT => {
                    let record = crate::parser::META_DELETEOBJECT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.delete_object(record_number, record)?;
                }
                RecordType::META_DIBCREATEPATTERNBRUSH => {
                    let record = META_DIBCREATEPATTERNBRUSH::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player
                        .create_device_independent_bitmap_pattern_brush(
                            record_number,
                            record,
                        )?;
                }
                RecordType::META_SELECTCLIPREGION => {
                    let record = crate::parser::META_SELECTCLIPREGION::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.select_clip_region(record_number, record)?;
                }
                RecordType::META_SELECTOBJECT => {
                    let record = crate::parser::META_SELECTOBJECT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.select_object(record_number, record)?;
                }
                RecordType::META_SELECTPALETTE => {
                    let record = crate::parser::META_SELECTPALETTE::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.select_palette(record_number, record)?;
                }
                RecordType::META_ANIMATEPALETTE => {
                    let record = crate::parser::META_ANIMATEPALETTE::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.animate_palette(record_number, record)?;
                }
                RecordType::META_EXCLUDECLIPRECT => {
                    let record = crate::parser::META_EXCLUDECLIPRECT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.exclude_clip_rect(record_number, record)?;
                }
                RecordType::META_INTERSECTCLIPRECT => {
                    let record = crate::parser::META_INTERSECTCLIPRECT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.intersect_clip_rect(record_number, record)?;
                }
                RecordType::META_MOVETO => {
                    let record =
                        META_MOVETO::parse(buf, record_size, record_function)?;

                    debug!(%record_number, ?record);
                    player = player.move_to(record_number, record)?;
                }
                RecordType::META_OFFSETCLIPRGN => {
                    let record = crate::parser::META_OFFSETCLIPRGN::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.offset_clip_region(record_number, record)?;
                }
                RecordType::META_OFFSETVIEWPORTORG => {
                    let record = crate::parser::META_OFFSETVIEWPORTORG::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.offset_viewport_origin(record_number, record)?;
                }
                RecordType::META_OFFSETWINDOWORG => {
                    let record = crate::parser::META_OFFSETWINDOWORG::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.offset_window_origin(record_number, record)?;
                }
                RecordType::META_REALIZEPALETTE => {
                    let record = crate::parser::META_REALIZEPALETTE::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.realize_palette(record_number, record)?;
                }
                RecordType::META_RESIZEPALETTE => {
                    let record = crate::parser::META_RESIZEPALETTE::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.resize_palette(record_number, record)?;
                }
                RecordType::META_RESTOREDC => {
                    let record = crate::parser::META_RESTOREDC::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.restore_device_context(record_number, record)?;
                }
                RecordType::META_SAVEDC => {
                    let record =
                        META_SAVEDC::parse(buf, record_size, record_function)?;

                    debug!(%record_number, ?record);
                    player =
                        player.save_device_context(record_number, record)?;
                }
                RecordType::META_SCALEVIEWPORTEXT => {
                    let record = crate::parser::META_SCALEVIEWPORTEXT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.scale_viewport_ext(record_number, record)?;
                }
                RecordType::META_SCALEWINDOWEXT => {
                    let record = crate::parser::META_SCALEWINDOWEXT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.scale_window_ext(record_number, record)?;
                }
                RecordType::META_SETBKCOLOR => {
                    let record = crate::parser::META_SETBKCOLOR::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_bk_color(record_number, record)?;
                }
                RecordType::META_SETBKMODE => {
                    let record = crate::parser::META_SETBKMODE::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_bk_mode(record_number, record)?;
                }
                RecordType::META_SETLAYOUT => {
                    let record = crate::parser::META_SETLAYOUT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_layout(record_number, record)?;
                }
                RecordType::META_SETMAPMODE => {
                    let record = crate::parser::META_SETMAPMODE::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_map_mode(record_number, record)?;
                }
                RecordType::META_SETMAPPERFLAGS => {
                    let record = crate::parser::META_SETMAPPERFLAGS::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_mapper_flags(record_number, record)?;
                }
                RecordType::META_SETPALENTRIES => {
                    let record = crate::parser::META_SETPALENTRIES::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_pal_entries(record_number, record)?;
                }
                RecordType::META_SETPOLYFILLMODE => {
                    let record = crate::parser::META_SETPOLYFILLMODE::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_polyfill_mode(record_number, record)?;
                }
                RecordType::META_SETRELABS => {
                    let record = crate::parser::META_SETRELABS::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_relabs(record_number, record)?;
                }
                RecordType::META_SETROP2 => {
                    let record =
                        META_SETROP2::parse(buf, record_size, record_function)?;

                    debug!(%record_number, ?record);
                    player =
                        player.set_raster_operation(record_number, record)?;
                }
                RecordType::META_SETSTRETCHBLTMODE => {
                    let record = crate::parser::META_SETSTRETCHBLTMODE::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.set_stretch_blt_mode(record_number, record)?;
                }
                RecordType::META_SETTEXTALIGN => {
                    let record = crate::parser::META_SETTEXTALIGN::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_text_align(record_number, record)?;
                }
                RecordType::META_SETTEXTCHAREXTRA => {
                    let record = crate::parser::META_SETTEXTCHAREXTRA::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.set_text_char_extra(record_number, record)?;
                }
                RecordType::META_SETTEXTCOLOR => {
                    let record = crate::parser::META_SETTEXTCOLOR::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_text_color(record_number, record)?;
                }
                RecordType::META_SETTEXTJUSTIFICATION => {
                    let record = META_SETTEXTJUSTIFICATION::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.set_text_justification(record_number, record)?;
                }
                RecordType::META_SETVIEWPORTEXT => {
                    let record = crate::parser::META_SETVIEWPORTEXT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_viewport_ext(record_number, record)?;
                }
                RecordType::META_SETVIEWPORTORG => {
                    let record = crate::parser::META_SETVIEWPORTORG::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player =
                        player.set_viewport_origin(record_number, record)?;
                }
                RecordType::META_SETWINDOWEXT => {
                    let record = crate::parser::META_SETWINDOWEXT::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_window_ext(record_number, record)?;
                }
                RecordType::META_SETWINDOWORG => {
                    let record = crate::parser::META_SETWINDOWORG::parse(
                        buf,
                        record_size,
                        record_function,
                    )?;

                    debug!(%record_number, ?record);
                    player = player.set_window_origin(record_number, record)?;
                }
                RecordType::META_ESCAPE => {
                    if malformed_escapes >= Self::MAX_MALFORMED_ESCAPES {
                        crate::parser::consume_remaining_bytes(
                            buf,
                            record_size,
                        )?;
                        continue;
                    }

                    let (buf, _) = crate::parser::read_variable(
                        buf,
                        record_size.remaining_bytes(),
                    )
                    .map_err(crate::parser::ParseError::from)?;

                    // META_ESCAPE contains vendor-specific data that
                    // does not affect rendering. Parse failures are
                    // logged but intentionally not propagated.
                    match crate::parser::META_ESCAPE::parse(
                        &mut buf.as_slice(),
                        record_size,
                        record_function,
                    ) {
                        Ok(record) => {
                            debug!(%record_number, ?record);
                            player = player.escape(record_number, record)?;
                        }
                        Err(err) => {
                            error!(
                                %record_number,
                                ?err,
                                "META_ESCAPE parse error",
                            );

                            malformed_escapes += 1;
                            if malformed_escapes == Self::MAX_MALFORMED_ESCAPES
                            {
                                warn!(
                                    %record_number,
                                    "too many malformed META_ESCAPE records, \
                                     ignoring all that follow",
                                );
                            }
                        }
                    }
                }
            }
        }

        Ok(player.generate()?)
    }
}
