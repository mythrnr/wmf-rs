mod device_context;
mod document;
mod ellipse;
mod node;
mod placement;
mod region;
mod ternary_raster_operator;
mod util;

use crate::{
    converter::{
        ConvertError, GraphicsObject, GraphicsObjects, PlayError,
        svg::{
            ellipse::Ellipse,
            node::{Data, Node},
            placement::{Destination, SourcePart},
            ternary_raster_operator::TernaryRasterOperator,
            util::{
                DisplayPoint, css_color_from_color_ref, round_to_hundredths,
                url_string,
            },
        },
    },
    imports::*,
    parser::{
        META_EOF, META_INTERSECTCLIPRECT, MetafileHeader, PointS, Rect, Region,
        TextAlignmentMode, VerticalTextAlignmentMode,
    },
};

/// Parses the WMF records in `buffer` and renders them into an SVG
/// document with the built-in [`SVGPlayer`].
///
/// This is a shorthand for [`convert`](crate::converter::convert) for
/// callers that do not need a custom
/// [`Player`](crate::converter::Player).
///
/// # Example
///
/// ```no_run
/// let wmf_data = std::fs::read("input.wmf").expect("failed to read file");
///
/// let svg = wmf_core::converter::convert_to_svg(wmf_data.as_slice())
///     .expect("failed to convert");
/// ```
pub fn convert_to_svg<B>(buffer: B) -> Result<Vec<u8>, ConvertError>
where
    B: crate::Read,
{
    crate::converter::convert(buffer, SVGPlayer::new())
}

#[derive(Default)]
pub struct SVGPlayer {
    context_stack: Vec<crate::converter::svg::device_context::DeviceContext>,
    context_current: crate::converter::svg::device_context::DeviceContext,
    document: crate::converter::svg::document::Document,
    log_limit: crate::converter::log_limit::LogLimit,
    // Not part of the device context: SAVEDC and RESTOREDC leave the object
    // table alone.
    object_table: GraphicsObjects,
    // Tracks how many elements have been emitted per WMF record so that
    // `id` attributes stay unique even if a caller of the player uses the
    // same record number twice.
    record_element_counts: BTreeMap<usize, usize>,
}

impl SVGPlayer {
    /// The largest number of saved device contexts that the 16-bit nSavedDC
    /// field of META_RESTOREDC can tell apart.
    const MAX_SAVED_CONTEXTS: usize = i16::MAX as usize;

    pub fn new() -> Self {
        Self::default()
    }
}

impl SVGPlayer {
    /// Returns the point of a polygon or a polyline.
    fn a_point(points: &[PointS], index: usize) -> Result<&PointS, PlayError> {
        points.get(index).ok_or_else(|| PlayError::InvalidRecord {
            cause: format!("aPoints[{index}] is not defined"),
        })
    }

    /// Adds the rectangle to `data` that reaches `width` and `height` beyond
    /// `edge` on all sides.
    fn add_frame_strip(
        data: Data,
        edge: &Rect,
        width: f32,
        height: f32,
    ) -> Data {
        let left = f32::from(edge.left) - width;
        let top = f32::from(edge.top) - height;
        let right = f32::from(edge.right) + width;
        let bottom = f32::from(edge.bottom) + height;
        let [left, top, right, bottom] =
            [left, top, right, bottom].map(round_to_hundredths);

        data.move_to(format_args!("{left} {top}"))
            .line_to(format_args!("{right} {top}"))
            .line_to(format_args!("{right} {bottom}"))
            .line_to(format_args!("{left} {bottom}"))
            .close()
    }

    /// Adds the outline of a rectangle to `data`.
    fn add_rect_outline(data: Data, tl: &PointS, br: &PointS) -> Data {
        data.move_to(format_args!("{} {}", tl.x, tl.y))
            .line_to(format_args!("{} {}", br.x, tl.y))
            .line_to(format_args!("{} {}", br.x, br.y))
            .line_to(format_args!("{} {}", tl.x, br.y))
            .close()
    }

    /// Adds `content`, the text of `record` in the given character set, to
    /// `text`, which begins at `x`. A logical unit is `scale` SVG units wide.
    fn add_text(
        mut text: Node,
        content: &str,
        record: &crate::parser::META_EXTTEXTOUT,
        charset: crate::parser::CharacterSet,
        x: f32,
        scale: f32,
    ) -> Node {
        use unicode_segmentation::UnicodeSegmentation;

        let dx = &record.dx;
        if !Self::has_distances(dx) {
            return text.add(Node::new_text(content));
        }

        // The tspan dx attribute is an additional offset on top of the
        // natural advance computed by the SVG renderer, which accumulates
        // error through font-metric dependence. WMF Dx represents the
        // full advance between adjacent characters, so give each grapheme
        // an absolute x coordinate to make positioning independent of the
        // renderer's advance.
        //
        // MS-WMF asks for one distance per character. In practice, these
        // are the bytes of the string, so a grapheme is placed by the
        // distances of all bytes before it. With DBCS such as Big5/SJIS, the
        // advance of a character is split across both bytes (often a leading 0
        // followed by the full width on the trail byte). Bytes without a
        // character have a distance, too.
        let mut offsets = charset.char_offsets(&record.string).into_iter();
        let mut start: usize = 0;
        let mut cumulative_dx: f32 = 0.0;

        for s in content.graphemes(true) {
            let offset = offsets.next().unwrap_or(start);
            cumulative_dx += dx
                .iter()
                .take(offset)
                .skip(start)
                .map(|d| f32::from(*d))
                .sum::<f32>();
            start = offset;
            // The other characters of the grapheme are not placed.
            offsets.by_ref().take(s.chars().count() - 1).for_each(drop);

            let mut tspan = Node::new("tspan").add(Node::new_text(s));

            if offset > 0 {
                let abs_x = x + cumulative_dx * scale;
                tspan = tspan.set("x", round_to_hundredths(abs_x));
            }

            text = text.add(tspan);
        }

        text
    }

    /// Moves the current position past a text of `width`, which was drawn from
    /// `reference`, if the text alignment asks for that.
    fn advance_drawing_position(&mut self, width: f32, reference: &PointS) {
        if !self.context_current.text_align_update_cp {
            return;
        }

        let distance = match self.context_current.text_align_horizontal {
            TextAlignmentMode::TA_CENTER => 0.0,
            TextAlignmentMode::TA_RIGHT => -width,
            _ => width,
        };
        let (x, y) = self.context_current.object_selected.font.svg_direction();

        self.context_current.set_drawing_position(PointS {
            x: (f32::from(reference.x) + x * distance).round() as i16,
            y: (f32::from(reference.y) + y * distance).round() as i16,
        });
    }

    /// Returns where a bitmap is drawn whose position and size are given in
    /// logical coordinates.
    fn bitmap_destination(
        &self,
        x: i16,
        y: i16,
        width: i16,
        height: i16,
    ) -> Destination {
        let context = &self.context_current;
        let first = context.point_s_to_absolute_point(&PointS { x, y });
        let last = context.point_s_to_absolute_point(&PointS {
            x: x.saturating_add(width),
            y: y.saturating_add(height),
        });

        Destination::new(&first, &last)
    }

    fn check_denominators(
        record_name: &str,
        x_denom: i16,
        y_denom: i16,
    ) -> Result<(), PlayError> {
        if x_denom == 0 || y_denom == 0 {
            return Err(PlayError::InvalidRecord {
                cause: format!(
                    "{record_name} has zero denominator: x_denom={x_denom}, \
                     y_denom={y_denom}",
                ),
            });
        }

        Ok(())
    }

    fn convert_point(&mut self, x: i16, y: i16) -> PointS {
        let point =
            self.context_current.point_s_to_absolute_point(&PointS { x, y });
        self.context_current.extend_window(&point);
        point
    }

    /// Returns the position and the size of `rect`, given in logical
    /// coordinates, in SVG units.
    fn convert_rect(&mut self, rect: &Rect) -> (i16, i16, i32, i32) {
        let p1 = self.convert_point(rect.left, rect.top);
        let p2 = self.convert_point(rect.right, rect.bottom);

        Self::normalized_rect(&p1, &p2)
    }

    /// Returns the part of `dib` that begins at (`x`, `y`). The origin of a
    /// bitmap whose rows are stored from the bottom up is its lower left
    /// corner.
    fn dib_part(
        dib: &crate::parser::DeviceIndependentBitmap,
        x: i16,
        y: i16,
        width: i16,
        height: i16,
    ) -> SourcePart {
        let header = &dib.dib_header_info;
        let [x, y, width, height] = [x, y, width, height].map(i32::from);

        if header.is_top_down() {
            return SourcePart::new(x, y, width, height);
        }

        let bitmap_height = i32::try_from(header.height()).unwrap_or(i32::MAX);
        SourcePart::from_lower_left(x, y, width, height, bitmap_height)
    }

