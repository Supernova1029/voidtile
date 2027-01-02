//! Special workspaces lie over the normal ones, and come and go with one key.
//! That is handy for a chat or for music. They have numbers too, high ones.

use crate::canvas::{paint, scaled};
use crate::desk::*;
use crate::layout::Rect;
use crate::manager::*;
use crate::slide::Sliding;
use crate::tile::*;
use crate::win32::*;
use crate::{app::app, call};
use std::rc::Rc;
use std::time::{Duration, Instant};

pub const FIRST_SPECIAL: i32 = 101;

extern "system" fn behind_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    match id {
        WM_PAINT => paint(window, |c| c.fill(c.area, 0)),
        WM_LEFT_DOWN => app().manager.close_special(true),
        _ => return otherwise(window, id, w, l),
    }
    0
}

impl Manager {
    /// Reports whether a window belongs to what is on the screen now.
    pub fn on(&self, t: &Tile) -> bool {
        let (special, here) = (self.special.get(), t.workspace.get());
        here == self.workspace.get() || special != 0 && here == special || t.pinned.get()
    }

    /// Gives the number of a special workspace.
    pub fn special_of(&self, name: &str) -> i32 {
        let mut all = self.specials.borrow_mut();
        let at = all.iter().position(|one| one == name).unwrap_or_else(|| {
            all.push(name.to_string());
            all.len() - 1
        });
        FIRST_SPECIAL + at as i32
    }

    /// Gives the workspace that a new window belongs to, or 0: a special one, if we
    /// just started its program for that, or what the settings say. Some show a
    /// small window first.
    pub fn home(&self, exe: &str, title: &str) -> i32 {
        let c = self.config();
        let called = |name: &str| self.called.borrow().get(name).is_some_and(|at| at.elapsed() < Duration::from_secs(60));
        if let Some(one) = c.belong.iter().find(|one| one.which.fits(exe, title) && called(&one.name)) {
            return self.special_of(&one.name);
        }
        c.lives.iter().find(|one| one.which.fits(exe, title) && !self.paused.get()).map_or(0, |one| self.number(&one.workspace))
    }

    /// Gives the workspace for a new window. If the settings say which programs
    /// live in the special one, others don't join them there: a game that was
    /// started from there opens in the normal one.
    pub fn for_new(&self, exe: &str, title: &str) -> i32 {
        let (home, special) = (self.home(exe, title), self.special.get());
        if home != 0 {
            return home;
        }
        let name = self.specials.borrow().get((special - FIRST_SPECIAL).max(0) as usize).cloned();
        let taken = self.config().belong.iter().any(|one| Some(&one.name) == name.as_ref());
        if special == 0 || taken {
            self.workspace.get()
        } else {
            special
        }
    }

    /// Tells whether the user goes along with a new window to its workspace.
    pub fn follows(&self, exe: &str, title: &str) -> bool {
        self.ready.get() && self.config().lives.iter().find(|one| one.which.fits(exe, title)).is_some_and(|one| !one.silent)
    }

    pub fn toggle_special(&self, name: &str) {
        if self.paused.get() {
            return;
        }
        let n = self.special_of(name);
        if self.special.get() == n {
            self.close_special(true);
            return;
        }
        self.refresh();
        for one in self.config().belong.iter().filter(|one| one.name == name) {
            let mut there = false;
            for t in self.list() {
                if one.which.fits(&t.exe.borrow(), &t.title()) && !t.pinned.get() {
                    there = true;
                    if t.workspace.replace(n) != n {
                        t.slot.set(Rect::default());
                        t.big.set(false);
                        t.glide.set(None);
                    }
                }
            }
            if !there && !one.start.is_empty() {
                self.called.borrow_mut().insert(name.to_string(), Instant::now());
                app().open_app(&one.start);
            }
        }
        self.show_special(n);
    }

