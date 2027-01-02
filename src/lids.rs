//! Takes the buttons at the top right of windows away: minimize, maximize and
//! close. Most programs draw those themselves, so nobody else can switch them off.
//! A small window of ours lies over them. It shows the line of the title that is
//! just left of them, as a live picture, so it always has the right colour.

use crate::app::MSG_BACKDROP;
use crate::call;
use crate::canvas::paint;
use crate::desk::*;
use crate::is;
use crate::layout::{Point, Rect};
use crate::manager::*;
use crate::slide::{drop_picture, picture_size, place_picture, register_picture};
use crate::tile::Tile;
use crate::win32::*;
use crate::words::swapped;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::Duration;

/// Where the buttons of a window are: so far from its right edge, and so high.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Buttons {
    pub wide: i32,
    pub high: i32,
    /// If Windows draws the title: its colour, or `UNKNOWN`. That isn't in a live
    /// picture.
    plain: Option<u32>,
}

const UNKNOWN: u32 = 0xff000000;

/// What lies over them.
#[derive(Default)]
pub struct Lid {
    window: Cell<usize>,
    picture: Cell<usize>,
    at: Cell<Rect>,
    colour: Cell<Option<u32>>,
    /// Somebody looks for the buttons.
    asked: Cell<bool>,
}

/// It's wanted.
static ON: AtomicBool = AtomicBool::new(false);
/// What was found, by window.
static FOUND: Mutex<BTreeMap<usize, Buttons>> = Mutex::new(BTreeMap::new());
/// The same by program, for its next window. Nothing if they aren't all alike.
static USUAL: Mutex<BTreeMap<String, Option<Buttons>>> = Mutex::new(BTreeMap::new());
/// Those that somebody looks at just now.
static BUSY: Mutex<BTreeSet<usize>> = Mutex::new(BTreeSet::new());

fn pixels(n: i32) -> i32 {
    n * call!(GetDpiForSystem) as u32 as i32 / 96
}

/// Gives the buttons of a window, if they shall not be seen.
fn hidden_buttons(window: usize) -> Option<Buttons> {
    if !ON.load(Relaxed) {
        return None;
    }
    FOUND.lock().ok()?.get(&window).copied()
}

/// Asks a window what is at some place of it.
fn hit(window: usize, x: i32, y: i32) -> Option<i32> {
    let mut answer = 0usize;
    let at = (x as u16 as usize) | (y as u16 as usize) << 16;
    let done = call!(SendMessageTimeoutW, window, 0x84, 0, at, 2, 250, &mut answer);
    (done as u32 != 0).then_some(answer as i32)
}

/// Finds the buttons in a window or in a part of it, if it says where they are.
/// It gives an error if the program is busy.
fn buttons_in(part: usize, seen: Rect) -> Result<Option<Buttons>, ()> {
    let is_button = |x: i32, y: i32| Ok(matches!(hit(part, x, y).ok_or(())?, 8 | 9 | 20 | 21));
    let (y, most) = (seen.top + pixels(13), pixels(300).min(seen.width() / 2));
    let mut first = pixels(2);
    while !is_button(seen.right - first, y)? {
        first += 3; // the edge of the window comes first
        if first > pixels(24) {
            return Ok(None);
        }
    }
    let mut wide = first;
    while wide < most && is_button(seen.right - wide - 4, y)? {
        wide += 4;
    }
    while wide < most && is_button(seen.right - wide - 1, y)? {
        wide += 1;
    }
    let (mut high, x) = (pixels(13), seen.right - first - pixels(8));
    while high < pixels(80) && is_button(x, seen.top + high)? {
        high += 1;
    }
    Ok((wide < most).then_some(Buttons { wide, high, plain: None }))
}

/// Reads the colour of a title, just left of the buttons. Something may lie over it.
fn colour_beside(window: usize, seen: Rect, one: Buttons) -> u32 {
    let (x, y) = (seen.right - one.wide - pixels(5), seen.top + one.high / 2);
    if window_at(Point { x, y }) != window {
        return UNKNOWN;
    }
    let screen = call!(GetDC, 0);
    let colour = call!(GetPixel, screen, x, y) as u32;
    call!(ReleaseDC, 0, screen);
    if colour > 0xffffff {
        UNKNOWN
    } else {
        swapped(colour)
    }
}

