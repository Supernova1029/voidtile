//! What windows are like and what can be done with them, and the pretended
//! desktop of the tests.

use crate::app::app;
use crate::call;
use crate::is;
use crate::layout::Point;
use crate::veil;
use crate::win32::*;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};

/// Is for tests on an invisible desktop, where Windows never gives the focus to
/// a window. The test then says which one is in front.
pub static PRETEND: AtomicBool = AtomicBool::new(false);
/// The same, without music and sensors.
pub static BARE: AtomicBool = AtomicBool::new(false);
static FRONT: AtomicUsize = AtomicUsize::new(0);
pub static MOUSE: Mutex<Option<Point>> = Mutex::new(None);

pub fn pretending() -> bool {
    PRETEND.load(Relaxed)
}

/// Locks something. If another thread went down with it, it is still good.
pub fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Our main window, for every thread.
pub static MAIN: AtomicUsize = AtomicUsize::new(0);

pub fn post(message: u32, w: usize, l: usize) {
    call!(PostMessageW, MAIN.load(Relaxed), message, w, l);
}

/// Runs something beside the rest of the program.
pub fn beside(work: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().stack_size(256 << 10).spawn(work);
}

/// The same, for work with the objects of Windows.
pub fn with_objects(work: impl FnOnce() + Send + 'static) {
    beside(move || {
        call!(CoInitializeEx, 0, 0);
        work();
        call!(CoUninitialize);
    });
}

/// The file with what is needed to put everything back.
pub fn state_file() -> PathBuf {
    if let Some(name) = std::env::var_os("VOIDTILE_STATE") {
        return name.into(); // for tests
    }
    std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join("voidtile").join("before.json")
}

/// One like that, with something at the end of its name.
pub fn beside_state(end: &str) -> PathBuf {
    let mut name = state_file().into_os_string();
    name.push(end);
    name.into()
}

/// Writes down what a test wants to know, instead of doing it.
pub fn did(what: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(beside_state(".did")) {
        let _ = file.write_all(format!("{what}\n").as_bytes());
    }
}

/// Says which window is in front, in a test.
pub fn pretend_front(window: usize) {
    FRONT.store(window, Relaxed);
}

pub fn in_front() -> usize {
    if pretending() {
        return FRONT.load(Relaxed);
    }
    call!(GetForegroundWindow)
}

/// Brings a window to the front. Windows only allows that to the program that
/// got the last input, so it sends an empty one first.
pub fn activate(window: usize) {
    if is!(IsIconic, window) {
        call!(ShowWindowAsync, window, SW_RESTORE);
    }
    if pretending() {
        FRONT.store(window, Relaxed);
        app().event(crate::app::EVENT_FRONT, window);
        return;
    }
    if !is!(SetForegroundWindow, window) || call!(GetForegroundWindow) != window {
        // a mouse movement by zero
        send_input(&[Input::default()]);
        call!(SetForegroundWindow, window);
    }
}

pub fn cursor() -> Point {
    if pretending() {
        if let Some(at) = MOUSE.lock().ok().and_then(|at| *at) {
            return at;
        }
    }
    let mut at = Point::default();
    call!(GetCursorPos, &mut at);
    at
}

/// The window at some place, with everything that it belongs to.
pub fn window_at(at: Point) -> usize {
    call!(GetAncestor, call!(WindowFromPoint, pack(at)), 2)
}

pub fn hidden_by_system(window: usize) -> bool {
    cloak_of(window) != 0 && !veil::is_veiled(window) // only until it is in its place
}

/// Reports whether the window covers a whole monitor, as games and videos do.
/// Then nothing should move.
pub fn full_screen(window: usize) -> bool {
    if window == 0 || is!(IsZoomed, window) || is!(IsIconic, window) || of_windows(window) {
        return false;
    }
    let (full, r) = (about_monitor(monitor_of(window)).full, seen_rect(window));
    r.left <= full.left && r.top <= full.top && r.right >= full.right && r.bottom >= full.bottom
}

/// Tells the desktop, the taskbar, the Start menu, Alt+Tab and the like. Some of
/// them cover the whole screen.
pub fn of_windows(window: usize) -> bool {
    matches!(
        class_of(window).as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "XamlExplorerHostIslandWindow"
            | "MultitaskingViewFrame"
            | "ForegroundStaging"
    )
}

/// Tells the windows of programs by what they look like, also if they can't be
/// seen.
pub fn shaped(window: usize) -> bool {
    let (style, extra) = (style_of(window), extra_style_of(window));
    if style & WS_CHILD != 0 || style & WS_THICK == 0 || extra & (EX_TOOL | EX_NO_ACTIVATE | EX_TOP) != 0 {
        return false;
    }
    if owned(window) && extra & EX_APP_WINDOW == 0 {
        return false; // it belongs to another window
    }
    process_of(window) != std::process::id()
}

