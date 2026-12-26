mod device_context;
mod document;
mod node;
mod ternary_raster_operator;
mod util;

use crate::{
    converter::{
        ConvertError, GraphicsObject, GraphicsObjects, LogLimit, PlayError,
        SelectedGraphicsObject,
        svg::{
            device_context::DeviceContext,
            document::Document,
            node::{Data, Node},
            ternary_raster_operator::TernaryRasterOperator,
            util::{Stroke, as_point_string, css_color_from_color_ref},
        },
    },
    imports::*,
    parser::*,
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
    context_stack: Vec<DeviceContext>,
    context_current: DeviceContext,
    document: Document,
    log_limit: LogLimit,
    object_selected: SelectedGraphicsObject,
    // Not part of the device context: SAVEDC and RESTOREDC leave the object
    // table alone.
    object_table: GraphicsObjects,
    current_clip_id: Option<String>,
    // Tracks how many elements have been emitted per WMF record so that
    // `id` attributes stay unique when a single record produces multiple
    // SVG elements (e.g. POLYPOLYGON emits one polygon per sub-polygon).
    record_element_counts: BTreeMap<usize, usize>,
}

impl SVGPlayer {
    /// The largest number of saved device contexts that the 16-bit nSavedDC
    /// field of META_RESTOREDC can tell apart.
    const MAX_SAVED_CONTEXTS: usize = i16::MAX as usize;

    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    fn push_element(
        &mut self,
        record_number: usize,
        mut element: Node,
    ) -> Result<(), PlayError> {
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
            element = element.set("id", id);
        }

        if let Some(ref clip_id) = self.current_clip_id {
            element = element.set("clip-path", format!("url(#{clip_id})"));
        }

        self.document.push(&element)
    }

    fn selected_brush(&self) -> &Arc<Brush> {
        &self.object_selected.brush
    }

    fn selected_pen(&self) -> &Pen {
        &self.object_selected.pen
    }

    fn resolve_fill(&mut self) -> String {
        self.document.fill(&self.object_selected.brush)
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

    /// Clips everything that is drawn from now on with `clip`.
    fn set_clip_path(
        &mut self,
        id: String,
        clip: Node,
    ) -> Result<(), PlayError> {
        self.document.define(&clip.set("id", &id));
        self.current_clip_id = Some(id);
        self.document.check_size()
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
            // Scan coordinates are u16; clamp to i16 range
            let top = i16::try_from(scan.top).unwrap_or(i16::MAX);
            let bottom = i16::try_from(scan.bottom).unwrap_or(i16::MAX);

            for scan_line in &scan.scan_lines {
                let left = i16::try_from(scan_line.left).unwrap_or(i16::MAX);
                let right = i16::try_from(scan_line.right).unwrap_or(i16::MAX);

                let tl = self.convert_point(left, top);
                let br = self.convert_point(right, bottom);

                data = data
                    .move_to(format!("{} {}", tl.x, tl.y))
                    .line_to(format!("{} {}", br.x, tl.y))
                    .line_to(format!("{} {}", br.x, br.y))
                    .line_to(format!("{} {}", tl.x, br.y))
                    .close();
            }

            // A single region can already exceed the limit.
            self.document.check_size_with(data.len())?;
        }

        // Fallback to bounding rectangle if no scanlines
        if region.a_scans.is_empty() {
            let r = &region.bounding_rectangle;
            let tl = self.convert_point(r.left, r.top);
            let br = self.convert_point(r.right, r.bottom);

            data = data
                .move_to(format!("{} {}", tl.x, tl.y))
                .line_to(format!("{} {}", br.x, tl.y))
                .line_to(format!("{} {}", br.x, br.y))
                .line_to(format!("{} {}", tl.x, br.y))
                .close();
        }

        Ok(data)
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

    /// Look up a Region from the object table by index.
    fn get_region_from_object_table(
        &mut self,
        region_index: u16,
    ) -> Result<Arc<Region>, PlayError> {
        let object = self.object_table.get(region_index as usize).clone();

        match object {
            GraphicsObject::Region(r) => Ok(r),
            _ => Err(PlayError::InvalidRecord {
                cause: format!(
                    "object at index {region_index} is not a Region"
                ),
            }),
        }
    }
}

impl crate::converter::Player for SVGPlayer {
    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn generate(self) -> Result<Vec<u8>, PlayError> {
        let view_box = self.context_current.window.as_view_box();

        Ok(self.document.render(view_box))
    }

