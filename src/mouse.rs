//! With the Windows key held down, the mouse moves and resizes windows from
//! anywhere inside them. We only look at the mouse while the key is down, so that
//! games and everything else are not slowed down.

use crate::app::*;
use crate::call;
use crate::canvas::scaled;
use crate::config::*;
use crate::desk::*;
use crate::keyboard::{modifiers_now, Chord, KEYS};
use crate::layout::*;
use crate::manager::*;
use crate::tile::Tile;
use crate::win32::*;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[repr(C)]
struct MouseEvent {
    at: Point,
    data: u32,
    flags: u32,
    time: u32,
    extra: usize,
}

/// A movement that the program hasn't looked at yet.
pub static MOVED: AtomicBool = AtomicBool::new(false);

/// Belongs to the thread that listens to the keys.
#[derive(Default)]
pub struct MouseWatch {
    hook: Cell<usize>,
    /// The button or key that holds a window, 0 for none.
    pub held: Cell<u32>,
    /// Of the wheel, less than a notch.
    turned: Cell<i32>,
    /// The Windows key was pressed, and nothing since.
    pub alone: Cell<bool>,
}

thread_local! {
    pub static WATCH: MouseWatch = const {
        MouseWatch { hook: Cell::new(0), held: Cell::new(0), turned: Cell::new(0), alone: Cell::new(false) }
    };
}

extern "system" fn mouse_hook(code: i32, id: usize, event: &MouseEvent) -> usize {
    if code == 0 && WATCH.with(|w| w.mouse(id as u32, event)) {
        return 1;
    }
    call!(CallNextHookEx, 0, code, id, event)
}

impl MouseWatch {
    /// Reports whether nobody else should see it.
    fn mouse(&self, id: u32, event: &MouseEvent) -> bool {
        let (button, down) = match id {
            WM_LEFT_DOWN => (BUTTON_LEFT, true),
            0x0204 => (BUTTON_RIGHT, true),
            0x0207 => (BUTTON_MIDDLE, true),
            WM_LEFT_UP => (BUTTON_LEFT, false),
            WM_RIGHT_UP => (BUTTON_RIGHT, false),
            WM_MIDDLE_UP => (BUTTON_MIDDLE, false),
            WM_MOUSE_MOVE => {
                if self.held.get() != 0 && !MOVED.swap(true, Relaxed) {
                    post(MSG_HELD, 0, pack(event.at));
                }
                return false;
            }
            WM_WHEEL if self.held.get() == 0 => return self.wheel((event.data >> 16) as i16 as i32),
            _ => return false,
        };
        if !down && self.held.get() == button {
            self.held.set(0);
            post(MSG_LET_GO, 0, pack(event.at));
            if modifiers_now() == 0 {
                self.stop();
            }
            return true;
        }
        if down && self.held.get() == 0 {
            self.alone.set(false);
            if let Some(resize) = grabs((modifiers_now(), button)) {
                self.hold(button, resize, event.at);
                return true;
            }
        }
        false
    }

    fn wheel(&self, by: i32) -> bool {
        let mods = modifiers_now();
        let number = |key: u32| KEYS.lock().ok().and_then(|keys| keys.wheels.get(&(mods, key)).copied());
        if number(WHEEL_UP).is_none() && number(WHEEL_DOWN).is_none() {
            return false;
        }
        self.alone.set(false);
        let turned = self.turned.get() + by;
        if turned.abs() < 120 {
            self.turned.set(turned);
            return true;
        }
        self.turned.set(0);
        if let Some(number) = number(if turned < 0 { WHEEL_DOWN } else { WHEEL_UP }) {
            post(WM_HOTKEY, number, 0);
        }
        press(0xE8); // so that the Start menu stays closed
        true
    }

    /// Begins to move or resize a window, with a button or a key.
    pub fn hold(&self, button: u32, resize: bool, at: Point) {
        self.held.set(button);
        post(MSG_GRAB, resize as usize, pack(at));
        press(0xE8); // so that the Start menu stays closed
    }

    /// Is told which modifiers are down after each key.
    pub fn keys(&self, mods: u32) {
        let wanted = KEYS.lock().is_ok_and(|keys| keys.grabs.keys().any(|(one, _)| *one == mods) || keys.wheels.keys().any(|(one, _)| *one == mods));
        if wanted && self.hook.get() == 0 {
            self.hook.set(call!(SetWindowsHookExW, 14, mouse_hook as *const (), call!(GetModuleHandleW, 0), 0));
        } else if !wanted && self.held.get() == 0 {
            self.stop();
        }
    }