pub fn owned(window: usize) -> bool {
    call!(GetWindow, window, 4) != 0
}

/// Reports whether a window has a frame or a title. Programs take that away when
/// they fill the screen.
pub fn framed(window: usize) -> bool {
    style_of(window) & 0x00CF0000 != 0
}

/// Reports whether a program is done with what it was asked before.
pub fn answers(window: usize) -> bool {
    call!(SendMessageTimeoutW, window, 0, 0, 0, 2, 15, 0) != 0
}

pub fn is_hung(window: usize) -> bool {
    is!(IsHungAppWindow, window)
}

/// Puts a window after another one in the order from front to back, and changes
/// nothing else.
pub fn put_after(window: usize, other: usize, more: u32) {
    call!(SetWindowPos, window, other, 0, 0, 0, 0, POS_NO_MOVE | POS_NO_SIZE | POS_NO_ACTIVATE | more);
}

/// The places in that order that aren't a window.
pub const FIRST: usize = 0;
pub const LAST: usize = 1;
pub const OVER_ALL: usize = -1isize as usize;
pub const NOT_OVER_ALL: usize = -2isize as usize;

/// Keeps a window over all the normal ones, or stops that.
pub fn keep_over(window: usize, on: bool) {
    if on && extra_style_of(window) & EX_TOP == 0 {
        // Windows doesn't always do it for a window that has just come up, unless
        // it hears the opposite first.
        put_after(window, NOT_OVER_ALL, POS_ASYNC);
    }
    put_after(window, if on { OVER_ALL } else { NOT_OVER_ALL }, POS_ASYNC);
}

/// Puts a window over the other normal ones, without the focus.
pub fn raise(window: usize) {
    put_after(window, FIRST, POS_ASYNC);
}

/// Asks a window for its small icon. It doesn't wait for windows that hang.
pub fn icon_of(window: usize) -> usize {
    for which in [2, 0, 1] {
        let mut icon = 0usize;
        if call!(SendMessageTimeoutW, window, WM_GET_ICON, which, 0, 2, 50, &mut icon) == 0 {
            break; // it is busy, and would be for the others too
        }
        if icon != 0 {
            return icon;
        }
    }
    [-34, -14].into_iter().map(|which| call!(GetClassLongPtrW, window, which)).find(|icon| *icon != 0).unwrap_or(0)
}

/// Takes our border and corners off a window.
pub fn plain(window: usize) {
    set_attribute(window, BORDER, 0xFFFFFFFF);
    set_attribute(window, CORNERS, 0);
    set_attribute(window, NO_FADING, 0);
}

/// A key, or with kind 0 the mouse. Every byte needs a name here: for the mouse,
/// the place of `unused` says which buttons go down. When that was a hole between
/// two fields, Windows got what was there by chance, and held buttons down.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Input {
    pub kind: u32,
    pub key: KeyPress,
    filler: [u32; 2],
}

#[repr(C, align(8))]
#[derive(Clone, Copy, Default)]
pub struct KeyPress {
    pub key: u16,
    pub scan: u16,
    pub flags: u32,
    pub time: u32,
    unused: u32,
    pub extra: usize,
}

const _: () = assert!(std::mem::offset_of!(KeyPress, unused) == 12 && std::mem::offset_of!(KeyPress, extra) == 16 && size_of::<KeyPress>() == 24);

impl Input {
    pub fn key(key: u16, up: bool) -> Input {
        Input { kind: 1, key: KeyPress { key, flags: if up { 2 } else { 0 }, ..KeyPress::default() }, ..Input::default() }
    }

    pub fn marked(mut self, extra: usize) -> Input {
        self.key.extra = extra;
        self
    }
}

/// Sends some keys at once, and tells whether Windows took them all.
pub fn send_input(list: &[Input]) -> bool {
    const { assert!(size_of::<Input>() == 40) };
    call!(SendInput, list.len(), list.as_ptr(), size_of::<Input>()) == list.len()
}

pub fn press(key: u16) {
    send_input(&[Input::key(key, false), Input::key(key, true)]);
}

/// Shows a message, beside the rest of the program.
pub fn tell(text: &str) {
    let text = wide(text.trim());
    beside(move || _ = call!(MessageBoxW, 0, text.as_ptr(), wide("voidtile").as_ptr(), 0x40000 | 0x40));
}

pub fn set_timer(which: usize, ms: usize) {
    call!(SetTimer, MAIN.load(Relaxed), which, ms, 0);
}

pub fn kill_timer(which: usize) {
    call!(KillTimer, MAIN.load(Relaxed), which);
}
