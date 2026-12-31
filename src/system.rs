//! The settings of Windows itself that a panel can change, for items of the type
//! option. They are named windows.something.

use crate::app::app;
use crate::desk::*;
use crate::facts::{fact_of, set_fact};
use crate::win32::*;
use crate::{call, choices};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::com::Guid;

const THEME: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const USER: usize = 0x80000001;

const POWER_MODES: [(&str, Guid); 3] = [
    ("saver", Guid(0x961cc777, 0x2547, 0x4f9d, [0x81, 0x74, 0x7d, 0x86, 0x18, 0x1b, 0x8a, 0x7a])),
    ("balanced", Guid(0, 0, 0, [0; 8])),
    ("fast", Guid(0xded574b5, 0x45a0, 0x4f42, [0x87, 0x37, 0x46, 0x34, 0x5c, 0x09, 0xc2, 0x38])),
];

/// A part of the power plan, and a number in it.
type Wait = [Guid; 2];
const SCREEN_OFF: Wait = [
    Guid(0x7516b95f, 0xf776, 0x4464, [0x8c, 0x53, 0x06, 0x16, 0x7f, 0x40, 0xcc, 0x99]),
    Guid(0x3c0bc021, 0xc8a8, 0x4e07, [0xa9, 0x73, 0x6b, 0x14, 0xcb, 0xcb, 0x2b, 0x7e]),
];
const SLEEP: Wait = [
    Guid(0x238c9fa8, 0x0aad, 0x41ed, [0x83, 0xf4, 0x97, 0xbe, 0x24, 0x2c, 0x8f, 0x20]),
    Guid(0x29f6c1db, 0x86da, 0x48c5, [0x9f, 0xdb, 0xf2, 0xb6, 0x7b, 0x1f, 0x44, 0xda]),
];

/// Gives a number of this user from the registry.
fn read_number(name: &str, other: u32) -> u32 {
    let (mut value, mut size) = (0u32, 4u32);
    let answer = call!(RegGetValueW, USER, wide(THEME).as_ptr(), wide(name).as_ptr(), 0x10, 0, &mut value, &mut size);
    if answer as u32 == 0 {
        value
    } else {
        other
    }
}

/// Changes how Windows and its programs look, and tells them.
fn themed(names: &[&str], value: u32) {
    for name in names {
        call!(RegSetKeyValueW, USER, wide(THEME).as_ptr(), wide(name).as_ptr(), 4, &value, 4);
    }
    // The text has to stay there for as long as somebody may still read it.
    let what: &'static [u16] = Box::leak(wide("ImmersiveColorSet").into_boxed_slice());
    call!(SendNotifyMessageW, 0xffff, WM_SETTING, 0, what.as_ptr());
}

/// Reads one of the older settings of Windows, such as for the mouse.
fn parameter(which: u32) -> u32 {
    let mut n = 0u32;
    call!(SystemParametersInfoW, which, 0, &mut n, 0);
    n
}

/// Changes one, beside the rest, because it tells every program.
fn set_parameter(which: u32, number: usize, other: usize) {
    beside(move || _ = call!(SystemParametersInfoW, which, number, other, 3));
}

fn with_plan<T>(work: impl FnOnce(usize) -> T) -> Option<T> {
    let mut plan = 0usize;
    if call!(PowerGetActiveScheme, 0, &mut plan) as u32 != 0 || plan == 0 {
        return None;
    }
    let answer = work(plan);
    call!(LocalFree, plan);
    Some(answer)
}

/// Gives how many minutes it takes until the screen goes off, or the computer
/// sleeps.
fn after(wait: &Wait) -> String {
    let mut seconds = 0u32;
    match with_plan(|plan| call!(PowerReadACValueIndex, 0, plan, &wait[0], &wait[1], &mut seconds) as u32) {
        Some(0) => (seconds / 60).to_string(),
        _ => String::new(),
    }
}

fn set_after(wait: &Wait, minutes: u32) {
    with_plan(|plan| {
        // plugged in, and not
        call!(PowerWriteACValueIndex, 0, plan, &wait[0], &wait[1], minutes * 60);
        call!(PowerWriteDCValueIndex, 0, plan, &wait[0], &wait[1], minutes * 60);
        call!(PowerSetActiveScheme, 0, plan);
    });
}

fn mouse_precision() -> [i32; 3] {
    let mut all = [0i32; 3];
    call!(SystemParametersInfoW, 3, 0, &mut all, 0);
    all
}

