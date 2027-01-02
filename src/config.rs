//! Reads the settings.

use crate::choices;
use crate::item::*;
use crate::motion::*;
use crate::option::Choice;
use crate::palette::*;
use crate::panel_conf::*;
use crate::pictures::wallpaper_shade;
use crate::words::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

const STANDARD: &str = include_str!("../conf/standard.conf");
const OWN_ITEMS: &str = include_str!("../conf/items.conf");
const SHELL: &str = include_str!("../conf/shell.conf");
pub const DEFAULT: &str = include_str!("../conf/default.conf");
const SHORTCUTS: &str = "builtin:shortcuts";
const EXAMPLES: &[(&str, &str)] = &[("builtin:drawers", include_str!("../examples/drawers.conf")), (SHORTCUTS, include_str!("../conf/shortcuts.conf"))];

/// The parts of Windows that we have our own for.
pub const PARTS: [&str; 6] = ["start", "switcher", "volume", "quick", "notifications", "power"];

pub const MESSAGE_KINDS: [&str; 12] =
    ["caps_lock", "num_lock", "speakers", "microphone", "keyboard", "charging", "game_mode", "do_not_disturb", "colors", "reload", "notifications", "notify"];

// The numbers that Hyprland uses.
pub const BUTTON_LEFT: u32 = 272;
pub const BUTTON_RIGHT: u32 = 273;
pub const BUTTON_MIDDLE: u32 = 274;
pub const WHEEL_UP: u32 = 0x1001;
pub const WHEEL_DOWN: u32 = 0x1002;
/// The Windows key.
pub const KEY_SUPER: u32 = 0x5B;
pub const MOD_SUPER: u32 = 8;

/// A shortcut, or what a click on an item does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bind {
    pub mods: u32,
    pub key: u32,
    pub action: &'static str,
    pub more: String,
    /// Where it was written.
    pub place: String,
    /// It is one of ours, for this part of Windows.
    pub part: &'static str,
}

/// Says how to treat the windows of a program, or with some title.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rule {
    pub action: &'static str,
    pub exe: String,
    pub title: String,
}

impl Rule {
    pub fn fits(&self, exe: &str, title: &str) -> bool {
        !self.exe.is_empty() && self.exe == exe.to_lowercase() || !self.title.is_empty() && title.to_lowercase().contains(&self.title)
    }
}

/// Says which program lives in a special workspace, and how to start it if it
/// isn't there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Belongs {
    pub name: String,
    pub which: Rule,
    pub start: String,
}

/// Says in which workspace some windows open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lives {
    pub which: Rule,
    /// As after movetoworkspace.
    pub workspace: String,
    /// The user stays where they are.
    pub silent: bool,
}

/// Something to do by itself when something happens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hook {
    /// One of EVENTS.
    pub event: &'static str,
    /// Only for these windows, or only with this value.
    pub which: Rule,
    pub value: String,
    pub act: Bind,
}

/// Something that the search can do, besides starting programs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Order {
    pub name: String,
    pub more: String,
    pub icon: String,
    pub act: Bind,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub gaps_in: i32,
    pub gaps_out: i32,
    pub gaps_special: i32,
    pub gaps_alone: i32,
    pub least_wide: i32,
    pub least_high: i32,
    pub border: bool,
    pub active: u32,
    pub passive: u32,
    pub rounding: bool,
    /// How round windows are, 0 is as Windows does it.
    pub corner: i32,
    pub dim_special: i32,
    /// dwindle or follow.
    pub layout: &'static str,
    /// On the desktop.
    pub icons: bool,
    pub follow_mouse: bool,
    /// powershell, cmd or a command.
    pub terminal: String,
    pub grey: bool,
    pub zoom: i32,

    pub share: f64,
    pub delay: i32,
    pub column: i32,

    /// own, windows or none.
    pub bar: &'static str,
    pub position: &'static str,
    pub size: i32,
    pub left: Vec<String>,
    pub right: Vec<String>,
    pub centre: Vec<String>,
    pub clock: String,
    pub font: String,
    pub font_size: i32,
    pub bar_round: i32,
    pub back: u32,
    pub text: u32,
    pub bar_on: u32,
    pub bar_off: u32,
    pub margin: i32,
    /// The middle of the bar is that of the free part.
    pub between: bool,
    /// What the wheel does on the bar.
    pub scroll: Vec<&'static str>,

    pub sign_font: String,
    /// The sign of each program.
    pub signs: BTreeMap<String, String>,
    /// The buttons at the top right of windows can be seen. And where they are in
    /// programs that don't say it: how wide and how high, by name.
    pub title_buttons: bool,
    pub buttons: BTreeMap<String, (i32, i32)>,
    pub font_list: Vec<PathBuf>,

    /// Windows glide to their places.
    pub motion: bool,
    pub duration: i32,
    pub curve: Curve,
    pub panel_ms: i32,
    pub moves: BTreeMap<&'static str, Movement>,
    pub curves: BTreeMap<String, Curve>,

    /// Around the screen.
    pub frame: i32,
    pub frame_round: i32,
    pub shadow: i32,
    pub col_frame: Option<u32>,

    /// The folder with wallpapers.
    pub pictures: String,
    /// Where $accent and the others come from.
    pub colours: &'static str,
    pub mode: &'static str,
    pub accent: u32,
    /// $accent and the others, as they are now.
    pub shades: BTreeMap<String, String>,
    /// Files to fill in with them.
    pub writes: Vec<[PathBuf; 2]>,
    /// How the colours turned out.
    pub light: bool,

    pub favorites: Vec<String>,
    pub hidden_apps: Vec<String>,
    pub messages: Vec<&'static str>,
    pub message_time: i32,

    pub items: BTreeMap<String, Rc<Item>>,
    pub panels: BTreeMap<String, PanelConf>,
    pub commands: Vec<Order>,
    pub belong: Vec<Belongs>,
    /// The parts of Windows that ours are used for.
    pub replace: Vec<&'static str>,

    pub binds: Vec<Bind>,
    /// With the mouse; the key is a button.
    pub grabs: Vec<Bind>,
    pub rules: Vec<Rule>,
    pub lives: Vec<Lives>,
    pub hooks: Vec<Hook>,
    pub start: Vec<String>,
    /// More can come up when the settings are put into use.
    pub problems: RefCell<Vec<String>>,
    /// That were read, besides the first one.
    pub files: Vec<PathBuf>,
}

/// What only matters while the settings are being read.
struct Reader {
    c: Config,
    vars: BTreeMap<String, String>,
    /// Names that have to exist in the end, and where they stand.
    needed: Vec<(String, String)>,
    /// The line being read.
    place: String,
    /// And the name of its file, if it is not the first one.
    from: String,
    folder: PathBuf,
    /// The part of Windows that is being read.
    part: &'static str,
    /// The shortcuts of those.
    own: Vec<Bind>,
    /// The usual shortcuts are being read.
    usual: bool,
    /// A section and a name that somebody asks for, and the last value of that.
    asked: (String, String),
    found: Option<String>,
}

