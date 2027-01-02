//! The settings that the user can change with the mouse, in the settings window
//! or in a panel.

use crate::app::{app, MSG_RELOAD};
use crate::canvas::*;
use crate::config::{change_for, read_text, Config};
use crate::desk::{post, tell};
use crate::item::Item;
use crate::items::*;
use crate::layout::Rect;
use crate::system;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;

/// One line. A slider has low and high, the others have choices.
#[derive(Clone, Copy)]
pub struct Choice {
    pub label: &'static str,
    /// Such as general.gaps_in, or windows.sleep for one of Windows itself.
    pub name: &'static str,
    pub low: i32,
    pub high: i32,
    pub unit: &'static str,
    pub choices: &'static [&'static str],
    pub values: &'static [&'static str],
    pub now: fn(&Config) -> String,
}

const fn slider(label: &'static str, name: &'static str, low: i32, high: i32, unit: &'static str, now: fn(&Config) -> String) -> Choice {
    Choice { label, name, low, high, unit, choices: &[], values: &[], now }
}

const fn choice(
    label: &'static str,
    name: &'static str,
    choices: &'static [&'static str],
    values: &'static [&'static str],
    now: fn(&Config) -> String,
) -> Choice {
    Choice { label, name, low: 0, high: 0, unit: "", choices, values, now }
}

/// In the settings window.
pub const OPTIONS: &[Choice] = &[
    choice("Layout", "general.layout", &["Like Hyprland", "The one in use grows"], &["dwindle", "follow"], |c| c.layout.to_string()),
    slider("Size of the one that grows", "follow.size", 30, 90, "%", |c| format!("{:.0}", c.share * 100.0)),
    slider("Wait before it grows", "follow.delay", 0, 1000, " ms", |c| c.delay.to_string()),
    slider("Gaps between windows", "general.gaps_in", 0, 60, "", |c| c.gaps_in.to_string()),
    slider("Gaps at the edge", "general.gaps_out", 0, 80, "", |c| c.gaps_out.to_string()),
    choice("Use a window when", "general.follow_mouse", &["Clicked", "The mouse is over it"], &["false", "true"], |c| c.follow_mouse.to_string()),
    choice("Coloured border", "general.border", &["On", "Off"], &["true", "false"], |c| c.border.to_string()),
    choice("Buttons in titles", "general.title_buttons", &["Shown", "Hidden"], &["true", "false"], |c| c.title_buttons.to_string()),
    choice("Animations", "animations.enabled", &["On", "Off"], &["true", "false"], |c| c.motion.to_string()),
    choice("Desktop icons", "general.desktop_icons", &["Hidden", "Shown"], &["false", "true"], |c| c.icons.to_string()),
    choice("Start, Alt+Tab and the like", "general.replace", &["Ours", "Windows"], &["all", "none"], |c| c.replaced()),
    choice("Terminal of Win+T", "general.terminal", &["PowerShell", "Command Prompt"], &["powershell", "cmd"], |c| c.terminal.clone()),
    choice("Taskbar", "bar.mode", &["Ours", "Windows", "None"], &["own", "windows", "none"], |c| c.bar.to_string()),
    choice("Place of our bar", "bar.position", &["Bottom", "Top", "Left", "Right"], &["bottom", "top", "left", "right"], |c| c.position.to_string()),
    slider("Thickness of our bar", "bar.size", 24, 80, "", |c| c.size.to_string()),
];

/// Not in the settings window, but a panel can have them.
pub const MORE_OPTIONS: &[Choice] = &[
    slider("Frame around the screen", "frame.size", 0, 40, "", |c| c.frame.to_string()),
    slider("How round it is", "frame.rounding", 0, 60, "", |c| c.frame_round.to_string()),
    slider("How long movements take", "animations.duration", 0, 1000, " ms", |c| c.duration.to_string()),
    slider("How long messages stay", "messages.duration", 1000, 15000, " ms", |c| c.message_time.to_string()),
    choice("Colours", "colors.source", &["From the wallpaper", "One colour"], &["wallpaper", "accent"], |c| c.colours.to_string()),
    slider("Size of everything", "general.scale", 50, 200, "%", |c| c.zoom.to_string()),
];

const ON_OFF: &[&str] = &["true", "false"];
const MINUTES: &[&str] = &["5 min", "10", "15", "30", "1 hour", "Never"];
const MINUTE_VALUES: &[&str] = &["5", "10", "15", "30", "60", "0"];

