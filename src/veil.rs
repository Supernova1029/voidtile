//! A program shows its window where it wants, and often maximized. Until we moved
//! it, that could be seen for a moment. So a new window that isn't in its place
//! is hidden by the part of Windows that also hides those of other virtual
//! desktops. The program doesn't notice, and doesn't have to answer.

use crate::app::*;
use crate::com::*;
use crate::desk::*;
use crate::layout::Rect;
use crate::manager::Manager;
use crate::tile::Tile;
use crate::win32::*;
use crate::{call, curtain, is};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread::sleep;
use std::time::{Duration, Instant};

const SHELL: Guid = Guid(0xC2F03A33, 0x21F5, 0x47FA, [0xB4, 0xBB, 0x15, 0x63, 0x62, 0xA2, 0xF2, 0x39]);
const SERVICES: Guid = Guid(0x6D5140C1, 0x7436, 0x11CE, [0x80, 0x34, 0x00, 0xAA, 0x00, 0x60, 0x09, 0xFA]);
const VIEWS: Guid = Guid(0x1841C6D7, 0x4F9D, 0x42C0, [0xAF, 0x41, 0x87, 0x47, 0x53, 0x8F, 0x10, 0xE5]);
const VIEW: Guid = Guid(0x372E1D3B, 0x38D3, 0x42E4, [0xA1, 0x5B, 0x8A, 0xB2, 0xB1, 0x78, 0xF5, 0x13]);
const VIEW_OF_WINDOW: usize = 6;
const SET_CLOAK: usize = 12;

/// A window that nobody can see for now.
#[derive(Clone, Copy)]
pub struct Veil {
    since: Instant,
    /// How often it was in its place.
    right: u32,
    /// It is new, so it may come in with a movement.
    enters: bool,
}

/// The windows that we hide, for every thread.
static VEILED: Mutex<BTreeSet<usize>> = Mutex::new(BTreeSet::new());
/// The new ones that nobody saw yet, and the place that they were given.
static AWAITED: Mutex<BTreeMap<usize, Rect>> = Mutex::new(BTreeMap::new());

pub fn is_veiled(window: usize) -> bool {
    VEILED.lock().is_ok_and(|all| all.contains(&window))
}

pub fn all_veiled() -> Vec<usize> {
    VEILED.lock().map(|all| all.iter().copied().collect()).unwrap_or_default()
}

pub fn set_veiled(window: usize, on: bool) {
    if let Ok(mut all) = VEILED.lock() {
        if on {
            all.insert(window);
        } else {
            all.remove(&window);
        }
    }
}

/// The windows of other workspaces. They are hidden in the same way, and not
/// really: then they would have to draw themselves anew when they come back, and
/// that could be seen.
static STOWED: Mutex<BTreeSet<usize>> = Mutex::new(BTreeSet::new());

pub fn is_stowed(window: usize) -> bool {
    STOWED.lock().is_ok_and(|all| all.contains(&window))
}

/// Notes that a window isn't in another workspace any more, and tells whether it
/// was.
pub fn unstow(window: usize) -> bool {
    STOWED.lock().is_ok_and(|mut all| all.remove(&window))
}

pub fn await_window(window: usize, place: Rect) {
    // It may have to shrink, and Windows would show that. To say so once it is on
    // the screen is too late.
    set_attribute(window, NO_FADING, 1);
    _ = AWAITED.lock().map(|mut all| all.insert(window, place));
    curtain::arm(window, true);
}

pub fn any_awaited() -> bool {
    AWAITED.lock().is_ok_and(|all| !all.is_empty())
}

pub fn is_awaited(window: usize) -> bool {
    AWAITED.lock().is_ok_and(|all| all.contains_key(&window))
}

/// Is for one that is gone. It always gives false, for `retain`.
pub fn forget(window: usize) -> bool {
    _ = AWAITED.lock().map(|mut all| all.remove(&window));
    false
}

thread_local! {
    /// The desktop of Windows, for the threads that ask it something.
    static DESKTOP: RefCell<Option<Object>> = const { RefCell::new(None) };
}