    // .
    // .
    // Functions to handle Bitmap Record
    // .
    // .
    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn bit_blt(
        mut self,
        record_number: usize,
        record: META_BITBLT,
    ) -> Result<Self, PlayError> {
        let operator = match record {
            META_BITBLT::WithBitmap {
                raster_operation,
                height,
                width,
                y_dest,
                x_dest,
                target,
                ..
            } => {
                let mut operator = TernaryRasterOperator::new(
                    raster_operation,
                    x_dest,
                    y_dest,
                    height,
                    width,
                );

                if raster_operation.use_selected_brush() {
                    operator = operator.brush(self.selected_brush().clone());
                }

                if raster_operation.use_source() {
                    operator = operator.source_bitmap16(target);
                }

                operator
            }
            META_BITBLT::WithoutBitmap {
                raster_operation,
                height,
                width,
                y_dest,
                x_dest,
                ..
            } => {
                let mut operator = TernaryRasterOperator::new(
                    raster_operation,
                    x_dest,
                    y_dest,
                    height,
                    width,
                );

                if raster_operation.use_selected_brush() {
                    operator = operator.brush(self.selected_brush().clone());
                }

                operator
            }
        };

        self.run_raster_operator(record_number, operator)?;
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
        record: META_DIBBITBLT,
    ) -> Result<Self, PlayError> {
        let operator = match record {
            META_DIBBITBLT::WithBitmap {
                raster_operation,
                height,
                width,
                y_dest,
                x_dest,
                target,
                ..
            } => {
                let mut operator = TernaryRasterOperator::new(
                    raster_operation,
                    x_dest,
                    y_dest,
                    height,
                    width,
                );

                if raster_operation.use_selected_brush() {
                    operator = operator.brush(self.selected_brush().clone());
                }

                if raster_operation.use_source() {
                    operator = operator.source_bitmap(*target);
                }

                operator
            }
            META_DIBBITBLT::WithoutBitmap {
                raster_operation,
                height,
                width,
                y_dest,
                x_dest,
                ..
            } => {
                let mut operator = TernaryRasterOperator::new(
                    raster_operation,
                    x_dest,
                    y_dest,
                    height,
                    width,
                );

                if raster_operation.use_selected_brush() {
                    operator = operator.brush(self.selected_brush().clone());
                }

                operator
            }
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
        record: META_DIBSTRETCHBLT,
    ) -> Result<Self, PlayError> {
        let operator = match record {
            META_DIBSTRETCHBLT::WithBitmap {
                raster_operation,
                dest_height,
                dest_width,
                y_dest,
                x_dest,
                target,
                ..
            } => {
                let mut operator = TernaryRasterOperator::new(
                    raster_operation,
                    x_dest,
                    y_dest,
                    dest_height,
                    dest_width,
                );

                if raster_operation.use_selected_brush() {
                    operator = operator.brush(self.selected_brush().clone());
                }

                if raster_operation.use_source() {
                    operator = operator.source_bitmap(*target);
                }

                operator
            }
            META_DIBSTRETCHBLT::WithoutBitmap {
                raster_operation,
                dest_height,
                dest_width,
                y_dest,
                x_dest,
                ..
            } => {
                let mut operator = TernaryRasterOperator::new(
                    raster_operation,
                    x_dest,
                    y_dest,
                    dest_height,
                    dest_width,
                );

                if raster_operation.use_selected_brush() {
                    operator = operator.brush(self.selected_brush().clone());
                }

                operator
            }
        };

        self.run_raster_operator(record_number, operator)?;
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
        record: META_SETDIBTODEV,
    ) -> Result<Self, PlayError> {
        let bitmap = crate::converter::Bitmap::from(record.dib);
        // Clamp to i16::MAX when u16 exceeds i16 range
        let x = i16::try_from(record.x_dest).unwrap_or(i16::MAX);
        let y = i16::try_from(record.y_dest).unwrap_or(i16::MAX);
        let point = self.convert_point(x, y);

        let image = Node::new("image")
            .set("x", point.x)
            .set("y", point.y)
            .set("width", record.width)
            .set("height", record.height)
            .set("href", bitmap.as_data_url());

        self.push_element(record_number, image)?;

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
        record: META_STRETCHBLT,
    ) -> Result<Self, PlayError> {
        let operator = match record {
            META_STRETCHBLT::WithBitmap {
                raster_operation,
                dest_height,
                dest_width,
                y_dest,
                x_dest,
                target,
                ..
            } => {
                let mut operator = TernaryRasterOperator::new(
                    raster_operation,
                    x_dest,
                    y_dest,
                    dest_height,
                    dest_width,
                );

                if raster_operation.use_selected_brush() {
                    operator = operator.brush(self.selected_brush().clone());
                }

                if raster_operation.use_source() {
                    operator = operator.source_bitmap16(target);
                }

                operator
            }
            META_STRETCHBLT::WithoutBitmap {
                raster_operation,
                dest_height,
                dest_width,
                y_dest,
                x_dest,
                ..
            } => {
                let mut operator = TernaryRasterOperator::new(
                    raster_operation,
                    x_dest,
                    y_dest,
                    dest_height,
                    dest_width,
                );

                if raster_operation.use_selected_brush() {
                    operator = operator.brush(self.selected_brush().clone());
                }

                operator
            }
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
        record: META_STRETCHDIB,
    ) -> Result<Self, PlayError> {
        let META_STRETCHDIB {
            raster_operation,
            dest_height,
            dest_width,
            y_dst,
            x_dst,
            dib,
            ..
        } = record;

        let mut operator = TernaryRasterOperator::new(
            raster_operation,
            x_dst,
            y_dst,
            dest_height,
            dest_width,
        );

        if raster_operation.use_selected_brush() {
            operator = operator.brush(self.selected_brush().clone());
        }

        if raster_operation.use_source() {
            operator = operator.source_bitmap(dib);
        }

        self.run_raster_operator(record_number, operator)?;
        Ok(self)
    }

    // .
    // .
    // Functions to handle Control Record
    // .
    // .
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

            self.context_current.window_origin(left, top);
            self.context_current.window_ext(right - left, bottom - top);
        }

        self.object_table =
            GraphicsObjects::new(header.number_of_objects as usize);

        Ok(self)
    }