const fn outside(name: &'static str, low: i32, high: i32, unit: &'static str, choices: &'static [&'static str], values: &'static [&'static str]) -> Choice {
    Choice { label: "", name, low, high, unit, choices, values, now: |_| String::new() }
}

/// The settings of Windows itself. What they are now comes from elsewhere.
pub const SYSTEM_OPTIONS: &[Choice] = &[
    outside("windows.wifi", 0, 0, "", &[], ON_OFF),
    outside("windows.bluetooth", 0, 0, "", &[], ON_OFF),
    outside("windows.microphone", 0, 0, "", &[], ON_OFF),
    outside("windows.do_not_disturb", 0, 0, "", &[], ON_OFF),
    outside("windows.game_mode", 0, 0, "", &[], ON_OFF),
    outside("windows.volume", 0, 100, "%", &[], &[]),
    outside("windows.brightness", 0, 100, "%", &[], &[]),
    outside("windows.apps", 0, 0, "", &["Light", "Dark"], &["1", "0"]),
    outside("windows.transparency", 0, 0, "", &[], ON_OFF),
    outside("windows.power_mode", 0, 0, "", &["Save power", "Balanced", "Fast"], &["saver", "balanced", "fast"]),
    outside("windows.screen_off", 0, 0, "", MINUTES, MINUTE_VALUES),
    outside("windows.sleep", 0, 0, "", MINUTES, MINUTE_VALUES),
    outside("windows.mouse_speed", 1, 20, "", &[], &[]),
    outside("windows.mouse_precision", 0, 0, "", &[], ON_OFF),
    outside("windows.scroll_lines", 1, 20, "", &[], &[]),
    outside("windows.key_delay", 0, 3, "", &["Short", "Medium", "Long", "Longest"], &["0", "1", "2", "3"]),
    outside("windows.key_speed", 0, 31, "", &[], &[]),
    outside("colors.now", 0, 0, "", &["Light", "Dark", "As the wallpaper"], &["light", "dark", "auto"]),
];

pub fn all_options() -> impl Iterator<Item = &'static Choice> {
    OPTIONS.iter().chain(MORE_OPTIONS).chain(SYSTEM_OPTIONS)
}

/// Gives the option with a name such as general.gaps_in.
pub fn find_option(name: &str) -> Option<&'static Choice> {
    all_options().find(|o| o.name == name)
}

impl Choice {
    pub fn slides(&self) -> bool {
        self.values.is_empty()
    }
    pub fn section(&self) -> &'static str {
        self.name.split_once('.').map_or("", |(section, _)| section)
    }
    pub fn key(&self) -> &'static str {
        self.name.split_once('.').map_or("", |(_, key)| key)
    }
}

thread_local! {
    /// What the user chose just now, as long as it isn't true yet.
    static TRIAL: RefCell<BTreeMap<&'static str, String>> = const { RefCell::new(BTreeMap::new()) };
}

pub fn forget_trial() {
    TRIAL.with_borrow_mut(BTreeMap::clear);
}

/// Forgets what the user only tried for one option.
pub fn forget_one(name: &str) -> Option<String> {
    TRIAL.with_borrow_mut(|trial| trial.remove(name))
}

impl Choice {
    /// Makes a value count.
    pub fn choose(&'static self, value: &str) {
        if system::has(self.name) {
            system::set(self.name, value);
            return;
        }
        match self.store(app().path(), value) {
            Ok(()) => {
                TRIAL.with_borrow_mut(|trial| trial.insert(self.name, value.to_string())); // until the file was read again
                post(MSG_RELOAD, 0, 0);
            }
            Err(why) => tell(&format!("The settings couldn't be saved.\n\n{why}")),
        }
    }

    pub fn value(&'static self, c: &Config) -> String {
        if let Some(value) = TRIAL.with_borrow(|trial| trial.get(self.name).cloned()) {
            return value;
        }
        if system::has(self.name) {
            system::value(self.name)
        } else {
            (self.now)(c)
        }
    }

    /// Writes one value to the file. The program notices and applies it.
    pub fn store(&self, path: &Path, value: &str) -> std::io::Result<()> {
        let text = read_text(path)?;
        std::fs::write(path, change_for(&text, path.parent().unwrap_or(Path::new("")), self, value))
    }

