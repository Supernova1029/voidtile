//! What can be on the bar and in the panels, as it stands in the settings.

use crate::config::{parse_action, parse_which, Bind, Rule};
use crate::layout::Rect;
use crate::option::find_option;
use crate::words::*;
use std::cell::Cell;
use std::rc::Rc;

/// Everything on the bar and in the panels is an item. The ones that are there
/// from the start are written down in items.conf, in the same way as those in
/// the settings of the user. Numbers that are -1 are as elsewhere, and colours
/// that are nothing are none of its own.
#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub kind: &'static str,
    pub text: String,
    pub side: String,
    pub label: String,
    pub icon: String,
    pub value: String,
    pub style: &'static str,
    pub run: String,
    pub every: i32,
    pub width: i32,
    pub height: i32,
    pub font_size: i32,
    pub round: i32,
    pub pad: i32,
    pub bold: bool,
    pub rotate: bool,
    pub stack: bool,
    pub shown: i32,
    pub inside: Vec<String>,
    pub col_text: Option<u32>,
    pub col_back: Option<u32>,
    pub col_active: Option<u32>,
    pub col_track: Option<u32>,
    pub click: Bind,
    pub right_click: Bind,
    pub up: Bind,
    pub down: Bind,
    pub hover: String,
    pub when: String,
    pub file: String,
    pub font: String,
    pub text2: String,
    pub label2: String,
    pub value2: String,
    pub gap: i32,
    pub thick: i32,
    pub weight: i32,
    pub label_size: i32,
    pub icon_size: i32,
    /// The height of a line in a list.
    pub line: i32,
    pub align: &'static str,
    pub grow: bool,
    pub padded: bool,
    pub col_icon: Option<u32>,
    pub col_knob: Option<u32>,
    pub col_second: Option<u32>,
    pub col_second_track: Option<u32>,
    pub col_here: Option<u32>,
    /// Signs for workspaces.
    pub full: String,
    pub empty: String,
    pub here: String,
    /// The item is lit up if this isn't empty.
    pub active: String,
    /// Programs whose icons are left out.
    pub hide: Vec<String>,
    /// The windows that can be seen too.
    pub all: bool,
    pub setting: String,
    /// Of the tray.
    pub first: Vec<String>,
    /// The most signs in one workspace.
    pub per_space: i32,
    /// What it has instead of the usual choices.
    pub choices: Vec<String>,
    pub values: Vec<String>,
    /// The program in a panel, and how to start it.
    pub which: Rule,
    pub start: String,
    /// Which are round.
    pub corners: &'static str,

    /// The slider, when it was last drawn. Copies of an item share this and the
    /// next one.
    pub place: Rc<Cell<Rect>>,
    /// The month of the calendar, from this one.
    pub month: Rc<Cell<i32>>,
}

pub const ITEM_KINDS: &[&str] = &[
    "text",
    "ring",
    "slider",
    "line",
    "group",
    "start",
    "workspaces",
    "windows",
    "apps",
    "wallpapers",
    "space",
    "column",
    "calendar",
    "picture",
    "cover",
    "overview",
    "tray",
    "networks",
    "devices",
    "notifications",
    "messages",
    "option",
    "program",
];

/// The kinds that need the room of a panel.
pub const PANEL_ONLY: &[&str] =
    &["apps", "wallpapers", "column", "calendar", "overview", "networks", "devices", "notifications", "messages", "option", "program"];

/// The kinds that are a list which can be scrolled.
pub const LIST_KINDS: &[&str] = &["networks", "devices", "notifications", "messages"];

/// Everything that can stand in an item.
#[cfg(test)]
pub const ITEM_SETTINGS: &[&str] = &[
    "type",
    "text",
    "text_side",
    "label",
    "icon",
    "icon_full",
    "icon_empty",
    "icon_here",
    "icon_size",
    "active",
    "hide",
    "first",
    "signs",
    "show",
    "setting",
    "choices",
    "corners",
    "when",
    "file",
    "font",
    "weight",
    "text2",
    "label2",
    "value2",
    "label_size",
    "line_height",
    "gap",
    "thickness",
    "align",
    "grow",
    "col.icon",
    "col.knob",
    "col.active_text",
    "col.second",
    "col.second_inactive",
    "value",
    "style",
    "run",
    "every",
    "width",
    "height",
    "font_size",
    "rounding",
    "padding",
    "bold",
    "rotate",
    "stack",
    "count",
    "items",
    "col.text",
    "col.background",
    "col.active",
    "col.inactive",
    "click",
    "right_click",
    "scroll_up",
    "scroll_down",
    "hover",
    "program",
];

impl Item {
    pub fn new(name: &str) -> Item {
        Item {
            name: name.to_string(),
            kind: "text",
            text: String::new(),
            side: String::new(),
            label: String::new(),
            icon: String::new(),
            value: String::new(),
            style: "",
            run: String::new(),
            every: 10,
            width: 0,
            height: 0,
            font_size: -1,
            round: -1,
            pad: 9,
            bold: false,
            rotate: false,
            stack: false,
            shown: -1,
            inside: Vec::new(),
            col_text: None,
            col_back: None,
            col_active: None,
            col_track: None,
            click: Bind::default(),
            right_click: Bind::default(),
            up: Bind::default(),
            down: Bind::default(),
            hover: String::new(),
            when: String::new(),
            file: String::new(),
            font: String::new(),
            text2: String::new(),
            label2: String::new(),
            value2: String::new(),
            gap: 0,
            thick: 0,
            weight: 0,
            label_size: 0,
            icon_size: 0,
            line: 0,
            align: "center",
            grow: false,
            padded: false,
            col_icon: None,
            col_knob: None,
            col_second: None,
            col_second_track: None,
            col_here: None,
            full: String::new(),
            empty: String::new(),
            here: String::new(),
            active: String::new(),
            hide: Vec::new(),
            all: false,
            setting: String::new(),
            first: Vec::new(),
            per_space: 0,
            choices: Vec::new(),
            values: Vec::new(),
            which: Rule::default(),
            start: String::new(),
            corners: "",
            place: Rc::default(),
            month: Rc::default(),
        }
    }

