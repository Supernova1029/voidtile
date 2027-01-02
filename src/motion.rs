//! How things move: how long it takes, and in what way.

use crate::layout::Rect;
use std::time::Duration;

pub type Curve = [f64; 4];

/// Says how long something takes, and in what way it moves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Movement {
    pub ms: i32,
    pub curve: Curve,
    pub vertical: bool,
    pub fade: bool,
    /// How far it goes, or how large it starts; 0 is the usual.
    pub part: f64,
    /// A new window comes in from this side, `auto` for the nearest one.
    pub side: &'static str,
}

impl Movement {
    pub fn long(&self) -> Duration {
        Duration::from_millis(self.ms.max(0) as u64)
    }

    /// Tells how far a movement is after some time.
    pub fn at(&self, since: Duration) -> f64 {
        if self.ms <= 0 || since >= self.long() {
            return 1.0;
        }
        bend(self.curve, since.as_secs_f64() / self.long().as_secs_f64())
    }

    /// Gives the place from which a new window grows.
    pub fn start(&self, slot: Rect) -> Rect {
        if self.part <= 0.0 || self.part >= 1.0 {
            return slot;
        }
        let (x, y) = slot.middle();
        let (wide, high) = ((slot.width() as f64 * self.part / 2.0) as i32, (slot.height() as f64 * self.part / 2.0) as i32);
        Rect::new(x - wide, y - high, x + wide, y + high)
    }
}

impl Movement {
    /// Gives the place where a new window comes from, on a screen.
    pub fn entrance(&self, slot: Rect, screen: Rect) -> Rect {
        let (left, right) = (slot.right - screen.left, screen.right - slot.left);
        let (top, bottom) = (slot.bottom - screen.top, screen.bottom - slot.top);
        let side = match self.side {
            "" => return self.start(slot),
            "auto" => [("bottom", bottom), ("left", left), ("right", right), ("top", top)].into_iter().min_by_key(|(_, far)| *far).map_or("", |(side, _)| side),
            side => side,
        };
        let (x, y) = match side {
            "left" => (-left, 0),
            "right" => (right, 0),
            "top" => (0, -top),
            _ => (0, bottom),
        };
        Rect::new(slot.left + x, slot.top + y, slot.right + x, slot.bottom + y)
    }
}

/// Follows a curve, given by its two middle points as in CSS. Without one, it
/// starts fast and ends softly.
pub fn bend(curve: Curve, part: f64) -> f64 {
    if curve == Curve::default() {
        let rest = 1.0 - part;
        return 1.0 - rest * rest * rest;
    }
    let at = |a: f64, b: f64, t: f64| 3.0 * a * t * (1.0 - t) * (1.0 - t) + 3.0 * b * t * t * (1.0 - t) + t * t * t;
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 {
        let middle = (low + high) / 2.0;
        if at(curve[0], curve[2], middle) < part {
            low = middle;
        } else {
            high = middle;
        }
    }
    at(curve[1], curve[3], low)
}

/// Gives a place on the way.
pub fn between(from: Rect, to: Rect, part: f64) -> Rect {
    let rest = 1.0 - part;
    let at = |a: i32, b: i32| b + ((a - b) as f64 * rest) as i32;
    Rect::new(at(from.left, to.left), at(from.top, to.top), at(from.right, to.right), at(from.bottom, to.bottom))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A new window comes from just outside of the screen, or grows in its place.
    #[test]
    fn entrances() {
        let (screen, slot) = (Rect::new(0, 0, 1600, 900), Rect::new(820, 10, 1590, 890));
        let from = |side| Movement { side, part: 0.5, ..Movement::default() }.entrance(slot, screen);
        assert_eq!(from("left"), Rect::new(-770, 10, 0, 890));
        assert_eq!(from("right"), Rect::new(1600, 10, 2370, 890));
        assert_eq!(from("top"), Rect::new(820, -880, 1590, 0));
        assert_eq!(from("bottom"), Rect::new(820, 900, 1590, 1780));
        assert_eq!(from("auto"), from("right"));
        assert_eq!((from("").width(), from("").middle()), (384, slot.middle()));
    }
}
