//! Windows glide to their places. A program that is slow to draw itself gets
//! fewer steps, so that nothing piles up.

use crate::app::*;
use crate::call;
use crate::canvas::{blend, scaled};
use crate::desk::*;
use crate::layout::Rect;
use crate::manager::*;
use crate::motion::{between, Movement};
use crate::tile::*;
use crate::win32::*;
use std::time::Instant;

impl Manager {
    /// Brings a window to its place, at once or gliding.
    pub fn move_to(&self, t: &Tile, slot: Rect) {
        let (c, seen) = (self.config(), seen_rect(t.window));
        let changed = t.slot.replace(slot) != slot;
        if changed {
            t.misses.set(0);
        }
        let (mut how, mut from) = (c.move_of("windowsMove"), seen);
        if t.fresh.replace(false) {
            // and not from where the program made it
            how = if crate::curtain::has_entrances() { Movement::default() } else { c.move_of("windowsIn") };
            from = how.start(slot);
        }
        let sent = t.sent.get();
        if self.slide.borrow().is_some() {
            // Nobody sees it, so it can be there at once.
            t.glide.set(None);
            if changed || !t.waits(seen, 300) {
                self.put(t, slot);
            }
        } else if seen == slot && (sent == slot || sent.is_empty()) {
            t.glide.set(None);
            self.gave(t, outer_rect(t.window));
        } else if self.live.get() {
            t.glide.set(None);
            if !t.waits(seen, 100) {
                self.put(t, slot);
            }
        } else if changed && how.ms > 0 && !t.lent.get() {
            // Only once for each new place. Again and again would keep a slow
            // program busy for ever.
            t.glide.set(Some(Glide { from, began: Instant::now(), how }));
            set_timer(TIMER_GLIDE, 10);
        } else if changed || !t.gliding() && !t.waits(seen, 1000) {
            self.put(t, slot);
        }
    }

    /// Brings all moving windows a bit further. It reports false when they have
    /// arrived.
    fn step(&self) -> bool {
        if self.is_resizing() {
            let behind = |t: &Tile| self.on(t) && !t.slot.get().is_empty() && !t.whole.get() && !t.full() && seen_rect(t.window) != t.slot.get();
            let going = self.list().iter().any(|t| behind(t));
            if going {
                self.catch_up();
            }
            return going;
        }
        let border = self.config().move_of("border");
        let mut going = false;
        for t in self.list() {
            if let Some(tint) = t.tint.get() {
                let part = border.at(tint.began.elapsed());
                let mut colour = t.colour.get();
                if part < 1.0 {
                    going = true;
                    colour = blend(tint.from, colour, (part.max(0.0) * 256.0) as u32);
                } else {
                    t.tint.set(None);
                }
                t.tinted.set(colour);
                set_attribute(t.window, BORDER, colour);
            }
            going |= self.glide_on(&t);
        }
        going
    }

    fn glide_on(&self, t: &Tile) -> bool {
        let Some(glide) = t.glide.get() else { return false };
        let slot = t.slot.get();
        if slot.is_empty() || t.floating.get() || t.whole.get() || !self.on(t) || t.is_iconic() || t.is_zoomed() || t.full() {
            t.glide.set(None);
            return false;
        }
        let since = glide.began.elapsed();
        if since >= glide.how.long() {
            t.glide.set(None);
            self.put(t, slot);
            return false;
        }
        let seen = seen_rect(t.window);
        if !t.waits(seen, 1000) {
            // not more than one step that isn't done
            let next = between(glide.from, slot, glide.how.at(since));
            if next != seen {
                self.put(t, next);
            }
        }
        true
    }

    /// Is `step`, and what depends on it.
    pub fn glide_step(&self) -> bool {
        let going = self.step();
        self.trims();
        going
    }

    /// Moves a window, and makes up for its invisible edge.
    pub fn put(&self, t: &Tile, place: Rect) {
        let (mut outer, seen) = (outer_rect(t.window), seen_rect(t.window));
        if !framed(t.window) && !t.lent.get() || outer_rect(t.window) != outer {
            return; // it begins to fill the screen, or moves, just now
        }
        let edges = [seen.left - outer.left, seen.top - outer.top, outer.right - seen.right, outer.bottom - seen.bottom];
        if edges.iter().any(|edge| !(0..=scaled(40)).contains(edge)) {
            outer = seen; // measured at different moments, so it says nothing
        }
        let want = Rect::new(
            place.left + outer.left - seen.left,
            place.top + outer.top - seen.top,
            place.right + outer.right - seen.right,
            place.bottom + outer.bottom - seen.bottom,
        );
        if !self.live.get() && (!t.gliding() || place == t.slot.get()) {
            self.gave(t, want); // not each step on the way, but always the last one
        }
        let sent = t.sent.get();
        if seen == place && (sent == place || sent.is_empty()) {
            return;
        }
        t.sent.set(place);
        mark(&t.sent_at);
        let done = call!(SetWindowPos, t.window, 0, want.left, want.top, want.width(), want.height(), POS_NO_ORDER | POS_NO_ACTIVATE | POS_ASYNC);
        if !is_done(done) {
            let problem = last_error();
            self.refused.borrow_mut().push(format!("{} {problem}", t.title()));
            if problem == ACCESS_DENIED {
                // It runs as administrator, and then we may not touch it.
                self.skip.borrow_mut().insert(t.window);
                t.floating.set(true);
                t.fixed.set(true);
            }
        }
    }

    /// Helps a window that began to fill the screen while our last request was
    /// still on its way. That came later, and made it small again. It reports
    /// whether to look again.
    pub fn give_back(&self, t: &Tile) -> bool {
        if t.lent.get() || t.sent.get().is_empty() || !within(&t.sent_at, 10000) || framed(t.window) {
            return false;
        }
        t.glide.set(None);
        if !self.on(t) || seen_rect(t.window) != t.sent.get() || t.is_iconic() || t.is_zoomed() {
            return true;
        }
        self.fill_screen(t); // only once
        true
    }

    /// Lets a window without a frame fill its screen.
    pub fn fill_screen(&self, t: &Tile) {
        t.sent.set(Rect::default());
        let full = about_monitor(monitor_of(t.window)).full;
        call!(SetWindowPos, t.window, 0, full.left, full.top, full.width(), full.height(), POS_NO_ORDER | POS_NO_ACTIVATE | POS_ASYNC);
    }
}