    // .
    // .
    // Functions to handle Drawing Record
    // .
    // .

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn arc(
        mut self,
        record_number: usize,
        record: META_ARC,
    ) -> Result<Self, PlayError> {
        let stroke = Stroke::from(self.selected_pen());
        let start = self.convert_point(record.x_start_arc, record.y_start_arc);
        let end = self.convert_point(record.x_end_arc, record.y_end_arc);
        // Use f32 to avoid precision loss from integer division.
        // Take abs() because SVG requires non-negative radii,
        // while WMF may have inverted bounding rectangles.
        let rx = (f32::from(record.right_rect - record.left_rect) / 2.0).abs();
        let ry = (f32::from(record.bottom_rect - record.top_rect) / 2.0).abs();
        let center_x = f32::midpoint(
            f32::from(record.left_rect),
            f32::from(record.right_rect),
        );
        let center_y = f32::midpoint(
            f32::from(record.top_rect),
            f32::from(record.bottom_rect),
        );
        let center = self
            .convert_point(center_x.round() as i16, center_y.round() as i16);
        // Start and end vectors relative to the center of the ellipse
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
            .move_to(format!("{} {}", start.x, start.y))
            .elliptical_arc_to(format!(
                "{rx} {ry} {} {large_arc} {} {} {}",
                0, 0, end.x, end.y,
            ));
        let path = Node::new("path").set("fill", "none").set("d", data);
        let path = stroke.set_props(path);

        self.context_current.drawing_position(end);
        self.push_element(record_number, path)?;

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
        record: META_CHORD,
    ) -> Result<Self, PlayError> {
        // Use f32 to avoid precision loss from integer division.
        let rx = (f32::from(record.right_rect - record.left_rect) / 2.0).abs();
        let ry = (f32::from(record.bottom_rect - record.top_rect) / 2.0).abs();
        if rx == 0.0 || ry == 0.0 {
            if self.log_limit.allow() {
                info!("META_CHORD is skipped because rx or ry is zero.");
            }

            return Ok(self);
        }
        let center_x = f32::midpoint(
            f32::from(record.left_rect),
            f32::from(record.right_rect),
        );
        let center_y = f32::midpoint(
            f32::from(record.top_rect),
            f32::from(record.bottom_rect),
        );
        let center = self.context_current.point_s_to_absolute_point(&PointS {
            x: center_x.round() as i16,
            y: center_y.round() as i16,
        });

        let p1 = self.context_current.point_s_to_absolute_point(&PointS {
            x: record.x_radial1,
            y: record.y_radial1,
        });
        let p2 = self.context_current.point_s_to_absolute_point(&PointS {
            x: record.x_radial2,
            y: record.y_radial2,
        });

        let fill = self.resolve_fill();
        let fill_rule = self.context_current.poly_fill_rule();
        let stroke = Stroke::from(self.selected_pen());

        // SVG arc parameters:
        // - always small arc (large_arc=0)
        // - always clockwise (sweep=1)
        let large_arc = 0;
        let sweep = 1;
        let data = Data::new()
            .move_to(format!("{} {}", p1.x, p1.y))
            .elliptical_arc_to(format!(
                "{} {} 0 {} {} {} {}",
                rx, ry, large_arc, sweep, p2.x, p2.y
            ))
            .line_to(format!("{} {}", center.x, center.y))
            .close();
        let path = Node::new("path")
            .set("fill", fill.as_str())
            .set("fill-rule", fill_rule)
            .set("d", data);
        let path = stroke.set_props(path);

        self.push_element(record_number, path)?;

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
        record: META_ELLIPSE,
    ) -> Result<Self, PlayError> {
        // Use f32 to avoid precision loss from integer division.
        // Take abs() because SVG requires non-negative radii,
        // while WMF may have inverted bounding rectangles.
        let rx = (f32::from(record.right_rect - record.left_rect) / 2.0).abs();
        let ry = (f32::from(record.bottom_rect - record.top_rect) / 2.0).abs();

        if rx == 0.0 || ry == 0.0 {
            if self.log_limit.allow() {
                info!(
                    %rx, %ry,
                    "META_ELLIPSE is skipped because rx or ry is zero.",
                );
            }

            return Ok(self);
        }

        let stroke = Stroke::from(self.selected_pen());
        let fill = self.resolve_fill();
        let fill_rule = self.context_current.poly_fill_rule();
        let center_x = f32::midpoint(
            f32::from(record.left_rect),
            f32::from(record.right_rect),
        );
        let center_y = f32::midpoint(
            f32::from(record.top_rect),
            f32::from(record.bottom_rect),
        );
        let point = self
            .convert_point(center_x.round() as i16, center_y.round() as i16);

        let ellipse = Node::new("ellipse")
            .set("fill", fill.as_str())
            .set("fill-rule", fill_rule)
            .set("cx", point.x)
            .set("cy", point.y)
            .set("rx", rx)
            .set("ry", ry);
        let ellipse = stroke.set_props(ellipse);

        self.push_element(record_number, ellipse)?;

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
        record: META_EXTFLOODFILL,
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
        record: META_EXTTEXTOUT,
    ) -> Result<Self, PlayError> {
        use unicode_segmentation::UnicodeSegmentation;
        use unicode_width::UnicodeWidthStr;

        let font_charset = self.object_selected.font.charset;
        let font_height = self.object_selected.font.height;
        let text_content = record.into_utf8(font_charset).map_err(|err| {
            PlayError::InvalidRecord { cause: err.to_string() }
        })?;
        let point = {
            let point = PointS {
                x: if self.context_current.text_align_update_cp {
                    self.context_current.drawing_position.x
                } else {
                    record.x
                },
                y: if self.context_current.text_align_update_cp {
                    self.context_current.drawing_position.y
                } else {
                    record.y
                },
            };

            // update_cp == true: already in SVG space, no conversion
            let point = if self.context_current.text_align_update_cp {
                point
            } else {
                self.context_current.point_s_to_absolute_point(&point)
            };

            // Pre-place y on the alphabetic baseline; see
            // DeviceContext::text_baseline_y_offset for the rationale.
            let baseline_y_offset = self
                .context_current
                .text_baseline_y_offset(font_height, font_charset);
            let point = PointS {
                x: point.x,
                y: point.y.saturating_add(baseline_y_offset),
            };

            self.context_current.extend_window(&point);
            point
        };
        let text_align = self.context_current.as_css_text_align();
        let shape_inside = if let (true, Some(rect)) = (
            record.fw_opts.contains(&ExtTextOutOptions::ETO_CLIPPED),
            record.rectangle,
        ) {
            let tl = self.convert_point_for_text(rect.left, rect.top);
            let tr = self.convert_point_for_text(rect.right, rect.top);
            let bl = self.convert_point_for_text(rect.left, rect.bottom);
            let br = self.convert_point_for_text(rect.right, rect.bottom);

            Some(format!(
                "shape-inside: polygon({} {} {} {});",
                as_point_string(&tl),
                as_point_string(&bl),
                as_point_string(&br),
                as_point_string(&tr),
            ))
        } else {
            None
        };

        let mut text = Node::new("text")
            .set("x", point.x)
            .set("y", point.y)
            .set("text-anchor", text_align)
            .set("fill", self.context_current.text_color_as_css_color());

        if record.dx.len() <= 1 {
            text = text.add(Node::new_text(&text_content));
        } else {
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
            let graphemes: Vec<&str> = text_content.graphemes(true).collect();
            let encoding: &'static encoding_rs::Encoding = font_charset.into();
            let is_symbol =
                font_charset == crate::parser::CharacterSet::SYMBOL_CHARSET;

            // Precompute the original byte offset of each grapheme's first
            // byte. With DBCS such as SJIS, the advance for grapheme i is
            // stored at dx[byte_offsets[i]].
            let mut byte_offsets = Vec::with_capacity(graphemes.len());
            let mut acc: usize = 0;
            for s in &graphemes {
                byte_offsets.push(acc);
                let len = if is_symbol {
                    s.chars().count()
                } else {
                    encoding.encode(s).0.len()
                };
                acc = acc.saturating_add(len);
            }

            let mut cumulative_dx: i32 = 0;

            for (i, s) in graphemes.iter().enumerate() {
                let mut tspan = Node::new("tspan").add(Node::new_text(*s));

                if i > 0 {
                    // The advance for grapheme i-1 spans every byte
                    // it occupies in the original encoding, not just
                    // its lead byte. With DBCS such as Big5/SJIS,
                    // the per-character advance is split across both
                    // bytes (often a leading 0 followed by the full
                    // width on the trail byte), so summing only the
                    // lead byte's entry collapses the next grapheme
                    // onto the previous one.
                    let prev_start = byte_offsets[i - 1];
                    let prev_end = byte_offsets[i];
                    let dx_value: i32 = record
                        .dx
                        .get(prev_start..prev_end)
                        .unwrap_or(&[])
                        .iter()
                        .map(|d| i32::from(*d))
                        .sum();
                    cumulative_dx = cumulative_dx.saturating_add(dx_value);
                    let abs_x =
                        i32::from(point.x).saturating_add(cumulative_dx);
                    tspan = tspan.set("x", abs_x);
                }

                text = text.add(tspan);
            }
        }

        let (mut text, mut styles) =
            self.object_selected.font.set_props(text, &point);

        if let Some(shape_inside) = shape_inside {
            styles.push(shape_inside);
        }

        if self.context_current.text_char_extra > 0 {
            styles.push(format!(
                "letter-spacing: {}px;",
                self.context_current.text_char_extra,
            ));
        }

        if self.context_current.text_break_count > 0
            && self.context_current.text_break_extra > 0
        {
            let word_spacing = f32::from(self.context_current.text_break_extra)
                / f32::from(self.context_current.text_break_count);
            styles.push(format!("word-spacing: {word_spacing}px;"));
        }

        if !styles.is_empty() {
            text = text.set("style", styles.join(""));
        }

        if self.context_current.text_align_update_cp {
            let half_height = f32::from(font_height.abs()) / 2.0;
            let text_width =
                f32::from(i16::try_from(text_content.width()).unwrap_or(1));
            let dx = (half_height * text_width).round() as i16;
            let point = PointS { x: point.x + dx, y: point.y };
            self.context_current.drawing_position(point);
        }

        // Draw background rectangle for OPAQUE text mode.
        // Insert the rect before the text so it renders behind.
        if self.context_current.bk_mode == MixMode::OPAQUE {
            let bg_fill = if matches!(**self.selected_brush(), Brush::Null) {
                css_color_from_color_ref(&self.context_current.text_bk_color)
            } else {
                self.resolve_fill()
            };

            // Estimate text bounding box from font metrics
            let abs_height = f32::from(font_height.abs());
            let half_height = abs_height / 2.0;
            let text_width =
                f32::from(i16::try_from(text_content.width()).unwrap_or(1));
            let estimated_width = half_height * text_width;

            // Adjust rect x based on text-anchor alignment
            let rect_x = match self.context_current.text_align_horizontal {
                TextAlignmentMode::TA_CENTER => {
                    f32::from(point.x) - estimated_width / 2.0
                }
                TextAlignmentMode::TA_RIGHT => {
                    f32::from(point.x) - estimated_width
                }
                _ => f32::from(point.x),
            };
            let rect_y = f32::from(point.y) - abs_height;

            let bg_rect = Node::new("rect")
                .set("x", rect_x)
                .set("y", rect_y)
                .set("width", estimated_width)
                .set("height", abs_height)
                .set("fill", bg_fill)
                .set("stroke", "none");

            // Wrap background rect and text in a group so
            // that only the group receives the element id
            let group = Node::new("g").add(bg_rect).add(text);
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
        record: META_FILLREGION,
    ) -> Result<Self, PlayError> {
        let region = self.get_region_from_object_table(record.region)?;
        let fill = self.resolve_fill_from_object_table(record.brush)?;
        let outline = self.region_outline(&region)?;
        let path = Node::new("use")
            .set("href", outline)
            .set("fill", fill)
            .set("stroke", "none");

        self.push_element(record_number, path)?;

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
        record: META_FLOODFILL,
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
        record: META_FRAMEREGION,
    ) -> Result<Self, PlayError> {
        let region = self.get_region_from_object_table(record.region)?;
        let fill = self.resolve_fill_from_object_table(record.brush)?;
        let r = &region.bounding_rectangle;
        let tl = self.convert_point(r.left, r.top);
        let br = self.convert_point(r.right, r.bottom);

        // Correct for possible axis inversion to avoid
        // negative dimensions
        let x = tl.x.min(br.x);
        let y = tl.y.min(br.y);
        let width = (br.x - tl.x).abs();
        let height = (br.y - tl.y).abs();

        let rect = Node::new("rect")
            .set("x", x)
            .set("y", y)
            .set("width", width)
            .set("height", height)
            .set("fill", "none")
            .set("stroke", fill)
            .set("stroke-width", record.width.abs().max(record.height.abs()));

        self.push_element(record_number, rect)?;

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
        record: META_INVERTREGION,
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
        record: META_LINETO,
    ) -> Result<Self, PlayError> {
        let stroke = Stroke::from(self.selected_pen());
        let point = self.convert_point(record.x, record.y);

        let data = Data::new()
            .move_to(format!(
                "{} {}",
                self.context_current.drawing_position.x,
                self.context_current.drawing_position.y
            ))
            .line_to(format!("{} {}", point.x, point.y));
        let path = Node::new("path").set("fill", "none").set("d", data);
        let path = stroke.set_props(path);

        self.context_current.drawing_position(point);
        self.push_element(record_number, path)?;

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
        record: META_PAINTREGION,
    ) -> Result<Self, PlayError> {
        let region = self.get_region_from_object_table(record.region)?;
        let fill = self.resolve_fill();
        let outline = self.region_outline(&region)?;
        let path = Node::new("use")
            .set("href", outline)
            .set("fill", fill)
            .set("stroke", "none");

        self.push_element(record_number, path)?;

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
        record: META_PATBLT,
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
        let p1 = self.convert_point(record.x_left, record.y_left);
        let p2 = self.convert_point(
            record.x_left + record.width,
            record.y_left + record.height,
        );

        let rect = Node::new("rect")
            .set("fill", fill.as_str())
            .set("fill-rule", fill_rule)
            .set("stroke", "none")
            .set("x", p1.x.min(p2.x))
            .set("y", p1.y.min(p2.y))
            .set("height", (p2.y - p1.y).abs())
            .set("width", (p2.x - p1.x).abs());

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
        record: META_PIE,
    ) -> Result<Self, PlayError> {
        let stroke = Stroke::from(self.selected_pen());
        let fill = self.resolve_fill();
        let fill_rule = self.context_current.poly_fill_rule();
        // Use f32 to avoid precision loss from integer division.
        // Take abs() because SVG requires non-negative radii,
        // while WMF may have inverted bounding rectangles.
        let rx = (f32::from(record.right_rect - record.left_rect) / 2.0).abs();
        let ry = (f32::from(record.bottom_rect - record.top_rect) / 2.0).abs();
        let center_x = f32::midpoint(
            f32::from(record.left_rect),
            f32::from(record.right_rect),
        );
        let center_y = f32::midpoint(
            f32::from(record.top_rect),
            f32::from(record.bottom_rect),
        );
        let center_xi = center_x.round() as i16;
        let center_yi = center_y.round() as i16;

        let ellipse = Node::new("ellipse")
            .set("fill", fill.as_str())
            .set("fill-rule", fill_rule)
            .set("cx", center_x)
            .set("cy", center_y)
            .set("rx", rx)
            .set("ry", ry);
        let ellipse = stroke.set_props(ellipse);

        let p1 = self.convert_point(record.x_radial1, record.y_radial1);
        let center = self.convert_point(center_xi, center_yi);
        let p2 = self.convert_point(record.x_radial2, record.y_radial2);

        let data = Data::new()
            .move_to(format!("{} {}", p1.x, p1.y))
            .line_to(format!("{} {}", center.x, center.y))
            .line_to(format!("{} {}", p2.x, p2.y));
        let path = Node::new("path").set("fill", "none").set("d", data);
        let path = stroke.set_props(path);

        self.context_current.drawing_position(p2);
        self.push_element(record_number, ellipse)?;
        self.push_element(record_number, path)?;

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
        record: META_POLYLINE,
    ) -> Result<Self, PlayError> {
        let stroke = Stroke::from(self.selected_pen());
        let Some(point) = record.a_points.first() else {
            return Err(PlayError::InvalidRecord {
                cause: "aPoints[0] is not defined".to_owned(),
            });
        };

        let mut coordinate = self.convert_point(point.x, point.y);

        let mut data =
            Data::new().move_to(format!("{} {}", coordinate.x, coordinate.y));

        for i in 1..record.number_of_points {
            let Some(point) = record.a_points.get(i as usize) else {
                return Err(PlayError::InvalidRecord {
                    cause: format!("aPoints[{i}] is not defined"),
                });
            };

            coordinate = self.convert_point(point.x, point.y);

            data = data.line_to(format!("{} {}", coordinate.x, coordinate.y));
        }

        let path = Node::new("path").set("fill", "none").set("d", data);
        let path = stroke.set_props(path);

        self.context_current.drawing_position(coordinate);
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
        record: META_POLYGON,
    ) -> Result<Self, PlayError> {
        if record.number_of_points == 0 {
            if self.log_limit.allow() {
                info!(%record.number_of_points, "polygon has no points");
            }

            return Ok(self);
        }

        let stroke = Stroke::from(self.selected_pen());
        let fill = self.resolve_fill();
        let fill_rule = self.context_current.poly_fill_rule();

        let mut points = Vec::with_capacity(record.number_of_points as usize);

        for i in 0..record.number_of_points {
            let Some(point) = record.a_points.get(i as usize) else {
                return Err(PlayError::InvalidRecord {
                    cause: format!("aPoints[{i}] is not defined"),
                });
            };

            let point = self.convert_point(point.x, point.y);
            points.push(as_point_string(&point));
        }

        let polygon = Node::new("polygon")
            .set("fill", fill.as_str())
            .set("fill-rule", fill_rule)
            .set("points", points.join(" "));
        let polygon = stroke.set_props(polygon);

        self.push_element(record_number, polygon)?;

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
        record: META_POLYPOLYGON,
    ) -> Result<Self, PlayError> {
        let stroke = Stroke::from(self.selected_pen());
        let fill = self.resolve_fill();
        let fill_rule = self.context_current.poly_fill_rule();

        let mut a_point: VecDeque<_> = record.poly_polygon.a_points.into();
        let total_points = a_point.len();

        // Emit all sub-polygons as a single path with multiple subpaths so
        // the fill-rule (evenodd / nonzero) can subtract inner rings from
        // outer rings — required for glyphs and shapes with holes.
        let mut data = Data::new();
        let mut emitted = false;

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
                let Some(point) = a_point.pop_front() else {
                    return Err(PlayError::InvalidRecord {
                        cause: format!(
                            "aPoints[{}] is not defined",
                            total_points - a_point.len(),
                        ),
                    });
                };

                let point = self.convert_point(point.x, point.y);
                let coord = as_point_string(&point);
                data = if j == 0 {
                    data.move_to(coord)
                } else {
                    data.line_to(coord)
                };
            }

            data = data.close();
            emitted = true;
        }