/// Waits for new windows to show themselves. It has a thread of its own, because
/// every millisecond counts and the other one may be drawing.
pub fn watch_new() {
    extern "system" fn one(_hook: usize, event: u32, window: usize, object: i32, child: i32, _thread: u32, _time: u32) {
        if object != 0 || child != 0 || window == 0 {
            return;
        }
        if event == EVENT_CREATE {
            // It fills the screen from the start, and it may do so at once.
            const MAXIMIZED: u32 = 0x01000000;
            if style_of(window) & (WS_CAPTION | MAXIMIZED | WS_CHILD) == WS_CAPTION | MAXIMIZED {
                curtain::draw_early(window);
            }
            return;
        }
        let place = AWAITED.lock().ok().and_then(|all| all.get(&window).copied());
        if !is!(IsWindowVisible, window) || hidden_by_system(window) {
            return;
        }
        let Some(place) = place else {
            // Some are on the screen from the start. Whether it gets a place is for
            // the other thread to say, but that may be busy.
            let program = style_of(window) & WS_CAPTION == WS_CAPTION && extra_style_of(window) & EX_TOOL == 0;
            if event == EVENT_SHOW && program && !is_veiled(window) && !is!(IsIconic, window) && process_of(window) != std::process::id() {
                curtain::draw(window);
            }
            return;
        };
        forget(window);
        if is!(IsIconic, window) || !is!(IsZoomed, window) && (outer_rect(window) == place && !curtain::has_entrances() || full_screen(window)) {
            set_attribute(window, NO_FADING, 0);
            return; // it is there already
        }
        curtain::draw(window);
        set_veiled(window, true);
        // Also if that says no: it may have worked, and then someone has to show
        // the window again.
        set_cloaked(window, true);
        post(MSG_VEIL, window, 0);
    }
    curtain::prepare();
    with_objects(|| {
        for event in [EVENT_CREATE, EVENT_SHOW, EVENT_UNCLOAK] {
            call!(SetWinEventHook, event, event, 0, one as *const (), 0, 0, 2);
        }
        pump();
    });
}

/// Takes messages for as long as there are any.
pub fn pump() {
    let mut m = Message::default();
    while call!(GetMessageW, &mut m, 0, 0, 0) as i32 > 0 {
        call!(DispatchMessageW, &m);
    }
}

/// Work for the thread that talks to the desktop of Windows.
enum Work {
    Cloak(Cloaking),
    /// Windows may show again how it fades this one in and out.
    Fade(usize),
    /// Takes the curtain away, after what was asked before.
    Lift,
}

struct Cloaking {
    window: usize,
    on: bool,
    /// A later wish for the same window undoes this one.
    turn: u64,
    tries: u32,
    done: Sender<bool>,
}

/// The latest wish for each window, and how many there were.
static TURNS: Mutex<(BTreeMap<usize, u64>, u64)> = Mutex::new((BTreeMap::new(), 0));

/// What the work needs of Windows, so that a test can pretend that it is slow.
#[derive(Clone, Copy)]
struct Hands {
    set: fn(usize, bool) -> bool,
    who: fn(usize) -> u32,
    there: fn(usize) -> bool,
}

/// Hides a window or shows it again, on a thread of its own: the desktop of
/// Windows does the work, and it may be busy.
pub fn cloak(window: usize, on: bool) -> Receiver<bool> {
    let (done, answer) = channel();
    let turn = TURNS.lock().map_or(0, |mut all| {
        all.1 += 1;
        let turn = all.1;
        all.0.insert(window, turn);
        turn
    });
    send(Work::Cloak(Cloaking { window, on, turn, tries: 0, done }), Duration::ZERO);
    answer
}

/// Shows a new window that has arrived, unless its workspace went away meanwhile.
pub fn show_new(window: usize) -> Option<Receiver<bool>> {
    // For as long as this is held, nobody can put it there.
    let stowed = STOWED.lock().ok()?;
    (!stowed.contains(&window)).then(|| cloak(window, false))
}

/// Takes the curtain away after what was asked before.
pub fn lift_after() {
    send(Work::Lift, Duration::ZERO);
}