/// Looks for the buttons of a window, and in the parts that it has for its title.
fn find(window: usize) -> Result<Option<Buttons>, ()> {
    let seen = seen_rect(window);
    if seen.is_empty() || is!(IsIconic, window) {
        return Err(());
    }
    let (outer, mut drawn) = (outer_rect(window), Rect::default());
    call!(DwmGetWindowAttribute, window, 5, &mut drawn, size_of::<Rect>());
    if let Some(mut all) = buttons_in(window, seen)? {
        if !drawn.is_empty() {
            // Windows draws them, and wider than it says.
            all = Buttons { wide: seen.right - outer.left - drawn.left, high: outer.top + drawn.bottom - seen.top, plain: None };
            all.plain = Some(colour_beside(window, seen, all));
        }
        return Ok(Some(all));
    }
    let mut part = 0;
    for _ in 0..40 {
        part = call!(FindWindowExW, window, part, 0, 0);
        if part == 0 {
            break;
        }
        let r = outer_rect(part);
        let there = is!(IsWindowVisible, part) && r.right >= seen.right - pixels(60) && r.top <= seen.top + pixels(12) && r.height() > pixels(13);
        if there {
            if let Some(all) = buttons_in(part, seen)? {
                return Ok(Some(Buttons { high: all.high.min(r.bottom - seen.top), ..all }));
            }
        }
    }
    Ok(None)
}

/// Looks for the buttons beside the rest. A new window may not have them yet, so
/// it tries again a few times.
fn search(window: usize, exe: String, new: bool) {
    if !BUSY.lock().is_ok_and(|mut all| all.insert(window)) {
        return;
    }
    beside(move || {
        let waits: &[u64] = if new { &[0, 100, 300, 800, 2000, 5000] } else { &[30, 200] };
        for (i, wait) in waits.iter().enumerate() {
            sleep(Duration::from_millis(*wait));
            // One that is busy just now gets asked again soon.
            let Some(now) = (0..30).find_map(|i| {
                sleep(Duration::from_millis(if i > 0 { 100 } else { 0 }));
                find(window).ok()
            }) else {
                continue;
            };
            let last = i + 1 == waits.len();
            if now.is_none() && !last {
                continue;
            }
            // Its title gets another colour when it comes to the front or leaves it,
            // and that takes a moment.
            let fades = now.is_some_and(|one| one.plain.is_some()) && !last;
            let now = match (now, FOUND.lock().ok().and_then(|all| all.get(&window).copied())) {
                (Some(one), Some(before)) if one.plain == Some(UNKNOWN) => Some(Buttons { plain: before.plain.or(one.plain), ..one }),
                _ => now,
            };
            let changed = FOUND.lock().is_ok_and(|mut all| match now {
                Some(now) => all.insert(window, now) != Some(now),
                None => all.remove(&window).is_some(),
            });
            let now = now.filter(|one| one.plain.is_none());
            if let Ok(mut all) = USUAL.lock() {
                all.entry(exe.clone()).and_modify(|one| *one = one.filter(|one| Some(*one) == now)).or_insert(now);
            }
            if changed {
                post(MSG_BACKDROP, 0, 0);
            }
            if fades {
                continue;
            }
            break;
        }
        _ = BUSY.lock().map(|mut all| all.remove(&window));
    });
}

/// A picture that goes over the buttons in a live picture of a window.
#[derive(Clone, Copy, Default)]
pub struct Patch {
    thumb: usize,
    wide: i32,
    high: i32,
}

/// Gets one, for the same window of ours that has the picture. It has to come
/// after that.
pub fn patch(inside: usize, window: usize) -> Patch {
    match hidden_buttons(window) {
        Some(one) if one.plain.is_none() => Patch { thumb: register_picture(inside, window), wide: one.wide, high: one.high },
        _ => Patch::default(),
    }
}

impl Patch {
    /// Places it. `at` is where one sees the window there.
    pub fn place(&self, window: usize, at: Rect, strong: f64) {
        if self.thumb == 0 {
            return;
        }
        let (size, outer, seen) = (picture_size(self.thumb), outer_rect(window), seen_rect(window));
        if seen.is_empty() {
            return;
        }
        let whole = (size.x, size.y) == (outer.width(), outer.height());
        let (x, y) = if whole { (seen.left - outer.left, seen.top - outer.top) } else { (0, 0) };
        let left = x + seen.width() - self.wide - 3;
        let (wide, high) = (at.width() as f64 / seen.width() as f64, at.height() as f64 / seen.height() as f64);
        let part = |n: i32, by: f64| (n as f64 * by).round() as i32;
        let to = Rect::new(at.right - part(self.wide, wide), at.top + part(1, high), at.right - part(1, wide), at.top + part(self.high, high));
        place_picture(self.thumb, to, Rect::new(left, y + 1, left + 1, y + self.high), strong);
    }

    pub fn is_there(&self) -> bool {
        self.thumb != 0
    }

    pub fn end(&self) {
        drop_picture(self.thumb);
    }
}

extern "system" fn lid_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    if id == WM_LEFT_DOWN {
        // As a click on the rest of the title.
        let m = &crate::app::app().manager;
        if let Some(t) = m.under_lid(window) {
            activate(t.window);
        }
        return 0;
    }
    if id == WM_PAINT {
        let colour = crate::app::app().manager.under_lid(window).and_then(|t| t.lid.colour.get()).unwrap_or(0);
        paint(window, |c| c.fill(c.area, colour & 0xffffff));
        return 0;
    }
    otherwise(window, id, w, l)
}