        if !emitted {
            return Ok(self);
        }

        let path = Node::new("path")
            .set("fill", fill.as_str())
            .set("fill-rule", fill_rule)
            .set("d", data);
        let path = stroke.set_props(path);

        self.push_element(record_number, path)?;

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
        record: META_RECTANGLE,
    ) -> Result<Self, PlayError> {
        let stroke = Stroke::from(self.selected_pen());
        let fill = self.resolve_fill();
        let fill_rule = self.context_current.poly_fill_rule();
        let p1 = self.convert_point(record.left_rect, record.top_rect);
        let p2 = self.convert_point(record.right_rect, record.bottom_rect);

        let rect = Node::new("rect")
            .set("fill", fill.as_str())
            .set("fill-rule", fill_rule)
            .set("x", p1.x.min(p2.x))
            .set("y", p1.y.min(p2.y))
            .set("height", (p2.y - p1.y).abs())
            .set("width", (p2.x - p1.x).abs());
        let rect = stroke.set_props(rect);

        self.push_element(record_number, rect)?;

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
        record: META_ROUNDRECT,
    ) -> Result<Self, PlayError> {
        let stroke = Stroke::from(self.selected_pen());
        let fill = self.resolve_fill();
        let fill_rule = self.context_current.poly_fill_rule();
        let p1 = self.convert_point(record.left_rect, record.top_rect);
        let p2 = self.convert_point(record.right_rect, record.bottom_rect);

        let width = (p2.x - p1.x).abs();
        let height = (p2.y - p1.y).abs();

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

        let rect = Node::new("rect")
            .set("fill", fill.as_str())
            .set("fill-rule", fill_rule)
            .set("x", p1.x.min(p2.x))
            .set("y", p1.y.min(p2.y))
            .set("height", height)
            .set("width", width)
            .set("rx", record.width)
            .set("ry", record.height);
        let rect = stroke.set_props(rect);

        self.push_element(record_number, rect)?;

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
        record: META_SETPIXEL,
    ) -> Result<Self, PlayError> {
        let point = self.convert_point(record.x, record.y);
        let color = css_color_from_color_ref(&record.color_ref);

        let rect = Node::new("rect")
            .set("x", point.x)
            .set("y", point.y)
            .set("width", 1)
            .set("height", 1)
            .set("fill", color.as_str())
            .set("stroke", "none");

        self.push_element(record_number, rect)?;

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
        record: META_TEXTOUT,
    ) -> Result<Self, PlayError> {
        use unicode_width::UnicodeWidthStr;

        let font_charset = self.object_selected.font.charset;
        let font_height = self.object_selected.font.height;
        let text_content = record.into_utf8(font_charset).map_err(|err| {
            PlayError::InvalidRecord { cause: err.to_string() }
        })?;
        let point = self.convert_point_for_text(record.x_start, record.y_start);
        // Pre-place y on the alphabetic baseline; see
        // DeviceContext::text_baseline_y_offset for the rationale.
        let baseline_y_offset = self
            .context_current
            .text_baseline_y_offset(font_height, font_charset);
        let point =
            PointS { x: point.x, y: point.y.saturating_add(baseline_y_offset) };

        let text = Node::new("text")
            .set("x", point.x)
            .set("y", point.y)
            .set("fill", self.context_current.text_color_as_css_color())
            .add(Node::new_text(&text_content));
        let (text, mut styles) =
            self.object_selected.font.set_props(text, &point);

        if self.context_current.text_char_extra > 0 {
            styles.push(format!(
                "letter-spacing: {}px;",
                self.context_current.text_char_extra,
            ));
        }

        if self.context_current.text_break_count > 0
            && self.context_current.text_break_extra > 0
        {
            let word_spacing = f32::from(self.context_current.text_break_extra)
                / f32::from(self.context_current.text_break_count);
            styles.push(format!("word-spacing: {word_spacing}px;"));
        }

        let text = text.set("style", styles.join(""));

        // Draw background rectangle for OPAQUE text mode
        if self.context_current.bk_mode == MixMode::OPAQUE {
            let bg_color =
                css_color_from_color_ref(&self.context_current.text_bk_color);
            let abs_height = f32::from(font_height.abs());
            let half_height = abs_height / 2.0;
            let text_width =
                f32::from(i16::try_from(text_content.width()).unwrap_or(1));
            let estimated_width = half_height * text_width;
            let rect_y = f32::from(point.y) - abs_height;

            let bg_rect = Node::new("rect")
                .set("x", point.x)
                .set("y", rect_y)
                .set("width", estimated_width)
                .set("height", abs_height)
                .set("fill", bg_color)
                .set("stroke", "none");

            // Wrap background rect and text in a group so
            // that only the group receives the element id
            let group = Node::new("g").add(bg_rect).add(text);
            self.push_element(record_number, group)?;
        } else {
            self.push_element(record_number, text)?;
        }

        Ok(self)
    }

    // .
    // .
    // Functions to handle Object Record
    // .
    // .
    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn create_brush_indirect(
        mut self,
        record_number: usize,
        record: META_CREATEBRUSHINDIRECT,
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
        record: META_CREATEFONTINDIRECT,
    ) -> Result<Self, PlayError> {
        self.object_table.push(GraphicsObject::Font(record.font));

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
        record: META_CREATEPALETTE,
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
        record: META_CREATEPATTERNBRUSH,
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
        record: META_CREATEPENINDIRECT,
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
        record: META_CREATEREGION,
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
        record: META_DELETEOBJECT,
    ) -> Result<Self, PlayError> {
        self.object_table.delete(record.object_index as usize);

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
        record: META_DIBCREATEPATTERNBRUSH,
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
    fn select_clip_region(
        mut self,
        record_number: usize,
        record: META_SELECTCLIPREGION,
    ) -> Result<Self, PlayError> {
        let object = self.object_table.get(record.region as usize);

        if let GraphicsObject::Region(region) = object {
            let rect = &region.bounding_rectangle;
            let id = format!("clip{record_number}");
            let clip = Node::new("clipPath");
            let rect_node = Node::new("rect")
                .set("x", rect.left)
                .set("y", rect.top)
                .set("width", rect.right - rect.left)
                .set("height", rect.bottom - rect.top);
            self.set_clip_path(id, clip.add(rect_node))?;
        } else {
            self.current_clip_id = None;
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
        record: META_SELECTOBJECT,
    ) -> Result<Self, PlayError> {
        let object = self.object_table.get(record.object_index as usize);

        match object {
            GraphicsObject::Brush(v) => {
                self.object_selected.set_brush(v.clone());
            }
            GraphicsObject::Font(v) => {
                self.object_selected.set_font(v.clone());
            }
            GraphicsObject::Pen(v) => {
                self.object_selected.set_pen(v.clone());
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
        record: META_SELECTPALETTE,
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

    // .
    // .
    // Functions to handle State Record
    // .
    // .
    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn animate_palette(
        mut self,
        record_number: usize,
        record: META_ANIMATEPALETTE,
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
    fn exclude_clip_rect(
        mut self,
        record_number: usize,
        record: META_EXCLUDECLIPRECT,
    ) -> Result<Self, PlayError> {
        // Convert logical coordinates to SVG coordinates so
        // clipping matches rendered elements. Use
        // point_s_to_absolute_point directly to avoid
        // expanding the viewBox for non-drawing geometry.
        let to_abs = |x, y| {
            self.context_current.point_s_to_absolute_point(&PointS { x, y })
        };
        let tl = to_abs(record.left, record.top);
        let tr = to_abs(record.right, record.top);
        let br = to_abs(record.right, record.bottom);
        let bl = to_abs(record.left, record.bottom);

        // Build a clip path that punches the excluded rect as
        // a hole using the even-odd fill rule
        let id = format!("clip_excl{record_number}");
        let path_data = format!(
            "M-32768,-32768 H32767 V32767 H-32768 Z M{},{} L{},{} L{},{} \
             L{},{} Z",
            tl.x, tl.y, tr.x, tr.y, br.x, br.y, bl.x, bl.y,
        );
        let path =
            Node::new("path").set("d", path_data).set("clip-rule", "evenodd");
        self.set_clip_path(id, Node::new("clipPath").add(path))?;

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

        self.context_current.clipping_region(Rect { left, top, right, bottom });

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
        record: META_MOVETO,
    ) -> Result<Self, PlayError> {
        let point = self.convert_point(record.x, record.y);
        self.context_current.drawing_position(point);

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
        record: META_OFFSETCLIPRGN,
    ) -> Result<Self, PlayError> {
        if let Some(ref mut region) = self.context_current.clipping_region {
            region.left = region.left.saturating_add(record.x_offset);
            region.right = region.right.saturating_add(record.x_offset);
            region.top = region.top.saturating_add(record.y_offset);
            region.bottom = region.bottom.saturating_add(record.y_offset);

            // Copy values before conversion to avoid borrow
            // conflict with self.context_current
            let (left, top, right, bottom) =
                (region.left, region.top, region.right, region.bottom);

            // Convert logical coordinates to SVG coordinates
            // so clipping matches rendered elements. Use
            // point_s_to_absolute_point directly to avoid
            // expanding the viewBox for non-drawing geometry.
            let tl = self
                .context_current
                .point_s_to_absolute_point(&PointS { x: left, y: top });
            let br = self
                .context_current
                .point_s_to_absolute_point(&PointS { x: right, y: bottom });

            let x = tl.x.min(br.x);
            let y = tl.y.min(br.y);
            let width = (br.x - tl.x).abs();
            let height = (br.y - tl.y).abs();

            let id = format!("clip{record_number}");
            let rect = Node::new("rect")
                .set("x", x)
                .set("y", y)
                .set("width", width)
                .set("height", height);
            self.set_clip_path(id, Node::new("clipPath").add(rect))?;
        }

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
        record: META_OFFSETVIEWPORTORG,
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
        record: META_OFFSETWINDOWORG,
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
    fn realize_palette(
        mut self,
        record_number: usize,
        record: META_REALIZEPALETTE,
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
    fn resize_palette(
        mut self,
        record_number: usize,
        record: META_RESIZEPALETTE,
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
        record: META_RESTOREDC,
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

        if let Some(saved) = index.and_then(|idx| {
            self.context_stack.truncate(idx + 1);
            self.context_stack.pop()
        }) {
            // viewBox tracking values are not subject to save/restore
            // (preserve the visible bounds of already-rendered elements)
            let window_min_x = self.context_current.window.min_x;
            let window_min_y = self.context_current.window.min_y;
            let window_max_x = self.context_current.window.x;
            let window_max_y = self.context_current.window.y;

            self.context_current = saved;
            self.context_current.window.min_x =
                window_min_x.min(self.context_current.window.min_x);
            self.context_current.window.min_y =
                window_min_y.min(self.context_current.window.min_y);
            self.context_current.window.x =
                window_max_x.max(self.context_current.window.x);
            self.context_current.window.y =
                window_max_y.max(self.context_current.window.y);
        }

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
        record: META_SAVEDC,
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
        record: META_SCALEVIEWPORTEXT,
    ) -> Result<Self, PlayError> {
        if record.x_denom == 0 || record.y_denom == 0 {
            return Err(PlayError::InvalidRecord {
                cause: format!(
                    "META_SCALEVIEWPORTEXT has zero denominator: x_denom={}, \
                     y_denom={}",
                    record.x_denom, record.y_denom,
                ),
            });
        }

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
        record: META_SCALEWINDOWEXT,
    ) -> Result<Self, PlayError> {
        if record.x_denom == 0 || record.y_denom == 0 {
            return Err(PlayError::InvalidRecord {
                cause: format!(
                    "META_SCALEWINDOWEXT has zero denominator: x_denom={}, \
                     y_denom={}",
                    record.x_denom, record.y_denom,
                ),
            });
        }

        let scale_x = (self.context_current.window.scale_x
            * f32::from(record.x_num))
            / f32::from(record.x_denom);
        let scale_y = (self.context_current.window.scale_y
            * f32::from(record.y_num))
            / f32::from(record.y_denom);

        self.context_current.window_scale(scale_x, scale_y);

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
        record: META_SETBKCOLOR,
    ) -> Result<Self, PlayError> {
        self.context_current.text_bk_color(record.color_ref);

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
        record: META_SETBKMODE,
    ) -> Result<Self, PlayError> {
        self.context_current.bk_mode(record.bk_mode);

        Ok(self)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn set_layout(
        mut self,
        record_number: usize,
        record: META_SETLAYOUT,
    ) -> Result<Self, PlayError> {
        self.context_current.layout(record.layout);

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
        record: META_SETMAPMODE,
    ) -> Result<Self, PlayError> {
        self.context_current.map_mode(record.map_mode);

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
        record: META_SETMAPPERFLAGS,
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
        record: META_SETPALENTRIES,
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
    fn set_polyfill_mode(
        mut self,
        record_number: usize,
        record: META_SETPOLYFILLMODE,
    ) -> Result<Self, PlayError> {
        self.context_current.poly_fill_mode(record.poly_fill_mode);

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
        record: META_SETRELABS,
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
    fn set_raster_operation(
        mut self,
        record_number: usize,
        record: META_SETROP2,
    ) -> Result<Self, PlayError> {
        self.context_current.draw_mode(record.draw_mode);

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
        record: META_SETSTRETCHBLTMODE,
    ) -> Result<Self, PlayError> {
        self.context_current.stretch_mode(record.stretch_mode);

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
        record: META_SETTEXTALIGN,
    ) -> Result<Self, PlayError> {
        let update_cp = record.text_alignment_mode
            & (TextAlignmentMode::TA_UPDATECP as u16)
            == TextAlignmentMode::TA_UPDATECP as u16;
        let align_horizontal =
            [TextAlignmentMode::TA_CENTER, TextAlignmentMode::TA_RIGHT]
                .into_iter()
                .find(|a| record.text_alignment_mode & (*a as u16) == *a as u16)
                .unwrap_or(TextAlignmentMode::TA_LEFT);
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
        let align_vertical =
            if (record.text_alignment_mode & ta_baseline) == ta_baseline {
                VerticalTextAlignmentMode::VTA_BASELINE
            } else if (record.text_alignment_mode & ta_bottom) == ta_bottom {
                VerticalTextAlignmentMode::VTA_BOTTOM
            } else {
                VerticalTextAlignmentMode::VTA_TOP
            };

        self.context_current.text_align_update_cp(update_cp);
        self.context_current.text_align_horizontal(align_horizontal);
        self.context_current.text_align_vertical(align_vertical);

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
        record: META_SETTEXTCHAREXTRA,
    ) -> Result<Self, PlayError> {
        self.context_current.text_char_extra(record.char_extra);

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
        record: META_SETTEXTCOLOR,
    ) -> Result<Self, PlayError> {
        self.context_current.text_color(record.color_ref);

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
        record: META_SETTEXTJUSTIFICATION,
    ) -> Result<Self, PlayError> {
        self.context_current
            .text_justification(record.break_count, record.break_extra);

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
        record: META_SETVIEWPORTEXT,
    ) -> Result<Self, PlayError> {
        self.context_current.viewport_ext(record.x, record.y);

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
        record: META_SETVIEWPORTORG,
    ) -> Result<Self, PlayError> {
        self.context_current.viewport_origin(record.x, record.y);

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
        record: META_SETWINDOWEXT,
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

        self.context_current.window_ext(record.x, record.y);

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
        record: META_SETWINDOWORG,
    ) -> Result<Self, PlayError> {
        self.context_current.window_origin(record.x, record.y);

        Ok(self)
    }

    // .
    // .
    // Functions to handle Escape Record
    // .
    // .

    #[cfg_attr(feature = "tracing", tracing::instrument(
        level = tracing::Level::TRACE,
        skip(self),
        err(level = tracing::Level::ERROR, Display),
    ))]
    fn escape(
        self,
        record_number: usize,
        record: META_ESCAPE,
    ) -> Result<Self, PlayError> {
        Ok(self)
    }
}
