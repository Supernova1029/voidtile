//! Workspaces slide in and out. The windows themselves stay where they are: over
//! them lies a window of our own, in which Windows shows live pictures of them.
//! So a slow program can't make it stutter, and nothing is in the wrong place if
//! we should be stopped halfway.

use crate::app::*;
use crate::canvas::paint;
use crate::desk::*;
use crate::layout::{Point, Rect};
use crate::lids::{patch, Patch};
use crate::manager::*;
use crate::motion::{between, Movement};
use crate::special::stacked;
use crate::taskbar::find_window;
use crate::tile::*;
use crate::veil::is_veiled;
use crate::win32::*;
use crate::{call, is, shell};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Says what kind of movement it is.
#[derive(Clone, Copy, Default)]
pub struct Sliding {
    pub special: bool,
    pub opening: bool,
    /// 1: the new ones come from the right.
    pub way: i32,
}

pub struct Slider {
    kind: Sliding,
    how: Movement,
    window: usize,
    area: Rect,
    /// The picture of the wallpaper.
    desktop: usize,
    pictures: Vec<LivePicture>,
    asked: Instant,
    began: Moment,
    /// When the old windows were told to go.
    hid: Moment,
    over: Arc<AtomicBool>,
}

/// The live picture of a window.
struct LivePicture {
    thumb: usize,
    /// Hides its buttons.
    patch: Patch,
    tile: Rc<Tile>,
    /// It doesn't move.
    stays: bool,
    comes: bool,
    /// The picture has the invisible edge too.
    whole: bool,
    /// Where the window was at the start.
    was: Rect,
}

thread_local! {
    /// Until when there are no movements, because Windows was too busy for the
    /// last one.
    static REST: Moment = const { Cell::new(None) };
}

/// A step that the program hasn't done yet.
pub static STEP_ASKED: AtomicBool = AtomicBool::new(false);

pub extern "system" fn slide_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    if id == WM_PAINT {
        paint(window, |c| c.fill(c.area, 0));
        return 0;
    }
    otherwise(window, id, w, l)
}

/// Asks Windows for a live picture of one window in another one.
pub fn register_picture(inside: usize, window: usize) -> usize {
    let mut thumb = 0usize;
    if call!(DwmRegisterThumbnail, inside, window, &mut thumb) as u32 != 0 {
        return 0;
    }
    thumb
}

pub fn drop_picture(thumb: usize) {
    if thumb != 0 {
        call!(DwmUnregisterThumbnail, thumb);
    }
}

pub fn picture_size(thumb: usize) -> Point {
    let mut size = Point::default();
    if thumb != 0 {
        // Windows can hang for seconds if there is none.
        call!(DwmQueryThumbnailSourceSize, thumb, &mut size);
    }
    size
}

/// Places a live picture in the window that it is for. `from` is the part to
/// show, or empty for all of it.
pub fn place_picture(thumb: usize, at: Rect, from: Rect, strong: f64) {
    /// The fields stand close together, without any filling.
    #[repr(C, packed)]
    struct Properties {
        flags: u32,
        at: Rect,
        from: Rect,
        strong: u8,
        visible: u32,
        inside: u32,
    }
    if thumb != 0 {
        let flags = if from.is_empty() { 1 | 4 | 8 } else { 1 | 2 | 4 | 8 };
        let how = Properties { flags, at, from, strong: (255.0 * strong.clamp(0.0, 1.0)) as u8, visible: 1, inside: 0 };
        call!(DwmUpdateThumbnailProperties, thumb, &how);
    }
}

fn moved(r: Rect, x: i32, y: i32) -> Rect {
    Rect::new(r.left + x, r.top + y, r.right + x, r.bottom + y)
}

impl Slider {
    fn register(&self, window: usize) -> usize {
        if pretending() || self.asked.elapsed() > Duration::from_millis(120) {
            return 0; // an invisible desktop has no pictures
        }
        register_picture(self.window, window)
    }

    fn show(&self, thumb: usize, at: Rect, from: Rect, strong: f64) {
        place_picture(thumb, moved(at, -self.area.left, -self.area.top), from, strong);
    }