/// Everything that can stand in a section.
#[cfg(test)]
pub const SETTINGS: &[&str] = &[
    "general:layout",
    "general:replace",
    "general:desktop_icons",
    "general:gaps_in",
    "general:gaps_single",
    "general:gaps_special",
    "general:dim_special",
    "general:gaps_out",
    "general:min_width",
    "general:min_height",
    "general:border",
    "general:title_buttons",
    "general:col.active_border",
    "general:col.inactive_border",
    "general:rounding",
    "general:terminal",
    "general:follow_mouse",
    "general:text_smoothing",
    "general:scale",
    "animations:bezier",
    "animations:animation",
    "animations:enabled",
    "animations:duration",
    "animations:panel_duration",
    "animations:curve",
    "colors:write",
    "colors:source",
    "colors:mode",
    "colors:accent",
    "follow:size",
    "follow:delay",
    "follow:column",
    "bar:margin",
    "bar:center_in",
    "bar:icon_font",
    "bar:mode",
    "bar:position",
    "bar:size",
    "bar:left",
    "bar:center",
    "bar:right",
    "bar:scroll",
    "bar:clock",
    "bar:font",
    "bar:font_size",
    "bar:rounding",
    "bar:col.background",
    "bar:col.text",
    "bar:col.active",
    "bar:col.inactive",
    "frame:size",
    "frame:rounding",
    "frame:shadow",
    "frame:col.background",
    "wallpapers:folder",
    "messages:show",
    "messages:duration",
];

/// Everything that a shortcut can do.
pub const ACTIONS: &[&str] = &[
    "movefocus",
    "movewindow",
    "resize",
    "resizeactive",
    "togglesplit",
    "fullscreen",
    "togglespecialworkspace",
    "pin",
    "pip",
    "centerwindow",
    "app",
    "terminal",
    "killactive",
    "workspace",
    "movetoworkspace",
    "movetoworkspacesilent",
    "togglefloating",
    "pause",
    "settings",
    "reload",
    "exec",
    "panic",
    "panel",
    "volume",
    "media",
    "power",
    "wallpaper",
    "brightness",
    "toggle",
    "colors",
    "notifications",
    "startmenu",
    "switch",
    "run",
    "focuswindow",
    "unminimize",
];

/// What can happen, whether that is about a window, and whether it has a value.
pub const EVENTS: &[(&str, bool, bool)] = &[
    ("openwindow", true, false),
    ("closewindow", true, false),
    ("activewindow", true, false),
    ("windowtitle", true, false),
    ("movewindow", true, true),
    ("changefloatingmode", true, true),
    ("fullscreen", true, true),
    ("pin", true, true),
    ("workspace", false, true),
    ("activespecial", false, true),
    ("colors", false, true),
    ("pause", false, true),
    ("configreloaded", false, false),
    ("quit", false, false),
];

/// Reads which windows are meant: exe:name.exe or title:some words.
pub fn parse_which(text: &str) -> Option<Rule> {
    let (kind, text) = text.split_once(':')?;
    let text = text.trim().to_lowercase();
    match kind {
        _ if text.is_empty() => None,
        "exe" => Some(Rule { exe: text, ..Rule::default() }),
        "title" => Some(Rule { title: text, ..Rule::default() }),
        _ => None,
    }
}

/// Tells whether an action can have this after it.
fn allowed(action: &str, more: &str) -> bool {
    let digits = |text: &str, most: usize| (1..=most).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    let number = |text: &str, most: usize| digits(text.strip_prefix(['+', '-']).unwrap_or(text), most);
    let word = |text: &str| !text.contains(char::is_whitespace);
    let space = |text: &str| text == "+1" || text == "-1" || text.len() == 1 && ("1"..="9").contains(&text);
    match action {
        "movefocus" | "movewindow" => ["l", "r", "u", "d"].contains(&more),
        "resize" => number(more, 2),
        "resizeactive" => more.split_once(' ').is_some_and(|(x, y)| number(x, 4) && number(y, 4)),
        "fullscreen" => ["", "0", "1"].contains(&more),
        "togglespecialworkspace" => word(more),
        "app" | "exec" | "run" | "wallpaper" => !more.is_empty(),
        "workspace" => space(more) || more == "previous" || more == "empty",
        "focuswindow" => parse_which(more).is_some() || more.strip_prefix("window:").is_some_and(|n| n.parse::<usize>().is_ok()),
        "movetoworkspace" | "movetoworkspacesilent" => {
            space(more)
                || more == "previous"
                || more == "empty"
                || more == "special"
                || more.strip_prefix("special:").is_some_and(|name| !name.is_empty() && word(name))
        }
        "panel" => !more.is_empty() && word(more),
        "volume" => more == "mute" || number(more, 3),
        "media" => ["play", "next", "previous", "stop", "show", "close"].contains(&more),
        "power" => ["lock", "sleep", "logout", "restart", "shutdown"].contains(&more),
        "brightness" => number(more, 3),
        "toggle" => ["wifi", "bluetooth", "microphone", "game_mode", "do_not_disturb"].contains(&more),
        "colors" => ["light", "dark", "auto", "toggle"].contains(&more),
        "notifications" => more == "clear",
        "startmenu" => more.is_empty() || more == "windows",
        "switch" => ["next", "previous", "all"].contains(&more),
        _ => more.is_empty(),
    }
}

pub fn action(name: &str, more: &str) -> Result<Bind, String> {
    let known = ACTIONS.iter().find(|one| **one == name).ok_or_else(|| format!("doesn't know the action {name:?}"))?;
    if !allowed(known, more) {
        return Err(format!("can't use {more:?} after {name}"));
    }
    Ok(Bind { action: known, more: more.to_string(), ..Bind::default() })
}

pub fn parse_action(value: &str) -> Result<Bind, String> {
    let (name, more) = cut(value, ',');
    action(name, more)
}

pub const KEYS: &[(&str, u32)] = &[
    ("left", 0x25),
    ("up", 0x26),
    ("right", 0x27),
    ("down", 0x28),
    ("return", 0x0D),
    ("enter", 0x0D),
    ("space", 0x20),
    ("tab", 0x09),
    ("escape", 0x1B),
    ("backspace", 0x08),
    ("delete", 0x2E),
    ("insert", 0x2D),
    ("home", 0x24),
    ("end", 0x23),
    ("pageup", 0x21),
    ("pagedown", 0x22),
    ("minus", 0xBD),
    ("equal", 0xBB),
    ("comma", 0xBC),
    ("period", 0xBE),
    ("slash", 0xBF),
    ("semicolon", 0xBA),
    ("volumeup", 0xAF),
    ("volumedown", 0xAE),
    ("volumemute", 0xAD),
    ("print", 0x2C),
    ("pause", 0x13),
    ("grave", 0xC0),
    ("bracketleft", 0xDB),
    ("bracketright", 0xDD),
    ("backslash", 0xDC),
    ("apostrophe", 0xDE),
];

