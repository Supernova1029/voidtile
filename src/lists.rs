//! Lists in a panel: networks, devices, notifications and messages. They look
//! the same and work the same.

use crate::canvas::*;
use crate::connect::{devices_now, networks_now, open_page, radios_now};
use crate::desk::pretending;
use crate::item::Item;
use crate::items::*;
use crate::layout::Rect;
use crate::notices::{self, dismiss, notices_now};
use crate::pictures::shelved;
use crate::programs::path_of;
use crate::words::glyph;
use std::rc::Rc;

type Deed = Rc<dyn Fn()>;

#[derive(Clone, Default)]
struct Line {
    icon: String,
    /// Of a program, instead of the icon.
    picture: String,
    head: String,
    title: String,
    more: String,
    /// A sign at the end of the line.
    button: &'static str,
    /// In use.
    on: bool,
    /// The button only shows when the mouse is there.
    quiet: bool,
    act: Option<Deed>,
    press: Option<Deed>,
}

/// What is in a list now, or the words for when there is nothing, and what a
/// click on those does.
#[derive(Default)]
struct Entries {
    all: Vec<Line>,
    empty: String,
    click: Option<Deed>,
}

impl Entries {
    fn denied(page: &'static str) -> Entries {
        Entries { empty: "Windows wants you to allow this first".into(), click: Some(Rc::new(|| open_page(page))), ..Entries::default() }
    }
}

fn networks() -> Entries {
    let (now, radios) = (networks_now(), radios_now());
    let off = radios.wifi && !radios.wifi_on;
    if now.denied && !off {
        return Entries::denied("ms-settings:privacy-location");
    }
    let all = now.list.into_iter().map(|one| {
        let one = Rc::new(one);
        let (join, leave) = (one.clone(), one.clone());
        let join: Deed = Rc::new(move || join.join());
        let mut next = Line { icon: one.sign().into(), title: one.name.clone(), on: one.on, ..Line::default() };
        (next.button, next.act, next.press) = ("link", Some(join.clone()), Some(join));
        next.more = match () {
            _ if one.waiting => "Connecting...",
            _ if one.on => {
                (next.button, next.act) = ("unlink", None);
                next.press = Some(Rc::new(move || leave.leave()));
                "Connected"
            }
            _ if !one.profile.is_empty() => "Saved",
            _ if one.locked => "Needs a password",
            _ => "Open to everybody",
        }
        .into();
        next
    });
    Entries { all: all.collect(), empty: if off { "Wi-Fi is off" } else { "No networks found" }.into(), click: None }
}

fn devices() -> Entries {
    let radios = radios_now();
    let all = devices_now().into_iter().map(|one| {
        let (on, waiting) = (one.on, one.waiting);
        let mut next = Line { icon: one.sign.into(), title: one.name.clone(), on, button: if on && !waiting { "unlink" } else { "link" }, ..Line::default() };
        next.more = match () {
            _ if waiting => "One moment...",
            _ if on => "Connected",
            _ => "Not connected",
        }
        .into();
        let press: Deed = Rc::new(move || one.connect(!on));
        if !on && !waiting {
            next.act = Some(press.clone());
        }
        next.press = Some(press);
        next
    });
    let off = radios.blue && !radios.blue_on;
    Entries { all: all.collect(), empty: if off { "Bluetooth is off" } else { "No devices" }.into(), click: None }
}

fn notifications() -> Entries {
    let now = notices_now();
    if now.denied {
        return Entries::denied("ms-settings:privacy-notifications");
    }
    let all = now.list.into_iter().map(|one| {
        let one = Rc::new(one);
        let (id, open) = (one.id, one.clone());
        let mut next = Line {
            icon: "bell".into(),
            head: one.app.clone(),
            title: one.title.clone(),
            more: one.text.clone(),
            button: "close",
            quiet: true,
            ..Line::default()
        };
        next.act = Some(Rc::new(move || open.open()));
        next.press = Some(Rc::new(move || dismiss(id)));
        if !one.app_id.is_empty() {
            next.picture = path_of(&one.app_id);
        }
        if one.when > 0 {
            next.head += &format!("  {:02}:{:02}", one.hour, one.minute);
        }
        next
    });
    Entries { all: all.collect(), empty: "Nothing new".into(), click: None }
}

