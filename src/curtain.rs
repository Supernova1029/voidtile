//! Windows lets us hide a new window only once its desktop has heard of it. By
//! then it was on the screen for a picture or two. So for that time a window of
//! our own lies over it, with live pictures of what was there before. To make
//! those takes long when a window has just come, so they are ready before it.
//!
//! Windows that one can see through lose their blur in a live picture. So if
//! there is time, a photo of the screen takes its place.
//!
//! New windows also make their entrance here: each as a live picture that grows in
//! a window of its own. The real one is uncovered when it has arrived. That has
//! another thread, so that several can come at once, and be covered meanwhile.

use crate::app::app;
use crate::call;
use crate::canvas::Canvas;
use crate::desk::*;
use crate::layout::{Point, Rect};
use crate::lids::{patch, Patch};
use crate::motion::{between, Movement};
use crate::slide::{drop_picture, picture_size, place_picture, register_picture, slide_proc};
use crate::taskbar::find_window;
use crate::veil::{any_awaited, cloak, is_awaited, is_stowed, show_new};
use crate::win32::*;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::Receiver;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Until nothing has changed for so long, in milliseconds.
const REST: usize = 120;
/// For so long Windows may still show one that it has hidden, in milliseconds.
const HOLD: usize = 150;
/// Most programs show a window within this time after they made it. A photo stands
/// still, so that one stays for a shorter time.
const SOON: usize = 600;
const SOON_STILL: usize = 300;
/// A photo is good for so long. Then another one is taken, but not for ever.
const PHOTO: Duration = Duration::from_millis(600);
const PHOTOS: u32 = 8;
const MSG_ARM: u32 = WM_APP + 1;
const MSG_UP: u32 = WM_APP + 2;
const MSG_ENTER: u32 = WM_APP + 3;
const MSG_DOWN: u32 = WM_APP + 4;
const TIMER_REST: usize = 1;
const TIMER_UP: usize = 2;
const TIMER_PHOTO: usize = 3;

/// What the pictures show.
#[derive(Clone, PartialEq)]
struct Scene {
    /// The screen that it's for.
    full: Rect,
    /// The window that it has to be under, or `OVER_ALL`.
    below: usize,
    windows: Vec<(usize, Rect)>,
}

static WINDOW: AtomicUsize = AtomicUsize::new(0);
/// It's there if the pictures are ready.
static SCENE: Mutex<Option<Scene>> = Mutex::new(None);
/// The window that lies over all now, or 0.
static UP: AtomicUsize = AtomicUsize::new(0);
/// The one with the photo, and the screen that is on it, and since when.
static STILL: AtomicUsize = AtomicUsize::new(0);
static TAKEN: Mutex<Option<(Rect, Instant)>> = Mutex::new(None);
/// New windows have a movement of their own.
static ENTRANCES: AtomicBool = AtomicBool::new(false);
/// The window that is told about them, the pictures that are on their way, from
/// front to back, and whether they have to arrive now.
static HALL: AtomicUsize = AtomicUsize::new(0);
static STAGES: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static HURRY: AtomicBool = AtomicBool::new(false);
/// Those that are ready for it.
static WAITING: Mutex<Vec<(usize, Movement)>> = Mutex::new(Vec::new());

thread_local! {
    /// Each window, its picture, and what hides its buttons.
    static PICTURES: RefCell<Vec<(usize, usize, Patch)>> = const { RefCell::new(Vec::new()) };
    static MONITOR: Cell<usize> = const { Cell::new(0) };
    static UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
    static TRIES: Cell<u32> = const { Cell::new(0) };
    static PLAYING: Cell<bool> = const { Cell::new(false) };
}

/// Starts the thread that makes the pictures.
pub fn prepare() {
    if pretending() {
        return; // an invisible desktop has no pictures
    }
    with_objects(|| {
        let window = make();
        if window != 0 {
            call!(SetLayeredWindowAttributes, window, 0, 255, 2);
            STILL.store(make(), SeqCst); // it gets a photo, and those need another kind of window
            WINDOW.store(window, SeqCst);
            crate::veil::pump();
        }
    });
    with_objects(|| {
        HALL.store(make(), SeqCst);
        crate::veil::pump();
    });
}

