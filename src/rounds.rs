//! Windows rounds the corners of windows by 8 pixels, and nothing else is
//! possible. For more, four small windows of our own lie over the corners. They
//! show the wallpaper that is behind, and the border.

use crate::app::MSG_BACKDROP;
use crate::call;
use crate::canvas::{scaled, Canvas};
use crate::desk::*;
use crate::layout::{Point, Rect};
use crate::manager::*;
use crate::taskbar::find_window;
use crate::win32::*;
use crate::words::swapped;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

/// What lies over the corners of a window.
#[derive(Default)]
pub struct Trim {
    pieces: [Cell<usize>; 4],
    /// Where the window was then, and the colour of the border.
    at: Cell<Rect>,
    colour: Cell<u32>,
}

type Place = (i32, i32);
type Parts = BTreeMap<Place, Vec<u32>>;

/// Holds the wallpaper behind the corners, by place.
#[derive(Default)]
pub struct Backdrop {
    parts: RefCell<Parts>,
    size: Cell<i32>,
}

static BUSY: AtomicBool = AtomicBool::new(false);
static FOUND: Mutex<Parts> = Mutex::new(Parts::new());

/// Gives where the four pieces of a window lie.
fn spots(r: Rect, size: i32) -> [Place; 4] {
    [(r.left, r.top), (r.right - size, r.top), (r.left, r.bottom - size), (r.right - size, r.bottom - size)]
}

impl Manager {
    /// Puts the pieces where they belong. It is quick if nothing changed.
    pub fn trims(&self) {
        self.lids();
        let c = self.config();
        let radius = scaled(c.corner);
        let size = radius + 1;
        if c.corner == 0 || !c.rounding {
            self.tiles.borrow().iter().for_each(|t| t.trim.drop_pieces());
            return;
        }
        if self.backdrop.size.replace(size) != size {
            self.backdrop.parts.borrow_mut().clear();
        }
        let sliding = self.slide.borrow().is_some() || self.dragging.get();
        let mut missing = BTreeSet::new();
        for t in self.list() {
            let slot = t.slot.get();
            // Only over the wallpaper: with another window behind it, we don't
            // know what would be there.
            if sliding
                || t.workspace != self.workspace
                || slot.is_empty()
                || t.floating.get()
                || t.pinned.get()
                || t.whole.get()
                || t.waiting.get()
                || t.gliding()
                || self.is_held(&t)
                || !t.is_visible()
                || t.is_iconic()
                || t.is_zoomed()
                || seen_rect(t.window) != slot
                || t.full()
            {
                t.trim.drop_pieces();
                continue;
            }
            let colour = if t.tint.get().is_some() { t.tinted.get() } else { t.colour.get() };
            if t.trim.at.get() != slot || t.trim.colour.get() != colour || t.trim.pieces[0].get() == 0 {
                let (places, parts) = (spots(slot, size), self.backdrop.parts.borrow());
                let before = missing.len();
                missing.extend(places.into_iter().filter(|at| !parts.contains_key(at)));
                if missing.len() != before || places.iter().any(|at| !parts.contains_key(at)) {
                    drop(parts);
                    t.trim.drop_pieces();
                    continue;
                }
                for (i, at) in places.into_iter().enumerate() {
                    t.trim.show(i, at, radius, colour, c.border, &parts[&at]);
                }
                t.trim.at.set(slot);
                t.trim.colour.set(colour);
            }
            t.trim.follow(t.window, t.lid.window());
        }
        if !missing.is_empty() {
            fetch(missing, size);
        }
    }

    /// Takes what `fetch` found.
    pub fn arrived(&self) {
        let found = FOUND.lock().map(|mut found| std::mem::take(&mut *found)).unwrap_or_default();
        if found.is_empty() {
            self.lids(); // it was about the buttons of a window
            return;
        }
        {
            let (mut parts, size) = (self.backdrop.parts.borrow_mut(), self.backdrop.size.get());
            if parts.len() > 400 {
                parts.clear();
            }
            parts.extend(found.into_iter().filter(|(_, part)| part.len() == (size * size) as usize));
        }
        self.trims();
    }

    /// Forgets the wallpaper, because there is another one.
    pub fn redecorate(&self) {
        self.backdrop.parts.borrow_mut().clear();
        self.tiles.borrow().iter().for_each(|t| t.trim.at.set(Rect::default()));
    }
}

impl Trim {
    pub fn drop_pieces(&self) {
        for one in &self.pieces {
            let window = one.replace(0);
            if window != 0 {
                call!(DestroyWindow, window);
            }
        }
    }