    /// Gives the value at a part of the line.
    pub fn nearest(&self, part: f64) -> String {
        (self.low + (part.clamp(0.0, 1.0) * (self.high - self.low) as f64 + 0.5).floor() as i32).to_string()
    }
}

/// While the user drags the line of an option.
pub fn slide(it: &Item, part: f64) {
    if let Some(o) = find_option(&it.setting) {
        let value = o.nearest(part);
        if system::is_live(o.name) {
            system::set(o.name, &value);
        } else {
            TRIAL.with_borrow_mut(|trial| trial.insert(o.name, value));
        }
    }
}

/// When they let go. It tells whether something of Windows was changed.
pub fn slid(it: &Item) -> bool {
    let Some(o) = find_option(&it.setting).filter(|o| !system::is_live(o.name)) else { return false };
    let Some(value) = forget_one(o.name) else { return false };
    o.choose(&value);
    system::has(o.name)
}

/// The height of a line, and that of one with something to drag.
pub const OPTION_HIGH: (i32, i32) = (56, 74);

impl Item {
    /// Tells whether an option is a line to drag.
    pub fn slides(&self) -> bool {
        self.kind == "option" && self.values.is_empty() && find_option(&self.setting).is_some_and(Choice::slides)
    }

    /// Tells what can be moved with the mouse.
    pub fn drags(&self) -> bool {
        self.kind == "slider" || self.slides()
    }
}

/// How much two colours differ, from 0 to 765.
fn far(a: u32, b: u32) -> u32 {
    [0, 8, 16].iter().map(|by| (a >> by & 255).abs_diff(b >> by & 255)).sum()
}

fn only_left(act: impl Fn() + 'static) -> Option<Act> {
    Some(Rc::new(move |which| {
        if which == Button::Left {
            act();
        }
    }))
}