fn make() -> usize {
    let window = new_window("voidtile.curtain", "", curtain_proc, WS_POPUP, EX_TOOL | EX_TOP | EX_NO_ACTIVATE | EX_LAYERED | EX_THROUGH, Rect::default());
    set_attribute(window, NO_FADING, 1);
    window
}

extern "system" fn curtain_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    match id {
        MSG_ARM => {
            MONITOR.set(monitor_of(w));
            if l != 0 {
                refresh();
                TRIES.set(0);
                take_photo(window);
                if is_awaited(w) {
                    draw_early(w);
                }
            }
            call!(SetTimer, window, TIMER_REST, REST, 0);
        }
        MSG_UP => {
            UNTIL.set(Some(Instant::now() + Duration::from_millis(w as u64)));
            call!(SetTimer, window, TIMER_UP, 10, 0);
        }
        MSG_ENTER => play(),
        MSG_DOWN => down(),
        WM_TIMER if w == TIMER_PHOTO => take_photo(window),
        WM_TIMER if w == TIMER_REST && !is_up() => {
            call!(KillTimer, window, TIMER_REST);
            refresh();
        }
        WM_TIMER if w == TIMER_UP => match UNTIL.get() {
            Some(until) if Instant::now() < until => follow(),
            _ => down(),
        },
        _ => return slide_proc(window, id, w, l),
    }
    0
}

fn tell(what: u32, w: usize, l: usize) {
    let window = WINDOW.load(SeqCst);
    if window != 0 {
        call!(PostMessageW, window, what, w, l);
    }
}

/// Gets ready for the next new window, on the screen with this one. It's for
/// whenever something has changed, and `now` if a window is on its way.
pub fn arm(near: usize, now: bool) {
    ENTRANCES.store(HALL.load(SeqCst) != 0 && app().manager.config().move_of("windowsIn").ms > 0, SeqCst);
    tell(MSG_ARM, near, now as usize);
}

/// Tells whether new windows come in with a movement here. If not, they have to
/// move themselves.
pub fn has_entrances() -> bool {
    ENTRANCES.load(SeqCst)
}

fn is_up() -> bool {
    UP.load(SeqCst) != 0
}

fn forget_scene() {
    _ = SCENE.lock().map(|mut scene| scene.take());
}

/// Makes the pictures, if something has changed since.
fn refresh() {
    if is_up() {
        return;
    }
    let now = look(MONITOR.get());
    match SCENE.lock() {
        Ok(mut scene) if *scene != now && !is_up() => {
            if let (Some(before), Some(now)) = (scene.as_mut(), &now) {
                if (before.full, &before.windows) == (now.full, &now.windows) {
                    before.below = now.below;
                    return; // the pictures are still right
                }
            }
            *scene = None;
        }
        _ => return,
    }
    for (_, thumb, patch) in PICTURES.take() {
        drop_picture(thumb);
        patch.end();
    }
    let Some(now) = now else { return };
    for (one, _) in now.windows.iter().rev() {
        let thumb = register_picture(WINDOW.load(SeqCst), *one);
        let patch = patch(WINDOW.load(SeqCst), *one);
        place(now.full, *one, thumb, patch);
        PICTURES.with_borrow_mut(|all| all.push((*one, thumb, patch)));
    }
    _ = SCENE.lock().map(|mut scene| *scene = Some(now));
}

/// Puts a picture where its window is.
fn place(full: Rect, window: usize, thumb: usize, patch: Patch) {
    place_picture(thumb, from_corner(full, sized(window, thumb, seen_rect(window))), Rect::default(), 1.0);
    patch.place(window, from_corner(full, seen_rect(window)), 1.0);
}

/// Gives the place for a picture, so that what one sees of the window is at `at`.
/// Most pictures have its invisible edge too.
fn sized(window: usize, thumb: usize, at: Rect) -> Rect {
    let (size, outer, seen) = (picture_size(thumb), outer_rect(window), seen_rect(window));
    if (size.x, size.y) != (outer.width(), outer.height()) || seen.is_empty() {
        return at;
    }
    let (wide, high) = (at.width() as f64 / seen.width() as f64, at.height() as f64 / seen.height() as f64);
    let part = |n: i32, by: f64| (n as f64 * by).round() as i32;
    Rect::new(
        at.left - part(seen.left - outer.left, wide),
        at.top - part(seen.top - outer.top, high),
        at.right + part(outer.right - seen.right, wide),
        at.bottom + part(outer.bottom - seen.bottom, high),
    )
}

