// cspell:ignore hypot

use crate::{
    converter::svg::node::Data,
    parser::{PointS, Rect},
};

/// An ellipse in SVG units.
#[derive(Clone, Debug)]
pub struct Ellipse {
    pub center_x: f32,
    pub center_y: f32,
    pub rx: f32,
    pub ry: f32,
}

impl From<&Rect> for Ellipse {
    /// Returns the ellipse that is bounded by `v`, given in SVG units.
    fn from(v: &Rect) -> Self {
        let (left, right) = (f32::from(v.left), f32::from(v.right));
        let (top, bottom) = (f32::from(v.top), f32::from(v.bottom));

        Self {
            center_x: f32::midpoint(left, right),
            center_y: f32::midpoint(top, bottom),
            rx: (right - left).abs() / 2.0,
            ry: (bottom - top).abs() / 2.0,
        }
    }
}

impl Ellipse {
    /// Returns the direction of `point` from the center, as a point of the
    /// unit circle that the ellipse is a stretched form of.
    fn direction_to(&self, point: &PointS) -> (f32, f32) {
        let x = (f32::from(point.x) - self.center_x) / self.rx;
        let y = (f32::from(point.y) - self.center_y) / self.ry;
        let length = x.hypot(y);

        // The center itself has no direction.
        if length > 0.0 { (x / length, y / length) } else { (1.0, 0.0) }
    }

    /// Returns whether the ellipse has no area.
    pub fn is_degenerate(&self) -> bool {
        self.rx == 0.0 || self.ry == 0.0
    }

    /// Returns the point of the ellipse in `direction`.
    fn point_at(&self, direction: (f32, f32)) -> (f32, f32) {
        (
            Self::rounded(self.center_x + self.rx * direction.0),
            Self::rounded(self.center_y + self.ry * direction.1),
        )
    }

    /// Rounds to hundredths, to keep the SVG small.
    fn rounded(value: f32) -> f32 {
        // Adding zero turns -0 into 0.
        (value * 100.0).round() / 100.0 + 0.0
    }
}

/// A part of an ellipse, which runs counterclockwise from one direction to
/// another. If both are the same, it is the whole ellipse.
#[derive(Clone, Debug)]
pub struct EllipticalArc {
    ellipse: Ellipse,
    end: (f32, f32),
    start: (f32, f32),
}

impl EllipticalArc {
    /// Creates the arc between the lines from the center of `ellipse` through
    /// `start` and `end`, which do not have to be on the ellipse. `ellipse`
    /// must not be degenerate.
    pub fn new(ellipse: Ellipse, start: &PointS, end: &PointS) -> Self {
        Self {
            end: ellipse.direction_to(end),
            start: ellipse.direction_to(start),
            ellipse,
        }
    }
}