fn parse_key(text: &str) -> Option<u32> {
    let name = text.to_lowercase();
    if let Some((_, code)) = KEYS.iter().find(|(one, _)| *one == name) {
        return Some(*code);
    }
    match name.as_bytes() {
        [one] if one.is_ascii_alphanumeric() => Some(one.to_ascii_uppercase() as u32),
        [b'f', ..] => name[1..].parse().ok().filter(|n| (1..=24).contains(n)).map(|n: u32| 0x70 + n - 1),
        _ => None,
    }
}

fn parse_modifiers(text: &str) -> Result<u32, String> {
    let mut mods = 0;
    for name in text.split([' ', '+', '_']).filter(|name| !name.is_empty()) {
        mods |= match name.to_uppercase().as_str() {
            "ALT" => 1,
            "CTRL" | "CONTROL" => 2,
            "SHIFT" => 4,
            "SUPER" | "WIN" => MOD_SUPER,
            _ => return Err(format!("doesn't know the modifier {name:?}")),
        };
    }
    Ok(mods)
}

/// Also knows the wheel, and the Windows key alone.
fn which_key(mods: u32, name: &str) -> Result<(u32, u32), String> {
    match name.to_lowercase().as_str() {
        "mouse_up" | "mouse_down" if mods == 0 => Err("needs a key such as SUPER, or you couldn't scroll any more".into()),
        "mouse_up" => Ok((mods, WHEEL_UP)),
        "mouse_down" => Ok((mods, WHEEL_DOWN)),
        "super" | "super_l" if mods & !MOD_SUPER != 0 => Err("can only use the Windows key alone".into()),
        "super" | "super_l" => Ok((0, KEY_SUPER)),
        _ => parse_key(name).map(|key| (mods, key)).ok_or_else(|| format!("doesn't know the key {name:?}")),
    }
}

fn read_curve(text: &str) -> Result<Curve, String> {
    let wrong = || "must be four numbers, such as 0.38, 1.21, 0.22, 1".to_string();
    let part = pieces(text);
    let mut curve = Curve::default();
    if part.len() != 4 {
        return Err(wrong());
    }
    for (i, one) in part.iter().enumerate() {
        let n: f64 = one.parse().map_err(|_| wrong())?;
        if !(-3.0..=3.0).contains(&n) || i % 2 == 0 && !(0.0..=1.0).contains(&n) {
            return Err(wrong());
        }
        curve[i] = n;
    }
    Ok(curve)
}

const MOVEMENTS: [&str; 6] = ["windows", "windowsIn", "windowsMove", "workspaces", "specialWorkspace", "border"];

impl Default for Config {
    fn default() -> Config {
        Config::new()
    }
}

impl Config {
    fn new() -> Config {
        Config {
            gaps_in: 0,
            gaps_out: 0,
            gaps_special: 40,
            gaps_alone: -1,
            least_wide: 0,
            least_high: 0,
            border: false,
            active: 0,
            passive: 0,
            rounding: false,
            corner: 0,
            dim_special: 20,
            layout: "",
            icons: false,
            follow_mouse: false,
            terminal: String::new(),
            grey: false,
            zoom: 100,
            share: 0.0,
            delay: 0,
            column: 0,
            bar: "",
            position: "",
            size: 0,
            left: Vec::new(),
            right: Vec::new(),
            centre: Vec::new(),
            clock: String::new(),
            font: String::new(),
            font_size: 0,
            bar_round: 0,
            back: 0,
            text: 0,
            bar_on: 0,
            bar_off: 0,
            margin: 4,
            between: false,
            scroll: Vec::new(),
            sign_font: String::new(),
            signs: BTreeMap::new(),
            title_buttons: true,
            buttons: BTreeMap::new(),
            font_list: Vec::new(),
            motion: false,
            duration: 0,
            curve: Curve::default(),
            panel_ms: 0,
            moves: BTreeMap::new(),
            curves: BTreeMap::new(),
            frame: 0,
            frame_round: 0,
            shadow: 0,
            col_frame: None,
            pictures: r"%USERPROFILE%\Pictures\Wallpapers".into(),
            colours: "accent",
            mode: "dark",
            accent: 0xff9a4c,
            shades: BTreeMap::new(),
            writes: Vec::new(),
            light: false,
            favorites: Vec::new(),
            hidden_apps: Vec::new(),
            messages: MESSAGE_KINDS.to_vec(),
            message_time: 4000,
            items: BTreeMap::new(),
            panels: BTreeMap::new(),
            commands: Vec::new(),
            belong: Vec::new(),
            replace: PARTS.to_vec(),
            binds: Vec::new(),
            grabs: Vec::new(),
            rules: Vec::new(),
            lives: Vec::new(),
            hooks: Vec::new(),
            start: Vec::new(),
            problems: RefCell::default(),
            files: Vec::new(),
        }
    }

    pub fn problem(&self, text: String) {
        self.problems.borrow_mut().push(text);
    }

    pub fn has_problems(&self) -> bool {
        !self.problems.borrow().is_empty()
    }

    /// How the settings window shows which parts are ours.
    pub fn replaced(&self) -> String {
        match self.replace.len() {
            0 => "none".into(),
            n if n == PARTS.len() => "all".into(),
            _ => self.replace.join(", "),
        }
    }

