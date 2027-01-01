use crate::{
    converter::svg::util::round_to_hundredths,
    imports::*,
    parser::{
        BinaryRasterOperation, ColorRef, PointS, PolyFillMode, Rect,
        StretchMode, VerticalTextAlignmentMode,
    },
};

/// The clipping region. Its rectangles are in SVG units, because changing the
/// mapping does not move a region that has been set.
#[derive(Clone, Debug, Default)]
pub struct Clip {
    /// The `clipPath` that was defined for the latest excluded rectangle, and
    /// that rectangle.
    pub exclusion: Option<(String, Rect)>,
    /// The `clipPath` of the whole region.
    pub id: Option<String>,
    /// What the region is limited to, apart from excluded rectangles.
    pub rect: Option<Rect>,
}

impl Clip {
    fn contains(outer: &Rect, inner: &Rect) -> bool {
        outer.left <= inner.left
            && outer.top <= inner.top
            && inner.right <= outer.right
            && inner.bottom <= outer.bottom
    }

    /// Returns what `rect` and the limit of the region have in common. It has
    /// no width or height if that is nothing.
    pub fn intersection(&self, rect: Rect) -> Rect {
        let Some(ref limit) = self.rect else {
            return rect;
        };

        let left = limit.left.max(rect.left);
        let top = limit.top.max(rect.top);

        Rect {
            left,
            top,
            right: limit.right.min(rect.right).max(left),
            bottom: limit.bottom.min(rect.bottom).max(top),
        }
    }

    /// Returns whether the latest excluded rectangle covers `rect`.
    pub fn is_excluded(&self, rect: &Rect) -> bool {
        self.exclusion
            .as_ref()
            .is_some_and(|(_, excluded)| Self::contains(excluded, rect))
    }
}

#[derive(Clone, Debug)]
pub struct DeviceContext {
    pub bk_mode: crate::parser::MixMode,
    pub clip: Clip,
    draw_mode: Option<BinaryRasterOperation>,
    pub drawing_position: PointS,
    pub object_selected: crate::converter::SelectedGraphicsObject,
    poly_fill_mode: PolyFillMode,
    stretch_mode: StretchMode,
    pub text_align_horizontal: crate::parser::TextAlignmentMode,
    pub text_align_update_cp: bool,
    text_align_vertical: VerticalTextAlignmentMode,
    pub text_bk_color: ColorRef,
    /// Number of break characters in the line
    text_break_count: u16,
    /// Total extra space in logical units to distribute
    /// across break characters
    text_break_extra: u16,
    /// Extra inter-character spacing in logical units
    text_char_extra: u16,
    text_color: ColorRef,
    pub window: Window,
}

impl Default for DeviceContext {
    fn default() -> Self {
        Self {
            bk_mode: crate::parser::MixMode::TRANSPARENT,
            clip: Clip::default(),
            draw_mode: None,
            drawing_position: PointS { x: 0, y: 0 },
            object_selected: crate::converter::SelectedGraphicsObject::default(
            ),
            poly_fill_mode: PolyFillMode::ALTERNATE,
            stretch_mode: StretchMode::BLACKONWHITE,
            text_align_horizontal: crate::parser::TextAlignmentMode::TA_LEFT,
            text_align_update_cp: false,
            // Per MS-WMF 2.3.5.24, the default text alignment is
            // TA_TOP | TA_LEFT when META_SETTEXTALIGN has not been
            // emitted, so the reference y points to the top edge of
            // the bounding box.
            text_align_vertical: VerticalTextAlignmentMode::VTA_TOP,
            text_bk_color: ColorRef::white(),
            text_break_count: 0,
            text_break_extra: 0,
            text_char_extra: 0,
            text_color: ColorRef::black(),
            window: Window::new(),
        }
    }
}

impl DeviceContext {
    pub fn extend_window(&mut self, p: &PointS) {
        self.window.min_x = self.window.min_x.min(p.x);
        self.window.min_y = self.window.min_y.min(p.y);

        if self.window.max_x < p.x {
            self.window.max_x = p.x;
        }

        if self.window.max_y < p.y {
            self.window.max_y = p.y;
        }
    }

    pub fn offset_viewport_origin(&mut self, x: i16, y: i16) {
        self.window.offset_viewport_origin(x, y);
    }