    /// Returns the arc of the ellipse in `rect` between two radials, whose
    /// ends are `start` and `end`. All are given in logical coordinates. There
    /// is no arc if the ellipse has no area.
    fn elliptical_arc(
        &mut self,
        rect: &Rect,
        start: &PointS,
        end: &PointS,
    ) -> Option<crate::converter::svg::ellipse::EllipticalArc> {
        let context = &self.context_current;
        let ellipse = Ellipse::from(&context.rect_to_absolute_rect(rect));
        if ellipse.is_degenerate() {
            return None;
        }

        let arc = crate::converter::svg::ellipse::EllipticalArc::new(
            ellipse,
            &context.point_s_to_absolute_point(start),
            &context.point_s_to_absolute_point(end),
        );
        self.extend_window_by(&arc.bounds());

        Some(arc)
    }

    /// Estimates the width of `text` from the size of the font, because the
    /// metrics of the font are not known.
    fn estimated_text_width(text: &str, font_size: f32) -> f32 {
        use unicode_width::UnicodeWidthStr;

        font_size / 2.0 * f32::from(i16::try_from(text.width()).unwrap_or(1))
    }

    /// Makes sure that a text that has the given width and is aligned at
    /// `point` is visible. The width can be an estimate, so an extent that the
    /// file has set takes precedence.
    fn extend_window_by_text(&mut self, width: f32, point: &PointS) {
        if self.context_current.window.has_extent {
            return;
        }

        let font = &self.context_current.object_selected.font;
        let (ascent, descent) =
            crate::converter::svg::device_context::DeviceContext::font_metrics(
                font.charset,
            );
        let height = self.font_size();
        let left = self.text_start(width, point) - f32::from(point.x);
        let (x, y) = font.svg_direction();

        for (along, below) in [
            (left, -ascent * height),
            (left + width, -ascent * height),
            (left, descent * height),
            (left + width, descent * height),
        ] {
            let corner_x = f32::from(point.x) + x * along - y * below;
            let corner_y = f32::from(point.y) + y * along + x * below;

            // Only outwards, because the bounds are whole numbers
            self.extend_window_by(&Rect {
                left: corner_x.floor() as i16,
                top: corner_y.floor() as i16,
                right: corner_x.ceil() as i16,
                bottom: corner_y.ceil() as i16,
            });
        }
    }

    /// Makes sure that `rect`, given in SVG units, is visible.
    fn extend_window_by(&mut self, rect: &Rect) {
        self.context_current
            .extend_window(&PointS { x: rect.left, y: rect.top });
        self.context_current
            .extend_window(&PointS { x: rect.right, y: rect.bottom });
    }

    /// Returns an element that is painted with the selected brush and pen.
    fn filled_shape(&mut self, name: &'static str) -> Node {
        let fill = self.resolve_fill();
        let shape = Node::new(name)
            .set_string("fill", fill)
            .set_string("fill-rule", self.context_current.poly_fill_rule());

        self.stroke().set_props(shape)
    }

    /// Returns the size of the selected font in SVG units. The sign of the
    /// height only tells whether it includes the internal leading.
    fn font_size(&self) -> f32 {
        let height = self.context_current.object_selected.font.height;
        let (_, scale) = self.context_current.scale();

        round_to_hundredths(f32::from(height).abs() * scale)
    }

    /// Look up a Region from the object table by index.
    fn get_region_from_object_table(
        &mut self,
        region_index: u16,
    ) -> Result<Arc<Region>, PlayError> {
        match self.object_table.get(region_index as usize) {
            GraphicsObject::Region(r) => Ok(r.clone()),
            _ => Err(PlayError::InvalidRecord {
                cause: format!(
                    "object at index {region_index} is not a Region"
                ),
            }),
        }
    }

    /// Returns whether `dx` places the characters of a text. A single distance
    /// has no second character to place.
    fn has_distances(dx: &[i16]) -> bool {
        dx.len() > 1
    }

    fn horizontal_alignment(mode: u16) -> TextAlignmentMode {
        [TextAlignmentMode::TA_CENTER, TextAlignmentMode::TA_RIGHT]
            .into_iter()
            .find(|a| mode & (*a as u16) == *a as u16)
            .unwrap_or(TextAlignmentMode::TA_LEFT)
    }

    /// Returns the position and the size of the rectangle between two corners,
    /// which can be any because the axes may be inverted.
    fn normalized_rect(p1: &PointS, p2: &PointS) -> (i16, i16, i32, i32) {
        (
            p1.x.min(p2.x),
            p1.y.min(p2.y),
            (i32::from(p2.x) - i32::from(p1.x)).abs(),
            (i32::from(p2.y) - i32::from(p1.y)).abs(),
        )
    }

    #[inline]
    fn push_element(
        &mut self,
        record_number: usize,
        mut element: Node,
    ) -> Result<(), PlayError> {
        let clip_path = self.context_current.clip.id.as_deref().map(url_string);

        // A clip on the element itself would be transformed as well.
        if clip_path.is_some() && element.has_attribute("transform") {
            element = Node::new("g").add(element);
        }

        if record_number > 0 {
            // Append a suffix to second and later elements from the same
            // record to satisfy the SVG `id` uniqueness constraint.
            let count =
                self.record_element_counts.entry(record_number).or_insert(0);
            let id = if *count == 0 {
                format!("elem{record_number}")
            } else {
                format!("elem{record_number}-{count}")
            };

            *count += 1;
            element = element.set_string("id", id);
        }

        if let Some(clip_path) = clip_path {
            element = element.set_string("clip-path", clip_path);
        }

        self.document.push(&element)
    }

    /// Draws the region or the frame whose definition `reference` refers to.
    fn push_use(
        &mut self,
        record_number: usize,
        reference: String,
        fill: String,
    ) -> Result<(), PlayError> {
        let element = Node::new("use")
            .set_string("href", reference)
            .set_string("fill", fill)
            .set_string("stroke", "none");

        self.push_element(record_number, element)
    }

    /// Returns a reference to the frame of `region`, which is defined unless
    /// the current outline of `region` already has one with this `size`.
    ///
    /// MS-WMF does not say on which side of the edges the frame is. Wine and
    /// ReactOS draw it inside of the region.
    fn region_frame(
        &mut self,
        region: &Arc<Region>,
        size: crate::converter::svg::region::FrameSize,
    ) -> Result<String, PlayError> {
        let outline_reference = self.region_outline(region)?;
        if let Some(reference) = self.document.frame(&outline_reference, size) {
            return Ok(reference);
        }

        self.document.count_frame(region, &outline_reference)?;
        let strips = self.region_to_frame_strips(region, size)?;
        Ok(self.document.define_frame(outline_reference, size, strips))
    }

    /// Returns a reference to the outline of `region`, which is defined
    /// unless that has been done for the current mapping before.
    fn region_outline(
        &mut self,
        region: &Arc<Region>,
    ) -> Result<String, PlayError> {
        let mapping = self.context_current.window.mapping();
        if let Some(reference) = self.document.outline(region, &mapping) {
            return Ok(reference);
        }

        self.document.count_outline(region)?;
        let outline = self.region_to_path(region)?;
        Ok(self.document.define_outline(region, mapping, outline))
    }

    /// Returns an SVG path that covers the frame of `region`, and as much on
    /// the other side of its edges.
    fn region_to_frame_strips(
        &self,
        region: &Region,
        size: crate::converter::svg::region::FrameSize,
    ) -> Result<Data, PlayError> {
        let (scale_x, scale_y) = self.context_current.scale();
        let width = f32::from(size.width) * scale_x;
        let height = f32::from(size.height) * scale_y;
        let mut data = Data::new();

        let bands = crate::converter::svg::region::Bands::from(region);

        for edge in bands.edges() {
            // The outline, which clips the strips, has extended the window.
            let edge = self.context_current.rect_to_absolute_rect(&edge);

            data = Self::add_frame_strip(data, &edge, width, height);

            // A single region can already exceed the limit.
            self.document.check_size_with(data.len())?;
        }

        Ok(data)
    }