    /// Puts all pictures where they are after a part of the movement.
    fn draw(&self, dim_special: i32, part: f64) {
        let (kind, how) = (self.kind, self.how);
        let mut dark = 0.0;
        if kind.special {
            dark = dim_special as f64 / 100.0 * if kind.opening { part } else { 1.0 - part };
        }
        if self.desktop != 0 {
            let all = outer_rect(find_window("Progman"));
            self.show(self.desktop, self.area, moved(self.area, -all.left, -all.top), 1.0 - dark);
        }
        let mut far = if how.vertical { self.area.height() } else { self.area.width() };
        if how.part > 0.0 {
            far = (far as f64 * how.part) as i32;
        } else if how.fade {
            far = 0;
        }
        for one in &self.pictures {
            let (outer, seen, slot) = (outer_rect(one.tile.window), seen_rect(one.tile.window), one.tile.slot.get());
            let mut at = seen;
            if !slot.is_empty() && !one.tile.full() {
                if one.comes {
                    at = slot;
                } else if one.stays {
                    at = between(one.was, slot, part); // the others make room, or get it back
                }
            }
            let sight = at;
            if one.whole {
                at = Rect::new(
                    at.left + outer.left - seen.left,
                    at.top + outer.top - seen.top,
                    at.right + outer.right - seen.right,
                    at.bottom + outer.bottom - seen.bottom,
                );
            }
            let (mut strong, moving) = match () {
                _ if one.stays => (1.0 - dark, 0.0),
                _ if one.comes => (1.0, 1.0 - part),
                _ => (1.0, -part),
            };
            if !one.stays && how.fade {
                strong = if one.comes { part } else { 1.0 - part };
            }
            // A special one comes from above, and goes there again.
            let way = match kind {
                Sliding { special: true, .. } if one.comes => -1,
                Sliding { special: true, .. } => 1,
                kind => kind.way,
            };
            let by = (moving * far as f64 * way as f64) as i32;
            let go = |r: Rect| if how.vertical { moved(r, 0, by) } else { moved(r, by, 0) };
            self.show(one.thumb, go(at), Rect::default(), strong);
            one.patch.place(one.tile.window, moved(go(sight), -self.area.left, -self.area.top), strong);
        }
    }
}

impl Manager {
    /// Gives the windows on the screen, from back to front.
    pub fn shown(&self) -> Vec<Rc<Tile>> {
        let mut list = self.list();
        list.retain(|t| self.on(t) && !t.waiting.get() && t.is_visible() && !t.is_iconic());
        stacked(list)
    }