    pub fn offset_window_origin(&mut self, x: i16, y: i16) {
        self.window.offset_origin(x, y);
    }

    pub fn scale_viewport_ext(
        &mut self,
        x_num: i16,
        x_denom: i16,
        y_num: i16,
        y_denom: i16,
    ) {
        self.window.scale_viewport_ext(
            f32::from(x_num),
            f32::from(x_denom),
            f32::from(y_num),
            f32::from(y_denom),
        );
    }

    pub fn set_bk_mode(&mut self, bk_mode: crate::parser::MixMode) {
        self.bk_mode = bk_mode;
    }

    pub fn set_draw_mode(&mut self, draw_mode: BinaryRasterOperation) {
        self.draw_mode = draw_mode.into();
    }

    pub fn set_drawing_position(&mut self, drawing_position: PointS) {
        self.drawing_position = drawing_position;
    }

    pub fn set_map_mode(&mut self, map_mode: crate::parser::MapMode) {
        self.window.map_mode = map_mode;
    }

    pub fn set_poly_fill_mode(&mut self, poly_fill_mode: PolyFillMode) {
        self.poly_fill_mode = poly_fill_mode;
    }

    pub fn set_stretch_mode(&mut self, stretch_mode: StretchMode) {
        self.stretch_mode = stretch_mode;
    }

    pub fn set_text_align_horizontal(
        &mut self,
        text_align_horizontal: crate::parser::TextAlignmentMode,
    ) {
        self.text_align_horizontal = text_align_horizontal;
    }

    pub fn set_text_align_update_cp(&mut self, text_align_update_cp: bool) {
        self.text_align_update_cp = text_align_update_cp;
    }

    pub fn set_text_align_vertical(
        &mut self,
        text_align_vertical: VerticalTextAlignmentMode,
    ) {
        self.text_align_vertical = text_align_vertical;
    }

    pub fn set_text_bk_color(&mut self, text_bk_color: ColorRef) {
        self.text_bk_color = text_bk_color;
    }

    pub fn set_text_char_extra(&mut self, char_extra: u16) {
        self.text_char_extra = char_extra;
    }

    pub fn set_text_color(&mut self, text_color: ColorRef) {
        self.text_color = text_color;
    }

    pub fn set_text_justification(
        &mut self,
        break_count: u16,
        break_extra: u16,
    ) {
        self.text_break_count = break_count;
        self.text_break_extra = break_extra;
    }

    pub fn set_viewport_ext(&mut self, x: i16, y: i16) {
        self.window.set_viewport_ext(x, y);
    }

    pub fn set_viewport_origin(&mut self, x: i16, y: i16) {
        self.window.set_viewport_origin(x, y);
    }

    pub fn set_window_ext(&mut self, x: f32, y: f32) {
        self.window.set_ext(x, y);
    }

    pub fn set_window_origin(&mut self, x: i16, y: i16) {
        self.window.set_origin(x, y);
    }

    pub fn set_window_scale(&mut self, x: f32, y: f32) {
        self.window.set_scale(x, y);
    }
}

impl DeviceContext {
    /// Returns how far below the reference point of a text its alphabetic
    /// baseline is, for a font of `font_size`.
    ///
    /// `dominant-baseline` is unreliable across SVG renderers; many
    /// fall back to `auto` (alphabetic) regardless of the requested
    /// value, which then offsets the text vertically. Moving the text
    /// to the baseline and emitting no `dominant-baseline`
    /// attribute keeps placement consistent across renderers.
    pub fn baseline_offset(
        &self,
        font_size: f32,
        charset: crate::parser::CharacterSet,
    ) -> f32 {
        let (ascent_ratio, descent_ratio) = Self::font_metrics(charset);

        match self.text_align_vertical {
            // The reference point is on the top edge → down by ascent.
            VerticalTextAlignmentMode::VTA_TOP => font_size * ascent_ratio,
            // The reference point is on the bottom edge → up by descent.
            VerticalTextAlignmentMode::VTA_BOTTOM => -font_size * descent_ratio,
            // VTA_BASELINE: it already is on the baseline.
            _ => 0.0,
        }
    }