    /// Gives what the rules say about a window: ignore, float or nothing.
    pub fn treat(&self, exe: &str, title: &str) -> &'static str {
        match self.rules.iter().find(|r| r.fits(exe, title)) {
            Some(r) => r.action,
            None if self.host_of(exe, title).is_some() => "guest",
            None => "",
        }
    }

    /// Finds the panel that a program belongs in, and its item there.
    pub fn host_of(&self, exe: &str, title: &str) -> Option<(String, String)> {
        let it = self.items.values().find(|it| it.kind == "program" && it.which.fits(exe, title))?;
        let panel = self.panels.values().find(|conf| self.in_panel(conf, &it.name))?;
        Some((panel.name.clone(), it.name.clone()))
    }

    /// Tells whether an item stands somewhere in a panel.
    pub fn in_panel(&self, conf: &PanelConf, name: &str) -> bool {
        conf.tabs.iter().flat_map(|page| &page.rows).any(|row| self.leads_to(row, name, 0))
    }

    fn leads_to(&self, row: &[String], name: &str, deep: i32) -> bool {
        row.iter().any(|one| one == name || deep < 20 && self.items.get(one).is_some_and(|it| it.is_group() && self.leads_to(&it.inside, name, deep + 1)))
    }

    /// Gives the program that is in a row of a panel.
    pub fn guest_in(&self, row: &[String]) -> Option<Rc<Item>> {
        self.items.values().find(|it| it.kind == "program" && self.leads_to(row, &it.name, 0)).cloned()
    }

    /// The file with the first mistake, if it is not the first one.
    pub fn wrong_file(&self) -> Option<&Path> {
        let problems = self.problems.borrow();
        let first = problems.first()?;
        self.files.iter().find(|one| first.starts_with(&format!("{} ", base(one)))).map(PathBuf::as_path)
    }

    /// How long panels take to open.
    pub fn panel_time(&self) -> Duration {
        let ms = if self.panel_ms > 0 { self.panel_ms as f64 } else { self.duration as f64 * 1.25 };
        Duration::from_secs_f64(ms / 1000.0)
    }

    /// Tells how far a movement of panels is after some time. It can go a bit too
    /// far and come back, if the curve says so.
    pub fn along(&self, since: Duration) -> f64 {
        if !self.motion || since >= self.panel_time() {
            return 1.0;
        }
        bend(self.curve, since.as_secs_f64() / self.panel_time().as_secs_f64())
    }

    /// Gives the movement that the settings have for something. Without one, it
    /// follows from the general duration.
    pub fn move_of(&self, name: &str) -> Movement {
        if !self.motion {
            return Movement::default();
        }
        if let Some(how) = self.moves.get(name) {
            return *how;
        }
        let usual = Movement { ms: self.duration, ..Movement::default() };
        match name {
            "windowsIn" => Movement::default(), // it is there at once
            "workspaces" => Movement { ms: self.duration * 3 / 2, ..usual },
            "specialWorkspace" => Movement { ms: self.duration * 3 / 2, vertical: true, fade: true, part: 0.15, ..usual },
            _ => usual,
        }
    }

    pub fn frame_colour(&self) -> u32 {
        self.col_frame.unwrap_or(self.back)
    }

    /// Takes away what costs a game time: movement, shadows and gaps.
    pub fn calm(&mut self) {
        (self.motion, self.rounding) = (false, false);
        (self.gaps_in, self.gaps_out, self.shadow) = (0, 0, 0);
    }

    /// Changes one setting of a section, for as long as this copy is there.
    pub fn try_value(&mut self, option: &Choice, value: &str) {
        let mut reader = Reader::new(std::mem::take(self), Path::new(""));
        let _ = reader.set(option.section(), option.key(), value);
        *self = reader.c;
    }

    /// Reports whether a group contains itself, maybe by way of another one.
    fn loops(&self, name: &str, start: &str, deep: usize) -> bool {
        if deep > self.items.len() {
            return true;
        }
        self.items.get(name).filter(|it| it.is_group()).is_some_and(|it| it.inside.iter().any(|one| one == start || self.loops(one, start, deep + 1)))
    }

    /// Reports names that nothing belongs to.
    fn check(&mut self, needed: &[(String, String)]) {
        let mut wrong = Vec::new();
        for name in self.items.keys().cloned().collect::<Vec<_>>() {
            if self.loops(&name, &name, 0) {
                if let Some(it) = self.items.get_mut(&name).map(Rc::make_mut) {
                    it.inside.clear();
                }
                wrong.push(format!("item {name}: this group contains itself"));
            }
        }
        for name in self.left.iter().chain(&self.centre).chain(&self.right) {
            if let Some(it) = self.items.get(name).filter(|it| PANEL_ONLY.contains(&it.kind)) {
                wrong.push(format!("item {name}: {} only works in a panel, not on the bar", it.kind));
            }
        }
        for (place, name) in needed {
            if !self.items.contains_key(name) {
                wrong.push(format!("{place}: doesn't know {name:?}"));
            }
        }
        for it in self.items.values() {
            for b in [&it.click, &it.right_click, &it.up, &it.down] {
                if b.action == "panel" && !self.panels.contains_key(&b.more) {
                    wrong.push(format!("item {}: there is no panel {:?}", it.name, b.more));
                }
            }
            if !it.hover.is_empty() && !self.panels.contains_key(&it.hover) {
                wrong.push(format!("item {}: there is no panel {:?}", it.name, it.hover));
            }
        }
        let hooks = self.hooks.iter().map(|hook| &hook.act);
        for b in self.binds.iter().chain(hooks).filter(|b| b.action == "panel" && !self.panels.contains_key(&b.more)) {
            wrong.push(format!("{}: there is no panel {:?}", b.place, b.more));
        }
        let problems = self.problems.get_mut();
        problems.append(&mut wrong);
        problems.sort();
    }
}

