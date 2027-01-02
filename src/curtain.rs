//! Windows lets us hide a new window only once its desktop has heard of it. By
//! then it was on the screen for a picture or two. So for that time a window of
//! our own lies over it, with live pictures of what was there before. To make
//! those takes long when a window has just come, so they are ready before it.
//!
//! Windows that one can see through lose their blur in a live picture. So if
//! there is time, a photo of the screen takes its place.
//!
//! New windows also make their entrance here: as a live picture that grows in a
//! window of its own. The real one is uncovered when it has arrived.

use crate::app::app;
use crate::call;
use crate::canvas::Canvas;
use crate::desk::*;
use crate::layout::{Point, Rect};
use crate::motion::{between, Movement};
use crate::slide::{drop_picture, picture_size, place_picture, register_picture, slide_proc};
use crate::taskbar::find_window;
use crate::veil::{any_awaited, cloak};
use crate::win32::*;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Until nothing has changed for so long, in milliseconds.
const REST: usize = 120;
/// For so long Windows may still show one that it has hidden, in milliseconds.
const HOLD: usize = 150;
/// A program that makes a maximized window mostly shows it within this time.
const SOON: usize = 400;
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
/// Those that are ready for it.
static WAITING: Mutex<Vec<(usize, Movement)>> = Mutex::new(Vec::new());

thread_local! {
    /// Each window, and its picture.
    static PICTURES: RefCell<Vec<(usize, usize)>> = const { RefCell::new(Vec::new()) };
    static MONITOR: Cell<usize> = const { Cell::new(0) };
    static UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
    static TRIES: Cell<u32> = const { Cell::new(0) };
    /// The window in which the new ones come in.
    static STAGE: Cell<usize> = const { Cell::new(0) };
}

/// Starts the thread that makes the pictures.
pub fn prepare() {
    if pretending() {
        return; // an invisible desktop has no pictures
    }
    with_objects(|| {
        let make = || {
            let window =
                new_window("voidtile.curtain", "", curtain_proc, WS_POPUP, EX_TOOL | EX_TOP | EX_NO_ACTIVATE | EX_LAYERED | EX_THROUGH, Rect::default());
            set_attribute(window, NO_FADING, 1);
            window
        };
        let (window, stage) = (make(), make());
        if window != 0 && stage != 0 {
            call!(SetLayeredWindowAttributes, window, 0, 255, 2);
            STAGE.set(stage);
            STILL.store(make(), SeqCst); // it gets a photo, and those need another kind of window
            WINDOW.store(window, SeqCst);
            crate::veil::pump();
        }
    });
}

extern "system" fn curtain_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    match id {
        MSG_ARM => {
            MONITOR.set(monitor_of(w));
            if l != 0 {
                refresh();
                TRIES.set(0);
                take_photo(window);
            }
            call!(SetTimer, window, TIMER_REST, REST, 0);
        }
        MSG_UP => {
            UNTIL.set(Some(Instant::now() + Duration::from_millis(w as u64)));
            call!(SetTimer, window, TIMER_UP, 10, 0);
        }
        MSG_ENTER => {
            let next = WAITING.lock().ok().and_then(|mut all| all.pop());
            if let Some((new, how)) = next {
                enter(new, how);
            }
        }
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
    ENTRANCES.store(WINDOW.load(SeqCst) != 0 && app().manager.config().move_of("windowsIn").ms > 0, SeqCst);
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
    for (_, thumb) in PICTURES.take() {
        drop_picture(thumb);
    }
    let Some(now) = now else { return };
    for (one, _) in now.windows.iter().rev() {
        let thumb = register_picture(WINDOW.load(SeqCst), *one);
        place(now.full, *one, thumb);
        PICTURES.with_borrow_mut(|all| all.push((*one, thumb)));
    }
    _ = SCENE.lock().map(|mut scene| *scene = Some(now));
}

/// Puts a picture where its window is.
fn place(full: Rect, window: usize, thumb: usize) {
    place_picture(thumb, from_corner(full, sized(window, thumb, seen_rect(window))), Rect::default(), 1.0);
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
    if busy {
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
    PICTURES.with_borrow(|all| all.iter().for_each(|(window, thumb)| place(full, *window, *thumb)));
}

/// Gives what can be seen on a screen, from front to back.
fn look(monitor: usize) -> Option<Scene> {
    let (full, desktop) = (about_monitor(monitor).full, find_window("Progman"));
    if full.is_empty() || desktop == 0 {
        return None;
    }
    let (mut below, mut windows) = (OVER_ALL, Vec::new());
    for one in all_windows() {
        if !crate::is!(IsWindowVisible, one) || crate::is!(IsIconic, one) || cloak_of(one) != 0 {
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

/// Does that before the window is on the screen.
pub fn draw_early(new: usize) {
    if !is_clear() {
        cover(new, SOON);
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
    UP.store(window, SeqCst);
    call!(SetWindowPos, window, below, full.left, full.top, full.width(), full.height(), POS_NO_ACTIVATE | POS_SHOW);
    tell(MSG_UP, long, 0);
}

/// Shows a window that was hidden until now, and is in its place.
pub fn present(window: usize, how: Movement) {
    if !has_entrances() || how.ms <= 0 {
        let _ = cloak(window, false);
        crate::veil::lift_after();
        return;
    }
    _ = WAITING.lock().map(|mut all| all.insert(0, (window, how)));
    tell(MSG_ENTER, 0, 0);
}

/// Takes it away, when the window under it can be seen.
pub fn lift() {
    tell(MSG_DOWN, 0, 0);
}

/// Lets a picture of the new window come in, and then shows the window itself.
fn enter(new: usize, how: Movement) {
    while let Some(left) = UNTIL.get().and_then(|until| until.checked_duration_since(Instant::now())).filter(|_| is_up()) {
        follow();
        std::thread::sleep(left.min(Duration::from_millis(8)));
    }
    down();
    let (stage, full) = (STAGE.get(), about_monitor(monitor_of(new)).full);
    let below = look(monitor_of(new)).map_or(OVER_ALL, |scene| scene.below);
    let (from, thumb) = (how.entrance(seen_rect(new), full), register_picture(stage, new));
    let show = |at: Rect, strong: f64| {
        // A window can't be partly over the edge of the screen without being on
        // the next one, so it ends there.
        let part = Rect::new(at.left.max(full.left), at.top.max(full.top), at.right.min(full.right), at.bottom.min(full.bottom));
        call!(SetLayeredWindowAttributes, stage, 0, (strong.clamp(0.0, 1.0) * 255.0) as u32, 2);
        place_picture(thumb, from_corner(part, sized(new, thumb, at)), Rect::default(), 1.0);
        if !part.is_empty() {
            call!(SetWindowPos, stage, below, part.left, part.top, part.width(), part.height(), POS_NO_ACTIVATE | POS_SHOW);
        }
        call!(DwmFlush);
    };
    if thumb != 0 {
        // Windows needs a moment for a window that wasn't there, and the first part
        // would be lost.
        show(from, 0.0);
        show(from, 0.0);
        let began = Instant::now();
        while began.elapsed() < how.long() && crate::is!(IsWindow, new) {
            let part = how.at(began.elapsed());
            // It may still change its size.
            show(between(from, seen_rect(new), part), if how.fade { part } else { 1.0 });
        }
        show(seen_rect(new), 1.0);
    }
    let _ = cloak(new, false).recv_timeout(Duration::from_millis(300));
    for _ in 0..3 {
        call!(DwmFlush); // the window has to be on the screen first
    }
    call!(ShowWindow, stage, SW_HIDE);
    drop_picture(thumb);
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