impl Lid {
    pub fn window(&self) -> usize {
        self.window.get()
    }

    /// Takes it off.
    pub fn open(&self) {
        drop_picture(self.picture.take());
        let window = self.window.take();
        if window != 0 {
            call!(DestroyWindow, window);
        }
        self.at.take();
        self.colour.take();
    }

    /// Puts it over the buttons.
    fn close(&self, window: usize, seen: Rect, one: Buttons) {
        let at = Rect::new(seen.right - one.wide, seen.top + 1, seen.right - 1, seen.top + one.high);
        if self.at.get() == at && self.window.get() != 0 && self.colour.get() == one.plain {
            return;
        }
        let new = self.window.get() == 0;
        if new {
            let lid = new_window("voidtile.lid", "", lid_proc, WS_POPUP, EX_TOOL | EX_NO_ACTIVATE, at);
            if lid == 0 {
                return;
            }
            set_attribute(lid, NO_FADING, 1);
            self.window.set(lid);
            self.picture.set(if pretending() || one.plain.is_some() { 0 } else { register_picture(lid, window) });
        }
        if self.colour.replace(one.plain) != one.plain {
            call!(InvalidateRect, self.window.get(), 0, 0);
        }
        let before = self.at.replace(at);
        if new || (before.width(), before.height()) != (at.width(), at.height()) {
            let picture = Patch { thumb: self.picture.get(), wide: one.wide, high: one.high };
            picture.place(window, Rect::new(seen.left - at.left, seen.top - at.top, seen.right - at.left, seen.bottom - at.top), 1.0);
        }
        call!(SetWindowPos, self.window.get(), 0, at.left, at.top, at.width(), at.height(), POS_NO_ORDER | POS_NO_ACTIVATE | POS_SHOW);
    }
}

impl Manager {
    /// The window that a lid lies over.
    pub fn under_lid(&self, lid: usize) -> Option<Rc<Tile>> {
        self.list().into_iter().find(|t| lid != 0 && t.lid.window() == lid)
    }

    /// Hides the buttons of all windows, if the settings say so. It is quick if
    /// nothing changed.
    pub fn lids(&self) {
        let c = self.config();
        ON.store(!c.title_buttons, Relaxed);
        for t in self.list() {
            if c.title_buttons {
                t.lid.open();
                t.lid.asked.set(false);
                continue;
            }
            let (slot, seen) = (t.slot.get(), seen_rect(t.window));
            let there = self.slide.borrow().is_none()
                && t.workspace == self.workspace
                && !t.waiting.get()
                && t.is_visible()
                && !t.is_iconic()
                && (t.whole.get() || !t.full() && !slot.is_empty() && !t.floating.get());
            if !there {
                t.lid.open();
                continue;
            }
            if !t.lid.asked.replace(true) {
                self.ask_buttons(&t, true);
            }
            match hidden_buttons(t.window) {
                Some(one) if one.wide * 2 < seen.width() && one.high < seen.height() => {
                    t.lid.close(t.window, seen, one);
                    t.trim.follow(t.window, t.lid.window());
                }
                _ => t.lid.open(),
            }
        }
    }

    /// Looks where the buttons of a window are. Some programs never say that, but
    /// the settings may.
    fn ask_buttons(&self, t: &Tile, new: bool) {
        let exe = t.exe.borrow().to_lowercase();
        let told = self.config().buttons.get(exe.strip_suffix(".exe").unwrap_or(&exe)).copied();
        if let Some((wide, high)) = told {
            _ = FOUND.lock().map(|mut all| all.insert(t.window, Buttons { wide: pixels(wide), high: pixels(high), plain: None }));
            return;
        }
        if new {
            if let Some(one) = USUAL.lock().ok().and_then(|all| all.get(&exe).copied().flatten()) {
                _ = FOUND.lock().map(|mut all| all.insert(t.window, one));
            }
        }
        search(t.window, exe, new);
    }

    /// Looks again when a window comes to the front: its title may be another one.
    pub fn lid_again(&self, window: usize) {
        for t in self.list().into_iter().filter(|t| t.lid.asked.get() && (t.window == window || t.lid.colour.get().is_some())) {
            self.ask_buttons(&t, false); // the one before changes its colour too
        }
    }

    /// Learns about the buttons of a window before it is shown, if that is known.
    pub fn lid_early(&self, t: &Tile) {
        if !self.config().title_buttons && !t.lid.asked.replace(true) {
            self.ask_buttons(t, true);
        }
    }
}

/// Forgets a window that is gone.
pub fn forget(window: usize) {
    _ = FOUND.lock().map(|mut all| all.remove(&window));
}