fn base(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Reads settings on top of the built-in ones. A wrong line is reported and
/// skipped, so that one typing mistake doesn't take everything down.
pub fn parse_in(text: &str, folder: &Path) -> Config {
    parse_for(text, folder, "").0
}

/// The same, and gives the value of one setting, such as general:gaps_in.
pub fn parse_for(text: &str, folder: &Path, asked: &str) -> (Config, Option<String>) {
    let (section, name) = asked.rsplit_once(':').unwrap_or_default();
    let read = |shades: BTreeMap<String, String>| {
        let mut r = Reader::new(Config::new(), folder);
        r.asked = (section.trim().to_string(), name.trim().to_string());
        r.vars = shades;
        r.vars.insert("$here".into(), folder.to_string_lossy().into_owned());
        r.read(OWN_ITEMS, 0);
        r.read(STANDARD, 0);
        r.part = PARTS[0];
        r.read(SHELL, 0);
        r.part = "";
        r.read(text, 0);
        r.join_parts();
        r
    };
    let usual = palette(USUAL, false);
    let mut first = read(usual.clone());
    if !text.contains("colors") && !text.contains("builtin:drawers") && first.c.files.is_empty() {
        first.c.check(&first.needed);
        first.c.shades = usual;
        return (first.c, first.found);
    }
    // The colours have to be known before the rest is read.
    let mut from = Shade::of(swapped(first.c.accent));
    let chosen = choices::mode();
    let mode = if chosen.is_empty() { first.c.mode } else { &chosen };
    let mut light = mode == "light";
    if first.c.colours == "wallpaper" {
        if let Some((shade, bright)) = wallpaper_shade() {
            from = shade;
            light = light || mode == "auto" && bright;
        }
    }
    let shades = palette(from, light);
    let mut r = read(shades.clone());
    r.c.check(&r.needed);
    (r.c.light, r.c.shades) = (light, shades);
    (r.c, r.found)
}

impl Reader {
    fn new(c: Config, folder: &Path) -> Reader {
        Reader {
            c,
            vars: BTreeMap::new(),
            needed: Vec::new(),
            place: String::new(),
            from: String::new(),
            folder: folder.to_path_buf(),
            part: "",
            own: Vec::new(),
            usual: false,
            asked: Default::default(),
            found: None,
        }
    }

    fn need(&mut self, names: &[String]) {
        self.needed.extend(names.iter().map(|name| (self.place.clone(), name.clone())));
    }

    /// Items are the names of what to show, which may be written down later on.
    fn items(&mut self, value: &str) -> Vec<String> {
        let list = pieces(value);
        self.need(&list);
        list
    }

    /// A file that the settings name. It is looked for next to them.
    fn file(&self, name: &str) -> PathBuf {
        self.folder.join(filled(name.trim()))
    }

    fn set(&mut self, section: &str, name: &str, value: &str) -> Option<Done> {
        Some(self.try_set(section, name, value).transpose()?.map(|_| ()))
    }

    fn try_set(&mut self, section: &str, name: &str, value: &str) -> Result<Option<()>, String> {
        let c = &mut self.c;
        match (section, name) {
            ("general", "layout") => c.layout = one_of(value, &["dwindle", "follow"])?,
            ("general", "replace") if value == "all" => c.replace = PARTS.to_vec(),
            ("general", "replace") => c.replace = list_of(value, &PARTS)?,
            ("general", "desktop_icons") => c.icons = yes_no(value)?,
            ("general", "gaps_in") => c.gaps_in = whole(value, 0, 200)?,
            ("general", "gaps_single") => c.gaps_alone = whole(value, 0, 200)?,
            ("general", "gaps_special") => c.gaps_special = whole(value, 0, 300)?,
            ("general", "dim_special") => c.dim_special = whole(value, 0, 90)?,
            ("general", "gaps_out") => c.gaps_out = whole(value, 0, 200)?,
            ("general", "min_width") => c.least_wide = whole(value, 100, 2000)?,
            ("general", "min_height") => c.least_high = whole(value, 60, 2000)?,
            ("general", "border") => c.border = yes_no(value)?,
            ("general", "title_buttons") => c.title_buttons = yes_no(value)?,
            ("general", "col.active_border") => c.active = colour(value)?,
            ("general", "col.inactive_border") => c.passive = colour(value)?,
            ("general", "rounding") => match value.parse() {
                Ok(n @ 2..=40) => (c.rounding, c.corner) = (true, n),
                _ => {
                    c.corner = 0;
                    c.rounding = yes_no(value)?;
                }
            },
            ("general", "terminal") => c.terminal = filled_in(value)?,
            ("general", "follow_mouse") => c.follow_mouse = yes_no(value)?,
            ("general", "text_smoothing") => c.grey = one_of(value, &["color", "gray"])? == "gray",
            ("general", "scale") => c.zoom = whole(value, 50, 300)?,
            ("animations", "bezier") => {
                let (name, rest) = cut(value, ',');
                let curve = read_curve(rest).map_err(|_| "must be a name and four numbers, such as quick, 0.05, 0.7, 0.1, 1")?;
                c.curves.insert(name.to_string(), curve);
            }
            ("animations", "animation") => self.add_movement(value)?,
            ("animations", "enabled") => c.motion = yes_no(value)?,
            ("animations", "duration") => c.duration = whole(value, 0, 2000)?,
            ("animations", "panel_duration") => c.panel_ms = whole(value, 0, 3000)?,
            ("animations", "curve") => c.curve = read_curve(value)?,
            ("colors", "write") => {
                let (from, to) = value.split_once(',').ok_or("needs two files: what to read, and what to write")?;
                let one = [self.file(from), self.file(to)];
                self.c.writes.push(one);
            }
            ("colors", "source") => c.colours = one_of(value, &["accent", "wallpaper"])?,
            ("colors", "mode") => c.mode = one_of(value, &["dark", "light", "auto"])?,
            ("colors", "accent") => c.accent = colour(value)?,
            ("follow", "size") => c.share = whole(value, 30, 90)? as f64 / 100.0,
            ("follow", "delay") => c.delay = whole(value, 0, 5000)?,
            ("follow", "column") => c.column = whole(value, 1, 20)?,
            ("bar", "margin") => c.margin = whole(value, 0, 60)?,
            ("bar", "center_in") => c.between = one_of(value, &["bar", "free"])? == "free",
            ("bar", "icon_font") => c.sign_font = filled_in(value)?,
            ("bar", "mode") => c.bar = one_of(value, &["own", "windows", "none"])?,
            ("bar", "position") => c.position = one_of(value, &["bottom", "top", "left", "right"])?,
            ("bar", "size") => c.size = whole(value, 20, 200)?,
            ("bar", "left") => self.c.left = self.items(value),
            ("bar", "center") => self.c.centre = self.items(value),
            ("bar", "right") => self.c.right = self.items(value),
            ("bar", "scroll") => c.scroll = list_of(value, &["workspaces", "volume", "brightness"])?,
            ("bar", "clock") => c.clock = filled_in(value)?,
            ("bar", "font") => c.font = filled_in(value)?,
            ("bar", "font_size") => c.font_size = whole(value, 6, 40)?,
            ("bar", "rounding") => c.bar_round = whole(value, 0, 60)?,
            ("bar", "col.background") => c.back = colour(value)?,
            ("bar", "col.text") => c.text = colour(value)?,
            ("bar", "col.active") => c.bar_on = colour(value)?,
            ("bar", "col.inactive") => c.bar_off = colour(value)?,
            ("frame", "size") => c.frame = whole(value, 0, 100)?,
            ("frame", "rounding") => c.frame_round = whole(value, 0, 200)?,
            ("frame", "shadow") => c.shadow = whole(value, 0, 40)?,
            ("frame", "col.background") => c.col_frame = Some(colour(value)?),
            ("wallpapers", "folder") => c.pictures = filled_in(value)?,
            ("messages", "show") => c.messages = list_of(value, &MESSAGE_KINDS)?,
            ("messages", "duration") => c.message_time = whole(value, 500, 60000)?,
            _ => return Ok(None),
        }
        Ok(Some(()))
    }

    /// Reads a line such as: animation = workspaces, 1, 5, quick, slide
    /// The number is in tenths of a second, as in Hyprland.
    fn add_movement(&mut self, value: &str) -> Done {
        let mut part = pieces(value);
        if part.len() < 2 || part.len() > 5 {
            return Err("must look like: workspaces, 1, 5, default, slide".into());
        }
        part.resize(5, String::new());
        let known = MOVEMENTS.iter().find(|one| **one == part[0]).copied();
        let name = known.ok_or_else(|| format!("doesn't know {:?}, only {}", part[0], MOVEMENTS.join(", ")))?;
        let mut how = Movement::default();
        match part[1].as_str() {
            "1" => {
                let n: f64 = part[2].parse().unwrap_or(-1.0);
                if !(0.0..=50.0).contains(&n) {
                    return Err("needs how long it takes after the 1, in tenths of a second".into());
                }
                how.ms = (n * 100.0) as i32;
            }
            "0" => {}
            _ => return Err("needs 1 for on or 0 for off after the name".into()),
        }
        if !part[3].is_empty() && part[3] != "default" {
            how.curve = *self.c.curves.get(&part[3]).ok_or_else(|| format!("doesn't know the curve {:?}, it needs a bezier line above", part[3]))?;
        }
        let (style, size) = part[4].split_once(' ').unwrap_or((&part[4], ""));
        let size = size.trim();
        if name == "windowsIn" && style == "slide" {
            let side = ["auto", "left", "right", "top", "bottom"].into_iter().find(|side| *side == size || size.is_empty());
            how.side = side.ok_or_else(|| format!("can't slide from {size:?}, only from left, right, top or bottom"))?;
        } else if !size.is_empty() {
            let n: i32 = size.strip_suffix('%').unwrap_or(size).parse().unwrap_or(0);
            if !(1..=100).contains(&n) {
                return Err(format!("can't use {size:?}, it must be a part such as 80%"));
            }
            how.part = n as f64 / 100.0;
        }
        let window = name.starts_with("windows");
        match (style, window) {
            ("slide" | "fade", true) if name != "windowsIn" => return Err(format!("can't use the style {style:?} for {name}")),
            ("slide", true) => {}
            ("fade", true) => how.fade = true,
            ("", true) => (how.part, how.fade) = (0.87, true),
            ("popin", true) => how.fade = true,
            ("", false) if name == "specialWorkspace" => (how.vertical, how.fade, how.part) = (true, true, 0.15),
            ("", false) | ("slide", false) => {}
            ("slidevert", false) => how.vertical = true,
            ("fade", false) => how.fade = true,
            ("slidefade" | "slidefadevert", false) => {
                (how.fade, how.vertical) = (true, style == "slidefadevert");
                if how.part == 0.0 {
                    how.part = 0.15;
                }
            }
            _ => return Err(format!("can't use the style {style:?} for {name}")),
        }
        if name == "windows" {
            self.c.moves.insert("windowsIn", how);
            self.c.moves.insert("windowsMove", how);
        } else {
            self.c.moves.insert(name, how);
        }
        Ok(())
    }

    /// Reads a line such as: special = chat, exe:discord.exe, Discord
    fn add_special(&mut self, value: &str) -> Done {
        let wrong = || "must look like: chat, exe:discord.exe, Discord".to_string();
        let mut part = value.splitn(3, ',').map(str::trim);
        let (name, which) = (part.next().unwrap_or(""), part.next().ok_or_else(wrong)?);
        let (kind, text) = which.split_once(':').unwrap_or((which, ""));
        let text = text.trim().to_lowercase();
        if name.is_empty() || name.contains(' ') || text.is_empty() {
            return Err(wrong());
        }
        let mut rule = Rule::default();
        match kind {
            "exe" => rule.exe = text,
            "title" => rule.title = text,
            _ => return Err("needs exe:name.exe or title:some words after the name".into()),
        }
        self.c.belong.push(Belongs { name: name.to_string(), which: rule, start: part.next().unwrap_or("").to_string() });
        Ok(())
    }

    fn add_command(&mut self, value: &str) -> Done {
        let part: Vec<&str> = value.splitn(4, ',').map(str::trim).collect();
        let [name, icon, more, act] = part[..] else { return Err("must look like: Name, icon, what it does, action".into()) };
        glyph(icon)?;
        self.c.commands.push(Order { name: name.into(), icon: icon.into(), more: more.into(), act: parse_action(act)? });
        Ok(())
    }

    fn add_grab(&mut self, value: &str) -> Done {
        let part: Vec<&str> = value.split(',').map(str::trim).collect();
        let [mods, button, act] = part[..] else { return Err("must look like: SUPER, mouse:272, movewindow".into()) };
        let mods = parse_modifiers(mods)?;
        if mods == 0 {
            return Err("needs a key such as SUPER, or you couldn't click any more".into());
        }
        let key = match button {
            "mouse:272" => Some(BUTTON_LEFT),
            "mouse:273" => Some(BUTTON_RIGHT),
            "mouse:274" => Some(BUTTON_MIDDLE),
            _ => parse_key(button), // or a key, held down
        };
        let key = key.ok_or("only knows mouse:272 (left), mouse:273 (right), mouse:274 (middle) and keys")?;
        let action = ["movewindow", "resizewindow"].into_iter().find(|one| *one == act).ok_or("can only do movewindow and resizewindow")?;
        self.c.grabs.push(Bind { mods, key, action, place: self.place.clone(), ..Bind::default() });
        Ok(())
    }

    fn add_bind(&mut self, value: &str) -> Done {
        let mut part = value.splitn(4, ',').map(str::trim);
        let mut next = || part.next().unwrap_or("");
        let (mods, key, name, more) = (parse_modifiers(next())?, next(), next(), next());
        let (mods, key) = which_key(mods, key)?;
        let b = Bind { mods, key, place: self.place.clone(), part: self.part, ..action(name, more)? };
        if !self.part.is_empty() {
            self.own.push(b);
            return Ok(());
        }
        if self.usual && self.c.binds.iter().any(|one| (one.mods, one.key) == (mods, key)) {
            return Ok(()); // what the user said goes first
        }
        self.forget(mods, key); // the last one counts
        self.c.binds.push(b);
        Ok(())
    }

    fn forget(&mut self, mods: u32, key: u32) {
        self.c.binds.retain(|one| (one.mods, one.key) != (mods, key));
        self.own.retain(|one| (one.mods, one.key) != (mods, key));
    }

    /// Takes a shortcut away that stands further up.
    fn unbind(&mut self, value: &str) -> Done {
        let (mods, key) = cut(value, ',');
        let (mods, key) = which_key(parse_modifiers(mods)?, key)?;
        self.forget(mods, key);
        Ok(())
    }

    fn add_rule(&mut self, value: &str) -> Done {
        let (act, which) = cut(value, ',');
        let rule = parse_which(which).ok_or("must end with exe:name.exe or title:some words");
        if let ("workspace", to) = cut(act, ' ') {
            let (to, silent) = to.strip_suffix(" silent").map_or((to, false), |to| (to.trim(), true));
            if to.starts_with(['+', '-']) || to == "previous" || !allowed("movetoworkspace", to) {
                return Err(format!("can't use {to:?} as a workspace"));
            }
            self.c.lives.push(Lives { which: rule?, workspace: to.to_string(), silent });
            return Ok(());
        }
        let action = ["ignore", "float"].into_iter().find(|one| *one == act).ok_or("must start with ignore, float or workspace")?;
        let rule = rule?;
        self.c.rules.push(Rule { action, ..rule });
        Ok(())
    }

    /// Reads a line such as: on = openwindow exe:discord.exe, movetoworkspacesilent, 3
    fn add_hook(&mut self, value: &str) -> Done {
        let (when, act) = cut(value, ',');
        let (name, which) = cut(when, ' ');
        let Some((event, of_window, has_value)) = EVENTS.iter().find(|(one, ..)| *one == name) else {
            let all: Vec<_> = EVENTS.iter().map(|(one, ..)| *one).collect();
            return Err(format!("doesn't know {name:?}, only {}", all.join(", ")));
        };
        let mut hook = Hook { event, act: Bind { place: self.place.clone(), ..parse_action(act)? }, ..Hook::default() };
        match parse_which(which) {
            _ if which.is_empty() => {}
            Some(rule) if *of_window => hook.which = rule,
            None if *has_value && (!which.contains(':') || which.starts_with("special:")) => hook.value = which.to_string(),
            _ => return Err(format!("can't use {which:?} after {name}")),
        }
        self.c.hooks.push(hook);
        Ok(())
    }

    /// Reads another file as if it stood here.
    fn include(&mut self, name: &str, deep: usize) -> Done {
        if deep > 5 {
            return Err("goes round in circles".into());
        }
        if let Some((_, text)) = EXAMPLES.iter().find(|(one, _)| *one == name) {
            let before = self.usual;
            self.usual = before || name == SHORTCUTS;
            self.read(text, deep + 1);
            self.usual = before;
            return Ok(());
        }
        let path = self.file(name);
        self.c.files.push(path.clone()); // also if it is not there yet
        let text = read_text(&path).map_err(|_| format!("can't read {}", path.display()))?;
        // What that file names is looked for next to it.
        let folder = std::mem::replace(&mut self.folder, path.parent().unwrap_or(Path::new("")).to_path_buf());
        let from = std::mem::replace(&mut self.from, base(&path) + " ");
        self.vars.insert("$here".into(), self.folder.to_string_lossy().into_owned());
        self.read(&text, deep + 1);
        self.vars.insert("$here".into(), folder.to_string_lossy().into_owned());
        (self.folder, self.from) = (folder, from);
        Ok(())
    }

    /// Lets this program use a font that isn't installed.
    fn add_font(&mut self, name: &str) -> Done {
        let path = self.file(name);
        if !path.exists() {
            return Err(format!("can't read {}", path.display()));
        }
        if !self.c.font_list.contains(&path) {
            self.c.font_list.push(path);
        }
        Ok(())
    }

    fn add_sign(&mut self, value: &str) -> Done {
        let (exe, icon) = cut(value, ',');
        glyph(icon)?;
        self.c.signs.insert(exe.strip_suffix(".exe").unwrap_or(exe).to_lowercase(), icon.to_string());
        Ok(())
    }

    /// Reads a line such as: app_buttons = discord, 106 32
    fn add_buttons(&mut self, value: &str) -> Done {
        let (exe, size) = cut(value, ',');
        let size = size.split_once(' ').and_then(|(wide, high)| Some((wide.trim().parse().ok()?, high.trim().parse().ok()?)));
        match size {
            Some((wide @ 10..=400, high @ 10..=100)) if !exe.is_empty() => {
                self.c.buttons.insert(exe.strip_suffix(".exe").unwrap_or(exe).to_lowercase(), (wide, high));
                Ok(())
            }
            _ => Err("needs the name of a program, and how wide and high its buttons are, such as: discord, 106 32".into()),
        }
    }

    /// Changes a panel. One of ours keeps its rows, until the user writes down
    /// others: then nothing is left of it but what the user said.
    fn set_panel(&mut self, panel: &str, name: &str, value: &str) -> Option<Done> {
        let p = self.c.panels.get_mut(panel)?;
        if !p.part.is_empty() && self.part.is_empty() && PANEL_SETTINGS.contains(&name) {
            if name == "row" || name == "tab" {
                let mut fresh = PanelConf::new(panel);
                for (name, value) in &p.changes {
                    let _ = fresh.set(name, value);
                }
                *p = fresh;
            } else {
                p.changes.push((name.to_string(), value.to_string()));
            }
        }
        let done = p.set(name, value);
        if name == "row" {
            self.need(&pieces(value));
        }
        done
    }

    fn set_item(&mut self, item: &str, name: &str, value: &str) -> Option<Done> {
        if name == "like" {
            // it begins as another one
            let Some(from) = self.c.items.get(value) else { return Some(Err(format!("doesn't know {value:?}, it has to stand above"))) };
            let one = Item { name: item.to_string(), place: Rc::default(), month: Rc::default(), ..Item::clone(from) };
            self.c.items.insert(item.to_string(), Rc::new(one));
            return Some(Ok(()));
        }
        let done = Rc::make_mut(self.c.items.get_mut(item)?).set(name, value);
        if name == "items" {
            self.need(&pieces(value));
        }
        done
    }

    /// Is for when everything has been read.
    fn join_parts(&mut self) {
        let c = &mut self.c;
        c.binds.extend(self.own.drain(..).filter(|b| c.replace.contains(&b.part)));
        // The user may have a panel for that.
        let volume = c.panels.values().any(|p| p.part.is_empty() && p.volume);
        let message = c.panels.values().any(|p| p.part.is_empty() && p.message);
        for p in c.panels.values_mut().filter(|p| !p.part.is_empty()) {
            let ours = c.replace.contains(&p.part);
            p.volume = p.volume && !volume && ours;
            p.message = p.message && !message && ours;
        }
    }

    /// Puts what is known in place of names such as $mod.
    fn replaced(&self, value: &str) -> String {
        let mut value = value.to_string();
        if !value.contains('$') {
            return value;
        }
        // Longer names first, so that $mod doesn't spoil $mod2.
        let mut names: Vec<_> = self.vars.iter().filter(|(name, _)| (2..=40).contains(&name.len())).collect();
        names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        for (name, to) in names {
            if value.contains(name.as_str()) {
                value = value.replace(name.as_str(), to);
            }
        }
        value
    }

    fn wrong(&self, i: usize, text: String) {
        self.c.problem(format!("{}line {}: {text}", self.from, i + 1));
    }

    fn read(&mut self, text: &str, deep: usize) {
        let mut section = String::new();
        for (i, line) in text.split('\n').enumerate() {
            let line = without_remark(line.trim_end_matches('\r'));
            if line.is_empty() {
                continue;
            }
            if line == "}" {
                if section.is_empty() {
                    self.wrong(i, "this } closes nothing".into());
                }
                section.clear();
                continue;
            }
            if let Some(name) = line.strip_suffix('{') {
                if !section.is_empty() {
                    self.wrong(i, format!("{section} is still open, a }} is missing above"));
                }
                section = name.trim().to_string();
                match cut(&section, ' ') {
                    ("item", name) => {
                        self.c.items.entry(name.to_string()).or_insert_with(|| Rc::new(Item::new(name)));
                    }
                    ("panel", name) => {
                        let part = self.part;
                        self.c.panels.entry(name.to_string()).or_insert_with(|| PanelConf { part, ..PanelConf::new(name) });
                    }
                    _ => {}
                }
                continue;
            }
            self.place = format!("{}line {}", self.from, i + 1);
            let Some((name, value)) = line.split_once('=') else {
                self.wrong(i, "expected something like: name = value".into());
                continue;
            };
            let (name, value) = (name.trim(), value.trim());
            if name.starts_with('$') {
                self.vars.insert(name.to_string(), value.to_string());
                continue;
            }
            let value = self.replaced(value);
            if !section.is_empty() {
                if self.asked.1 == name && self.asked.0 == section {
                    self.found = Some(value.clone());
                }
                let done = match cut(&section, ' ') {
                    ("item", which) if !which.is_empty() => self.set_item(which, name, &value),
                    ("panel", which) if !which.is_empty() => self.set_panel(which, name, &value),
                    _ => self.set(&section, name, &value),
                };
                match done {
                    None => self.wrong(i, format!("{section} has no setting called {name:?}")),
                    Some(Err(why)) => self.wrong(i, format!("{name} {why}")),
                    Some(Ok(())) => {}
                }
                continue;
            }
            if let Err(why) = self.word(name, &value, deep) {
                self.wrong(i, format!("{name} {why}"));
            }
        }
        if !section.is_empty() {
            self.c.problem(format!("{}{section} is never closed with a }}", self.from));
        }
    }

    /// A line outside of the sections.
    fn word(&mut self, name: &str, value: &str, deep: usize) -> Done {
        match name {
            "bind" => self.add_bind(value),
            "part" if !self.part.is_empty() => {
                // only in shell.conf
                self.part = PARTS.iter().find(|one| **one == value).copied().unwrap_or("");
                Ok(())
            }
            "bindm" => self.add_grab(value),
            "unbind" => self.unbind(value),
            "special" => self.add_special(value),
            "windowrule" => self.add_rule(value),
            "on" => self.add_hook(value),
            "source" => self.include(value, deep),
            "command" => self.add_command(value),
            "font_file" => self.add_font(value),
            "app_icon" => self.add_sign(value),
            "app_buttons" => self.add_buttons(value),
            "favorite" => {
                self.c.favorites.extend(pieces(value));
                Ok(())
            }
            "hidden_app" => {
                self.c.hidden_apps.extend(pieces(value));
                Ok(())
            }
            "exec-once" => {
                self.c.start.push(value.to_string());
                Ok(())
            }
            _ => Err("doesn't belong outside of a section".into()),
        }
    }
}

/// Replaces one value in the text of a config file, and leaves the rest,
/// comments included, as it is. If it is there more often, the last one is the
/// one that counts.
pub fn change(text: &str, section: &str, name: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    let (mut inside, mut found, mut end) = (String::new(), None, None);
    for (i, line) in lines.iter().enumerate() {
        let bare = without_remark(line.trim_end_matches('\r'));
        if let Some(name) = bare.strip_suffix('{') {
            inside = name.trim().to_string();
        } else if bare == "}" {
            if inside == section {
                end = Some(i);
            }
            inside.clear();
        } else if inside == section && bare.split_once('=').is_some_and(|(key, _)| key.trim() == name) {
            found = Some(i);
        }
    }
    let Some(found) = found else {
        let Some(end) = end else { return adding(text, section, name, value) };
        lines.insert(end, format!("    {name} = {value}")); // the setting wasn't there yet
        return lines.join("\n");
    };
    let line = &lines[found];
    let old = without_remark(line.trim_end_matches('\r')).split_once('=').map_or("", |(_, old)| old.trim());
    let at = line.find('=').map_or(line.len(), |at| at + 1);
    let mut rest = line[at..].to_string();
    if !old.is_empty() {
        rest = rest[rest.find(old).unwrap_or(0) + old.len()..].to_string();
        let words = rest.trim_start_matches(' ');
        let spaces = rest.len() - words.len();
        if spaces > 1 {
            // keep comments in line
            rest = " ".repeat((spaces + old.len()).saturating_sub(value.len()).max(1)) + words;
        }
    }
    lines[found] = format!("{} {value}{rest}", &line[..at]);
    lines.join("\n")
}

/// Puts a value at the end of the text.
fn adding(text: &str, section: &str, name: &str, value: &str) -> String {
    format!("{}\n\n{section} {{\n    {name} = {value}\n}}\n", text.trim_end_matches(['\r', '\n']))
}

/// Does that so that it has an effect: a file that is read later on, with
/// source, may have the last word.
pub fn change_for(text: &str, folder: &Path, option: &Choice, value: &str) -> String {
    let next = change(text, option.section(), option.key(), value);
    if (option.now)(&parse_in(next.trim_start_matches('\u{feff}'), folder)) == value {
        return next;
    }
    adding(text, option.section(), option.key(), value)
}

pub fn config_file() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("voidtile").join("voidtile.conf")
}

