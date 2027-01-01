use crate::{converter::svg::node::Node, imports::*, parser::PointS};

/// Where a bitmap or a brush is drawn, in SVG units.
#[derive(Clone, Debug)]
pub struct Destination {
    bounds: crate::parser::Rect,
    mirrored_x: bool,
    mirrored_y: bool,
}

impl Destination {
    /// Creates the destination between the corner of the bitmap where its
    /// first pixel goes and the opposite one.
    pub fn new(first: &PointS, last: &PointS) -> Self {
        Self {
            bounds: crate::parser::Rect {
                left: first.x.min(last.x),
                top: first.y.min(last.y),
                right: first.x.max(last.x),
                bottom: first.y.max(last.y),
            },
            mirrored_x: last.x < first.x,
            mirrored_y: last.y < first.y,
        }
    }
}

impl Destination {
    pub fn bounds(&self) -> &crate::parser::Rect {
        &self.bounds
    }

    /// Returns an element that shows `part` of the image at `url`, which has
    /// the given size in pixels.
    pub fn image(
        &self,
        url: String,
        (width, height): (i32, i32),
        part: Option<&SourcePart>,
    ) -> Node {
        // The size of a bitmap often has other proportions than its
        // destination, which SVG would keep.
        let stretched =
            |name| Node::new(name).set_string("preserveAspectRatio", "none");
        let image = stretched("image").set_string("href", url);
        let node = match part.filter(|part| part.is_cut_from(width, height)) {
            Some(part) => {
                let view_box = format!(
                    "{} {} {} {}",
                    part.x, part.y, part.width, part.height,
                );
                let cut = stretched("svg")
                    .set_rect(&self.bounds)
                    .set_string("viewBox", view_box)
                    .add(image.set("width", width).set("height", height));

                Node::new("g").add(cut)
            }
            None => image.set_rect(&self.bounds),
        };

        let mirrored_x =
            self.mirrored_x != part.is_some_and(|part| part.mirrored_x);
        let mirrored_y =
            self.mirrored_y != part.is_some_and(|part| part.mirrored_y);
        if !mirrored_x && !mirrored_y {
            return node;
        }

        let axis = |mirrored, low: i16, high: i16| {
            if mirrored {
                (-1, i32::from(low) + i32::from(high))
            } else {
                (1, 0)
            }
        };
        let crate::parser::Rect { left, top, right, bottom } = self.bounds;
        let (scale_x, x) = axis(mirrored_x, left, right);
        let (scale_y, y) = axis(mirrored_y, top, bottom);

        node.set_string(
            "transform",
            format!("matrix({scale_x} 0 0 {scale_y} {x} {y})"),
        )
    }

    /// Returns a rectangle that covers the destination.
    pub fn rect(&self) -> Node {
        Node::new("rect").set_rect(&self.bounds)
    }
}

/// The part of a bitmap that is drawn, in pixels from its upper left corner.
#[derive(Clone, Debug)]
pub struct SourcePart {
    height: i32,
    mirrored_x: bool,
    mirrored_y: bool,
    width: i32,
    x: i32,
    y: i32,
}

impl SourcePart {
    /// Creates the part that begins at (`x`, `y`). It is mirrored if its size
    /// is negative.
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            height: height.abs(),
            mirrored_x: width < 0,
            mirrored_y: height < 0,
            width: width.abs(),
            x: x.min(x + width),
            y: y.min(y + height),
        }
    }

    /// Like `new`, but `y` is counted upwards from the lower edge of a bitmap
    /// that is `bitmap_height` pixels high.
    pub fn from_lower_left(
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        bitmap_height: i32,
    ) -> Self {
        let part = Self::new(x, y, width, height);
        let y = bitmap_height.saturating_sub(part.y + part.height);

        Self { y, ..part }
    }
}

impl SourcePart {
    /// Returns whether this is less than a whole bitmap of the given size. What
    /// reaches beyond the bitmap is not a usable part.
    fn is_cut_from(&self, width: i32, height: i32) -> bool {
        self.width > 0
            && self.height > 0
            && self.is_within(width, height)
            && (self.width, self.height) != (width, height)
    }