    /// Draws one piece.
    fn show(&self, i: usize, at: Place, radius: i32, colour: u32, border: bool, behind: &[u32]) {
        let size = radius + 1;
        let place = Rect::new(at.0, at.1, at.0 + size, at.1 + size);
        if self.pieces[i].get() == 0 {
            self.pieces[i].set(new_window("voidtile.round", "", idle_proc, WS_POPUP, EX_TOOL | EX_NO_ACTIVATE | EX_LAYERED | EX_THROUGH, place));
            set_attribute(self.pieces[i].get(), NO_FADING, 1);
        }
        let mut c = Canvas::new(size, size);
        if !c.is_ready() {
            return;
        }
        let (r, usual) = (radius as f64, (8 * call!(GetDpiForSystem)) as f64 / 96.0);
        let (line, lined) = (swapped(colour), border && colour <= 0xffffff);
        let shade = if i >= 2 { 0.82 } else { 0.92 }; // the shadow of the window
        for y in 0..size {
            for (x, one) in c.row(y).iter_mut().enumerate() {
                // From the outer corner.
                let (mut dx, mut dy) = (x as f64 + 0.5, y as f64 + 0.5);
                if i % 2 == 1 {
                    dx = size as f64 - dx;
                }
                if i >= 2 {
                    dy = size as f64 - dy;
                }
                if dx >= r || dy >= r {
                    continue;
                }
                // What Windows cuts off itself already shows what is behind, and
                // the shadow of the window too.
                if dx < usual && dy < usual && (usual - dx).hypot(usual - dy) > usual + 0.8 {
                    continue;
                }
                let far = (r - dx).hypot(r - dy);
                let outside = (far - r + 0.5).clamp(0.0, 1.0);
                let edge = if lined { (far - r + 1.5).clamp(0.0, 1.0) - outside } else { 0.0 };
                let under = behind[y as usize * size as usize + x];
                let part = |shift: u32| {
                    let of = |colour: u32| (colour >> shift & 0xff) as f64;
                    ((of(under) * outside * shade + of(line) * edge) as u32) << shift
                };
                let alpha = ((outside + edge) * 255.0) as u32;
                if alpha > 0 {
                    *one = alpha << 24 | part(16) | part(8) | part(0);
                }
            }
        }
        c.show_in(self.pieces[i].get(), Point { x: at.0, y: at.1 });
        call!(ShowWindow, self.pieces[i].get(), SW_SHOW_NO_FOCUS);
    }

    /// Keeps the pieces right over their window, and under everything that lies
    /// over it.
    pub fn follow(&self, window: usize, lid: usize) {
        // The last one is on top: the corners lie over the lid too.
        let all: Vec<usize> = std::iter::once(lid).chain(self.pieces.iter().map(Cell::get)).filter(|one| *one != 0).collect();
        let ours = |one: usize| all.contains(&one);
        let (mut over, mut count) = (call!(GetWindow, window, 3), 0);
        while over != 0 && ours(over) {
            over = call!(GetWindow, over, 3);
            count += 1;
        }
        if count == all.len() {
            return;
        }
        if over != 0 && extra_style_of(over) & EX_TOP != 0 {
            over = FIRST; // it is the first of the normal ones
        }
        for one in all {
            put_after(one, over, 0);
        }
    }
}

/// Reads the wallpaper beside the rest, in case the desktop is busy.
fn fetch(places: BTreeSet<Place>, size: i32) {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    beside(move || {
        if let Some(found) = read_behind(places, size) {
            _ = FOUND.lock().map(|mut to| *to = found);
            post(MSG_BACKDROP, 0, 0);
        }
        BUSY.store(false, Relaxed);
    });
}

fn read_behind(places: BTreeSet<Place>, size: i32) -> Option<Parts> {
    let desktop = Some(find_window("Progman")).filter(|one| *one != 0)?;
    let all = outer_rect(desktop);
    let mut c = Canvas::new(all.width(), all.height());
    if !c.is_ready() || call!(PrintWindow, desktop, c.dc, 2) as u32 == 0 {
        return None;
    }
    let area = c.area;
    let bits = c.bits();
    let colour = |x: i32, y: i32| if area.has(x, y) { bits[(y * area.right + x) as usize] & 0xffffff } else { 0 };
    let part = |(left, top): Place| (0..size * size).map(|i| colour(left - all.left + i % size, top - all.top + i / size)).collect();
    Some(places.into_iter().map(|at| (at, part(at))).collect())
}
