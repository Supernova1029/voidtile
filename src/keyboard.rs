//! Windows keeps some shortcuts for itself, such as Win+2. For those, and only if
//! they are in the settings, this looks at the keys before Windows does. Nothing
//! is stored, and all other keys go on as they are.

use crate::app::*;
use crate::call;
use crate::desk::*;
use crate::mouse::{grabs, WATCH};
use crate::veil::pump;
use crate::win32::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;

/// Some modifiers, and a key or button.
pub type Chord = (u32, u32);

/// What the thread that listens has to know.
#[derive(Default)]
pub struct Keys {
    /// Shortcuts of Windows that are ours now, with their number in the list of
    /// binds.
    pub taken: BTreeMap<Chord, usize>,
    /// Buttons that hold a window, and whether they resize it.
    pub grabs: BTreeMap<Chord, bool>,
    /// What the wheel does with some keys held down.
    pub wheels: BTreeMap<Chord, usize>,
}

pub static KEYS: Mutex<Keys> = Mutex::new(Keys { taken: BTreeMap::new(), grabs: BTreeMap::new(), wheels: BTreeMap::new() });

/// The Windows key, pressed and let go without another one.
pub const SUPER_ALONE: Chord = (0x100, 0x5B);

// These are added to the number of a shortcut.
/// It may repeat.
pub const REPEATS: usize = 1 << 16;
/// It changes windows.
pub const SWITCHES: usize = 1 << 17;
/// And that stays open.
pub const SWITCHES_ALL: usize = 1 << 18;

/// Marks a key that we pressed for Windows.
pub const NOT_FOR_US: usize = 0x666F6375;

/// Changing windows is going on until the user lets go of Alt, or until the user
/// chooses. The listener sets it, so that a quick user isn't faster.
pub static SWITCH_STATE: AtomicU32 = AtomicU32::new(0);
pub const SWITCH_HELD: u32 = 1;
pub const SWITCH_STAYS: u32 = 2;
/// Which key is held for it.
static SWITCH_MODS: AtomicU32 = AtomicU32::new(0);
/// What the listener tells the switcher, besides keys.
pub const SWITCH_DONE: usize = 0;

/// Somebody wants to know about Caps Lock and Num Lock.
pub static WATCH_LOCKS: AtomicBool = AtomicBool::new(false);
static LISTENING: AtomicBool = AtomicBool::new(false);

/// Has its own thread, so that typing never waits for the rest of the program.
pub fn catch(keys: Keys) {
    let some = keys.taken.len() + keys.grabs.len() + keys.wheels.len() > 0;
    if let Ok(mut all) = KEYS.lock() {
        *all = keys;
    }
    if (some || WATCH_LOCKS.load(Relaxed)) && !LISTENING.swap(true, Relaxed) {
        beside(|| {
            if call!(SetWindowsHookExW, 13, key_hook as *const (), call!(GetModuleHandleW, 0), 0) == 0 {
                LISTENING.store(false, Relaxed);
                return;
            }
            pump();
        });
    }
}

#[repr(C)]
struct KeyEvent {
    key: u32,
    scan: u32,
    flags: u32,
    time: u32,
    extra: usize,
}

thread_local! {
    static DOWN: RefCell<BTreeSet<u32>> = const { RefCell::new(BTreeSet::new()) };
}

extern "system" fn key_hook(code: i32, id: usize, event: &KeyEvent) -> usize {
    if code == 0 && is_ours(event, id == 0x101 || id == 0x105) {
        return 1;
    }
    call!(CallNextHookEx, 0, code, id, event)
}

fn is_down(key: u32) -> bool {
    DOWN.with_borrow(|down| down.contains(&key))
}

fn set_down(key: u32, on: bool) {
    DOWN.with_borrow_mut(|down| if on { down.insert(key) } else { down.remove(&key) });
}