fn from_corner(full: Rect, r: Rect) -> Rect {
    Rect::new(r.left - full.left, r.top - full.top, r.right - full.left, r.bottom - full.top)
}

/// Gives the screen that the live pictures are for.
fn screen() -> Rect {
    SCENE.lock().ok().and_then(|scene| scene.as_ref().map(|one| one.full)).unwrap_or_default()
}

/// Tells whether the wallpaper shines through one of the windows.
fn is_clear() -> bool {
    // Only windows that draw in the newer way can be see-through like that. The
    // others look right in a live picture, and that one can move. The last one
    // is the wallpaper, and nothing shines through that.
    const NEWER: u32 = 0x00200000;
    SCENE.lock().is_ok_and(|scene| scene.as_ref().is_some_and(|one| one.windows.iter().rev().skip(1).any(|(window, _)| extra_style_of(*window) & NEWER != 0)))
}

/// Keeps a photo of the screen ready for as long as a new window may come.
fn take_photo(window: usize) {
    call!(KillTimer, window, TIMER_PHOTO);
    if is_up() {
        return;
    }
    let full = about_monitor(MONITOR.get()).full;
    TRIES.set(TRIES.get() + 1);
    if TRIES.get() > PHOTOS || !any_awaited() {
        _ = TAKEN.lock().map(|mut taken| taken.take());
        Canvas::new(1, 1).fill_window(STILL.load(SeqCst), Point::default()); // gives the memory back
        return;
    }
    if !is_clear() {
        _ = TAKEN.lock().map(|mut taken| taken.take());
        call!(SetTimer, window, TIMER_PHOTO, PHOTO.as_millis() as usize, 0);
        return;
    }
    // What moves or goes away by itself must not stay on it.
    let moving = ["panel", "stage", "dim", "dark", "slide", "switcher"];
    let busy = all_windows().into_iter().any(|one| {
        crate::is!(IsWindowVisible, one) && class_of(one).strip_prefix("voidtile.").is_some_and(|kind| moving.contains(&kind)) && outer_rect(one).width() > 1
    });
    if busy || !STAGES.lock().is_ok_and(|all| all.is_empty()) {
        _ = TAKEN.lock().map(|mut taken| taken.take());
        call!(SetTimer, window, TIMER_PHOTO, 60, 0);
        return;
    }
    let photo = Canvas::photo(full);
    if photo.is_ready() {
        photo.fill_window(STILL.load(SeqCst), Point { x: full.left, y: full.top });
        _ = TAKEN.lock().map(|mut taken| *taken = Some((full, Instant::now())));
    }
    call!(SetTimer, window, TIMER_PHOTO, PHOTO.as_millis() as usize - 100, 0);
}

/// While it is up, the other windows may begin to make room.
fn follow() {
    if UP.load(SeqCst) != WINDOW.load(SeqCst) {
        return; // a photo stays as it is
    }
    let full = screen();
    PICTURES.with_borrow(|all| all.iter().for_each(|(window, thumb, patch)| place(full, *window, *thumb, *patch)));
}

/// Gives what can be seen on a screen, from front to back.
fn look(monitor: usize) -> Option<Scene> {
    let (full, desktop) = (about_monitor(monitor).full, find_window("Progman"));
    if full.is_empty() || desktop == 0 {
        return None;
    }
    let (mut below, mut windows) = (OVER_ALL, Vec::new());
    for one in all_windows() {
        if !crate::is!(IsWindowVisible, one)
            || crate::is!(IsIconic, one)
            || cloak_of(one) != 0
            || matches!(class_of(one).as_str(), "voidtile.curtain" | "voidtile.lid")
        {
            continue;
        }
        if extra_style_of(one) & EX_TOP != 0 {
            below = one; // it stays over this
            continue;
        }
        let r = outer_rect(one);
        let apart = r.is_empty() || r.right <= full.left || r.left >= full.right || r.bottom <= full.top || r.top >= full.bottom;
        if apart || of_windows(one) {
            continue;
        }
        if class_of(one) == "voidtile.behind" {
            return None; // it makes the rest darker, and a picture can't show that
        }
        windows.push((one, r));
        if seen_rect(one) == full || windows.len() > 30 {
            break; // nothing behind it can be seen
        }
    }
    windows.push((desktop, outer_rect(desktop)));
    Some(Scene { full, below, windows })
}