    fn stop(&self) {
        let hook = self.hook.replace(0);
        if hook != 0 {
            call!(UnhookWindowsHookEx, hook);
        }
    }
}

/// Says whether a button with some keys resizes a window, or moves it.
pub fn grabs(which: Chord) -> Option<bool> {
    KEYS.lock().ok()?.grabs.get(&which).copied()
}

/// The window that the user moves or resizes with the mouse.
#[derive(Clone)]
pub struct Held {
    tile: Rc<Tile>,
    pub resize: bool,
    start: Point,
    last: Point,
    /// Outer, at the start.
    place: Rect,
    /// The edges that move.
    across: Side,
    along: Side,
}

fn opposite(side: Side) -> Side {
    match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
        Side::Up => Side::Down,
        Side::Down => Side::Up,
    }
}

impl Manager {
    pub fn grab(&self, at: Point, resize: bool) {
        let under = window_at(at);
        let Some(t) = self.find(under).or_else(|| self.under_lid(under)) else { return };
        if self.paused.get() || !self.on(&t) || t.whole.get() || t.full() || t.is_zoomed() {
            return;
        }
        activate(t.window);
        if t.lent.get() {
            return; // it fills the screen now
        }
        t.glide.set(None);
        self.dragging.set(true);
        let place = outer_rect(t.window);
        let (x, y) = place.middle();
        let across = if at.x < x { Side::Left } else { Side::Right };
        let along = if at.y < y { Side::Up } else { Side::Down };
        self.held.replace(Some(Held { tile: t, resize, start: at, last: at, place, across, along }));
    }

    pub fn is_resizing(&self) -> bool {
        self.held.borrow().as_ref().is_some_and(|h| h.resize)
    }

    pub fn is_held(&self, t: &Tile) -> bool {
        self.held.borrow().as_ref().is_some_and(|h| h.tile.window == t.window)
    }

    pub fn drag(&self, at: Point) {
        let Some(h) = self.held.borrow().clone().filter(|h| at != h.last) else { return };
        if let Some(h) = self.held.borrow_mut().as_mut() {
            h.last = at;
        }
        let t = &h.tile;
        if h.resize && !t.floating.get() {
            let (x, y, gap) = (at.x - h.last.x, at.y - h.last.y, scaled(self.config().gaps_in));
            let done = self.with_leaf(t, |tree, leaf| {
                // At the edge of the screen, the other side moves.
                for (side, by) in [(h.across, x), (h.along, y)] {
                    if by != 0 && !tree.edge(leaf, side, by, gap) {
                        tree.edge(leaf, opposite(side), by, gap);
                    }
                }
            });
            if done.is_none() {
                let x = if h.across == Side::Left { -x } else { x };
                self.set_share(self.share.get() + x as f64 / about_monitor(t.monitor.get()).work.width().max(1) as f64);
            }
            self.catch_up();
            return;
        }
        let (mut r, x, y) = (h.place, at.x - h.start.x, at.y - h.start.y);
        if h.resize {
            if h.across == Side::Left {
                r.left = (r.left + x).min(r.right - scaled(100));
            } else {
                r.right = (r.right + x).max(r.left + scaled(100));
            }
            if h.along == Side::Up {
                r.top = (r.top + y).min(r.bottom - scaled(60));
            } else {
                r.bottom = (r.bottom + y).max(r.top + scaled(60));
            }
        } else {
            r = Rect::new(r.left + x, r.top + y, r.right + x, r.bottom + y);
        }
        call!(SetWindowPos, t.window, 0, r.left, r.top, r.width(), r.height(), POS_NO_ACTIVATE | POS_NO_ORDER | POS_ASYNC);
    }

    /// Brings the windows to where the mouse already is. The slow ones need that
    /// a bit longer.
    pub fn catch_up(&self) {
        let key = self.held.borrow().as_ref().filter(|h| h.resize && !h.tile.floating.get()).map(|h| key_of(&h.tile));
        if let Some(key) = key {
            self.live.set(true);
            self.place(key);
            self.live.set(false);
            set_timer(TIMER_GLIDE, 10);
        }
    }

    pub fn let_go(&self, at: Point) {
        self.drag(at);
        let Some(h) = self.held.take() else { return };
        self.dragging.set(false);
        if !h.resize && !h.tile.floating.get() && at != h.start {
            self.dropped_at(&h.tile, at);
        }
    }
}