    fn show_special(&self, n: i32) {
        if self.special.get() == n || self.paused.get() {
            return;
        }
        self.end_slide();
        let before = self.shown();
        let old = self.special.replace(n);
        mark(&self.switched);
        self.lived.set(false);
        let mut come = self.list();
        come.retain(|t| t.workspace.get() == n && !t.pinned.get());
        // Before they show themselves, or they would be seen without the movement.
        self.slide_to(&before, &come, Sliding { special: true, opening: true, way: 0 });
        let mut next: Option<Rc<Tile>> = None;
        for t in come.iter().filter(|t| !t.waiting.get()) {
            self.away(t, false);
            self.ask(t, SW_SHOW_AS_IS);
            if !t.is_iconic() && next.as_ref().is_none_or(|next| t.used > next.used) {
                next = Some(t.clone());
            }
        }
        if old != 0 {
            self.leave(Some(old));
        }
        self.dim();
        for t in stacked(come) {
            raise(t.window);
        }
        if let Some(next) = next {
            activate(next.window);
            self.lived.set(true);
        }
        self.update();
    }

    /// Sends the special workspace away. With `back`, the window that was in use
    /// before gets the focus again.
    pub fn close_special(&self, back: bool) {
        let n = self.special.get();
        if n == 0 {
            return;
        }
        self.end_slide();
        let before = self.shown();
        self.special.set(0);
        mark(&self.switched);
        self.slide_to(&before, &[], Sliding { special: true, ..Sliding::default() });
        self.dim();
        self.leave(Some(n));
        if back {
            let mut here = self.list();
            here.retain(|t| self.on(t));
            self.activate_last(&here);
        }
        self.update();
    }

    /// Hides the windows of a workspace, or of all that aren't on the screen, now
    /// or after the movement.
    pub fn leave(&self, workspace: Option<i32>) {
        for t in self.list() {
            if !self.on(&t) && workspace.is_none_or(|one| one == t.workspace.get()) {
                self.away(&t, true);
                if self.slide.borrow().is_none() {
                    self.ask(&t, SW_HIDE); // or they would be gone before they moved
                }
            }
        }
    }

    /// Closes the special workspace when the user goes on elsewhere, or when its
    /// last window is gone. It reports whether it did.
    pub fn overlook(&self, front: Option<&Tile>) -> bool {
        let special = self.special.get();
        if special == 0 || within(&self.switched, 600) || self.held.borrow().is_some() {
            return false;
        }
        if front.is_some_and(|front| front.workspace.get() == special) {
            self.lived.set(true);
        }
        if !self.lived.get() {
            return false; // nothing was there yet
        }
        let empty = self.tiles.borrow().iter().all(|t| t.workspace.get() != special);
        if empty || front.is_some_and(|front| front.workspace == self.workspace && !front.pinned.get()) {
            self.close_special(empty);
            return true;
        }
        false
    }

    /// Shows the workspace of a window, whatever kind it is.
    pub fn go_to(&self, workspace: i32) {
        if workspace >= FIRST_SPECIAL {
            self.show_special(workspace);
        } else {
            self.switch_now(workspace, 0);
        }
    }

    /// Makes what lies behind the special workspace darker. A click there closes
    /// it.
    pub fn dim(&self) {
        let dark = self.config().dim_special;
        if self.special.get() == 0 || dark == 0 {
            let behind = self.behind.replace(0);
            if behind != 0 {
                call!(DestroyWindow, behind);
            }
            return;
        }
        if self.behind.get() == 0 {
            let full = about_monitor(primary_monitor()).full;
            self.behind.set(new_window("voidtile.behind", "", behind_proc, WS_POPUP, EX_TOOL | EX_NO_ACTIVATE | EX_LAYERED, full));
            call!(SetLayeredWindowAttributes, self.behind.get(), 0, dark * 255 / 100, 2);
            call!(ShowWindow, self.behind.get(), SW_SHOW_NO_FOCUS);
        }
        // At once, so that the windows raised after it lie over it.
        put_after(self.behind.get(), FIRST, 0);
    }

    /// Makes sure that the dark one lies under the special workspace. The windows
    /// come to the front by themselves, when they have time.
    pub fn layers(&self) {
        let behind = self.behind.get();
        if behind == 0 {
            return;
        }
        let (mut last, mut seen, mut over) = (0, false, false);
        for window in all_windows() {
            if window == behind {
                seen = true;
            } else if self.find(window).is_some_and(|t| t.workspace == self.special && !t.waiting.get() && t.is_visible() && !t.is_iconic()) {
                // When the dark one lies over a window that should be brighter.
                (last, over) = (window, seen);
            }
        }
        if over {
            put_after(behind, last, 0);
        }
    }