    /// Starts the movement from the windows that were there to the new ones. The
    /// caller has already changed which workspace is on the screen.
    pub fn slide_to(&self, before: &[Rc<Tile>], come: &[Rc<Tile>], kind: Sliding) {
        let c = self.config();
        let how = c.move_of(if kind.special { "specialWorkspace" } else { "workspaces" });
        let resting = REST.with(|rest| rest.get().is_some_and(|until| Instant::now() < until));
        if how.ms <= 0 || self.paused.get() || resting || before.len() + come.len() == 0 {
            return;
        }
        let monitor = primary_monitor();
        let about = about_monitor(monitor);
        let inside = |t: &&Rc<Tile>| t.monitor.get() == monitor || t.monitor.get() == 0;
        let area = match () {
            _ if before.iter().chain(come).filter(inside).any(|t| t.full()) => about.full, // it covers the bar too
            _ if self.only.is_empty() => about.work,
            _ => leaves(&c, about.full, about.work),
        };
        crate::curtain::hurry();
        let window = new_window("voidtile.slide", "", slide_proc, WS_POPUP, EX_TOOL | EX_TOP | EX_NO_ACTIVATE | EX_LAYERED | EX_THROUGH, area);
        if window == 0 {
            return;
        }
        let mut s = Slider {
            kind,
            how,
            window,
            area,
            desktop: 0,
            pictures: Vec::new(),
            asked: Instant::now(),
            began: Moment::default(),
            hid: Moment::default(),
            over: Arc::default(),
        };
        call!(SetLayeredWindowAttributes, window, 0, 255, 2);
        set_attribute(window, NO_FADING, 1);
        let desktop = find_window("Progman");
        if desktop != 0 {
            s.desktop = s.register(desktop);
        }
        let come = stacked(come.to_vec());
        for (t, comes) in before.iter().map(|t| (t, false)).chain(come.iter().map(|t| (t, true))).filter(|(t, _)| inside(t)) {
            // Windows would fade it in or out by itself, on top of this.
            set_attribute(t.window, NO_FADING, 1);
            let thumb = s.register(t.window);
            let outer = outer_rect(t.window);
            let whole = thumb != 0 && picture_size(thumb) == Point { x: outer.width(), y: outer.height() };
            let patch = if thumb == 0 { Patch::default() } else { patch(window, t.window) };
            s.pictures.push(LivePicture { thumb, patch, tile: t.clone(), stays: self.on(t) && !comes, comes, whole, was: seen_rect(t.window) });
        }
        let s = Rc::new(s);
        self.slide.replace(Some(s.clone()));
        if s.asked.elapsed() > Duration::from_millis(120) {
            // Nobody wants to wait for that.
            REST.set(Some(Instant::now() + Duration::from_secs(10)));
            self.pack(&s);
            return;
        }
        s.draw(c.dim_special, 0.0);
        // Under the bar and the frame, and over all windows.
        put_after(window, shell::lowest(), 0);
        call!(ShowWindow, window, SW_SHOW_NO_FOCUS);
        call!(UpdateWindow, window);
        // While the screen is off, Windows may not draw anything for a long time.
        set_timer(TIMER_SLIDE, 40);
        let over = s.over.clone();
        beside(move || {
            // in step with the screen
            while !over.load(Relaxed) {
                let start = Instant::now();
                if !pretending() {
                    call!(DwmFlush);
                }
                if start.elapsed() < Duration::from_millis(2) {
                    sleep(Duration::from_millis(8));
                }
                if !STEP_ASKED.swap(true, Relaxed) {
                    post(MSG_SLIDE, 0, 0);
                }
            }
        });
    }

    /// Goes on with the movement.
    pub fn slide_step(&self) {
        let Some(s) = self.slide.borrow().clone() else { return };
        if s.began.get().is_none() {
            let late = s.asked.elapsed().as_millis();
            for t in s.pictures.iter().filter(|one| one.comes).map(|one| &one.tile) {
                if late < 150 && !t.is_visible() {
                    return; // its picture would still be empty
                }
                let slot = t.slot.get();
                if late < 250 && !slot.is_empty() && !t.full() && seen_rect(t.window) != slot {
                    return; // or have the wrong size
                }
            }
            mark(&s.began);
        }
        let gone = since(&s.began);
        s.draw(self.config().dim_special, s.how.at(gone));
        if gone < s.how.long() {
            return;
        }
        if s.hid.get().is_none() {
            mark(&s.hid);
            self.send_away();
            return;
        }
        // Or it would be seen for a moment, or the desktop where one should be.
        let late =
            |t: &Rc<Tile>| if self.on(t) { is_veiled(t.window) } else { is!(IsWindowVisible, t.window) && cloak_of(t.window) == 0 && !is_hung(t.window) };
        if within(&s.hid, 300) && self.list().iter().any(late) {
            return;
        }
        self.end_slide();
    }

    /// Hides all windows that are not in this workspace.
    fn send_away(&self) {
        for t in self.list() {
            if !self.on(&t) && !t.fixed.get() && t.is_visible() {
                self.away(&t, true);
                self.ask(&t, SW_HIDE);
            }
        }
    }

    /// Stops the movement, wherever it is.
    pub fn end_slide(&self) {
        let Some(s) = self.slide.borrow().clone() else { return };
        kill_timer(TIMER_SLIDE);
        self.pack(&s);
        if s.hid.get().is_none() {
            self.send_away();
        }
        set_timer(TIMER_SETTLE, 50);
    }

    /// Puts everything away that was needed for the movement.
    fn pack(&self, s: &Slider) {
        self.slide.replace(None);
        s.over.store(true, Relaxed);
        for one in &s.pictures {
            drop_picture(one.thumb);
            one.patch.end();
            if self.on(&one.tile) {
                set_attribute(one.tile.window, NO_FADING, 0); // the others when they are back
            }
        }
        drop_picture(s.desktop);
        call!(DestroyWindow, s.window);
    }
}