    /// Build an SVG path from a Region's scanlines.
    fn region_to_path(&mut self, region: &Region) -> Result<Data, PlayError> {
        let mut data = Data::new();

        for scan in crate::converter::svg::region::SignedScan::all_of(region) {
            let [top, bottom] = scan.heights;

            for [left, right] in scan.lines {
                let tl = self.convert_point(left, top);
                let br = self.convert_point(right, bottom);

                data = Self::add_rect_outline(data, &tl, &br);
            }

            // A single region can already exceed the limit.
            self.document.check_size_with(data.len())?;
        }

        Ok(data)
    }

    fn resolve_fill(&mut self) -> String {
        let context_colors = self.context_current.context_colors();

        self.document
            .fill(&self.context_current.object_selected.brush, &context_colors)
    }

    /// Resolve a brush from the object table by index.
    fn resolve_fill_from_object_table(
        &mut self,
        brush_index: u16,
    ) -> Result<String, PlayError> {
        let object = self.object_table.get(brush_index as usize);

        let GraphicsObject::Brush(brush) = object else {
            return Err(PlayError::InvalidBrush {
                cause: format!("object at index {brush_index} is not a Brush"),
            });
        };

        let context_colors = self.context_current.context_colors();

        Ok(self.document.fill(brush, &context_colors))
    }

    /// Draws `text`, which has the given width and is aligned at `point`, with
    /// its background. `opaque` is filled behind it, and the text is clipped
    /// to `clip`. Both rectangles are given in logical coordinates.
    fn push_text(
        &mut self,
        record_number: usize,
        text: Node,
        width: f32,
        point: &PointS,
        opaque: Option<&Rect>,
        clip: Option<&Rect>,
    ) -> Result<(), PlayError> {
        self.extend_window_by_text(width, point);

        // Only the outermost element receives the element id and the clip of
        // the device context.
        let mut element = text;

        if self.context_current.bk_mode == crate::parser::MixMode::OPAQUE {
            element = Node::new("g")
                .add(self.text_background(width, point))
                .add(element);
        }

        if let Some(clip) = clip {
            let shape = Node::new("rect")
                .set_rect(&self.context_current.rect_to_absolute_rect(clip));
            let id = self
                .document
                .define_with_id("clip_text", Node::new("clipPath").add(shape));
            element = Node::new("g").add(
                Node::new("g")
                    .set_string("clip-path", url_string(&id))
                    .add(element),
            );
        }

        if let Some(opaque) = opaque {
            let opaque = self.context_current.rect_to_absolute_rect(opaque);
            self.extend_window_by(&opaque);

            let fill =
                css_color_from_color_ref(&self.context_current.text_bk_color);
            element = Node::new("g")
                .add(
                    Node::new("rect")
                        .set_rect(&opaque)
                        .set_string("fill", fill)
                        .set_string("stroke", "none"),
                )
                .add(element);
        }

        self.push_element(record_number, element)
    }

    /// Returns an operator that draws with the selected brush and the current
    /// colors.
    fn raster_operator(
        &self,
        operation: crate::parser::TernaryRasterOperation,
        destination: Destination,
    ) -> TernaryRasterOperator {
        TernaryRasterOperator::new(
            operation,
            destination,
            self.selected_brush().clone(),
            self.context_current.context_colors(),
        )
    }

    fn run_raster_operator(
        &mut self,
        record_number: usize,
        operator: TernaryRasterOperator,
    ) -> Result<(), PlayError> {
        let bounds = operator.bounds();
        let Some(elem) = operator.run(&mut self.document, &mut self.log_limit)
        else {
            return Ok(());
        };

        self.extend_window_by(&bounds);
        self.push_element(record_number, elem)
    }

    fn selected_brush(&self) -> &Arc<crate::parser::Brush> {
        &self.context_current.object_selected.brush
    }

    fn selected_pen(&self) -> &crate::parser::Pen {
        &self.context_current.object_selected.pen
    }

    /// Clips everything that is drawn from now on with `shape`, and with the
    /// `clipPath` that has the id `within`.
    fn set_clip_path(
        &mut self,
        id: String,
        shape: Node,
        within: Option<&str>,
    ) -> Result<(), PlayError> {
        let mut clip = Node::new("clipPath").add(shape).set("id", &id);
        if let Some(within) = within {
            clip = clip.set_string("clip-path", url_string(within));
        }

        self.document.define(&clip);
        self.context_current.clip.id = Some(id);
        self.document.check_size()
    }

    /// Limits the clipping region to `rect`, given in SVG units. Rectangles
    /// that have been excluded stay so.
    fn set_clip_rect(
        &mut self,
        record_number: usize,
        rect: Rect,
    ) -> Result<(), PlayError> {
        let shape = Node::new("rect").set_rect(&rect);
        let within = self
            .context_current
            .clip
            .exclusion
            .as_ref()
            .map(|(id, _)| id.clone());

        self.context_current.clip.rect = Some(rect);
        self.set_clip_path(
            format!("clip{record_number}"),
            shape,
            within.as_deref(),
        )
    }

    /// Returns the stroke of the selected pen.
    fn stroke(&self) -> crate::converter::svg::util::Stroke {
        let (scale, _) = self.context_current.scale();

        crate::converter::svg::util::Stroke::new(self.selected_pen(), scale)
    }

    /// Returns a path that is drawn with the selected pen and not filled.
    fn stroked_path(&self, data: Data) -> Node {
        let path = Node::new("path")
            .set_string("fill", crate::converter::svg::document::Fill::NONE)
            .set_string("d", String::from(data));

        self.stroke().set_props(path)
    }

    /// Returns the rectangle behind a text that has the given width and is
    /// aligned at `point`.
    fn text_background(&self, width: f32, point: &PointS) -> Node {
        let font = &self.context_current.object_selected.font;
        let height = self.font_size();
        let (ascent_ratio, _) =
            crate::converter::svg::device_context::DeviceContext::font_metrics(
                font.charset,
            );
        let y = f32::from(point.y) - height * ascent_ratio;
        let background = Node::new("rect")
            .set("x", round_to_hundredths(self.text_start(width, point)))
            .set("y", round_to_hundredths(y))
            .set("width", round_to_hundredths(width))
            .set("height", height)
            .set_string(
                "fill",
                css_color_from_color_ref(&self.context_current.text_bk_color),
            )
            .set_string("stroke", "none");

        font.set_rotation(background, point)
    }

    /// Returns where the baseline of a text begins, ends or has its center,
    /// depending on the alignment, for the reference point of the text.
    fn text_baseline(&mut self, reference: &PointS) -> PointS {
        let font = &self.context_current.object_selected.font;
        let offset = self
            .context_current
            .baseline_offset(self.font_size(), font.charset);
        // Below the text is a quarter turn clockwise from its direction.
        let (x, y) = font.svg_direction();
        let point = PointS {
            x: (f32::from(reference.x) - y * offset).round() as i16,
            y: (f32::from(reference.y) + x * offset).round() as i16,
        };

        self.context_current.extend_window(&point);
        point
    }

    /// Returns a text element that begins, ends or has its center at `x`,
    /// depending on its anchor, with the selected font and the current text
    /// color. It turns around `point`. Both are given in SVG units.
    fn text_element(&self, x: f32, point: &PointS) -> Node {
        let text = Node::new("text")
            .set("x", round_to_hundredths(x))
            .set("y", point.y)
            .set_string("fill", self.context_current.text_color_as_css_color());

        self.context_current.object_selected.font.set_props(
            text,
            point,
            self.font_size(),
        )
    }

    /// Returns the reference point of a text in SVG units. The coordinates of
    /// the record do not matter if the current position is used.
    fn text_reference(&self, x: i16, y: i16) -> PointS {
        if self.context_current.text_align_update_cp {
            self.context_current.drawing_position.clone()
        } else {
            self.context_current.point_s_to_absolute_point(&PointS { x, y })
        }
    }

    /// Returns where a text of `width` begins if it is aligned at `point`.
    fn text_start(&self, width: f32, point: &PointS) -> f32 {
        let x = f32::from(point.x);

        match self.context_current.text_align_horizontal {
            TextAlignmentMode::TA_CENTER => x - width / 2.0,
            TextAlignmentMode::TA_RIGHT => x - width,
            _ => x,
        }
    }

    /// Returns the width of `content` in SVG units. `dx` holds the distances
    /// between the characters in logical units.
    fn text_width(&self, content: &str, dx: &[i16]) -> f32 {
        if !Self::has_distances(dx) {
            return Self::estimated_text_width(content, self.font_size());
        }

        let (scale, _) = self.context_current.scale();
        dx.iter().map(|d| f32::from(*d)).sum::<f32>() * scale
    }