/// Covers a new window with what lies behind it, if that is ready.
pub fn draw(new: usize) {
    cover(new, HOLD);
}

/// Does that before the window is on the screen. Once it is there, it's too late
/// for one picture, if that one is made right then.
pub fn draw_early(new: usize) {
    if !is_clear() {
        cover(new, SOON);
    } else if TAKEN.lock().is_ok_and(|taken| taken.is_some()) {
        cover(new, SOON_STILL);
    }
}

fn cover(new: usize, long: usize) {
    if is_up() {
        tell(MSG_UP, long, 0);
        return;
    }
    let full = about_monitor(monitor_of(new)).full;
    let photo = TAKEN.lock().is_ok_and(|taken| taken.is_some_and(|(area, at)| area == full && at.elapsed() < PHOTO));
    let (window, below) = match SCENE.lock().as_deref() {
        Ok(Some(scene)) if scene.full != full || scene.below != OVER_ALL && !crate::is!(IsWindow, scene.below) => return,
        Ok(Some(scene)) if photo => (STILL.load(SeqCst), scene.below),
        Ok(Some(scene)) if scene.windows.iter().all(|(one, r)| crate::is!(IsWindowVisible, *one) && outer_rect(*one) == *r) => {
            (WINDOW.load(SeqCst), scene.below)
        }
        _ => return, // better without than late
    };
    // Others that are still coming in stay over it.
    let below = STAGES.lock().ok().and_then(|all| all.last().copied()).unwrap_or(below);
    // Another thread may have been faster.
    if UP.compare_exchange(0, window, SeqCst, SeqCst).is_ok() {
        call!(SetWindowPos, window, below, full.left, full.top, full.width(), full.height(), POS_NO_ACTIVATE | POS_SHOW);
    }
    tell(MSG_UP, long, 0);
}

/// Shows a window that was hidden until now, and is in its place.
pub fn present(window: usize, how: Movement) {
    if !has_entrances() || how.ms <= 0 {
        let _ = cloak(window, false);
        crate::veil::lift_after();
        return;
    }
    _ = WAITING.lock().map(|mut all| all.push((window, how)));
    call!(PostMessageW, HALL.load(SeqCst), MSG_ENTER, 0, 0);
}

/// Ends all entrances, because the whole screen is about to change.
pub fn hurry() {
    HURRY.store(STAGES.lock().is_ok_and(|all| !all.is_empty()), SeqCst);
}

/// Takes it away, when the window under it can be seen.
pub fn lift() {
    tell(MSG_DOWN, 0, 0);
}

/// A new window that is coming in.
struct Entrance {
    window: usize,
    how: Movement,
    stage: usize,
    thumb: usize,
    patch: Patch,
    full: Rect,
    from: Rect,
    /// How many pictures of it there were before anything moved.
    shown: u32,
    began: Instant,
    /// Since when the window itself may be seen, and the answer to that.
    there: Option<(Instant, Option<Receiver<bool>>)>,
    /// How many pictures there were since.
    after: u32,
}

/// Lets pictures of the new windows come in, all at once, and then shows the
/// windows themselves.
fn play() {
    if PLAYING.replace(true) {
        return; // it looks for new ones itself
    }
    let mut list: Vec<Entrance> = Vec::new();
    loop {
        let mut m = Message::default();
        while call!(PeekMessageW, &mut m, 0, 0, 0, 1) as i32 != 0 {
            call!(DispatchMessageW, &m);
        }
        let hurry = HURRY.swap(false, SeqCst);
        let new = WAITING.lock().map(|mut all| std::mem::take(&mut *all)).unwrap_or_default();
        list.extend(new.into_iter().map(|(window, how)| Entrance::new(window, how)));
        list.retain_mut(|one| one.go_on(hurry));
        if !list.is_empty() {
            call!(DwmFlush);
        } else if WAITING.lock().is_ok_and(|all| all.is_empty()) {
            break;
        }
    }
    PLAYING.set(false);
}