    pub fn is_group(&self) -> bool {
        self.kind == "group" || self.kind == "column"
    }

    pub fn clickable(&self) -> bool {
        !self.click.action.is_empty() || !self.right_click.action.is_empty()
    }

    /// Changes one setting. It gives nothing if there is none with that name. A
    /// text with a mistake in it is taken over all the same.
    pub fn set(&mut self, name: &str, value: &str) -> Option<Done> {
        Some(self.try_set(name, value).transpose()?.map(|_| ()))
    }

    fn try_set(&mut self, name: &str, value: &str) -> Result<Option<()>, String> {
        let text = || value.to_string();
        let checked = |to: &mut String| {
            *to = value.to_string();
            check_text(value)
        };
        let sign = |to: &mut String| {
            *to = value.to_string();
            glyph(value).map(|_| ())
        };
        let named = |to: &mut String| {
            *to = value.to_string();
            check_text(&format!("{{{value}}}"))
        };
        match name {
            "type" => self.kind = one_of(value, ITEM_KINDS)?,
            "text" => {
                self.side.clear();
                checked(&mut self.text)?
            }
            "text_side" => checked(&mut self.side)?,
            "label" => checked(&mut self.label)?,
            "icon" if value.contains('{') => checked(&mut self.icon)?,
            "icon" => sign(&mut self.icon)?,
            "icon_full" => sign(&mut self.full)?,
            "icon_empty" => sign(&mut self.empty)?,
            "icon_here" => sign(&mut self.here)?,
            "icon_size" => self.icon_size = whole(value, 6, 400)?,
            "active" => checked(&mut self.active)?,
            "hide" => self.hide = pieces(value),
            "first" => self.first = pieces(value),
            "signs" => self.per_space = whole(value, 1, 9)?,
            "show" => self.all = one_of(value, &["all", "hidden"])? == "all",
            "setting" => {
                self.setting = text();
                if !value.is_empty() && find_option(value).is_none() {
                    return Err(format!("doesn't know the setting {value:?}"));
                }
            }
            "choices" => {
                self.choices.clear();
                self.values.clear();
                for one in pieces(value) {
                    let Some((name, value)) = one.split_once(':') else { return Err("must look like: Name: value, Other name: value".into()) };
                    self.choices.push(name.trim().to_string());
                    self.values.push(value.trim().to_string());
                }
            }
            "corners" => self.corners = one_of(value, &["all", "top", "bottom", "none"])?,
            "when" => checked(&mut self.when)?,
            "file" => self.file = filled_in(value)?,
            "font" => self.font = filled_in(value)?,
            "weight" => self.weight = whole(value, 100, 900)?,
            "text2" => checked(&mut self.text2)?,
            "label2" => checked(&mut self.label2)?,
            "value2" => named(&mut self.value2)?,
            "label_size" => self.label_size = whole(value, 6, 200)?,
            "line_height" => self.line = whole(value, 16, 300)?,
            "gap" => self.gap = whole(value, 0, 200)?,
            "thickness" => self.thick = whole(value, 1, 200)?,
            "align" => self.align = one_of(value, &["left", "center", "right"])?,
            "grow" => self.grow = yes_no(value)?,
            "col.icon" => self.col_icon = Some(colour(value)?),
            "col.knob" => self.col_knob = Some(colour(value)?),
            "col.active_text" => self.col_here = Some(colour(value)?),
            "col.second" => self.col_second = Some(colour(value)?),
            "col.second_inactive" => self.col_second_track = Some(colour(value)?),
            "value" => named(&mut self.value)?,
            "style" => self.style = one_of(value, &["numbers", "dots", "icons", "signs", "plain", "double", "bars", "handle", "fit"])?,
            "run" => self.run = filled_in(value)?,
            "every" => self.every = whole(value, 1, 86400)?,
            "width" => self.width = whole(value, 0, 4000)?,
            "height" => self.height = whole(value, 0, 4000)?,
            "font_size" => self.font_size = whole(value, 6, 200)?,
            "rounding" => self.round = whole(value, 0, 200)?,
            "padding" => (self.pad, self.padded) = (whole(value, 0, 200)?, true),
            "bold" => self.bold = yes_no(value)?,
            "rotate" => self.rotate = yes_no(value)?,
            "stack" => self.stack = yes_no(value)?,
            "count" => self.shown = whole(value, 0, 30)?,
            "items" => self.inside = pieces(value),
            "col.text" => self.col_text = Some(colour(value)?),
            "col.background" => self.col_back = Some(colour(value)?),
            "col.active" => self.col_active = Some(colour(value)?),
            "col.inactive" => self.col_track = Some(colour(value)?),
            "click" => self.click = parse_action(value)?,
            "right_click" => self.right_click = parse_action(value)?,
            "scroll_up" => self.up = parse_action(value)?,
            "scroll_down" => self.down = parse_action(value)?,
            "program" => {
                let (which, start) = value.split_once(',').unwrap_or((value, ""));
                self.which = parse_which(which.trim()).ok_or("must look like: exe:spotify.exe, Spotify")?;
                self.start = start.trim().to_string();
            }
            "hover" => self.hover = filled_in(value)?,
            _ => return Ok(None),
        }
        Ok(Some(()))
    }
}