    /// Returns the colors that brushes and bitmaps can refer to.
    pub fn context_colors(&self) -> crate::converter::ContextColors {
        let is_opaque = self.bk_mode == crate::parser::MixMode::OPAQUE;

        crate::converter::ContextColors {
            background: self.text_bk_color.clone(),
            hatch_background: is_opaque.then(|| self.text_bk_color.clone()),
            palette: self.object_selected.palette.clone(),
            text: self.text_color.clone(),
        }
    }

    /// Returns the ascent and the descent as fractions of the em.
    ///
    /// They differ by script, so the charset selects the ratio:
    /// Latin/European (ANSI etc.) uses ascent ≈ 0.8em and descent
    /// ≈ 0.2em; CJK (Shift-JIS, Big5, GB2312, Hangul, Johab) glyphs
    /// fill nearly the whole em above the baseline, so ascent ≈ 1.0em
    /// and descent ≈ 0em.
    ///
    /// Real metrics depend on the font, which the WMF stream does
    /// not embed; these averages are accurate enough to keep text
    /// inside its WMF bounding rectangle for both scripts.
    pub fn font_metrics(charset: crate::parser::CharacterSet) -> (f32, f32) {
        match charset {
            crate::parser::CharacterSet::SHIFTJIS_CHARSET
            | crate::parser::CharacterSet::HANGUL_CHARSET
            | crate::parser::CharacterSet::JOHAB_CHARSET
            | crate::parser::CharacterSet::GB2312_CHARSET
            | crate::parser::CharacterSet::CHINESEBIG5_CHARSET => (1.0, 0.0),
            _ => (0.8, 0.2),
        }
    }

    pub fn point_s_to_absolute_point(&self, point: &PointS) -> PointS {
        // Widen to f32 before subtraction to avoid i16
        // overflow. i16 values fit in f32 without precision
        // loss.
        let lx = f32::from(point.x) - f32::from(self.window.origin_x);
        let ly = f32::from(point.y) - f32::from(self.window.origin_y);
        let (dx, dy) = self.window.logical_to_device(lx, ly);

        // Round to nearest integer instead of truncating to
        // avoid a consistent bias toward negative coordinates.
        PointS { x: dx.round() as i16, y: dy.round() as i16 }
    }

    pub fn poly_fill_rule(&self) -> &'static str {
        match self.poly_fill_mode {
            PolyFillMode::ALTERNATE => "evenodd",
            PolyFillMode::WINDING => "nonzero",
        }
    }

    /// Returns `rect`, given in logical coordinates, in SVG units. Unlike the
    /// coordinates of what is drawn, those of a clip do not extend the window.
    pub fn rect_to_absolute_rect(&self, rect: &Rect) -> Rect {
        let p1 = self
            .point_s_to_absolute_point(&PointS { x: rect.left, y: rect.top });
        let p2 = self.point_s_to_absolute_point(&PointS {
            x: rect.right,
            y: rect.bottom,
        });

        // The axes may be inverted.
        Rect {
            left: p1.x.min(p2.x),
            top: p1.y.min(p2.y),
            right: p1.x.max(p2.x),
            bottom: p1.y.max(p2.y),
        }
    }

    /// Returns the size of a logical unit on each axis in SVG units.
    pub fn scale(&self) -> (f32, f32) {
        // A window that was scaled by zero has no usable size.
        let usable = |scale: f32| if scale.is_finite() { scale } else { 1.0 };
        let (origin_x, origin_y) = self.window.logical_to_device(0.0, 0.0);
        let (x, y) = self.window.logical_to_device(1.0, 1.0);

        (usable((x - origin_x).abs()), usable((y - origin_y).abs()))
    }

    pub fn text_anchor(&self) -> &'static str {
        match self.text_align_horizontal {
            crate::parser::TextAlignmentMode::TA_CENTER => "middle",
            crate::parser::TextAlignmentMode::TA_RIGHT => "end",
            _ => "start",
        }
    }

    pub fn text_color_as_css_color(&self) -> String {
        crate::converter::svg::util::css_color_from_color_ref(&self.text_color)
    }

    /// Returns the styles for the space between characters and words.
    pub fn text_spacing_styles(&self) -> Vec<String> {
        let (scale, _) = self.scale();
        let mut styles = Vec::with_capacity(2);

        if self.text_char_extra > 0 {
            let letter_spacing =
                round_to_hundredths(f32::from(self.text_char_extra) * scale);
            styles.push(format!("letter-spacing: {letter_spacing}px;"));
        }

        if self.text_break_count > 0 && self.text_break_extra > 0 {
            let word_spacing = round_to_hundredths(
                f32::from(self.text_break_extra) * scale
                    / f32::from(self.text_break_count),
            );
            styles.push(format!("word-spacing: {word_spacing}px;"));
        }

        styles
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub max_x: i16,
    pub max_y: i16,
    origin_x: i16,
    origin_y: i16,
    pub scale_x: f32,
    pub scale_y: f32,
    /// Minimum rendered coordinates for viewBox expansion
    pub min_x: i16,
    pub min_y: i16,
    /// Flip the axis when the extent is negative
    /// (in WMF, a negative extent reverses the axis direction)
    flip_x: bool,
    flip_y: bool,
    /// Current window extent (set by META_SETWINDOWEXT)
    pub current_ext_x: f32,
    pub current_ext_y: f32,
    /// Viewport origin
    viewport_origin_x: f32,
    viewport_origin_y: f32,
    /// Viewport extent (None = not explicitly set)
    pub viewport_ext_x: Option<f32>,
    pub viewport_ext_y: Option<f32>,
    /// Whether the file has set an extent, which then tells what is visible
    pub has_extent: bool,
    /// Current mapping mode
    map_mode: crate::parser::MapMode,
}