    /// Returns whether a bitmap of the given size contains this part.
    pub fn is_within(&self, width: i32, height: i32) -> bool {
        // Not `self.y + self.height`, which an `i32` cannot hold for a part
        // below a bitmap whose height is `i32::MAX`.
        self.x >= 0
            && self.y >= 0
            && self.x <= width - self.width
            && self.y <= height - self.height
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHOLE: &str = r#"height="60" href="u" preserveAspectRatio="none""#;

    fn destination(x1: i16, y1: i16, x2: i16, y2: i16) -> Destination {
        Destination::new(&PointS { x: x1, y: y1 }, &PointS { x: x2, y: y2 })
    }

    #[test]
    fn images_are_mirrored_within_their_destination() {
        let mirrored = SourcePart::new(4, 2, -4, -2);

        for (desc, destination, part, transform) in [
            ("Upright", destination(10, 20, 50, 80), None, ""),
            (
                "Mirrored in x",
                destination(50, 20, 10, 80),
                None,
                r#" transform="matrix(-1 0 0 1 60 0)""#,
            ),
            (
                "Mirrored in y",
                destination(10, 80, 50, 20),
                None,
                r#" transform="matrix(1 0 0 -1 0 100)""#,
            ),
            (
                "Mirrored source",
                destination(10, 20, 50, 80),
                Some(&mirrored),
                r#" transform="matrix(-1 0 0 -1 60 100)""#,
            ),
            (
                "Mirrored twice",
                destination(50, 80, 10, 20),
                Some(&mirrored),
                "",
            ),
        ] {
            let image = destination.image("u".to_owned(), (4, 2), part);

            assert_eq!(
                image.to_string(),
                format!(
                    r#"<image {WHOLE}{transform} width="40" x="10" y="20"></image>"#
                ),
                "{desc}",
            );
        }
    }

    #[test]
    fn parts_end_within_the_largest_bitmap() {
        const MAX: i32 = i32::MAX;

        let corner = SourcePart::new(0, 0, 2, 2);

        for (x, y, is_within) in [
            (MAX - 2, MAX - 2, true),
            (MAX - 1, MAX - 2, false),
            (MAX, MAX - 2, false),
            (MAX - 2, MAX - 1, false),
            (MAX - 2, MAX, false),
        ] {
            let part = SourcePart { x, y, ..corner };

            assert_eq!(part.is_within(MAX, MAX), is_within, "{part:?}");
        }
    }

    #[test]
    fn parts_are_cut_out_of_the_bitmap() {
        for (desc, part, view_box) in [
            ("Corner", SourcePart::new(0, 0, 1, 1), Some("0 0 1 1")),
            (
                "Corner, counted from below",
                SourcePart::from_lower_left(0, 0, 1, 1, 2),
                Some("0 1 1 1"),
            ),
            ("Mirrored", SourcePart::new(3, 2, -2, -1), Some("1 1 2 1")),
            ("Whole", SourcePart::new(0, 0, 4, 2), None),
            ("Empty", SourcePart::new(1, 1, 0, 0), None),
            ("Without a width", SourcePart::new(1, 1, 0, 1), None),
            ("Without a height", SourcePart::new(1, 1, 1, 0), None),
            ("Beyond the right edge", SourcePart::new(3, 0, 2, 1), None),
            ("Beyond the upper edge", SourcePart::new(0, -1, 1, 2), None),
        ] {
            let image = destination(10, 20, 50, 80)
                .image("u".to_owned(), (4, 2), Some(&part))
                .to_string();
            let actual = image
                .split_once("viewBox=\"")
                .and_then(|(_, rest)| rest.split('"').next());
            // The image, and the element that cuts out the part.
            let stretched = if view_box.is_some() { 2 } else { 1 };

            assert_eq!(actual, view_box, "{desc}: {image}");
            assert_eq!(
                image.matches(r#"preserveAspectRatio="none""#).count(),
                stretched,
                "{desc}: {image}",
            );
        }
    }
}