fn messages(panel: &str) -> Entries {
    let all = notices::messages().into_iter().map(|one| {
        let (panel, number) = (panel.to_string(), one.number);
        let forget: Deed = Rc::new(move || notices::forget(&panel, number));
        let mut next = Line { icon: one.icon.into(), head: one.head, title: one.title, more: one.more, act: Some(forget.clone()), ..Line::default() };
        if let Some(note) = one.note {
            if !note.app_id.is_empty() {
                next.picture = path_of(&note.app_id);
            }
            let (id, forget_too) = (note.id, forget.clone());
            next.act = Some(Rc::new(move || {
                note.open();
                forget();
            }));
            next.press = Some(Rc::new(move || {
                dismiss(id);
                forget_too();
            }));
            (next.button, next.quiet) = ("close", true);
        }
        next
    });
    Entries { all: all.collect(), ..Entries::default() }
}

impl Pen<'_> {
    fn entries(&self, it: &Item) -> Entries {
        let mut entries = match it.kind {
            "networks" => networks(),
            "devices" => devices(),
            "notifications" => notifications(),
            _ => messages(self.panel.map_or("", |p| &p.name)),
        };
        if !it.text.is_empty() && entries.click.is_none() {
            entries.empty = self.words(it);
        }
        entries
    }

    /// Tells how many lines there is room for.
    pub fn list_count(&self, it: &Item) -> i32 {
        let most = if it.shown < 1 { 5 } else { it.shown };
        if it.style == "fit" || it.kind == "messages" {
            return most.min((self.entries(it).all.len() as i32).max(1));
        }
        most
    }

    pub fn list(&mut self, it: &Rc<Item>, r: Rect, on: Colours) {
        let Some(panel) = self.panel else { return };
        let Entries { all, empty, click } = self.entries(it);
        let small_size = if it.label_size < 1 { (self.conf.font_size * 85 / 100).max(6) } else { it.label_size };
        let small = self.font_sized(it, small_size, 1.0);
        let muted = blend(self.under(it), on.text, 165);
        if all.is_empty() {
            let act = click.map(|click| Rc::new(move |_| click()) as Act);
            self.spot(it, r, Spot { act, ..Spot::default() });
            self.c.text(r, &empty, small, muted, TEXT_CENTRE);
            return;
        }
        let (row, gap) = (self.app_line(it), scaled(if it.gap > 0 { it.gap } else { 4 }));
        let radius = scaled(if it.round >= 0 { it.round } else { 12 }).min((row - gap) / 2) as f64;
        let count = ((r.height() + gap) / row).max(1) as usize;
        let from = panel.scrolled_to(&it.name, all.len().saturating_sub(count));
        self.spot(it, r, Spot::default()); // for the wheel
        for (i, one) in (0..).zip(all.iter().skip(from).take(count)) {
            let at = Rect::new(r.left, r.top + row * i, r.right, r.bottom.min(r.top + row * (i + 1) - gap));
            if at.is_empty() {
                return;
            }
            self.line(it, at, one, on, radius, small_size);
        }
        if all.len() > count {
            // how far down this is
            let size = scaled(16).max(r.height() * count as i32 / all.len() as i32);
            let top = r.top + (r.height() - size) * from as i32 / (all.len() - count) as i32;
            let colour = blend(self.under(it), on.text, 90);
            self.c.curve(Rect::new(r.right - scaled(3), top, r.right, top + size), scaled(3) as f64 / 2.0, colour);
        }
    }

    fn line(&mut self, it: &Rc<Item>, at: Rect, one: &Line, on: Colours, radius: f64, small_size: i32) {
        let hot = self.is_hot(at);
        let cards = it.kind == "notifications" || it.kind == "messages";
        let mut under = if cards { on.track } else { self.under(it) };
        if hot && one.act.is_some() {
            under = blend(under, on.text, 20);
        }
        if cards || hot && one.act.is_some() {
            self.c.curve(at, radius, under);
        }
        if let Some(act) = one.act.clone() {
            let press = one.press.clone().filter(|_| one.quiet);
            let act: Act = Rc::new(move |which| match (which, &press) {
                (Button::Right, Some(press)) => press(),
                (Button::Left, _) => act(),
                _ => {}
            });
            self.spot(it, at, Spot { act: Some(act), ..Spot::default() });
        }
        let (signs, sign_size) = self.signs(it, 1.4);
        let (y, pad, mark) = (at.middle().1, scaled(12), if one.on { on.active } else { on.text });
        let icon = Rect::new(at.left + pad, y - sign_size / 2, at.left + pad + sign_size, y - sign_size / 2 + sign_size);
        let picture = if one.picture.is_empty() || pretending() { None } else { shelved(&one.picture, sign_size) };
        if let Some(picture) = picture {
            self.c.picture(&picture, icon, 0.0);
        } else if let Ok(sign) = glyph(&one.icon) {
            self.c.text(Rect::new(icon.left - scaled(4), at.top, icon.right + scaled(4), at.bottom), &sign, signs, mark, TEXT_CENTRE);
        }
        let mut words = Rect::new(icon.right + pad, at.top, at.right - pad, at.bottom);
        if !one.button.is_empty() {
            let size = scaled(30).min(at.height());
            let button = Rect::new(at.right - pad / 2 - size, y - size / 2, at.right - pad / 2, y - size / 2 + size);
            words.right = button.left - scaled(6);
            if !one.quiet || hot {
                let mut colour = on.text;
                if one.on {
                    self.c.curve(button, size as f64 / 2.0, on.active);
                    colour = self.panel_back();
                } else if self.is_hot(button) {
                    self.c.curve(button, size as f64 / 2.0, blend(under, on.text, 40));
                }
                let (font, _) = self.signs_sized(small_size, it.icon_size, 1.2);
                self.c.text(button, &glyph(one.button).unwrap_or_default(), font, colour, TEXT_CENTRE);
            }
            if let Some(press) = one.press.clone() {
                let act: Act = Rc::new(move |which| {
                    if which == Button::Left {
                        press();
                    }
                });
                self.spot(it, button, Spot { act: Some(act), ..Spot::default() });
            }
        }
        // The head, the title, and as much of the rest as there is room for.
        let (font, small) = (self.font(it, 1.0), self.font_sized(it, small_size, 1.0));
        let (high, small_high) = (self.line_height(it), line_of(small_size));
        let muted = blend(self.under(it), on.text, 165);
        let mut all = high + if one.head.is_empty() { 0 } else { small_high };
        let mut rest = Vec::new();
        if !one.more.is_empty() {
            let room = (at.height() - all - scaled(8)) / small_high.max(1);
            rest = self.wrap(&one.more, small, words.width(), room.max(1) as usize);
            all += small_high * rest.len() as i32;
        }
        let mut top = y - all / 2;
        let mut put = |text: &str, font: usize, colour: u32, high: i32| {
            self.c.text(Rect { top, bottom: top + high, ..words }, text, font, colour, TEXT_LEFT);
            top += high;
        };
        if !one.head.is_empty() {
            put(&one.head, small, muted, small_high);
        }
        put(&one.title, font, mark, high);
        for line in rest {
            put(&line, small, muted, small_high);
        }
    }

    /// Divides a text over a few lines.
    fn wrap(&self, text: &str, font: usize, room: i32, most: usize) -> Vec<String> {
        let (words, mut lines, mut now) = (text.split_whitespace().collect::<Vec<_>>(), Vec::new(), String::new());
        for (i, word) in words.iter().enumerate() {
            let next = if now.is_empty() { word.to_string() } else { format!("{now} {word}") };
            if now.is_empty() || self.c.width(&next, font) <= room {
                now = next;
                continue;
            }
            if lines.len() + 1 == most {
                // the last one gets all of it, and is cut off
                now = format!("{now} {}", words[i..].join(" "));
                break;
            }
            lines.push(std::mem::replace(&mut now, word.to_string()));
        }
        lines.push(now);
        lines
    }
}