    /// Lets a window fill the whole screen, bar included, or stop that.
    pub fn cover(&self, t: &Tile) {
        if t.whole.get() {
            self.uncover(t);
            self.update();
            return;
        }
        if t.full() {
            return; // it does that by itself already
        }
        t.whole.set(true);
        t.known.set(false);
        t.glide.set(None);
        t.misses.set(0);
        t.from.set(seen_rect(t.window));
        if t.is_zoomed() {
            t.big.set(false);
            t.from.set(Rect::default());
            self.ask(t, SW_SHOW_NO_FOCUS);
        }
        self.borders(in_front());
        self.stretch(t);
        self.pending.set(10);
    }

    /// Brings such a window to its size. It reports whether to look again.
    pub fn stretch(&self, t: &Tile) -> bool {
        let large = t.is_zoomed();
        if large || t.is_iconic() {
            return large;
        }
        let (full, seen) = (about_monitor(monitor_of(t.window)).full, seen_rect(t.window));
        if seen.left <= full.left && seen.top <= full.top && seen.right >= full.right && seen.bottom >= full.bottom {
            t.misses.set(0);
            return false;
        }
        t.misses.set(t.misses.get() + 1);
        if t.misses.get() > 20 {
            return false;
        }
        self.put_anew(t, full);
        true
    }

    /// Moves a window, also if it was sent to the same place before.
    fn put_anew(&self, t: &Tile, place: Rect) {
        t.sent.set(Rect::default());
        self.put(t, place);
    }

    pub fn uncover(&self, t: &Tile) {
        t.whole.set(false);
        t.known.set(false);
        t.misses.set(0);
        let slot = t.slot.get();
        let place = if t.floating.get() || slot.is_empty() { t.from.get() } else { slot };
        if !place.is_empty() {
            self.put_anew(t, place);
        }
        self.borders(in_front());
    }

    /// Keeps a floating window over all others, in every workspace.
    pub fn pin(&self, t: &Tile, small: bool) {
        if t.whole.get() {
            self.uncover(t);
        }
        if t.pinned.replace(false) {
            mark(&t.loose);
            t.workspace.set(if self.special.get() != 0 { self.special.get() } else { self.workspace.get() });
            self.on_top(t, false);
            if t.by_pin.replace(false) {
                t.floating.set(false);
            }
            self.update();
            return;
        }
        if !t.floating.replace(true) {
            t.by_pin.set(true);
            t.slot.set(Rect::default());
        }
        t.pinned.set(true);
        t.glide.set(None);
        self.on_top(t, true);
        if small {
            // a quarter of the height, in the corner
            let (work, now) = (about_monitor(t.monitor.get()).work, seen_rect(t.window));
            let high = work.height() / 4;
            let wide = scaled(200).max(now.width() * high / now.height().max(1));
            let (high, off) = (high.max(scaled(150)), work.height() * 3 / 100);
            self.put_anew(t, Rect::new(work.right - off - wide, work.bottom - off - high, work.right - off, work.bottom - off));
        }
        self.update();
    }

    fn on_top(&self, t: &Tile, on: bool) {
        self.change_first(t.window, |one| {
            one.top = on; // before it happens, for the helper
            true
        });
        keep_over(t.window, on);
    }

    /// Puts a floating window in the middle.
    pub fn centre(&self, t: &Tile) {
        if !t.floating.get() || t.whole.get() {
            return;
        }
        let ((x, y), now) = (about_monitor(t.monitor.get()).work.middle(), seen_rect(t.window));
        let (left, top) = (x - now.width() / 2, y - now.height() / 2);
        self.put_anew(t, Rect::new(left, top, left + now.width(), top + now.height()));
    }
}

/// Sorts windows from back to front.
pub fn stacked(mut list: Vec<Rc<Tile>>) -> Vec<Rc<Tile>> {
    let order = all_windows();
    list.sort_by_key(|t| std::cmp::Reverse(order.iter().position(|one| *one == t.window)));
    list
}