fn look(name: &str) -> String {
    let on = |fact: &str| (!fact_of(fact).text.is_empty()).to_string();
    let part = |fact: &str| format!("{:.0}", fact_of(fact).part * 100.0);
    match name {
        "windows.wifi" => on("wifi_on"),
        "windows.bluetooth" => on("bluetooth_on"),
        "windows.microphone" => on("microphone_on"),
        "windows.do_not_disturb" => on("do_not_disturb"),
        "windows.game_mode" => on("game_mode"),
        "windows.volume" => part("volume"),
        "windows.brightness" => part("brightness"),
        "windows.apps" => read_number("AppsUseLightTheme", 1).to_string(),
        "windows.transparency" => (read_number("EnableTransparency", 1) != 0).to_string(),
        "windows.power_mode" => {
            let mut now = POWER_MODES[1].1;
            call!(PowerGetEffectiveOverlayScheme, &mut now);
            POWER_MODES.iter().find(|(_, one)| *one == now).map_or("", |(name, _)| name).to_string()
        }
        "windows.screen_off" => after(&SCREEN_OFF),
        "windows.sleep" => after(&SLEEP),
        "windows.mouse_speed" => parameter(0x70).to_string(),
        "windows.mouse_precision" => (mouse_precision()[2] != 0).to_string(),
        "windows.scroll_lines" => parameter(0x68).to_string(),
        "windows.key_delay" => parameter(0x16).to_string(),
        "windows.key_speed" => parameter(0x0A).to_string(),
        "colors.now" => Some(choices::mode()).filter(|mode| !mode.is_empty()).unwrap_or_else(|| "auto".into()),
        _ => String::new(),
    }
}

fn change(name: &str, value: &str) {
    let number: u32 = value.parse().unwrap_or(0);
    match name {
        "windows.wifi" | "windows.bluetooth" | "windows.microphone" | "windows.do_not_disturb" | "windows.game_mode" => {
            app().toggle(name.trim_start_matches("windows."));
        }
        "windows.volume" => set_fact("volume", number as f64 / 100.0),
        "windows.brightness" => set_fact("brightness", number as f64 / 100.0),
        "windows.apps" => themed(&["AppsUseLightTheme", "SystemUsesLightTheme"], number),
        "windows.transparency" => themed(&["EnableTransparency"], (value == "true") as u32),
        "windows.power_mode" => {
            if let Some((_, one)) = POWER_MODES.iter().find(|(name, _)| *name == value) {
                call!(PowerSetActiveOverlayScheme, one); // it takes the guid itself, which means a pointer to it
            }
        }
        "windows.screen_off" => set_after(&SCREEN_OFF, number),
        "windows.sleep" => set_after(&SLEEP, number),
        "windows.mouse_speed" => set_parameter(0x71, 0, number as usize),
        "windows.mouse_precision" => {
            let all: [i32; 3] = if value == "true" { [6, 10, 1] } else { [0; 3] };
            beside(move || _ = call!(SystemParametersInfoW, 4, 0, &all, 3));
        }
        "windows.scroll_lines" => set_parameter(0x69, number as usize, 0),
        "windows.key_delay" => set_parameter(0x17, number as usize, 0),
        "windows.key_speed" => set_parameter(0x0B, number as usize, 0),
        "colors.now" => app().colors(value),
        _ => {}
    }
}

/// These are only pretended in a test anyway.
const HARMLESS: [&str; 5] = ["windows.wifi", "windows.bluetooth", "windows.microphone", "windows.do_not_disturb", "windows.game_mode"];

/// It follows while the user drags.
pub fn is_live(name: &str) -> bool {
    name == "windows.volume" || name == "windows.brightness"
}

/// Tells whether an option is one of these, and not in the settings file.
pub fn has(name: &str) -> bool {
    name.starts_with("windows.") || name == "colors.now"
}

thread_local! {
    /// What Windows said is kept for a second: a panel is drawn with each
    /// movement of the mouse.
    static LOOKED: RefCell<BTreeMap<&'static str, (Instant, String)>> = const { RefCell::new(BTreeMap::new()) };
    static PRETENDED: RefCell<BTreeMap<&'static str, String>> = const { RefCell::new(BTreeMap::new()) };
}

pub fn value(name: &'static str) -> String {
    if let Some(value) = PRETENDED.with_borrow(|all| all.get(name).cloned()) {
        return value;
    }
    let known = LOOKED.with_borrow(|all| all.get(name).cloned());
    if let Some((_, value)) = known.filter(|(at, _)| at.elapsed() < Duration::from_secs(1)) {
        return value;
    }
    let value = look(name);
    keep(name, &value);
    value
}

fn keep(name: &'static str, value: &str) {
    LOOKED.with_borrow_mut(|all| all.insert(name, (Instant::now(), value.to_string())));
}

pub fn set(name: &'static str, value: &str) {
    LOOKED.with_borrow_mut(|all| all.remove(name));
    if pretending() && name.starts_with("windows.") && !is_live(name) && !HARMLESS.contains(&name) {
        did(&format!("{name} {value}"));
        PRETENDED.with_borrow_mut(|all| all.insert(name, value.to_string()));
        return;
    }
    change(name, value);
    keep(name, value);
}