fn send(work: Work, wait: Duration) {
    static WORKER: OnceLock<Mutex<Sender<(Instant, Work)>>> = OnceLock::new();
    let worker = WORKER.get_or_init(|| {
        let (to, from) = channel();
        let hands = Hands { set: set_cloaked, who: cloak_of, there: |window| is!(IsWindow, window) };
        with_objects(move || work_off(from, hands));
        Mutex::new(to)
    });
    _ = worker.lock().map(|to| to.send((Instant::now() + wait, work)));
}

/// Does one thing after the other. What has to wait doesn't stop the others.
fn work_off(from: Receiver<(Instant, Work)>, hands: Hands) {
    let mut list: Vec<(Instant, Work)> = Vec::new();
    loop {
        let next = list.iter().map(|(when, _)| *when).min();
        let more = match next {
            Some(when) => from.recv_timeout(when.saturating_duration_since(Instant::now())),
            None => from.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match more {
            Ok(one) => list.push(one),
            Err(RecvTimeoutError::Disconnected) if list.is_empty() => return,
            Err(RecvTimeoutError::Disconnected) => sleep(next.map_or(Duration::ZERO, |when| when.saturating_duration_since(Instant::now()))),
            Err(RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        while let Some(i) = list.iter().position(|(when, _)| *when <= now) {
            match list.remove(i).1 {
                Work::Fade(window) => set_attribute(window, NO_FADING, 0),
                Work::Lift => curtain::lift(),
                Work::Cloak(one) => {
                    if let Some((wait, one)) = cloak_now(one, hands) {
                        list.push((now + wait, Work::Cloak(one)));
                    }
                }
            }
        }
    }
}

/// Gives back what has to be tried again, and after how long.
fn cloak_now(mut one: Cloaking, hands: Hands) -> Option<(Duration, Cloaking)> {
    let latest = TURNS.lock().is_ok_and(|all| all.0.get(&one.window) == Some(&one.turn));
    if !latest {
        let _ = one.done.send(false);
        return None;
    }
    let done = (hands.set)(one.window, one.on);
    // It must never stay hidden. A busy desktop needs longer, and meanwhile the
    // others have their turn.
    if !one.on && (hands.there)(one.window) && (hands.who)(one.window) == 2 {
        one.tries += 1;
        if one.tries < 400 {
            return Some((Duration::from_millis(if one.tries > 100 { 1000 } else { 20 }), one));
        }
    }
    if one.on && !done && unstow(one.window) {
        // This window can only be hidden in the usual way.
        set_veiled(one.window, false);
        call!(ShowWindowAsync, one.window, SW_HIDE);
    }
    if !one.on {
        set_veiled(one.window, false); // not before, or it would count as hidden
        _ = TURNS.lock().map(|mut all| all.0.remove(&one.window));
    }
    let _ = one.done.send(done);
    None
}

fn is_busy() -> bool {
    TURNS.lock().is_ok_and(|all| !all.0.is_empty())
}

fn find_views() -> Option<Object> {
    let shell = create(&SHELL, 4, &SERVICES)?;
    let mut views = 0usize;
    ask!(shell, 3, &VIEWS, &VIEWS, &mut views);
    Object::from(views)
}

fn set_cloaked(window: usize, on: bool) -> bool {
    if pretending() {
        // For those of other workspaces, a test can only see the usual way.
        static HID: Mutex<BTreeSet<usize>> = Mutex::new(BTreeSet::new());
        if on && is_stowed(window) {
            _ = HID.lock().map(|mut all| all.insert(window));
            call!(ShowWindowAsync, window, SW_HIDE);
        } else if !on && HID.lock().is_ok_and(|mut all| all.remove(&window)) {
            call!(ShowWindowAsync, window, SW_SHOW_AS_IS);
        } else {
            did(if on { "veil" } else { "unveil" });
        }
        return true;
    }
    let began = Instant::now();
    DESKTOP.with_borrow_mut(|desktop| loop {
        if desktop.is_none() {
            *desktop = find_views();
        }
        let Some(views) = desktop else { return false }; // this Windows doesn't have it
        let mut found = 0usize;
        let result = ask!(views, VIEW_OF_WINDOW, window, &mut found);
        if let Some(found) = Object::from(found) {
            // Another Windows may have another table.
            return found.side(&VIEW).is_some_and(|view| ask!(view, SET_CLOAK, 1, if on { 2 } else { 0 }) == 0);
        }
        if began.elapsed() > Duration::from_millis(100) || !is!(IsWindow, window) {
            return false;
        }
        if matches!(result as u32 >> 16, 0x8007 | 0x8001) {
            *desktop = None; // the desktop was started again
        } else {
            sleep(Duration::from_millis(1)); // it hasn't heard of that window yet
        }
    })
}

impl Manager {
    /// Does the same for windows that were there before, but not on the screen.
    pub fn hide(&self, window: usize) {
        if !self.ready.get()
            || self.paused.get()
            || self.slide.borrow().is_some()
            || self.veils.borrow().contains_key(&window)
            || self.awaited.borrow().contains(&window)
            || style_of(window) & WS_CAPTION != WS_CAPTION
            || is!(IsIconic, window)
            || full_screen(window)
        {
            return;
        }
        let (title, exe) = (text_of(window), program_in(window, process_of(window)));
        if self.config().treat(&exe, &title) == "guest" {
            set_veiled(window, true);
            let _ = cloak(window, true);
            self.veil(window, false); // until it is in its panel
            return;
        }
        if !self.config().treat(&exe, &title).is_empty() {
            return;
        }
        let home = self.home(&exe, &title);
        let here = home == 0 || home == self.workspace.get() || home == self.special.get();
        if here && self.covered(window) {
            return;
        }
        curtain::draw(window);
        self.veil(window, true); // first, or Windows begins to show how it shrinks
        set_veiled(window, true);
        let _ = cloak(window, true);
    }

    /// Tells whether the window in use covers all others.
    pub fn covered(&self, window: usize) -> bool {
        self.find(in_front()).is_some_and(|front| front.window != window && (front.whole.get() || front.big.get() || front.full()))
    }

    /// Keeps an eye on a window that is hidden now.
    pub fn veil(&self, window: usize, enters: bool) {
        set_attribute(window, NO_FADING, 1); // or Windows shows how it shrinks
        self.veils.borrow_mut().insert(window, Veil { since: Instant::now(), right: 0, enters });
        self.save(); // so the helper can show it if we can't
        set_timer(TIMER_VEIL, 10);
    }

    /// Shows the hidden windows that are in their place now. It reports whether
    /// there are more.
    pub fn lift(&self) -> bool {
        let list: Vec<_> = self.veils.borrow().iter().map(|(window, v)| (*window, *v)).collect();
        if list.is_empty() {
            return false;
        }
        for (window, v) in list {
            if !is!(IsWindow, window) {
                self.veils.borrow_mut().remove(&window);
                set_veiled(window, false);
            } else if is_stowed(window) {
                self.veils.borrow_mut().remove(&window); // it went to another workspace
                send(Work::Fade(window), Duration::from_millis(400));
            } else if self.can_be_seen(window, v) {
                self.unveil(window, v.enters);
            }
        }
        let more = !self.veils.borrow().is_empty();
        if !more {
            self.save();
        }
        more
    }

    fn can_be_seen(&self, window: usize, v: Veil) -> bool {
        let (age, t) = (v.since.elapsed().as_millis(), self.find(window));
        if age > 1500 || t.is_none() && age > 400 {
            return true;
        }
        let Some(t) = t else { return false };
        if !self.on(&t) {
            return !t.is_visible(); // or it would flash up before it goes
        }
        if t.floating.get() || t.whole.get() || t.waiting.get() || t.fixed.get() || t.full() {
            return true;
        }
        let slot = t.slot.get();
        if t.is_zoomed() || slot.is_empty() {
            return false;
        }
        let seen = seen_rect(window);
        // While it grows into its place it is within it. If it can't get so
        // small, the time runs out.
        let inside = seen.left >= slot.left - 2 && seen.top >= slot.top - 2 && seen.right <= slot.right + 2 && seen.bottom <= slot.bottom + 2;
        if !inside && !t.gliding() && !t.waits(seen, 60) {
            self.put(&t, slot);
        }
        let right = if inside { v.right + 1 } else { 0 };
        if let Some(v) = self.veils.borrow_mut().get_mut(&window) {
            v.right = right;
        }
        right >= 2 // the first time, it still draws itself in the new size
    }

    /// Hides a window because its workspace isn't on the screen.
    pub fn stow(&self, window: usize) {
        _ = STOWED.lock().map(|mut all| all.insert(window));
        set_veiled(window, true);
        self.save(); // before it happens, for the helper
        let _ = cloak(window, true);
    }

    /// Brings such a window back, at once or when it is in its place.
    pub fn bring(&self, t: &Tile) {
        let slot = t.slot.get();
        if t.floating.get() || t.waiting.get() || t.is_iconic() || t.whole.get() || t.full() || !slot.is_empty() && seen_rect(t.window) == slot {
            let _ = cloak(t.window, false);
        } else {
            self.veil(t.window, false);
        }
    }

    fn unveil(&self, window: usize, enters: bool) {
        self.veils.borrow_mut().remove(&window);
        send(Work::Fade(window), Duration::from_millis(400));
        let enters = enters && self.slide.borrow().is_none() && !full_screen(window) && !is!(IsZoomed, window) && !is!(IsIconic, window);
        curtain::present(window, if enters { self.config().move_of("windowsIn") } else { Default::default() });
    }

    /// Is for the end.
    pub fn unveil_all(&self) {
        self.veils.borrow_mut().clear();
        for window in all_veiled() {
            send(Work::Fade(window), Duration::from_millis(400));
            let _ = cloak(window, false);
        }
        for window in STOWED.lock().map(|mut all| std::mem::take(&mut *all)).unwrap_or_default() {
            let _ = cloak(window, false);
        }
        for window in AWAITED.lock().map(|mut all| std::mem::take(&mut *all)).unwrap_or_default().into_keys() {
            set_attribute(window, NO_FADING, 0);
        }
        // Some may still be on their way from before.
        let end = Instant::now() + Duration::from_secs(4);
        while Instant::now() < end && is_busy() {
            sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

    /// A window that was hidden always comes back, also if the desktop needs a
    /// few tries, and the later wish counts.
    #[test]
    fn nothing_stays_hidden() {
        static LEFT: AtomicU32 = AtomicU32::new(5);
        static HIDDEN: AtomicU32 = AtomicU32::new(0);
        let hands = Hands {
            set: |window, on| {
                if window == 7 && !on && LEFT.load(SeqCst) > 0 {
                    LEFT.fetch_sub(1, SeqCst);
                    return false;
                }
                HIDDEN.store(if on { window as u32 } else { 0 }, SeqCst);
                true
            },
            who: |window| if HIDDEN.load(SeqCst) == window as u32 { 2 } else { 0 },
            there: |_| true,
        };
        let (to, from) = channel();
        std::thread::spawn(move || work_off(from, hands));
        let ask = |window: usize, on: bool, turn: u64| {
            let (done, answer) = channel();
            TURNS.lock().unwrap().0.insert(window, turn);
            to.send((Instant::now(), Work::Cloak(Cloaking { window, on, turn, tries: 0, done }))).unwrap();
            answer
        };
        set_veiled(7, true);
        assert_eq!(ask(7, true, 1).recv(), Ok(true));
        let shown = ask(7, false, 2);
        assert!(shown.recv_timeout(Duration::from_millis(40)).is_err() && is_veiled(7), "it can't be done yet");
        assert_eq!(shown.recv_timeout(Duration::from_secs(2)), Ok(true));
        assert!(!is_veiled(7) && !is_busy() && HIDDEN.load(SeqCst) == 0);
        LEFT.store(3, SeqCst);
        ask(7, true, 3).recv().unwrap();
        let old = ask(7, false, 4);
        sleep(Duration::from_millis(10));
        assert_eq!(ask(7, true, 5).recv(), Ok(true));
        assert_eq!(old.recv_timeout(Duration::from_secs(1)), Ok(false), "the later wish counts");
        assert_eq!(HIDDEN.load(SeqCst), 7);
    }
}