impl Pen<'_> {
    /// Shows one setting, and lets the user change it: a switch, a line to drag,
    /// or a few choices. It can be a setting of voidtile, such as general.gaps_in,
    /// or one of Windows, such as windows.sleep.
    pub fn option(&mut self, it: &Rc<Item>, r: Rect, colours: Colours) {
        let (o, under, text, active) = (find_option(&it.setting), self.under(it), colours.text, colours.active);
        let names = |own: &[String], usual: &[&str]| -> Vec<String> {
            if it.values.is_empty() {
                usual.iter().map(|one| one.to_string()).collect()
            } else {
                own.to_vec()
            }
        };
        let choices = o.map_or(Vec::new(), |o| names(&it.choices, o.choices));
        let values = o.map_or(Vec::new(), |o| names(&it.values, o.values));
        // Or nobody would see it.
        let track = if far(colours.track, under) < 60 { blend(under, text, 40) } else { colours.track };
        // The words and the knob on the active colour.
        let on = it.col_here.unwrap_or(if far(under, active) < 300 { text } else { under });
        let mark = it.col_icon.unwrap_or(blend(under, text, 170));
        let pad = scaled(if it.padded { it.pad } else { 18 });
        let (mut left, right, middle) = (r.left + pad, r.right - pad, r.middle().1);
        let slides = o.is_some() && values.is_empty();
        let mut head = r;
        if slides {
            head = Rect { top: r.top + scaled(4), bottom: r.top + r.height() * 11 / 20, ..r };
        }
        let sign = self.sign(it);
        if !sign.is_empty() {
            let (font, size) = self.signs(it, 1.4);
            self.c.text(Rect::new(left - scaled(2), r.top, left + size + scaled(2), r.bottom), &sign, font, mark, TEXT_CENTRE);
            left += size + scaled(14);
        }
        let font = self.font(it, 1.0);
        let end; // where the words have to end
        if let Some(o) = o {
            let value = o.value(&self.conf);
            if slides {
                self.c.text(Rect::new(right - scaled(90), head.top, right, head.bottom), &format!("{value}{}", o.unit), font, mark, TEXT_RIGHT);
                end = right - scaled(94);
                self.option_line(it, o, Rect::new(left, head.bottom - scaled(2), right, r.bottom - scaled(8)), r.bottom, &value, (active, track));
            } else if values.len() == 2 && values[0] == "true" {
                let (wide, tall, is) = (scaled(46), scaled(26), value == "true");
                let at = Rect::new(right - wide, middle - tall / 2, right, middle - tall / 2 + tall);
                let (back, dot, knob) = if is { (active, scaled(18), on) } else { (track, scaled(14), mark) };
                self.c.curve(at, tall as f64 / 2.0, back);
                let x = if is { at.right - tall / 2 } else { at.left + tall / 2 };
                self.c.curve(Rect::new(x - dot / 2, middle - dot / 2, x - dot / 2 + dot, middle - dot / 2 + dot), dot as f64 / 2.0, knob);
                let act = only_left(move || o.choose(if is { "false" } else { "true" }));
                self.spot(it, r, Spot { act, ..Spot::default() });
                end = at.left - scaled(12);
            } else {
                let wide: Vec<i32> = choices.iter().map(|one| self.c.width(one, font) + scaled(22)).collect();
                let all: i32 = wide.iter().map(|one| one + scaled(4)).sum();
                let (tall, mut x) = (scaled(34).min(r.height() - scaled(8)), left.max(right - all + scaled(4)));
                end = x - scaled(12);
                for ((one, pick), wide) in choices.iter().zip(values).zip(wide) {
                    if x + wide > right + scaled(4) {
                        break;
                    }
                    let at = Rect::new(x, middle - tall / 2, x + wide, middle - tall / 2 + tall);
                    let (back, colour, round) = match () {
                        _ if pick == value => (active, on, tall / 2),
                        _ if self.is_hot(at) => (blend(track, text, 26), text, scaled(8)),
                        _ => (track, text, scaled(8)),
                    };
                    self.c.curve(at, round as f64, back);
                    self.c.text(at, one, font, colour, TEXT_CENTRE);
                    let place = Rect::new(at.left - scaled(2), r.top, at.right + scaled(2), r.bottom);
                    self.spot(it, place, Spot { act: only_left(move || o.choose(&pick)), ..Spot::default() });
                    x += wide + scaled(4);
                }
            }
        } else {
            // it leads somewhere else
            let big = font_for(FontKey::new(&self.conf.font, 15, 400));
            self.c.text(Rect::new(right - scaled(14), r.top, right, r.bottom), "\u{203a}", big, mark, TEXT_RIGHT);
            self.spot(it, r, Spot::default());
            end = right - scaled(24);
        }
        let mut label = self.words(it);
        if label.is_empty() {
            label = o.map_or("", |o| o.label).into();
        }
        let (label, below) = (self.shorten(&label, font, end - left), self.conf.expand(it, &it.label));
        if below.is_empty() || slides {
            self.c.text(Rect::new(left, head.top, end, head.bottom), &label, font, text, TEXT_LEFT);
            return;
        }
        let small = if it.label_size == 0 { self.conf.font_size * 8 / 10 } else { it.label_size }.max(6);
        let (first, second, low) = (self.line_height(it), line_of(small), self.font_sized(it, small, 1.0));
        let top = middle - (first + second) / 2;
        self.c.text(Rect::new(left, top, end, top + first), &label, font, text, TEXT_LEFT);
        let below = self.shorten(&below.replace('\n', " "), low, end - left);
        self.c.text(Rect::new(left, top + first, end, top + first + second), &below, low, mark, TEXT_LEFT);
    }

    /// Draws the line to drag, in two colours.
    fn option_line(&mut self, it: &Rc<Item>, o: &Choice, line: Rect, bottom: i32, value: &str, (active, track): (u32, u32)) {
        it.place.set(line);
        let (y, thick) = (line.middle().1, scaled(8));
        let n = value.parse::<i32>().unwrap_or(0).clamp(o.low, o.high);
        let at = line.left + ((line.width() - scaled(6)) as f64 * (n - o.low) as f64 / (o.high - o.low).max(1) as f64) as i32;
        let (top, low) = (y - thick / 2, y - thick / 2 + thick);
        self.c.curve(Rect::new(line.left, top, line.left.max(at - scaled(5)), low), thick as f64 / 2.0, active);
        self.c.curve(Rect::new(line.right.min(at + scaled(11)), top, line.right, low), thick as f64 / 2.0, track);
        self.c.curve(Rect::new(at, y - scaled(10), at + scaled(6), y + scaled(10)), scaled(3) as f64, active);
        self.spot(it, Rect::new(line.left - scaled(8), line.top, line.right + scaled(8), bottom), Spot::default());
    }
}