    fn vertical_alignment(mode: u16) -> VerticalTextAlignmentMode {
        // Per MS-WMF section 2.3.5.24, the value is interpreted as
        // TextAlignmentMode for fonts with a horizontal default
        // baseline (the common case), and VerticalTextAlignmentMode
        // only when the font has a vertical default baseline (e.g.,
        // CJK vertical layout). Map the horizontal-baseline values
        // (TA_TOP / TA_BOTTOM / TA_BASELINE) to the internal vertical
        // alignment representation.
        //
        // Test TA_BASELINE first because it shares the TA_BOTTOM bit
        // (0x18 vs 0x08); a plain bit-AND against TA_BOTTOM would
        // incorrectly match TA_BASELINE as well.
        let ta_baseline = TextAlignmentMode::TA_BASELINE as u16;
        let ta_bottom = TextAlignmentMode::TA_BOTTOM as u16;
        if (mode & ta_baseline) == ta_baseline {
            VerticalTextAlignmentMode::VTA_BASELINE
        } else if (mode & ta_bottom) == ta_bottom {
            VerticalTextAlignmentMode::VTA_BOTTOM
        } else {
            VerticalTextAlignmentMode::VTA_TOP
        }
    }
}

impl crate::converter::Player for SVGPlayer {
    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn animate_palette(
        mut self,
        record_number: usize,
        record: crate::parser::META_ANIMATEPALETTE,
    ) -> Result<Self, PlayError> {
        if self.log_limit.allow() {
            info!(
                "META_ANIMATEPALETTE: skipped (palette animation is not \
                 applicable to SVG)",
            );
        }

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn arc(
        mut self,
        record_number: usize,
        record: crate::parser::META_ARC,
    ) -> Result<Self, PlayError> {
        let arc = self.elliptical_arc(
            &Rect {
                left: record.left_rect,
                top: record.top_rect,
                right: record.right_rect,
                bottom: record.bottom_rect,
            },
            &PointS { x: record.x_start_arc, y: record.y_start_arc },
            &PointS { x: record.x_end_arc, y: record.y_end_arc },
        );
        let Some(arc) = arc else {
            if self.log_limit.allow() {
                info!("META_ARC is skipped because rx or ry is zero.");
            }

            return Ok(self);
        };

        let path = self.stroked_path(arc.outline());
        self.push_element(record_number, path)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn bit_blt(
        mut self,
        record_number: usize,
        record: crate::parser::META_BITBLT,
    ) -> Result<Self, PlayError> {
        let (crate::parser::META_BITBLT::WithBitmap {
            raster_operation,
            height,
            width,
            y_dest,
            x_dest,
            ..
        }
        | crate::parser::META_BITBLT::WithoutBitmap {
            raster_operation,
            height,
            width,
            y_dest,
            x_dest,
            ..
        }) = &record;
        let operator = self.raster_operator(
            *raster_operation,
            self.bitmap_destination(*x_dest, *y_dest, *width, *height),
        );
        let operator = match record {
            crate::parser::META_BITBLT::WithBitmap {
                target,
                x_src,
                y_src,
                width,
                height,
                ..
            } => operator.source_bitmap16(target).copied_part(SourcePart::new(
                i32::from(x_src),
                i32::from(y_src),
                i32::from(width),
                i32::from(height),
            )),
            crate::parser::META_BITBLT::WithoutBitmap { .. } => operator,
        };

        self.run_raster_operator(record_number, operator)?;
        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn chord(
        mut self,
        record_number: usize,
        record: crate::parser::META_CHORD,
    ) -> Result<Self, PlayError> {
        let arc = self.elliptical_arc(
            &Rect {
                left: record.left_rect,
                top: record.top_rect,
                right: record.right_rect,
                bottom: record.bottom_rect,
            },
            &PointS { x: record.x_radial1, y: record.y_radial1 },
            &PointS { x: record.x_radial2, y: record.y_radial2 },
        );
        let Some(arc) = arc else {
            if self.log_limit.allow() {
                info!("META_CHORD is skipped because rx or ry is zero.");
            }

            return Ok(self);
        };

        let path = self
            .filled_shape("path")
            .set_string("d", String::from(arc.outline().close()));
        self.push_element(record_number, path)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn create_brush_indirect(
        mut self,
        record_number: usize,
        record: crate::parser::META_CREATEBRUSHINDIRECT,
    ) -> Result<Self, PlayError> {
        self.object_table
            .push(GraphicsObject::Brush(record.create_brush().into()));

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn create_device_independent_bitmap_pattern_brush(
        mut self,
        record_number: usize,
        record: crate::parser::META_DIBCREATEPATTERNBRUSH,
    ) -> Result<Self, PlayError> {
        self.object_table
            .push(GraphicsObject::Brush(record.create_brush().into()));

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn create_font_indirect(
        mut self,
        record_number: usize,
        record: crate::parser::META_CREATEFONTINDIRECT,
    ) -> Result<Self, PlayError> {
        self.object_table.push(GraphicsObject::Font(record.font.into()));

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn create_palette(
        mut self,
        record_number: usize,
        record: crate::parser::META_CREATEPALETTE,
    ) -> Result<Self, PlayError> {
        let palette = crate::converter::SharedPalette::new(&record.palette);
        self.object_table.push(GraphicsObject::Palette(palette.into()));

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn create_pattern_brush(
        mut self,
        record_number: usize,
        record: crate::parser::META_CREATEPATTERNBRUSH,
    ) -> Result<Self, PlayError> {
        self.object_table
            .push(GraphicsObject::Brush(record.create_brush().into()));

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn create_pen_indirect(
        mut self,
        record_number: usize,
        record: crate::parser::META_CREATEPENINDIRECT,
    ) -> Result<Self, PlayError> {
        self.object_table.push(GraphicsObject::Pen(record.pen));

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn create_region(
        mut self,
        record_number: usize,
        record: crate::parser::META_CREATEREGION,
    ) -> Result<Self, PlayError> {
        self.object_table.push(GraphicsObject::Region(record.region.into()));

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn delete_object(
        mut self,
        record_number: usize,
        record: crate::parser::META_DELETEOBJECT,
    ) -> Result<Self, PlayError> {
        self.object_table.delete(record.object_index as usize);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn device_independent_bitmap_bit_blt(
        mut self,
        record_number: usize,
        record: crate::parser::META_DIBBITBLT,
    ) -> Result<Self, PlayError> {
        let (crate::parser::META_DIBBITBLT::WithBitmap {
            raster_operation,
            height,
            width,
            y_dest,
            x_dest,
            ..
        }
        | crate::parser::META_DIBBITBLT::WithoutBitmap {
            raster_operation,
            height,
            width,
            y_dest,
            x_dest,
            ..
        }) = &record;
        let operator = self.raster_operator(
            *raster_operation,
            self.bitmap_destination(*x_dest, *y_dest, *width, *height),
        );
        let operator = match record {
            // Section 2.3.1.2 does not say which corner XSrc and YSrc define.
            // For META_DIBSTRETCHBLT it is the upper left one, no matter how
            // the rows are stored.
            crate::parser::META_DIBBITBLT::WithBitmap {
                target,
                x_src,
                y_src,
                width,
                height,
                ..
            } => operator.source_bitmap(*target).copied_part(SourcePart::new(
                i32::from(x_src),
                i32::from(y_src),
                i32::from(width),
                i32::from(height),
            )),
            crate::parser::META_DIBBITBLT::WithoutBitmap { .. } => operator,
        };

        self.run_raster_operator(record_number, operator)?;
        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn device_independent_bitmap_stretch_blt(
        mut self,
        record_number: usize,
        record: crate::parser::META_DIBSTRETCHBLT,
    ) -> Result<Self, PlayError> {
        let (crate::parser::META_DIBSTRETCHBLT::WithBitmap {
            raster_operation,
            dest_height,
            dest_width,
            y_dest,
            x_dest,
            ..
        }
        | crate::parser::META_DIBSTRETCHBLT::WithoutBitmap {
            raster_operation,
            dest_height,
            dest_width,
            y_dest,
            x_dest,
            ..
        }) = &record;
        let operator = self.raster_operator(
            *raster_operation,
            self.bitmap_destination(
                *x_dest,
                *y_dest,
                *dest_width,
                *dest_height,
            ),
        );
        let operator = match record {
            crate::parser::META_DIBSTRETCHBLT::WithBitmap {
                target,
                x_src,
                y_src,
                src_width,
                src_height,
                ..
            } => operator
                .source_part(SourcePart::new(
                    i32::from(x_src),
                    i32::from(y_src),
                    i32::from(src_width),
                    i32::from(src_height),
                ))
                .source_bitmap(*target),
            crate::parser::META_DIBSTRETCHBLT::WithoutBitmap { .. } => operator,
        };

        self.run_raster_operator(record_number, operator)?;
        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn ellipse(
        mut self,
        record_number: usize,
        record: crate::parser::META_ELLIPSE,
    ) -> Result<Self, PlayError> {
        let bounds = self.context_current.rect_to_absolute_rect(&Rect {
            left: record.left_rect,
            top: record.top_rect,
            right: record.right_rect,
            bottom: record.bottom_rect,
        });
        let shape = Ellipse::from(&bounds);

        if shape.is_degenerate() {
            if self.log_limit.allow() {
                info!(
                    rx = %shape.rx, ry = %shape.ry,
                    "META_ELLIPSE is skipped because rx or ry is zero.",
                );
            }

            return Ok(self);
        }

        self.extend_window_by(&bounds);

        let ellipse = self
            .filled_shape("ellipse")
            .set("cx", shape.center_x)
            .set("cy", shape.center_y)
            .set("rx", shape.rx)
            .set("ry", shape.ry);

        self.push_element(record_number, ellipse)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn eof(self, record_number: usize, _: META_EOF) -> Result<Self, PlayError> {
        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn escape(
        self,
        record_number: usize,
        record: crate::parser::META_ESCAPE,
    ) -> Result<Self, PlayError> {
        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn exclude_clip_rect(
        mut self,
        record_number: usize,
        record: crate::parser::META_EXCLUDECLIPRECT,
    ) -> Result<Self, PlayError> {
        let excluded = self.context_current.rect_to_absolute_rect(&Rect {
            left: record.left,
            top: record.top,
            right: record.right,
            bottom: record.bottom,
        });

        // Each exclusion refers to the one before. A file that repeats one
        // would nest them deeper than renderers can follow.
        if self.context_current.clip.is_excluded(&excluded) {
            return Ok(self);
        }

        // Build a clip path that punches the excluded rect as
        // a hole using the even-odd fill rule
        let id = format!("clip_excl{record_number}");
        let Rect { left, top, right, bottom } = excluded;
        let path_data = format!(
            "M{min},{min} H{max} V{max} H{min} Z M{left},{top} L{right},{top} \
             L{right},{bottom} L{left},{bottom} Z",
            min = i16::MIN,
            max = i16::MAX,
        );
        let path = Node::new("path")
            .set_string("d", path_data)
            .set_string("clip-rule", "evenodd");
        let within = self.context_current.clip.id.take();

        self.context_current.clip.exclusion = Some((id.clone(), excluded));
        self.set_clip_path(id, path, within.as_deref())?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn ext_flood_fill(
        mut self,
        record_number: usize,
        record: crate::parser::META_EXTFLOODFILL,
    ) -> Result<Self, PlayError> {
        if self.log_limit.allow() {
            info!(
                "META_EXTFLOODFILL: skipped (pixel-based flood fill cannot be \
                 represented in SVG)",
            );
        }

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn ext_text_out(
        mut self,
        record_number: usize,
        record: crate::parser::META_EXTTEXTOUT,
    ) -> Result<Self, PlayError> {
        let font_charset = self.context_current.object_selected.font.charset;
        let text_content = record.into_utf8(font_charset).map_err(|err| {
            PlayError::InvalidRecord { cause: err.to_string() }
        })?;
        let reference = self.text_reference(record.x, record.y);
        let point = self.text_baseline(&reference);
        let width = self.text_width(&text_content, &record.dx);
        // Every character with a position of its own would be aligned by
        // itself, so the text has to begin at its left end.
        let (text_anchor, x) = if Self::has_distances(&record.dx) {
            ("start", self.text_start(width, &point))
        } else {
            (self.context_current.text_anchor(), f32::from(point.x))
        };
        let mut text = Self::add_text(
            self.text_element(x, &point).set_string("text-anchor", text_anchor),
            &text_content,
            &record,
            font_charset,
            x,
            self.context_current.scale().0,
        );

        let mut styles = self.context_current.object_selected.font.styles();

        styles.extend(self.context_current.text_spacing_styles());

        if !styles.is_empty() {
            text = text.set_string("style", styles.join(""));
        }

        self.advance_drawing_position(width, &reference);

        let rectangle_for = |option| {
            record
                .rectangle
                .as_ref()
                .filter(|_| record.fw_opts.contains(&option))
        };

        self.push_text(
            record_number,
            text,
            width,
            &point,
            rectangle_for(crate::parser::ExtTextOutOptions::ETO_OPAQUE),
            rectangle_for(crate::parser::ExtTextOutOptions::ETO_CLIPPED),
        )?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn fill_region(
        mut self,
        record_number: usize,
        record: crate::parser::META_FILLREGION,
    ) -> Result<Self, PlayError> {
        let region = self.get_region_from_object_table(record.region)?;
        let fill = self.resolve_fill_from_object_table(record.brush)?;
        let reference = self.region_outline(&region)?;

        self.push_use(record_number, reference, fill)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn flood_fill(
        mut self,
        record_number: usize,
        record: crate::parser::META_FLOODFILL,
    ) -> Result<Self, PlayError> {
        if self.log_limit.allow() {
            info!(
                "META_FLOODFILL: skipped (pixel-based flood fill cannot be \
                 represented in SVG)",
            );
        }

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn frame_region(
        mut self,
        record_number: usize,
        record: crate::parser::META_FRAMEREGION,
    ) -> Result<Self, PlayError> {
        let region = self.get_region_from_object_table(record.region)?;
        let size = crate::converter::svg::region::FrameSize {
            height: record.height.unsigned_abs(),
            width: record.width.unsigned_abs(),
        };

        if size.width == 0 && size.height == 0 {
            if self.log_limit.allow() {
                info!(
                    "META_FRAMEREGION is skipped because width and height are \
                     zero.",
                );
            }

            return Ok(self);
        }

        let fill = self.resolve_fill_from_object_table(record.brush)?;
        let reference = self.region_frame(&region, size)?;

        self.push_use(record_number, reference, fill)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn generate(self) -> Result<Vec<u8>, PlayError> {
        let view_box = self.context_current.window.as_view_box();

        Ok(self.document.render(view_box))
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn header(
        mut self,
        record_number: usize,
        header: MetafileHeader,
    ) -> Result<Self, PlayError> {
        let (placeable, header) = match header {
            MetafileHeader::StartsWithHeader(header) => (None, header),
            MetafileHeader::StartsWithPlaceable(placeable, header) => {
                (Some(placeable), header)
            }
        };

        if let Some(placeable) = placeable {
            let Rect { left, top, right, bottom } = placeable.bounding_box;

            self.context_current.set_window_origin(left, top);
            self.context_current.set_window_ext(
                f32::from(right) - f32::from(left),
                f32::from(bottom) - f32::from(top),
            );
        }

        self.object_table =
            GraphicsObjects::new(header.number_of_objects as usize);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn intersect_clip_rect(
        mut self,
        record_number: usize,
        record: META_INTERSECTCLIPRECT,
    ) -> Result<Self, PlayError> {
        let META_INTERSECTCLIPRECT { bottom, right, top, left, .. } = record;

        let rect = self.context_current.rect_to_absolute_rect(&Rect {
            left,
            top,
            right,
            bottom,
        });
        let rect = self.context_current.clip.intersection(rect);
        self.set_clip_rect(record_number, rect)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn invert_region(
        mut self,
        record_number: usize,
        record: crate::parser::META_INVERTREGION,
    ) -> Result<Self, PlayError> {
        if self.log_limit.allow() {
            info!(
                "META_INVERTREGION: skipped (pixel-level color inversion \
                 cannot be represented in SVG)",
            );
        }

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn line_to(
        mut self,
        record_number: usize,
        record: crate::parser::META_LINETO,
    ) -> Result<Self, PlayError> {
        let point = self.convert_point(record.x, record.y);

        let data = Data::new()
            .move_to(format_args!(
                "{} {}",
                self.context_current.drawing_position.x,
                self.context_current.drawing_position.y
            ))
            .line_to(format_args!("{} {}", point.x, point.y));
        let path = self.stroked_path(data);

        self.context_current.set_drawing_position(point);
        self.push_element(record_number, path)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn move_to(
        mut self,
        record_number: usize,
        record: crate::parser::META_MOVETO,
    ) -> Result<Self, PlayError> {
        let point = self.convert_point(record.x, record.y);
        self.context_current.set_drawing_position(point);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn offset_clip_region(
        mut self,
        record_number: usize,
        record: crate::parser::META_OFFSETCLIPRGN,
    ) -> Result<Self, PlayError> {
        let Some(rect) = self.context_current.clip.rect.take() else {
            return Ok(self);
        };

        let origin = self
            .context_current
            .point_s_to_absolute_point(&PointS { x: 0, y: 0 });
        let moved = self.context_current.point_s_to_absolute_point(&PointS {
            x: record.x_offset,
            y: record.y_offset,
        });
        let x = moved.x.saturating_sub(origin.x);
        let y = moved.y.saturating_sub(origin.y);

        // Only the last excluded rectangle is known, so the exclusions cannot
        // be moved along.
        self.context_current.clip.exclusion = None;
        self.set_clip_rect(record_number, Rect {
            left: rect.left.saturating_add(x),
            top: rect.top.saturating_add(y),
            right: rect.right.saturating_add(x),
            bottom: rect.bottom.saturating_add(y),
        })?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn offset_viewport_origin(
        mut self,
        record_number: usize,
        record: crate::parser::META_OFFSETVIEWPORTORG,
    ) -> Result<Self, PlayError> {
        self.context_current
            .offset_viewport_origin(record.x_offset, record.y_offset);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn offset_window_origin(
        mut self,
        record_number: usize,
        record: crate::parser::META_OFFSETWINDOWORG,
    ) -> Result<Self, PlayError> {
        self.context_current
            .offset_window_origin(record.x_offset, record.y_offset);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn paint_region(
        mut self,
        record_number: usize,
        record: crate::parser::META_PAINTREGION,
    ) -> Result<Self, PlayError> {
        let region = self.get_region_from_object_table(record.region)?;
        let fill = self.resolve_fill();
        let reference = self.region_outline(&region)?;

        self.push_use(record_number, reference, fill)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn pat_blt(
        mut self,
        record_number: usize,
        record: crate::parser::META_PATBLT,
    ) -> Result<Self, PlayError> {
        if record.width == 0 || record.height == 0 {
            if self.log_limit.allow() {
                info!(
                    %record.width,
                    %record.height,
                    "META_PATBLT is skipped because width or height is zero.",
                );
            }

            return Ok(self);
        }

        let fill = self.resolve_fill();
        let fill_rule = self.context_current.poly_fill_rule();
        let (x, y, width, height) = self.convert_rect(&Rect {
            left: record.x_left,
            top: record.y_left,
            right: record.x_left.saturating_add(record.width),
            bottom: record.y_left.saturating_add(record.height),
        });

        let rect = Node::new("rect")
            .set_string("fill", fill)
            .set_string("fill-rule", fill_rule)
            .set_string("stroke", "none")
            .set("x", x)
            .set("y", y)
            .set("height", height)
            .set("width", width);

        self.push_element(record_number, rect)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn pie(
        mut self,
        record_number: usize,
        record: crate::parser::META_PIE,
    ) -> Result<Self, PlayError> {
        let arc = self.elliptical_arc(
            &Rect {
                left: record.left_rect,
                top: record.top_rect,
                right: record.right_rect,
                bottom: record.bottom_rect,
            },
            &PointS { x: record.x_radial1, y: record.y_radial1 },
            &PointS { x: record.x_radial2, y: record.y_radial2 },
        );
        let Some(arc) = arc else {
            if self.log_limit.allow() {
                info!("META_PIE is skipped because rx or ry is zero.");
            }

            return Ok(self);
        };

        let Ellipse { center_x, center_y, .. } = *arc.ellipse();
        let center =
            PointS { x: center_x.round() as i16, y: center_y.round() as i16 };
        self.context_current.extend_window(&center);

        let data = arc
            .outline()
            .line_to(format_args!("{center_x} {center_y}"))
            .close();
        let path =
            self.filled_shape("path").set_string("d", String::from(data));
        self.push_element(record_number, path)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn poly_polygon(
        mut self,
        record_number: usize,
        record: crate::parser::META_POLYPOLYGON,
    ) -> Result<Self, PlayError> {
        let mut points_read = 0;

        // Emit all sub-polygons as a single path with multiple subpaths so
        // the fill-rule (evenodd / nonzero) can subtract inner rings from
        // outer rings — required for glyphs and shapes with holes.
        let mut data = Data::new();

        for i in 0..record.poly_polygon.number_of_polygons {
            let Some(points_of_polygon) =
                record.poly_polygon.a_points_per_polygon.get(i as usize)
            else {
                return Err(PlayError::InvalidRecord {
                    cause: format!("aPointsPerPolygon[{i}] is not defined"),
                });
            };

            if *points_of_polygon == 0 {
                continue;
            }

            for j in 0..*points_of_polygon {
                let point =
                    Self::a_point(&record.poly_polygon.a_points, points_read)?;
                points_read += 1;

                let point = self.convert_point(point.x, point.y);
                let coord = DisplayPoint(&point);
                data = if j == 0 {
                    data.move_to(coord)
                } else {
                    data.line_to(coord)
                };
            }

            data = data.close();
        }

        if data.is_empty() {
            return Ok(self);
        }

        let path =
            self.filled_shape("path").set_string("d", String::from(data));

        self.push_element(record_number, path)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn polygon(
        mut self,
        record_number: usize,
        record: crate::parser::META_POLYGON,
    ) -> Result<Self, PlayError> {
        use core::fmt::Write;

        if record.number_of_points == 0 {
            if self.log_limit.allow() {
                info!(%record.number_of_points, "polygon has no points");
            }

            return Ok(self);
        }

        let polygon = self.filled_shape("polygon");

        let mut points = String::new();

        for i in 0..record.number_of_points {
            let point = Self::a_point(&record.a_points, i as usize)?;
            let point = self.convert_point(point.x, point.y);

            if i > 0 {
                points.push(' ');
            }

            let _ = write!(points, "{}", DisplayPoint(&point));
        }

        let polygon = polygon.set_string("points", points);

        self.push_element(record_number, polygon)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn polyline(
        mut self,
        record_number: usize,
        record: crate::parser::META_POLYLINE,
    ) -> Result<Self, PlayError> {
        let point = Self::a_point(&record.a_points, 0)?;
        let mut coordinate = self.convert_point(point.x, point.y);

        let mut data = Data::new()
            .move_to(format_args!("{} {}", coordinate.x, coordinate.y));

        for i in 1..record.number_of_points {
            let point = Self::a_point(&record.a_points, i as usize)?;
            coordinate = self.convert_point(point.x, point.y);

            data =
                data.line_to(format_args!("{} {}", coordinate.x, coordinate.y));
        }

        let path = self.stroked_path(data);

        self.context_current.set_drawing_position(coordinate);
        self.push_element(record_number, path)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn realize_palette(
        mut self,
        record_number: usize,
        record: crate::parser::META_REALIZEPALETTE,
    ) -> Result<Self, PlayError> {
        if self.log_limit.allow() {
            info!(
                "META_REALIZEPALETTE: skipped (system palette mapping is not \
                 applicable to SVG)",
            );
        }

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn rectangle(
        mut self,
        record_number: usize,
        record: crate::parser::META_RECTANGLE,
    ) -> Result<Self, PlayError> {
        let rect = self.filled_shape("rect");
        let (x, y, width, height) = self.convert_rect(&Rect {
            left: record.left_rect,
            top: record.top_rect,
            right: record.right_rect,
            bottom: record.bottom_rect,
        });

        let rect = rect
            .set("x", x)
            .set("y", y)
            .set("height", height)
            .set("width", width);

        self.push_element(record_number, rect)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn resize_palette(
        mut self,
        record_number: usize,
        record: crate::parser::META_RESIZEPALETTE,
    ) -> Result<Self, PlayError> {
        if self.log_limit.allow() {
            info!(
                "META_RESIZEPALETTE: skipped (resizing a palette is not \
                 supported)",
            );
        }

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn restore_device_context(
        mut self,
        record_number: usize,
        record: crate::parser::META_RESTOREDC,
    ) -> Result<Self, PlayError> {
        // MS-WMF spec:
        // Negative: relative offset from the top of the stack
        //   (-1 = most recent, -2 = one before that, ...)
        // Positive: 1-based absolute index
        // In both cases, all entries saved after the target are discarded
        let index = match record.n_saved_dc.cmp(&0) {
            core::cmp::Ordering::Less => {
                let offset = record.n_saved_dc.unsigned_abs() as usize;

                self.context_stack.len().checked_sub(offset)
            }
            core::cmp::Ordering::Greater => {
                let idx = (record.n_saved_dc as usize) - 1;

                if idx < self.context_stack.len() { Some(idx) } else { None }
            }
            core::cmp::Ordering::Equal => None,
        };

        let Some(saved) = index.and_then(|idx| {
            self.context_stack.truncate(idx + 1);
            self.context_stack.pop()
        }) else {
            return Ok(self);
        };

        // viewBox tracking values are not subject to save/restore
        // (preserve the visible bounds of already-rendered elements)
        let window = &self.context_current.window;
        let drawn_min = PointS { x: window.min_x, y: window.min_y };
        let drawn_max = PointS { x: window.max_x, y: window.max_y };

        self.context_current = saved;
        self.context_current.extend_window(&drawn_min);
        self.context_current.extend_window(&drawn_max);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn round_rect(
        mut self,
        record_number: usize,
        record: crate::parser::META_ROUNDRECT,
    ) -> Result<Self, PlayError> {
        let (x, y, width, height) = self.convert_rect(&Rect {
            left: record.left_rect,
            top: record.top_rect,
            right: record.right_rect,
            bottom: record.bottom_rect,
        });

        if width == 0 || height == 0 {
            if self.log_limit.allow() {
                info!(
                    %width, %height,
                    "META_ROUNDRECT is skipped because width or height is \
                     zero.",
                );
            }

            return Ok(self);
        }

        // The record holds the size of the ellipse, not its radii.
        let (scale_x, scale_y) = self.context_current.scale();
        let rect = self
            .filled_shape("rect")
            .set("x", x)
            .set("y", y)
            .set("height", height)
            .set("width", width)
            .set("rx", f32::from(record.width).abs() * scale_x / 2.0)
            .set("ry", f32::from(record.height).abs() * scale_y / 2.0);

        self.push_element(record_number, rect)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn save_device_context(
        mut self,
        record_number: usize,
        record: crate::parser::META_SAVEDC,
    ) -> Result<Self, PlayError> {
        if self.context_stack.len() >= Self::MAX_SAVED_CONTEXTS {
            return Err(PlayError::InvalidRecord {
                cause: format!(
                    "META_SAVEDC exceeds the limit of {} saved device contexts",
                    Self::MAX_SAVED_CONTEXTS,
                ),
            });
        }

        self.context_stack.push(self.context_current.clone());

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn scale_viewport_ext(
        mut self,
        record_number: usize,
        record: crate::parser::META_SCALEVIEWPORTEXT,
    ) -> Result<Self, PlayError> {
        Self::check_denominators(
            "META_SCALEVIEWPORTEXT",
            record.x_denom,
            record.y_denom,
        )?;

        self.context_current.scale_viewport_ext(
            record.x_num,
            record.x_denom,
            record.y_num,
            record.y_denom,
        );

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn scale_window_ext(
        mut self,
        record_number: usize,
        record: crate::parser::META_SCALEWINDOWEXT,
    ) -> Result<Self, PlayError> {
        Self::check_denominators(
            "META_SCALEWINDOWEXT",
            record.x_denom,
            record.y_denom,
        )?;

        let scale_x = (self.context_current.window.scale_x
            * f32::from(record.x_num))
            / f32::from(record.x_denom);
        let scale_y = (self.context_current.window.scale_y
            * f32::from(record.y_num))
            / f32::from(record.y_denom);

        self.context_current.set_window_scale(scale_x, scale_y);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn select_clip_region(
        mut self,
        record_number: usize,
        record: crate::parser::META_SELECTCLIPREGION,
    ) -> Result<Self, PlayError> {
        self.context_current.clip =
            crate::converter::svg::device_context::Clip::default();

        let object = self.object_table.get(record.region as usize);

        if let GraphicsObject::Region(region) = object {
            let rect = self
                .context_current
                .rect_to_absolute_rect(&region.bounding_rectangle);
            self.set_clip_rect(record_number, rect)?;
        }

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn select_object(
        mut self,
        record_number: usize,
        record: crate::parser::META_SELECTOBJECT,
    ) -> Result<Self, PlayError> {
        let object = self.object_table.get(record.object_index as usize);

        match object {
            GraphicsObject::Brush(v) => {
                self.context_current.object_selected.set_brush(v.clone());
            }
            GraphicsObject::Font(v) => {
                self.context_current.object_selected.set_font(v.clone());
            }
            GraphicsObject::Pen(v) => {
                self.context_current.object_selected.set_pen(v.clone());
            }
            // Only META_SELECTPALETTE selects a palette, and nothing is drawn
            // with the selected region.
            GraphicsObject::Palette(_) | GraphicsObject::Region(_) => {}
            GraphicsObject::Null => {
                return Err(PlayError::UnexpectedGraphicsObject {
                    cause: "Graphics Object is null".to_owned(),
                });
            }
        }

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn select_palette(
        mut self,
        record_number: usize,
        record: crate::parser::META_SELECTPALETTE,
    ) -> Result<Self, PlayError> {
        let object = self.object_table.get(record.palette as usize);

        let GraphicsObject::Palette(palette) = object else {
            return Err(PlayError::UnexpectedGraphicsObject {
                cause: "Graphics Object is not palette object".to_owned(),
            });
        };

        self.context_current.object_selected.set_palette(palette.clone());

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_bk_color(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETBKCOLOR,
    ) -> Result<Self, PlayError> {
        self.context_current.set_text_bk_color(record.color_ref);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_bk_mode(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETBKMODE,
    ) -> Result<Self, PlayError> {
        self.context_current.set_bk_mode(record.bk_mode);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_device_independent_bitmap_to_dev(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETDIBTODEV,
    ) -> Result<Self, PlayError> {
        let crate::parser::META_SETDIBTODEV {
            dib,
            x_dest,
            y_dest,
            width,
            height,
            x_dib,
            y_dib,
            ..
        } = record;
        // The fields are unsigned, but programs write negative positions.
        let [x_dest, y_dest] = [x_dest, y_dest].map(u16::cast_signed);
        let [width, height, x_dib, y_dib] = [width, height, x_dib, y_dib]
            .map(|v| i16::try_from(v).unwrap_or(i16::MAX));
        let first = self
            .context_current
            .point_s_to_absolute_point(&PointS { x: x_dest, y: y_dest });
        let (scale_x, scale_y) = self.context_current.scale();
        // The bitmap is copied without being stretched, so the direction of
        // the axes does not mirror it.
        let last = PointS {
            x: (f32::from(first.x) + f32::from(width) * scale_x).round() as i16,
            y: (f32::from(first.y) + f32::from(height) * scale_y).round()
                as i16,
        };

        let operator = self
            .raster_operator(
                crate::parser::TernaryRasterOperation::SRCCOPY,
                Destination::new(&first, &last),
            )
            .source_part(Self::dib_part(&dib, x_dib, y_dib, width, height))
            .source_bitmap(dib);

        self.run_raster_operator(record_number, operator)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_layout(
        self,
        record_number: usize,
        record: crate::parser::META_SETLAYOUT,
    ) -> Result<Self, PlayError> {
        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_map_mode(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETMAPMODE,
    ) -> Result<Self, PlayError> {
        self.context_current.set_map_mode(record.map_mode);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_mapper_flags(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETMAPPERFLAGS,
    ) -> Result<Self, PlayError> {
        if self.log_limit.allow() {
            info!(
                "META_SETMAPPERFLAGS: skipped (font mapper algorithm control \
                 is not applicable to SVG)",
            );
        }

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_pal_entries(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETPALENTRIES,
    ) -> Result<Self, PlayError> {
        let Some(palette) = &self.context_current.object_selected.palette
        else {
            if self.log_limit.allow() {
                info!(
                    "META_SETPALENTRIES is skipped because no palette is \
                     selected",
                );
            }

            return Ok(self);
        };

        let crate::parser::Palette { start, a_palette_entries, .. } =
            &record.palette;
        palette.set_entries(*start, a_palette_entries);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_pixel(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETPIXEL,
    ) -> Result<Self, PlayError> {
        let point = self.convert_point(record.x, record.y);
        let color = css_color_from_color_ref(&record.color_ref);

        let rect = Node::new("rect")
            .set("x", point.x)
            .set("y", point.y)
            .set("width", 1)
            .set("height", 1)
            .set_string("fill", color)
            .set_string("stroke", "none");

        self.push_element(record_number, rect)?;

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_polyfill_mode(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETPOLYFILLMODE,
    ) -> Result<Self, PlayError> {
        self.context_current.set_poly_fill_mode(record.poly_fill_mode);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_raster_operation(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETROP2,
    ) -> Result<Self, PlayError> {
        self.context_current.set_draw_mode(record.draw_mode);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_relabs(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETRELABS,
    ) -> Result<Self, PlayError> {
        if self.log_limit.allow() {
            info!("META_SETRELABS: reserved record and not supported");
        }

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_stretch_blt_mode(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETSTRETCHBLTMODE,
    ) -> Result<Self, PlayError> {
        self.context_current.set_stretch_mode(record.stretch_mode);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_text_align(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETTEXTALIGN,
    ) -> Result<Self, PlayError> {
        let update_cp = record.text_alignment_mode
            & (TextAlignmentMode::TA_UPDATECP as u16)
            == TextAlignmentMode::TA_UPDATECP as u16;
        self.context_current.set_text_align_update_cp(update_cp);
        self.context_current.set_text_align_horizontal(
            Self::horizontal_alignment(record.text_alignment_mode),
        );
        self.context_current.set_text_align_vertical(Self::vertical_alignment(
            record.text_alignment_mode,
        ));

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_text_char_extra(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETTEXTCHAREXTRA,
    ) -> Result<Self, PlayError> {
        self.context_current.set_text_char_extra(record.char_extra);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_text_color(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETTEXTCOLOR,
    ) -> Result<Self, PlayError> {
        self.context_current.set_text_color(record.color_ref);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_text_justification(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETTEXTJUSTIFICATION,
    ) -> Result<Self, PlayError> {
        self.context_current
            .set_text_justification(record.break_count, record.break_extra);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_viewport_ext(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETVIEWPORTEXT,
    ) -> Result<Self, PlayError> {
        self.context_current.set_viewport_ext(record.x, record.y);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_viewport_origin(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETVIEWPORTORG,
    ) -> Result<Self, PlayError> {
        self.context_current.set_viewport_origin(record.x, record.y);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_window_ext(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETWINDOWEXT,
    ) -> Result<Self, PlayError> {
        // Inside a SAVEDC scope, a META_SETWINDOWEXT call usually
        // defines a sub-region (e.g. a chart panel) that should
        // remap the saved (outer) device area to a smaller logical
        // window. Capture the prior window extent as an implicit
        // viewport extent so the new logical coordinates rescale to
        // fit the outer area; otherwise the sub-region would render
        // at unscaled logical size and collapse to a fraction of
        // its intended bounds. RESTOREDC reverts the captured
        // viewport extent along with the rest of the saved state.
        // Only triggered inside a SAVEDC scope to avoid regressing
        // metafiles whose only META_SETWINDOWEXT establishes the
        // overall logical coordinate system in MM_TEXT mode.
        if !self.context_stack.is_empty()
            && self.context_current.window.viewport_ext_x.is_none()
            && self.context_current.window.viewport_ext_y.is_none()
        {
            let prev_ext_x = self.context_current.window.current_ext_x;
            let prev_ext_y = self.context_current.window.current_ext_y;
            self.context_current.window.viewport_ext_x = Some(prev_ext_x);
            self.context_current.window.viewport_ext_y = Some(prev_ext_y);
        }

        self.context_current
            .set_window_ext(f32::from(record.x), f32::from(record.y));

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_window_origin(
        mut self,
        record_number: usize,
        record: crate::parser::META_SETWINDOWORG,
    ) -> Result<Self, PlayError> {
        self.context_current.set_window_origin(record.x, record.y);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn stretch_blt(
        mut self,
        record_number: usize,
        record: crate::parser::META_STRETCHBLT,
    ) -> Result<Self, PlayError> {
        let (crate::parser::META_STRETCHBLT::WithBitmap {
            raster_operation,
            dest_height,
            dest_width,
            y_dest,
            x_dest,
            ..
        }
        | crate::parser::META_STRETCHBLT::WithoutBitmap {
            raster_operation,
            dest_height,
            dest_width,
            y_dest,
            x_dest,
            ..
        }) = &record;
        let operator = self.raster_operator(
            *raster_operation,
            self.bitmap_destination(
                *x_dest,
                *y_dest,
                *dest_width,
                *dest_height,
            ),
        );
        let operator = match record {
            crate::parser::META_STRETCHBLT::WithBitmap {
                target,
                x_src,
                y_src,
                src_width,
                src_height,
                ..
            } => operator
                .source_part(SourcePart::new(
                    i32::from(x_src),
                    i32::from(y_src),
                    i32::from(src_width),
                    i32::from(src_height),
                ))
                .source_bitmap16(target),
            crate::parser::META_STRETCHBLT::WithoutBitmap { .. } => operator,
        };

        self.run_raster_operator(record_number, operator)?;
        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn stretch_device_independent_bitmap(
        mut self,
        record_number: usize,
        record: crate::parser::META_STRETCHDIB,
    ) -> Result<Self, PlayError> {
        let crate::parser::META_STRETCHDIB {
            raster_operation,
            dest_height,
            dest_width,
            y_dst,
            x_dst,
            src_height,
            src_width,
            y_src,
            x_src,
            dib,
            ..
        } = record;

        let operator = self
            .raster_operator(
                raster_operation,
                self.bitmap_destination(x_dst, y_dst, dest_width, dest_height),
            )
            .source_part(Self::dib_part(
                &dib, x_src, y_src, src_width, src_height,
            ))
            .source_bitmap(dib);

        self.run_raster_operator(record_number, operator)?;
        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn text_out(
        mut self,
        record_number: usize,
        record: crate::parser::META_TEXTOUT,
    ) -> Result<Self, PlayError> {
        let font_charset = self.context_current.object_selected.font.charset;
        let text_content = record.into_utf8(font_charset).map_err(|err| {
            PlayError::InvalidRecord { cause: err.to_string() }
        })?;
        let reference = self.text_reference(record.x_start, record.y_start);
        let point = self.text_baseline(&reference);
        let width = self.text_width(&text_content, &[]);

        let mut text = self
            .text_element(f32::from(point.x), &point)
            .set_string("text-anchor", self.context_current.text_anchor())
            .add(Node::new_text(&text_content));
        let mut styles = self.context_current.object_selected.font.styles();

        styles.extend(self.context_current.text_spacing_styles());

        if !styles.is_empty() {
            text = text.set_string("style", styles.join(""));
        }

        self.advance_drawing_position(width, &reference);

        self.push_text(record_number, text, width, &point, None, None)?;

        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        converter::svg::{document::Document, region::FrameSize},
        parser::{Scan, ScanLine},
    };

    /// The strips of a frame only become a part of the document when all of
    /// them are there, so they are limited on their own, before the document
    /// is.
    #[test]
    fn regions_are_limited() {
        use crate::converter::Player;

        let region = Arc::new(Region {
            next_in_chain: 0,
            object_type: 6,
            object_count: 0,
            size: 0,
            scan_count: 1,
            max_scan: 1,
            bounding_rectangle: Rect { left: 0, top: 0, right: 0, bottom: 0 },
            a_scans: vec![Scan {
                count: 2,
                top: 0,
                bottom: 10,
                scan_lines: vec![ScanLine { left: 0, right: 10 }],
                count2: 2,
            }],
        });
        let fill = crate::parser::META_FILLREGION {
            record_size: crate::parser::RecordSize::from_raw(5),
            record_function: 0x0228,
            region: 0,
            brush: 1,
        };
        let frame = crate::parser::META_FRAMEREGION {
            record_size: crate::parser::RecordSize::from_raw(7),
            record_function: 0x0429,
            region: 0,
            brush: 1,
            height: 1,
            width: 1,
        };
        let paint = crate::parser::META_PAINTREGION {
            record_size: crate::parser::RecordSize::from_raw(4),
            record_function: 0x012B,
            region: 0,
        };

        for (max_bytes, shape_fits, strips_fit, frame_fits) in [
            (1000, true, true, true),
            (300, true, true, false),
            (100, false, false, false),
        ] {
            let player = || {
                let mut object_table = GraphicsObjects::new(2);
                object_table.push(GraphicsObject::Region(region.clone()));
                object_table.push(GraphicsObject::Brush(Arc::new(
                    crate::parser::Brush::Null,
                )));

                SVGPlayer {
                    document: Document::with_max_bytes(max_bytes),
                    object_table,
                    ..SVGPlayer::new()
                }
            };
            let filled = player().fill_region(1, fill.clone());
            let painted = player().paint_region(1, paint.clone());
            let strips = player()
                .region_frame(&region, FrameSize { height: 1, width: 1 });
            let framed = player().frame_region(1, frame.clone());

            for (desc, actual, expected) in [
                ("fill", filled.is_ok(), shape_fits),
                ("paint", painted.is_ok(), shape_fits),
                ("strips", strips.is_ok(), strips_fit),
                ("frame", framed.is_ok(), frame_fits),
            ] {
                assert_eq!(actual, expected, "{desc}, limit {max_bytes}");
            }
        }
    }
}