impl Window {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Default for Window {
    fn default() -> Self {
        Self {
            max_x: 0,
            max_y: 0,
            origin_x: 0,
            origin_y: 0,
            scale_x: 1.0,
            scale_y: 1.0,
            min_x: 0,
            min_y: 0,
            flip_x: false,
            flip_y: false,
            current_ext_x: 1.0,
            current_ext_y: 1.0,
            viewport_origin_x: 0.0,
            viewport_origin_y: 0.0,
            viewport_ext_x: None,
            viewport_ext_y: None,
            has_extent: false,
            map_mode: crate::parser::MapMode::MM_TEXT,
        }
    }
}

impl Window {
    pub fn as_view_box(&self) -> (i32, i32, i32, i32) {
        let min_x = i32::from(self.min_x).min(0);
        let min_y = i32::from(self.min_y).min(0);
        let max_x = i32::from(self.max_x);
        let max_y = i32::from(self.max_y);

        (min_x, min_y, max_x - min_x, max_y - min_y)
    }

    /// Returns whether the current mapping mode is a fixed mode
    /// (MM_LOMETRIC through MM_TWIPS). In fixed modes,
    /// META_SETWINDOWEXT / META_SETVIEWPORTEXT do not affect
    /// coordinate conversion.
    fn is_fixed_map_mode(&self) -> bool {
        matches!(
            self.map_mode,
            crate::parser::MapMode::MM_LOMETRIC
                | crate::parser::MapMode::MM_HIMETRIC
                | crate::parser::MapMode::MM_LOENGLISH
                | crate::parser::MapMode::MM_HIENGLISH
                | crate::parser::MapMode::MM_TWIPS
        )
    }

    /// Convert logical coordinates to device coordinates.
    /// The conversion method varies depending on the MapMode.
    fn logical_to_device(&self, lx: f32, ly: f32) -> (f32, f32) {
        // Fixed mapping modes (MM_LOMETRIC through MM_TWIPS):
        // positive Y points up in logical space, so flip it to
        // match SVG coordinate system (positive Y points down).
        // No scaling by window/viewport extent.
        if self.is_fixed_map_mode() {
            let dx = lx + self.viewport_origin_x;
            let dy = -ly + self.viewport_origin_y;
            return (dx, dy);
        }

        let (dx, dy) = match (self.viewport_ext_x, self.viewport_ext_y) {
            (Some(vp_ext_x), Some(vp_ext_y)) => {
                // When viewport extent is set, apply the WMF
                // formula: Dx = Lx * VEx / WEx
                let rx = Self::viewport_ratio(
                    vp_ext_x,
                    self.current_ext_x * self.scale_x,
                );
                let ry = Self::viewport_ratio(
                    vp_ext_y,
                    self.current_ext_y * self.scale_y,
                );

                // MM_ISOTROPIC: preserve aspect ratio by applying
                // the smaller absolute scale to both axes. The
                // direction (sign) of each axis is preserved.
                if self.map_mode == crate::parser::MapMode::MM_ISOTROPIC {
                    let abs_min = rx.abs().min(ry.abs());
                    (lx * abs_min.copysign(rx), ly * abs_min.copysign(ry))
                } else {
                    (lx * rx, ly * ry)
                }
            }
            _ => (lx / self.scale_x, ly / self.scale_y),
        };

        let dx = if self.flip_x { -dx } else { dx } + self.viewport_origin_x;
        let dy = if self.flip_y { -dy } else { dy } + self.viewport_origin_y;

        (dx, dy)
    }

