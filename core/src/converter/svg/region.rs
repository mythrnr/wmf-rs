// cspell:ignore peekable

use crate::{
    imports::*,
    parser::{Rect, Region},
};

/// The parts of a region that have the same upper and the same lower end.
struct Band {
    bottom: i16,
    /// The left and the right ends, from left to right, with a gap between
    /// every two parts.
    parts: Vec<(i16, i16)>,
    top: i16,
}

impl Band {
    /// Returns the edges between this band and what is outside of it and of the
    /// bands that touch it.
    fn edges(
        &self,
        above: Option<&Self>,
        below: Option<&Self>,
    ) -> impl Iterator<Item = Rect> {
        let &Self { bottom, top, .. } = self;
        let horizontal =
            |y| move |(left, right)| Rect { left, top: y, right, bottom: y };
        let sides = self
            .parts
            .iter()
            .flat_map(|&(left, right)| [left, right])
            .map(move |x| Rect { left: x, top, right: x, bottom });
        let upper =
            self.parts_outside_of(above).into_iter().map(horizontal(top));
        let lower =
            self.parts_outside_of(below).into_iter().map(horizontal(bottom));

        sides.chain(upper).chain(lower)
    }

    /// Returns what is left of the parts where `other` has none.
    fn parts_outside_of(&self, other: Option<&Self>) -> Vec<(i16, i16)> {
        let mut other_parts =
            other.map_or(&[][..], |other| &other.parts).iter().peekable();
        let mut parts = Vec::with_capacity(self.parts.len());

        for &(mut left, right) in &self.parts {
            while let Some(&&(other_left, other_right)) =
                other_parts.peek().filter(|(other_left, _)| *other_left < right)
            {
                if left < other_left {
                    parts.push((left, other_left));
                }

                left = left.max(other_right);

                // It can also be next to the following part.
                if other_right > right {
                    break;
                }

                other_parts.next();
            }

            if left < right {
                parts.push((left, right));
            }
        }

        parts
    }
}

impl From<SignedScan> for Band {
    fn from(scan: SignedScan) -> Self {
        let sorted = |[a, b]: [i16; 2]| (a.min(b), a.max(b));
        let (top, bottom) = sorted(scan.heights);
        let mut parts: Vec<_> = scan
            .lines
            .into_iter()
            .map(sorted)
            .filter(|(left, right)| left < right)
            .collect();

        parts.sort_unstable();
        parts.dedup_by(|(left, right), (_, previous_right)| {
            let continues = *left <= *previous_right;

            if continues {
                *previous_right = (*previous_right).max(*right);
            }

            continues
        });

        Self { bottom, parts, top }
    }
}

/// The bands of a region, from top to bottom.
pub struct Bands(Vec<Band>);

impl Bands {
    /// Returns the edges between the region and what is outside of it, as
    /// rectangles without a width or a height.
    ///
    /// Scans whose heights overlap can also keep edges inside of the region.
    /// Leaving these out takes bands that are split where another one begins
    /// or ends, and their number can grow with the square of the scans.
    pub fn edges(&self) -> impl Iterator<Item = Rect> {
        let Self(bands) = self;
        let touch = |upper: &Band, lower: &Band| upper.bottom == lower.top;

        bands.iter().enumerate().flat_map(move |(i, band)| {
            let above = i
                .checked_sub(1)
                .and_then(|i| bands.get(i))
                .filter(|above| touch(above, band));
            let below = bands.get(i + 1).filter(|below| touch(band, below));

            band.edges(above, below)
        })
    }
}

impl From<&Region> for Bands {
    fn from(region: &Region) -> Self {
        let mut bands: Vec<_> =
            SignedScan::all_of(region).map(Band::from).collect();

        // A band that covers nothing can be between two that touch.
        bands.retain(|band| !band.parts.is_empty() && band.top < band.bottom);
        bands.sort_unstable_by_key(|band| band.top);

        Self(bands)
    }
}

/// The size of the frame of a region in logical units: how far it reaches into
/// the region from the left and the right edges, and from the upper and the
/// lower ones.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct FrameSize {
    pub height: u16,
    pub width: u16,
}

/// A scan whose coordinates are read as signed numbers.
pub struct SignedScan {
    /// The top and the bottom, in any order.
    pub heights: [i16; 2],
    /// The ends of every scanline, in any order.
    pub lines: Vec<[i16; 2]>,
}

impl SignedScan {
    /// Returns the scans of `region`. Without any, the region is its bounding
    /// rectangle.
    pub fn all_of(region: &Region) -> impl Iterator<Item = Self> {
        let rectangle = region
            .a_scans
            .is_empty()
            .then(|| Self::from(&region.bounding_rectangle));

        rectangle.into_iter().chain(region.a_scans.iter().map(Self::from))
    }
}

impl From<&Rect> for SignedScan {
    fn from(rect: &Rect) -> Self {
        let Rect { left, top, right, bottom } = *rect;

        Self { heights: [top, bottom], lines: vec![[left, right]] }
    }
}

impl From<&crate::parser::Scan> for SignedScan {
    fn from(scan: &crate::parser::Scan) -> Self {
        Self {
            heights: [scan.top, scan.bottom].map(u16::cast_signed),
            lines: scan
                .scan_lines
                .iter()
                .map(|line| [line.left, line.right].map(u16::cast_signed))
                .collect(),
        }
    }
}
