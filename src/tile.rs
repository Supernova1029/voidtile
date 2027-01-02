//! A window that we look after.

use crate::desk::*;
use crate::layout::{Point, Rect};
use crate::lids::Lid;
use crate::motion::Movement;
use crate::rounds::Trim;
use crate::veil::is_stowed;
use crate::win32::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A moment, if it was there already.
pub type Moment = Cell<Option<Instant>>;

/// How long ago that was. What never happened was very long ago.
pub fn since(moment: &Moment) -> Duration {
    moment.get().map_or(Duration::MAX, |at| at.elapsed())
}

pub fn within(moment: &Moment, ms: u64) -> bool {
    since(moment) < Duration::from_millis(ms)
}

pub fn mark(moment: &Moment) {
    moment.set(Some(Instant::now()));
}

/// A movement that is going on.
#[derive(Clone, Copy)]
pub struct Glide {
    pub from: Rect,
    pub began: Instant,
    pub how: Movement,
}

/// A border that goes from one colour to another.
#[derive(Clone, Copy)]
pub struct Tint {
    pub from: u32,
    pub began: Instant,
}

/// Leaves the border as Windows draws it, or takes it away.
pub const USUAL_BORDER: u32 = 0xFFFFFFFF;
pub const NO_BORDER: u32 = 0xFFFFFFFE;

#[derive(Default)]
pub struct Tile {
    pub window: usize,
    pub process: u32,
    pub exe: RefCell<String>,
    pub title: RefCell<Rc<str>>,
    pub icon: Cell<usize>,
    pub monitor: Cell<usize>,
    pub before: Cell<Placement>,
    /// Where we put it, empty if nowhere.
    pub slot: Cell<Rect>,
    pub floating: Cell<bool>,
    /// Of the border we gave it, if known.
    pub colour: Cell<u32>,
    pub known: Cell<bool>,

    pub workspace: Cell<i32>,
    /// Higher: used more recently.
    pub used: Cell<i64>,
    /// Minimized by us, because there is no room.
    pub waiting: Cell<bool>,
    /// The smallest size it can have, zero if not known yet.
    pub least: Cell<Point>,
    /// Maximized by the user, and not just opened like that.
    pub big: Cell<bool>,
    /// When that was changed with the shortcut.
    pub asked: Moment,
    /// How we last asked it to be shown, and when.
    pub wish: Cell<Option<u32>>,
    pub wished: Moment,
    /// How often it was still minimized or maximized.
    pub coming: Cell<u32>,
    pub glide: Cell<Option<Glide>>,
    /// Where we last sent it.
    pub sent: Cell<Rect>,
    pub sent_at: Moment,
    /// By settle.
    pub last_seen: Cell<Rect>,
    /// How often it didn't answer.
    pub busy: Cell<u32>,
    /// It filled the screen when we last looked.
    pub was_full: Cell<bool>,
    /// A game that got a place among the others, while one of those is in use. And
    /// where it goes when everything is put back, if that isn't the whole screen.
    pub lent: Cell<bool>,
    pub at_first: Cell<Rect>,
    /// When it was opened, until it is in use. A game needs a moment to get there.
    pub opened: Moment,
    /// It is in use again. So often we still look whether it fills the screen.
    pub back: Cell<u32>,
    /// It was in that place, and how often it left it again.
    pub there: Cell<bool>,
    pub fights: Cell<u32>,
    /// It doesn't want to be small.
    pub stubborn: Cell<bool>,
    /// How often it wasn't where we put it.
    pub misses: Cell<u32>,
    /// We can't hide it, so it is in every workspace.
    pub fixed: Cell<bool>,
    /// How often it was still there when it should be hidden.
    pub stays: Cell<u32>,
    /// It was opened just now, and has no place yet.
    pub fresh: Cell<bool>,
    /// We let it fill the screen, and where it was before that.
    pub whole: Cell<bool>,
    pub from: Cell<Rect>,
    /// Over all others, in every workspace. When that ended, which takes a moment.
    pub pinned: Cell<bool>,
    pub loose: Moment,
    /// It only floats because of that.
    pub by_pin: Cell<bool>,
    /// Its border is changing, and the colour it has just now.
    pub tint: Cell<Option<Tint>>,
    pub tinted: Cell<u32>,
    /// It was late.
    pub slow: Cell<bool>,
    /// What makes its corners rounder.
    pub trim: Trim,
    /// What hides the buttons in its title.
    pub lid: Lid,
}

impl Tile {
    pub fn is_iconic(&self) -> bool {
        crate::is!(IsIconic, self.window)
    }

    pub fn is_zoomed(&self) -> bool {
        crate::is!(IsZoomed, self.window)
    }

    pub fn is_visible(&self) -> bool {
        // One that we hid is there for its program, but not for anybody else. Its
        // program may have shown it again, though.
        let stowed = || is_stowed(self.window) && (pretending() || cloak_of(self.window) != 0 || within(&self.wished, 1000));
        crate::is!(IsWindowVisible, self.window) && !stowed()
    }

    /// Reports whether it fills the screen by itself, and not because we gave it
    /// that place. Such a window isn't moved while it is in use.
    pub fn full(&self) -> bool {
        !self.lent.get() && full_screen(self.window) && seen_rect(self.window) != self.slot.get()
    }

    pub fn gliding(&self) -> bool {
        self.glide.get().is_some()
    }

    /// Reports whether it hasn't done yet what it was last asked. One that
    /// answers is done, even if it ended up somewhere else.
    pub fn waits(&self, seen: Rect, limit: u64) -> bool {
        let sent = self.sent.get();
        !sent.is_empty() && seen != sent && within(&self.sent_at, limit) && (within(&self.sent_at, 30) || !answers(self.window))
    }

    pub fn title(&self) -> Rc<str> {
        self.title.borrow().clone()
    }
}