    /// Returns what decides about the conversion of coordinates, without the
    /// bounds of what has been drawn.
    pub fn mapping(&self) -> Self {
        Self {
            max_x: 0,
            max_y: 0,
            min_x: 0,
            min_y: 0,
            has_extent: false,
            ..self.clone()
        }
    }

    fn offset_origin(&mut self, x: i16, y: i16) {
        self.origin_x = self.origin_x.saturating_add(x);
        self.origin_y = self.origin_y.saturating_add(y);
    }

    fn offset_viewport_origin(&mut self, x: i16, y: i16) {
        self.viewport_origin_x += f32::from(x);
        self.viewport_origin_y += f32::from(y);
    }

    fn scale_viewport_ext(
        &mut self,
        x_num: f32,
        x_denom: f32,
        y_num: f32,
        y_denom: f32,
    ) {
        if self.is_fixed_map_mode() {
            return;
        }

        if let Some(ref mut ext_x) = self.viewport_ext_x {
            *ext_x = *ext_x * x_num / x_denom;
        }

        if let Some(ref mut ext_y) = self.viewport_ext_y {
            *ext_y = *ext_y * y_num / y_denom;
        }
    }

    /// The bounding box of a placeable metafile can be larger than an i16.
    fn set_ext(&mut self, x: f32, y: f32) {
        // In fixed mapping modes, window extent does not affect
        // coordinate conversion (per MS-WMF spec). ViewBox
        // tracking is delegated to extend_window.
        if self.is_fixed_map_mode() {
            return;
        }

        self.has_extent = true;
        self.flip_x = x < 0.0;
        self.flip_y = y < 0.0;

        let mag_x = x.abs();
        let mag_y = y.abs();

        // Preserve any previously tracked larger extents to
        // avoid shrinking the viewBox and clipping already
        // rendered content.
        self.max_x = self.max_x.max(mag_x as i16);
        self.max_y = self.max_y.max(mag_y as i16);

        self.current_ext_x = mag_x;
        self.current_ext_y = mag_y;

        // META_SETWINDOWEXT sets an absolute extent, so reset
        // the scale accumulated by META_SCALEWINDOWEXT
        self.scale_x = 1.0;
        self.scale_y = 1.0;
    }

    fn set_origin(&mut self, origin_x: i16, origin_y: i16) {
        self.origin_x = origin_x;
        self.origin_y = origin_y;
    }

    fn set_scale(&mut self, scale_x: f32, scale_y: f32) {
        if self.is_fixed_map_mode() {
            return;
        }

        self.scale_x = scale_x;
        self.scale_y = scale_y;
    }

    fn set_viewport_ext(&mut self, x: i16, y: i16) {
        if self.is_fixed_map_mode() {
            return;
        }

        self.viewport_ext_x = Some(f32::from(x));
        self.viewport_ext_y = Some(f32::from(y));
    }

    fn set_viewport_origin(&mut self, x: i16, y: i16) {
        self.viewport_origin_x = f32::from(x);
        self.viewport_origin_y = f32::from(y);
    }

    /// Returns the factor from the window to the viewport on one axis. A window
    /// without an extent is not scaled.
    fn viewport_ratio(viewport_ext: f32, window_ext: f32) -> f32 {
        if window_ext.abs() > f32::EPSILON {
            viewport_ext / window_ext
        } else {
            1.0
        }
    }
}