/// The default.conf files of earlier versions.
const OLD_DEFAULTS: &[u64] = &[
    0x5ccb18002ab8ea3d,
    0xa4cfe80ad03608b2,
    0xeb7ac199ec26313c,
    0x2e9922f1c9692d4f,
    0xd3c12e69c17ebe64,
    0xad0bbb8f13d6cb48,
    0x5978e37b5b170a99,
    0x95d2638634a17455,
    0x52617806a0236e41,
    0xa667c94b06f17a0f,
];

/// Gives a file that nobody changed what is new. What an installer put at the
/// end stays.
fn renewed(text: &str, old: &[u64]) -> Option<String> {
    if text.starts_with(DEFAULT) {
        return None;
    }
    let (mut sum, mut end) = (0xcbf29ce484222325u64, None);
    for (i, byte) in text.bytes().enumerate() {
        sum = (sum ^ byte as u64).wrapping_mul(0x100000001b3);
        if old.contains(&sum) {
            end = Some(i + 1);
        }
    }
    let rest = text.get(end?..)?;
    by_installer(rest).then(|| DEFAULT.to_string() + rest)
}

/// What the installer of a look, such as moonveil, puts at the end.
fn by_installer(rest: &str) -> bool {
    let rest = rest.trim();
    if rest.is_empty() {
        return true;
    }
    let Some((mark, source)) = rest.split_once('\n') else { return false };
    let name = mark.trim_end_matches('\r').strip_prefix("# The look from ").and_then(|mark| mark.strip_suffix(':'));
    name.is_some_and(|name| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        && source.starts_with("source = ")
        && !source.contains('\n')
}

/// Reads a file that an editor may replace at the same time.
pub fn read_text(path: &Path) -> std::io::Result<String> {
    let raw = std::fs::read(path)?;
    let text = String::from_utf8(raw).unwrap_or_else(|wrong| String::from_utf8_lossy(wrong.as_bytes()).into_owned());
    Ok(text.strip_prefix('\u{feff}').map(String::from).unwrap_or(text))
}

/// Reads the file, and writes the first one if there is none. That is only for
/// the start: later, a missing file is one that is being saved.
pub fn load_config(path: &Path) -> Config {
    let mut read = read_text(path);
    if read.as_ref().is_err_and(|why| why.kind() == std::io::ErrorKind::NotFound) {
        let _ = path.parent().map(std::fs::create_dir_all);
        read = std::fs::write(path, DEFAULT).map(|_| DEFAULT.to_string());
    }
    let (text, wrong) = match read {
        Ok(text) => (text, None),
        Err(why) => (String::new(), Some(why)),
    };
    let c = config_from(path, &text, "");
    if let Some(why) = wrong {
        c.problem(why.to_string());
    }
    c
}

/// What is in the file, and then more that counts until it is read again.
pub fn config_from(path: &Path, text: &str, more: &str) -> Config {
    choices::recall(path);
    let next = renewed(text, OLD_DEFAULTS);
    let written = next.as_ref().map_or(Ok(()), |next| std::fs::write(path, next));
    let mut all = next.as_deref().unwrap_or(text).to_string();
    if !more.is_empty() {
        all = all + "\n" + more;
    }
    let mut c = parse_in(&all, path.parent().unwrap_or(Path::new("")));
    if choices::game_mode() {
        c.calm();
    }
    if let Err(why) = written {
        c.problem(why.to_string());
    }
    c
}

#[cfg(test)]
#[path = "config_test.rs"]
mod tests;
