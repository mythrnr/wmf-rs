mod device_context;
mod document;
mod node;
mod ternary_raster_operator;
mod util;

use crate::{
    converter::{
        ConvertError, GraphicsObject, GraphicsObjects, PlayError,
        svg::{
            node::{Data, Node},
            ternary_raster_operator::TernaryRasterOperator,
            util::{
                DisplayPoint, Stroke, css_color_from_color_ref, url_string,
            },
        },
    },
    imports::*,
    parser::{
        Brush, ExtTextOutOptions, META_EOF, META_INTERSECTCLIPRECT,
        MetafileHeader, PointS, Rect, Region, TextAlignmentMode,
        VerticalTextAlignmentMode,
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

/// An ellipse in logical coordinates.
struct EllipseShape {
    rx: f32,
    ry: f32,
    center_x: f32,
    center_y: f32,
}

impl EllipseShape {
    /// Returns the center, rounded to whole coordinates.
    fn center(&self) -> PointS {
        PointS {
            x: self.center_x.round() as i16,
            y: self.center_y.round() as i16,
        }
    }

    /// Returns whether the ellipse has no area.
    fn is_degenerate(&self) -> bool {
        self.rx == 0.0 || self.ry == 0.0
    }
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
    // `id` attributes stay unique when a single record produces multiple
    // SVG elements (e.g. PIE emits an ellipse and a path).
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

    /// Adds the outline of a rectangle to `data`.
    fn add_rect_outline(data: Data, tl: &PointS, br: &PointS) -> Data {
        data.move_to(format_args!("{} {}", tl.x, tl.y))
            .line_to(format_args!("{} {}", br.x, tl.y))
            .line_to(format_args!("{} {}", br.x, br.y))
            .line_to(format_args!("{} {}", tl.x, br.y))
            .close()
    }

    /// Adds `content` to `text`, which begins at `x`. `dx` holds the distances
    /// between the characters.
    fn add_text(
        mut text: Node,
        content: &str,
        dx: &[i16],
        charset: crate::parser::CharacterSet,
        x: i16,
    ) -> Node {
        use unicode_segmentation::UnicodeSegmentation;

        if dx.len() <= 1 {
            return text.add(Node::new_text(content));
        }

        // The tspan dx attribute is an additional offset on top of the
        // natural advance computed by the SVG renderer, which accumulates
        // error through font-metric dependence. WMF Dx represents the
        // full advance between adjacent characters, so give each grapheme
        // an absolute x coordinate to make positioning independent of the
        // renderer's advance.
        //
        // Per the MS-WMF spec, the Dx array length equals StringLength
        // (in bytes). With variable-length encodings such as SJIS, the
        // advance for grapheme i lives at the byte index of grapheme i's
        // first byte in the original byte sequence. Therefore re-encode
        // each grapheme with the original charset to obtain its byte
        // length, and use the running total as the index into dx.
        let encoding: &'static encoding_rs::Encoding = charset.into();
        let is_symbol = charset == crate::parser::CharacterSet::SYMBOL_CHARSET;

        // The offset of the grapheme's first byte in the original encoding.
        let mut start: usize = 0;
        let mut cumulative_dx: i32 = 0;

        for (i, s) in content.graphemes(true).enumerate() {
            let mut tspan = Node::new("tspan").add(Node::new_text(s));

            if i > 0 {
                let abs_x = i32::from(x).saturating_add(cumulative_dx);
                tspan = tspan.set("x", abs_x);
            }

            text = text.add(tspan);

            // The advance for a grapheme spans every byte it
            // occupies in the original encoding, not just its lead
            // byte. With DBCS such as Big5/SJIS, the per-character
            // advance is split across both bytes (often a leading 0
            // followed by the full width on the trail byte), so
            // summing only the lead byte's entry collapses the next
            // grapheme onto this one.
            let len = if is_symbol {
                s.chars().count()
            } else {
                encoding.encode(s).0.len()
            };
            let end = start.saturating_add(len);
            let dx_value: i32 = dx
                .get(start..end)
                .unwrap_or(&[])
                .iter()
                .map(|d| i32::from(*d))
                .sum();
            cumulative_dx = cumulative_dx.saturating_add(dx_value);
            start = end;
        }

        text
    }

    /// Moves the drawing position behind `content`, which was drawn at `point`,
    /// if the text alignment asks for that.
    fn advance_drawing_position(&mut self, content: &str, point: &PointS) {
        if !self.context_current.text_align_update_cp {
            return;
        }

        let font_size =
            self.context_current.object_selected.font.svg_font_size();
        let dx = Self::estimated_text_width(content, font_size).round() as i16;
        self.context_current
            .set_drawing_position(PointS { x: point.x + dx, y: point.y });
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

    fn convert_point_for_text(&mut self, x: i16, y: i16) -> PointS {
        let src = PointS { x, y };
        let point = if self.context_current.text_align_update_cp {
            self.context_current.point_s_to_relative_point(&src)
        } else {
            self.context_current.point_s_to_absolute_point(&src)
        };
        self.context_current.extend_window(&point);
        point
    }

    /// Returns the position and the size of `rect`, given in logical
    /// coordinates, in SVG units.
    fn convert_rect(&mut self, rect: &Rect) -> (i16, i16, i16, i16) {
        let p1 = self.convert_point(rect.left, rect.top);
        let p2 = self.convert_point(rect.right, rect.bottom);

        Self::normalized_rect(&p1, &p2)
    }

    /// Like `convert_point`, but for coordinates that can be too large for an
    /// i16.
    fn convert_unsigned_point(&mut self, x: u16, y: u16) -> PointS {
        self.convert_point(
            i16::try_from(x).unwrap_or(i16::MAX),
            i16::try_from(y).unwrap_or(i16::MAX),
        )
    }

    /// Returns the ellipse that is bounded by `rect`, in logical coordinates.
    fn ellipse_in(rect: &Rect) -> EllipseShape {
        // Use f32 to avoid precision loss from integer division.
        // Take abs() because SVG requires non-negative radii,
        // while WMF may have inverted bounding rectangles.
        EllipseShape {
            rx: (f32::from(rect.right - rect.left) / 2.0).abs(),
            ry: (f32::from(rect.bottom - rect.top) / 2.0).abs(),
            center_x: f32::midpoint(
                f32::from(rect.left),
                f32::from(rect.right),
            ),
            center_y: f32::midpoint(
                f32::from(rect.top),
                f32::from(rect.bottom),
            ),
        }
    }

    /// Estimates the width of `text` from the size of the font, because the
    /// metrics of the font are not known.
    fn estimated_text_width(text: &str, font_size: i16) -> f32 {
        use unicode_width::UnicodeWidthStr;

        let half_size = f32::from(font_size) / 2.0;
        half_size * f32::from(i16::try_from(text.width()).unwrap_or(1))
    }

    /// Returns an element that is painted with the selected brush and pen.
    fn filled_shape(&mut self, name: &'static str) -> Node {
        let fill = self.resolve_fill();
        let shape = Node::new(name)
            .set_string("fill", fill)
            .set_string("fill-rule", self.context_current.poly_fill_rule());

        Stroke::from(self.selected_pen()).set_props(shape)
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

    fn horizontal_alignment(mode: u16) -> TextAlignmentMode {
        [TextAlignmentMode::TA_CENTER, TextAlignmentMode::TA_RIGHT]
            .into_iter()
            .find(|a| mode & (*a as u16) == *a as u16)
            .unwrap_or(TextAlignmentMode::TA_LEFT)
    }

    /// Returns the position and the size of the rectangle between two corners,
    /// which can be any because the axes may be inverted.
    fn normalized_rect(p1: &PointS, p2: &PointS) -> (i16, i16, i16, i16) {
        (
            p1.x.min(p2.x),
            p1.y.min(p2.y),
            (p2.x - p1.x).abs(),
            (p2.y - p1.y).abs(),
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

    fn push_region(
        &mut self,
        record_number: usize,
        region: &Arc<Region>,
        fill: String,
    ) -> Result<(), PlayError> {
        let outline = self.region_outline(region)?;
        let element = Node::new("use")
            .set_string("href", outline)
            .set_string("fill", fill)
            .set_string("stroke", "none");

        self.push_element(record_number, element)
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

    /// Build an SVG path from a Region's scanlines.
    fn region_to_path(&mut self, region: &Region) -> Result<Data, PlayError> {
        let mut data = Data::new();

        for scan in &region.a_scans {
            for scan_line in &scan.scan_lines {
                let tl = self.convert_unsigned_point(scan_line.left, scan.top);
                let br =
                    self.convert_unsigned_point(scan_line.right, scan.bottom);

                data = Self::add_rect_outline(data, &tl, &br);
            }

            // A single region can already exceed the limit.
            self.document.check_size_with(data.len())?;
        }

        if region.a_scans.is_empty() {
            let r = &region.bounding_rectangle;
            let tl = self.convert_point(r.left, r.top);
            let br = self.convert_point(r.right, r.bottom);

            data = Self::add_rect_outline(data, &tl, &br);
        }

        Ok(data)
    }

    fn resolve_fill(&mut self) -> String {
        self.document.fill(&self.context_current.object_selected.brush)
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

        Ok(self.document.fill(brush))
    }

    fn run_raster_operator(
        &mut self,
        record_number: usize,
        operator: TernaryRasterOperator,
    ) -> Result<(), PlayError> {
        let Some(elem) =
            operator.run(&mut self.document, &mut self.log_limit).map_err(
                |err| PlayError::InvalidRecord { cause: err.to_string() },
            )?
        else {
            return Ok(());
        };

        self.push_element(record_number, elem)
    }

    fn selected_brush(&self) -> &Arc<Brush> {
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
        let shape = Node::new("rect")
            .set("x", rect.left)
            .set("y", rect.top)
            .set("width", i32::from(rect.right) - i32::from(rect.left))
            .set("height", i32::from(rect.bottom) - i32::from(rect.top));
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

    /// Returns the style that clips a text to `rect`.
    fn shape_inside_style(&mut self, rect: &Rect) -> String {
        let tl = self.convert_point_for_text(rect.left, rect.top);
        let tr = self.convert_point_for_text(rect.right, rect.top);
        let bl = self.convert_point_for_text(rect.left, rect.bottom);
        let br = self.convert_point_for_text(rect.right, rect.bottom);

        format!(
            "shape-inside: polygon({} {} {} {});",
            DisplayPoint(&tl),
            DisplayPoint(&bl),
            DisplayPoint(&br),
            DisplayPoint(&tr),
        )
    }

    /// Returns a path that is drawn with the selected pen and not filled.
    fn stroked_path(&self, data: Data) -> Node {
        let path = Node::new("path")
            .set_string("fill", "none")
            .set_string("d", String::from(data));

        Stroke::from(self.selected_pen()).set_props(path)
    }

    /// Returns a text element at `point`, given in SVG units, with the
    /// selected font and the current text color.
    fn text_element(&self, point: &PointS) -> Node {
        let text = Node::new("text")
            .set("x", point.x)
            .set("y", point.y)
            .set_string("fill", self.context_current.text_color_as_css_color());

        self.context_current.object_selected.font.set_props(text, point)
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

    /// Draws a rectangle behind `text`, which shows `content` at `point` with
    /// the current text alignment.
    fn with_aligned_text_background(
        &mut self,
        text: Node,
        content: &str,
        point: &PointS,
    ) -> Node {
        let font_size =
            self.context_current.object_selected.font.svg_font_size();
        let bg_fill = if matches!(**self.selected_brush(), Brush::Null) {
            css_color_from_color_ref(&self.context_current.text_bk_color)
        } else {
            self.resolve_fill()
        };

        let estimated_width = Self::estimated_text_width(content, font_size);

        let rect_x = match self.context_current.text_align_horizontal {
            TextAlignmentMode::TA_CENTER => {
                f32::from(point.x) - estimated_width / 2.0
            }
            TextAlignmentMode::TA_RIGHT => f32::from(point.x) - estimated_width,
            _ => f32::from(point.x),
        };

        Self::with_text_background(
            text,
            rect_x,
            point.y,
            estimated_width,
            font_size,
            bg_fill,
        )
    }

    /// Draws a rectangle behind `text`, whose baseline is at `baseline_y`.
    fn with_text_background(
        text: Node,
        x: f32,
        baseline_y: i16,
        width: f32,
        font_size: i16,
        fill: String,
    ) -> Node {
        let height = f32::from(font_size);
        let background = Node::new("rect")
            .set("x", x)
            .set("y", f32::from(baseline_y) - height)
            .set("width", width)
            .set("height", height)
            .set_string("fill", fill)
            .set_string("stroke", "none");

        // Only the group receives the element id.
        Node::new("g").add(background).add(text)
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
        let start = self.convert_point(record.x_start_arc, record.y_start_arc);
        let end = self.convert_point(record.x_end_arc, record.y_end_arc);
        let shape = Self::ellipse_in(&Rect {
            left: record.left_rect,
            top: record.top_rect,
            right: record.right_rect,
            bottom: record.bottom_rect,
        });
        let EllipseShape { rx, ry, .. } = shape;
        let PointS { x, y } = shape.center();
        let center = self.convert_point(x, y);
        let start_dx = f32::from(start.x - center.x);
        let start_dy = f32::from(start.y - center.y);
        let end_dx = f32::from(end.x - center.x);
        let end_dy = f32::from(end.y - center.y);

        // Calculate cross product to determine if the arc is larger than 180
        // degrees. Invert the sign because upper-left is origin.
        let cross = -(start_dx * end_dy - start_dy * end_dx);
        // If the arc is less than 180 degrees (equivalent to the cross product
        // is positive), it is not the larger arc.
        let large_arc = i16::from(cross < 0.0);

        // sweep is always 0 (equivalent to "counter-clockwise" in SVG)
        let data = Data::new()
            .move_to(format_args!("{} {}", start.x, start.y))
            .elliptical_arc_to(format_args!(
                "{rx} {ry} {} {large_arc} {} {} {}",
                0, 0, end.x, end.y,
            ));
        let path = self.stroked_path(data);

        self.context_current.set_drawing_position(end);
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
        let operator = TernaryRasterOperator::new(
            *raster_operation,
            *x_dest,
            *y_dest,
            *height,
            *width,
            self.selected_brush().clone(),
        );
        let operator = match record {
            crate::parser::META_BITBLT::WithBitmap { target, .. } => {
                operator.source_bitmap16(target)
            }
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
        let shape = Self::ellipse_in(&Rect {
            left: record.left_rect,
            top: record.top_rect,
            right: record.right_rect,
            bottom: record.bottom_rect,
        });
        let EllipseShape { rx, ry, .. } = shape;
        if shape.is_degenerate() {
            if self.log_limit.allow() {
                info!("META_CHORD is skipped because rx or ry is zero.");
            }

            return Ok(self);
        }
        let center =
            self.context_current.point_s_to_absolute_point(&shape.center());

        let p1 = self.context_current.point_s_to_absolute_point(&PointS {
            x: record.x_radial1,
            y: record.y_radial1,
        });
        let p2 = self.context_current.point_s_to_absolute_point(&PointS {
            x: record.x_radial2,
            y: record.y_radial2,
        });

        let path = self.filled_shape("path");

        let large_arc = 0;
        let sweep = 1;
        let data = Data::new()
            .move_to(format_args!("{} {}", p1.x, p1.y))
            .elliptical_arc_to(format_args!(
                "{} {} 0 {} {} {} {}",
                rx, ry, large_arc, sweep, p2.x, p2.y
            ))
            .line_to(format_args!("{} {}", center.x, center.y))
            .close();
        let path = path.set_string("d", String::from(data));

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
        self.object_table.push(GraphicsObject::Palette);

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
        let operator = TernaryRasterOperator::new(
            *raster_operation,
            *x_dest,
            *y_dest,
            *height,
            *width,
            self.selected_brush().clone(),
        );
        let operator = match record {
            crate::parser::META_DIBBITBLT::WithBitmap { target, .. } => {
                operator.source_bitmap(*target)
            }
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
        let operator = TernaryRasterOperator::new(
            *raster_operation,
            *x_dest,
            *y_dest,
            *dest_height,
            *dest_width,
            self.selected_brush().clone(),
        );
        let operator = match record {
            crate::parser::META_DIBSTRETCHBLT::WithBitmap {
                target, ..
            } => operator.source_bitmap(*target),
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
        let shape = Self::ellipse_in(&Rect {
            left: record.left_rect,
            top: record.top_rect,
            right: record.right_rect,
            bottom: record.bottom_rect,
        });
        let EllipseShape { rx, ry, .. } = shape;

        if shape.is_degenerate() {
            if self.log_limit.allow() {
                info!(
                    %rx, %ry,
                    "META_ELLIPSE is skipped because rx or ry is zero.",
                );
            }

            return Ok(self);
        }

        let ellipse = self.filled_shape("ellipse");
        let PointS { x, y } = shape.center();
        let point = self.convert_point(x, y);

        let ellipse = ellipse
            .set("cx", point.x)
            .set("cy", point.y)
            .set("rx", rx)
            .set("ry", ry);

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
        let font_size =
            self.context_current.object_selected.font.svg_font_size();
        let point = {
            // update_cp == true: already in SVG space, no conversion
            let point = if self.context_current.text_align_update_cp {
                self.context_current.drawing_position.clone()
            } else {
                self.context_current.point_s_to_absolute_point(&PointS {
                    x: record.x,
                    y: record.y,
                })
            };

            let point = self.context_current.shift_to_baseline(
                &point,
                font_size,
                font_charset,
            );

            self.context_current.extend_window(&point);
            point
        };
        let text_anchor = self.context_current.text_anchor();
        let shape_inside = record
            .rectangle
            .as_ref()
            .filter(|_| {
                record.fw_opts.contains(&ExtTextOutOptions::ETO_CLIPPED)
            })
            .map(|rect| self.shape_inside_style(rect));

        let mut text = Self::add_text(
            self.text_element(&point).set_string("text-anchor", text_anchor),
            &text_content,
            &record.dx,
            font_charset,
            point.x,
        );

        let mut styles = self.context_current.object_selected.font.styles();

        if let Some(shape_inside) = shape_inside {
            styles.push(shape_inside);
        }

        styles.extend(self.context_current.text_spacing_styles());

        if !styles.is_empty() {
            text = text.set_string("style", styles.join(""));
        }

        self.advance_drawing_position(&text_content, &point);

        if self.context_current.bk_mode == crate::parser::MixMode::OPAQUE {
            let group =
                self.with_aligned_text_background(text, &text_content, &point);
            self.push_element(record_number, group)?;
        } else {
            self.push_element(record_number, text)?;
        }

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

        self.push_region(record_number, &region, fill)?;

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
        let fill = self.resolve_fill_from_object_table(record.brush)?;
        let (x, y, width, height) =
            self.convert_rect(&region.bounding_rectangle);

        let rect = Node::new("rect")
            .set("x", x)
            .set("y", y)
            .set("width", width)
            .set("height", height)
            .set_string("fill", "none")
            .set_string("stroke", fill)
            .set("stroke-width", record.width.abs().max(record.height.abs()));

        self.push_element(record_number, rect)?;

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
            self.context_current.set_window_ext(right - left, bottom - top);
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

        self.push_region(record_number, &region, fill)?;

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
            right: record.x_left + record.width,
            bottom: record.y_left + record.height,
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
        let ellipse = self.filled_shape("ellipse");
        let shape = Self::ellipse_in(&Rect {
            left: record.left_rect,
            top: record.top_rect,
            right: record.right_rect,
            bottom: record.bottom_rect,
        });
        let EllipseShape { rx, ry, .. } = shape;

        let ellipse = ellipse
            .set("cx", shape.center_x)
            .set("cy", shape.center_y)
            .set("rx", rx)
            .set("ry", ry);

        let p1 = self.convert_point(record.x_radial1, record.y_radial1);
        let PointS { x, y } = shape.center();
        let center = self.convert_point(x, y);
        let p2 = self.convert_point(record.x_radial2, record.y_radial2);

        let data = Data::new()
            .move_to(format_args!("{} {}", p1.x, p1.y))
            .line_to(format_args!("{} {}", center.x, center.y))
            .line_to(format_args!("{} {}", p2.x, p2.y));
        let path = self.stroked_path(data);

        self.context_current.set_drawing_position(p2);
        self.push_element(record_number, ellipse)?;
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
        let path = self.filled_shape("path");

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

        let path = path.set_string("d", String::from(data));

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
                "META_RESIZEPALETTE: skipped (palette management is not \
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
        let rect = self.filled_shape("rect");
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

        let rect = rect
            .set("x", x)
            .set("y", y)
            .set("height", height)
            .set("width", width)
            .set("rx", record.width)
            .set("ry", record.height);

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
            // Nothing is drawn with the selected palette or region.
            GraphicsObject::Palette | GraphicsObject::Region(_) => {}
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

        // Nothing is drawn with the selected palette.
        if !matches!(object, GraphicsObject::Palette) {
            return Err(PlayError::UnexpectedGraphicsObject {
                cause: "Graphics Object is not palette object".to_owned(),
            });
        }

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
        let bitmap = crate::converter::Bitmap::from(record.dib);
        let point = self.convert_unsigned_point(record.x_dest, record.y_dest);

        let image = Node::new("image")
            .set("x", point.x)
            .set("y", point.y)
            .set("width", record.width)
            .set("height", record.height)
            .set_string("href", bitmap.as_data_url());

        self.push_element(record_number, image)?;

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
        if self.log_limit.allow() {
            info!(
                "META_SETPALENTRIES: skipped (palette entry management is not \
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

        self.context_current.set_window_ext(record.x, record.y);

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
        let operator = TernaryRasterOperator::new(
            *raster_operation,
            *x_dest,
            *y_dest,
            *dest_height,
            *dest_width,
            self.selected_brush().clone(),
        );
        let operator = match record {
            crate::parser::META_STRETCHBLT::WithBitmap { target, .. } => {
                operator.source_bitmap16(target)
            }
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
            dib,
            ..
        } = record;

        let operator = TernaryRasterOperator::new(
            raster_operation,
            x_dst,
            y_dst,
            dest_height,
            dest_width,
            self.selected_brush().clone(),
        )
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
        let font_size =
            self.context_current.object_selected.font.svg_font_size();
        let point = self.convert_point_for_text(record.x_start, record.y_start);
        let point = self.context_current.shift_to_baseline(
            &point,
            font_size,
            font_charset,
        );

        let text = self.text_element(&point).add(Node::new_text(&text_content));
        let mut styles = self.context_current.object_selected.font.styles();

        styles.extend(self.context_current.text_spacing_styles());

        let text = text.set_string("style", styles.join(""));

        if self.context_current.bk_mode == crate::parser::MixMode::OPAQUE {
            let bg_color =
                css_color_from_color_ref(&self.context_current.text_bk_color);
            let group = Self::with_text_background(
                text,
                f32::from(point.x),
                point.y,
                Self::estimated_text_width(&text_content, font_size),
                font_size,
                bg_color,
            );
            self.push_element(record_number, group)?;
        } else {
            self.push_element(record_number, text)?;
        }

        Ok(self)
    }
}