impl Entrance {
    fn new(window: usize, how: Movement) -> Entrance {
        let (stage, monitor) = (make(), monitor_of(window));
        let full = about_monitor(monitor).full;
        let below = look(monitor).map_or(OVER_ALL, |scene| scene.below);
        call!(SetWindowPos, stage, below, 0, 0, 0, 0, POS_NO_ACTIVATE);
        _ = STAGES.lock().map(|mut all| all.push(stage));
        let (from, thumb) = (how.entrance(seen_rect(window), full), register_picture(stage, window));
        Entrance { window, how, stage, thumb, patch: Patch::default(), full, from, shown: 0, began: Instant::now(), there: None, after: 0 }
    }

    fn show(&mut self, at: Rect, strong: f64) {
        if !self.patch.is_there() {
            self.patch = patch(self.stage, self.window); // they may be found only now
        }
        // A window can't be partly over the edge of the screen without being on
        // the next one, so it ends there.
        let full = self.full;
        let part = Rect::new(at.left.max(full.left), at.top.max(full.top), at.right.min(full.right), at.bottom.min(full.bottom));
        call!(SetLayeredWindowAttributes, self.stage, 0, (strong.clamp(0.0, 1.0) * 255.0) as u32, 2);
        place_picture(self.thumb, from_corner(part, sized(self.window, self.thumb, at)), Rect::default(), 1.0);
        self.patch.place(self.window, from_corner(part, at), 1.0);
        if !part.is_empty() {
            call!(SetWindowPos, self.stage, 0, part.left, part.top, part.width(), part.height(), POS_NO_ORDER | POS_NO_ACTIVATE | POS_SHOW);
        }
    }

    /// Shows the next picture. It reports whether there are more.
    fn go_on(&mut self, hurry: bool) -> bool {
        let new = self.window;
        // It can be closed, minimized, or in another workspace by now.
        let gone = !crate::is!(IsWindowVisible, new) || crate::is!(IsIconic, new) || is_stowed(new);
        if let Some((since, answer)) = &self.there {
            // The window has to be on the screen first, and nothing may lie over it.
            let asked = answer.as_ref().is_some_and(|one| one.try_recv() == Err(std::sync::mpsc::TryRecvError::Empty));
            if asked && since.elapsed() < Duration::from_millis(300) {
                return true;
            }
            self.there = Some((*since, None));
            self.after += 1;
            if !gone && (self.after <= 3 || is_up()) {
                self.show(seen_rect(new), 1.0);
                return true;
            }
            self.end();
            return false;
        }
        if gone || self.thumb == 0 {
            show_new(new);
            self.end();
            return false;
        }
        // Windows needs a moment for a window that wasn't there, and the first part
        // would be lost.
        if self.shown < 2 && !hurry {
            self.shown += 1;
            self.show(self.from, 0.0);
            self.began = Instant::now();
            return true;
        }
        let age = self.began.elapsed();
        if age < self.how.long() && !hurry {
            let part = self.how.at(age);
            // It may still change its size.
            self.show(between(self.from, seen_rect(new), part), if self.how.fade { part } else { 1.0 });
        } else {
            self.show(seen_rect(new), 1.0);
            self.there = Some((Instant::now(), show_new(new)));
        }
        true
    }

    fn end(&self) {
        call!(ShowWindow, self.stage, SW_HIDE);
        _ = STAGES.lock().map(|mut all| all.retain(|one| *one != self.stage));
        drop_picture(self.thumb);
        self.patch.end();
        call!(DestroyWindow, self.stage);
        tell(MSG_ARM, self.window, 0); // it belongs to the pictures now
    }
}

fn down() {
    call!(KillTimer, WINDOW.load(SeqCst), TIMER_UP);
    UNTIL.set(None);
    if !is_up() {
        return;
    }
    for _ in 0..2 {
        follow();
        call!(DwmFlush); // what is under it has to be on the screen first
    }
    call!(ShowWindow, UP.load(SeqCst), SW_HIDE);
    forget_scene();
    _ = TAKEN.lock().map(|mut taken| taken.take());
    UP.store(0, SeqCst);
    let window = WINDOW.load(SeqCst);
    call!(SetTimer, window, TIMER_REST, REST, 0);
    call!(SetTimer, window, TIMER_PHOTO, REST, 0);
}