impl EllipticalArc {
    /// Returns the smallest rectangle of whole coordinates around the arc.
    pub fn bounds(&self) -> Rect {
        let extremes = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)]
            .into_iter()
            .filter(|direction| self.contains(*direction))
            .chain([self.end]);
        let (x, y) = self.ellipse.point_at(self.start);
        let (mut left, mut top, mut right, mut bottom) = (x, y, x, y);

        for direction in extremes {
            let (x, y) = self.ellipse.point_at(direction);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }

        Rect {
            left: left.floor() as i16,
            top: top.floor() as i16,
            right: right.ceil() as i16,
            bottom: bottom.ceil() as i16,
        }
    }

    fn contains(&self, direction: (f32, f32)) -> bool {
        if self.is_whole() {
            return true;
        }

        if self.is_large() {
            // Not in the rest of the ellipse, which is less than a half.
            Self::cross(self.end, direction) >= 0.0
                || Self::cross(direction, self.start) >= 0.0
        } else {
            Self::cross(self.start, direction) <= 0.0
                && Self::cross(direction, self.end) <= 0.0
        }
    }

    /// Is negative if `b` is less than half a turn counterclockwise from `a`.
    /// The y-axis points down.
    fn cross(a: (f32, f32), b: (f32, f32)) -> f32 {
        a.0 * b.1 - a.1 * b.0
    }

    pub fn ellipse(&self) -> &Ellipse {
        &self.ellipse
    }

    /// Returns whether the arc is more than half of the ellipse.
    fn is_large(&self) -> bool {
        Self::cross(self.start, self.end) > 0.0
    }

    fn is_whole(&self) -> bool {
        const TOLERANCE: f32 = 1e-6;

        let dot = self.start.0 * self.end.0 + self.start.1 * self.end.1;

        dot > 0.0 && Self::cross(self.start, self.end).abs() < TOLERANCE
    }

    /// Returns the path along the arc.
    pub fn outline(&self) -> Data {
        let Ellipse { rx, ry, .. } = self.ellipse;
        let (start_x, start_y) = self.ellipse.point_at(self.start);
        let (end_x, end_y) = self.ellipse.point_at(self.end);
        let data = Data::new().move_to(format_args!("{start_x} {start_y}"));

        if self.is_whole() {
            // SVG draws nothing if an arc ends where it starts.
            let (x, y) = self.ellipse.point_at((-self.start.0, -self.start.1));

            return data
                .elliptical_arc_to(format_args!("{rx} {ry} 0 0 0 {x} {y}"))
                .elliptical_arc_to(format_args!(
                    "{rx} {ry} 0 0 0 {start_x} {start_y}"
                ));
        }

        let large_arc = u8::from(self.is_large());

        data.elliptical_arc_to(format_args!(
            "{rx} {ry} 0 {large_arc} 0 {end_x} {end_y}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imports::*;

    /// The ellipse has the center (50, 40) and the radii 50 and 20.
    #[test]
    fn arcs_run_counterclockwise_between_two_directions() {
        const RIGHT: (i16, i16) = (100, 40);
        const TOP: (i16, i16) = (50, 20);
        const LEFT: (i16, i16) = (0, 40);
        const BOTTOM: (i16, i16) = (50, 60);

        for (desc, start, end, outline, bounds) in [
            ("Quarter", RIGHT, TOP, "M 100 40 A 50 20 0 0 0 50 20", [
                50, 20, 100, 40,
            ]),
            ("Three quarters", TOP, RIGHT, "M 50 20 A 50 20 0 1 0 100 40", [
                0, 20, 100, 60,
            ]),
            ("Upper half", RIGHT, LEFT, "M 100 40 A 50 20 0 0 0 0 40", [
                0, 20, 100, 40,
            ]),
            ("Lower half", LEFT, RIGHT, "M 0 40 A 50 20 0 0 0 100 40", [
                0, 40, 100, 60,
            ]),
            ("Left half", TOP, BOTTOM, "M 50 20 A 50 20 0 0 0 50 60", [
                0, 20, 50, 60,
            ]),
            (
                "Points outside of the ellipse",
                (32767, 40),
                (50, -32768),
                "M 100 40 A 50 20 0 0 0 50 20",
                [50, 20, 100, 40],
            ),
            (
                "Points inside of the ellipse",
                (51, 40),
                (50, 39),
                "M 100 40 A 50 20 0 0 0 50 20",
                [50, 20, 100, 40],
            ),
            (
                "Between the axes",
                (100, 20),
                (0, 20),
                "M 85.36 25.86 A 50 20 0 0 0 14.64 25.86",
                [14, 20, 86, 26],
            ),
            (
                "Same point",
                TOP,
                TOP,
                "M 50 20 A 50 20 0 0 0 50 60 A 50 20 0 0 0 50 20",
                [0, 20, 100, 60],
            ),
            (
                "Same direction",
                (57, 43),
                (71, 49),
                "M 84.12 54.62 A 50 20 0 0 0 15.88 25.38 A 50 20 0 0 0 84.12 \
                 54.62",
                [0, 20, 100, 60],
            ),
            ("Center", (50, 40), TOP, "M 100 40 A 50 20 0 0 0 50 20", [
                50, 20, 100, 40,
            ]),
        ] {
            let ellipse = Ellipse::from(&Rect {
                left: 0,
                top: 20,
                right: 100,
                bottom: 60,
            });
            let arc = EllipticalArc::new(
                ellipse,
                &PointS { x: start.0, y: start.1 },
                &PointS { x: end.0, y: end.1 },
            );
            let Rect { left, top, right, bottom } = arc.bounds();

            assert_eq!(String::from(arc.outline()), outline, "{desc}");
            assert_eq!([left, top, right, bottom], bounds, "{desc}");
        }
    }

    #[test]
    fn the_largest_rectangle_does_not_overflow() {
        let ellipse = Ellipse::from(&Rect {
            left: i16::MIN,
            top: i16::MIN,
            right: i16::MAX,
            bottom: i16::MAX,
        });

        assert_eq!((ellipse.rx, ellipse.ry), (32767.5, 32767.5));
        assert_eq!((ellipse.center_x, ellipse.center_y), (-0.5, -0.5));
    }
}