/// Reports whether nobody else should see this key.
fn is_ours(event: &KeyEvent, up: bool) -> bool {
    WATCH.with(|mouse| {
        let key = event.key;
        let taken = |which: Chord| KEYS.lock().ok().and_then(|keys| keys.taken.get(&which).copied());
        let modifier = modifier_of(key);
        if modifier != 0 {
            // This key isn't counted yet.
            let mods = if up { modifiers_now() & !modifier } else { modifiers_now() | modifier };
            mouse.keys(mods);
            if up && SWITCH_STATE.load(Relaxed) == SWITCH_HELD && mods & SWITCH_MODS.load(Relaxed) == 0 {
                post(MSG_SWITCH, SWITCH_DONE, 0);
            }
        }
        // The Windows key alone, if the settings want that. It counts when it goes
        // up and nothing came in between.
        if (key == 0x5B || key == 0x5C) && event.extra != NOT_FOR_US {
            let ours = taken(SUPER_ALONE).filter(|_| up && mouse.alone.get());
            if let Some(number) = ours {
                mouse.alone.set(false);
                let mut last = Input::key(key as u16, true);
                last.key.flags = 3;
                if send_input(&[Input::key(0xE8, false), Input::key(0xE8, true), last]) {
                    post(WM_HOTKEY, number, 0);
                    return true; // it goes up a moment later, after a key without a meaning
                }
            } else if !up && !is_down(key) {
                mouse.alone.set(modifiers_now() == 0);
            }
            set_down(key, !up);
        } else if !up && key != 0xE8 {
            mouse.alone.set(false);
        }
        let state = SWITCH_STATE.load(Relaxed);
        // Tab, Enter, Escape, the space bar, the arrows and Delete are for the one
        // who is changing windows, and nobody else.
        let chooses = matches!(key, 0x09 | 0x0D | 0x1B | 0x20 | 0x25..=0x28 | 0x2E);
        if state != 0 && !up && chooses && (state == SWITCH_HELD || key != 0x09 || modifiers_now() & 8 == 0) {
            post(MSG_SWITCH, key as usize, (modifiers_now() >> 2 & 1) as usize);
            return true;
        }
        if up && mouse.held.get() == key && key < 256 {
            mouse.held.set(0);
            post(MSG_LET_GO, 0, pack(cursor()));
            return true;
        }
        if !up && key < 256 {
            if let Some(resize) = grabs((modifiers_now(), key)) {
                if mouse.held.get() == 0 {
                    mouse.hold(key, resize, cursor());
                }
                return true;
            }
        }
        if up && (key == 0x14 || key == 0x90) && WATCH_LOCKS.load(Relaxed) {
            post(MSG_LOCK, key as usize, 0);
        }
        if up {
            set_down(key, false);
            return false;
        }
        let Some(number) = taken((modifiers_now(), key)) else { return false };
        if !is_down(key) || number & REPEATS != 0 {
            set_down(key, true);
            if number & SWITCHES != 0 && SWITCH_STATE.load(Relaxed) == 0 {
                SWITCH_MODS.store(modifiers_now() & !4, Relaxed);
                SWITCH_STATE.store(if number & SWITCHES_ALL != 0 { SWITCH_STAYS } else { SWITCH_HELD }, Relaxed);
            }
            post(WM_HOTKEY, number & (REPEATS - 1), 0);
            // Without another key in between, Windows would open the Start menu
            // when the Windows key goes up. This one has no meaning.
            press(0xE8);
        }
        true
    })
}

fn modifier_of(key: u32) -> u32 {
    match key {
        0x5B | 0x5C => 8,
        0x10 | 0xA0 | 0xA1 => 4,
        0x11 | 0xA2 | 0xA3 => 2,
        0x12 | 0xA4 | 0xA5 => 1,
        _ => 0,
    }
}

pub fn is_pressed(key: u32) -> bool {
    call!(GetAsyncKeyState, key) & 0x8000 != 0
}

pub fn modifiers_now() -> u32 {
    [(0x12, 1), (0x11, 2), (0x10, 4), (0x5B, 8), (0x5C, 8)].into_iter().filter(|(key, _)| is_pressed(*key)).fold(0, |mods, (_, one)| mods | one)
}
