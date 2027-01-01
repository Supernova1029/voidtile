//! Draws the items, on the bar and in the panels.

use crate::canvas::*;
use crate::config::Config;
use crate::facts::fact_of;
use crate::item::*;
use crate::layout::{Point, Rect};
use crate::look::Mover;
use crate::manager::Manager;
use crate::option::OPTION_HIGH;
use crate::panel::Panel;
use crate::shell;
use crate::spaces::Slide;
use crate::win32::*;
use crate::words::{glyph, split_up, Piece};
use crate::{call, tray};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

thread_local! {
    static FONTS: RefCell<HashMap<FontKey, usize>> = RefCell::default();
}

pub fn font_for(key: FontKey) -> usize {
    FONTS.with_borrow_mut(|fonts| {
        if let Some(font) = fonts.get(&key) {
            return *font;
        }
        let font = key.make();
        fonts.insert(key, font);
        font
    })
}

pub fn drop_fonts() {
    for font in FONTS.take().into_values() {
        call!(DeleteObject, font);
    }
}

/// The height of a line of text.
pub fn line_of(size: i32) -> i32 {
    size * dots() * 4 / 72 / 3
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

pub type Act = Rc<dyn Fn(Button)>;

/// A part of the bar or a panel that can be clicked.
#[derive(Clone, Default)]
pub struct Spot {
    pub at: Rect,
    pub item: Option<Rc<Item>>,
    pub window: usize,
    /// Of a workspace, or of a line in a list. Below 0 it is a page.
    pub number: i32,
    pub act: Option<Act>,
}

#[derive(Clone, Copy)]
pub struct Colours {
    pub text: u32,
    pub back: u32,
    pub active: u32,
    pub track: u32,
}

/// Draws items.
pub struct Pen<'a> {
    pub c: &'a mut Canvas,
    pub conf: Rc<Config>,
    pub m: &'static Manager,
    pub upright: bool,
    /// Nothing on the bar.
    pub panel: Option<&'a Panel>,
    /// Where all of this is on the screen.
    pub place: Point,
    pub spots: Vec<Spot>,
    /// What marks the workspace on the screen.
    pub pill: Option<&'a Slide>,
    /// No signs of programs in the other workspaces.
    pub few: bool,
    /// What never stands still.
    pub movers: Vec<Mover>,
    /// The bar can't have all icons of the tray, so this is how many places they
    /// get.
    pub most: Option<i32>,
}

impl Item {
    /// The padding of a group or column, which only have one if the user says
    /// so.
    pub fn room(&self) -> i32 {
        if self.padded {
            scaled(self.pad)
        } else {
            0
        }
    }
}

impl<'a> Pen<'a> {
    pub fn new(c: &'a mut Canvas, conf: Rc<Config>, m: &'static Manager) -> Pen<'a> {
        Pen { c, conf, m, upright: false, panel: None, place: Point::default(), spots: Vec::new(), pill: None, few: false, movers: Vec::new(), most: None }
    }

    pub fn colours(&self, it: &Item) -> Colours {
        let text = self.panel.and_then(|p| p.conf().text).unwrap_or(self.conf.text);
        Colours {
            text: it.col_text.unwrap_or(text),
            back: it.col_back.unwrap_or(0),
            active: it.col_active.unwrap_or(self.conf.bar_on),
            track: it.col_track.unwrap_or(self.conf.bar_off),
        }
    }

    pub fn item(&self, name: &str) -> Option<Rc<Item>> {
        self.conf.items.get(name).cloned()
    }

    /// The items in a group or a column.
    pub fn inside(&self, it: &Item) -> Vec<Rc<Item>> {
        it.inside.iter().filter(|name| **name != it.name).filter_map(|name| self.item(name)).collect()
    }

    pub fn size_of(&self, it: &Item) -> i32 {
        if it.font_size > 0 {
            it.font_size
        } else {
            self.conf.font_size
        }
    }

    pub fn weight_of(&self, it: &Item) -> i32 {
        match it.weight {
            weight if weight > 0 => weight,
            _ if it.bold => 600,
            _ => 400,
        }
    }

    pub fn face<'b>(&'b self, it: &'b Item) -> &'b str {
        if it.font.is_empty() {
            &self.conf.font
        } else {
            &it.font
        }
    }

    pub fn font(&self, it: &Item, scale: f64) -> usize {
        self.font_sized(it, self.size_of(it), scale)
    }

    /// The font of an item in another size than its own.
    pub fn font_sized(&self, it: &Item, size: i32, scale: f64) -> usize {
        font_for(FontKey::new(self.face(it), ((size as f64 * scale) as i32).max(5), self.weight_of(it)))
    }

    /// Gives the font for signs, and how large they are.
    pub fn signs(&self, it: &Item, scale: f64) -> (usize, i32) {
        self.signs_sized(self.size_of(it), it.icon_size, scale)
    }

    pub fn signs_sized(&self, size: i32, icon_size: i32, scale: f64) -> (usize, i32) {
        let size = if icon_size > 0 { icon_size } else { (size as f64 * scale) as i32 };
        let key = FontKey { signs: true, ..FontKey::new(&self.conf.sign_font, size, 400) };
        (font_for(key), size * dots() / 72)
    }

    pub fn line_height(&self, it: &Item) -> i32 {
        line_of(self.size_of(it))
    }

    pub fn corner(&self, it: &Item, r: Rect) -> f64 {
        let radius = if it.round >= 0 { it.round } else { self.conf.bar_round / 2 };
        scaled(radius).min(r.width() / 2).min(r.height() / 2) as f64
    }

    /// The text of an item as it is now.
    pub fn words(&self, it: &Item) -> String {
        let side = self.upright && self.panel.is_none() && !it.side.is_empty();
        self.conf.expand(it, if side { &it.side } else { &it.text })
    }

    pub fn wide_text(&self, text: &str, font: usize) -> i32 {
        text.split('\n').map(|line| self.c.width(line, font)).max().unwrap_or(0)
    }

    /// Reports whether an item has nothing to show now.
    pub fn absent(&self, it: &Item) -> bool {
        !it.when.is_empty() && self.conf.expand(it, &it.when).is_empty()
    }

    /// The icon of an item, which may come from a command.
    pub fn sign(&self, it: &Item) -> String {
        if it.icon.contains('{') { glyph(&self.conf.expand(it, &it.icon)) } else { glyph(&it.icon) }.unwrap_or_default()
    }

    /// The colour behind everything.
    pub fn panel_back(&self) -> u32 {
        self.panel.map_or(self.conf.back, Panel::back)
    }

    /// The colour that an item stands on.
    pub fn under(&self, it: &Item) -> u32 {
        it.col_back.unwrap_or_else(|| self.panel_back())
    }

    /// Tells whether the mouse is there.
    pub fn is_hot(&self, r: Rect) -> bool {
        self.panel.is_some_and(|p| r.has(p.mouse.get().x, p.mouse.get().y))
    }

    /// Gives the room that an item needs along the bar, 0 to leave it out.
    pub fn long(&self, it: &Item, thick: i32) -> i32 {
        if PANEL_ONLY.contains(&it.kind) || self.absent(it) {
            return 0;
        }
        let fixed = |n: i32| if it.width > 0 { scaled(it.width) } else { n };
        match it.kind {
            "tray" => {
                let mut n = tray::shown(it).len() as i32;
                if it.shown > 0 {
                    n = n.min(it.shown);
                }
                n = n.min(self.most.unwrap_or(n));
                return if n > 0 { n * tray::step_of(it) + 2 * it.room() } else { 0 };
            }
            "picture" | "cover" | "start" => return fixed(thick),
            "space" => return fixed(scaled(10)),
            "workspaces" => return self.long_spaces(it),
            "ring" => return thick,
            "slider" | "line" => return fixed(scaled(100)),
            "group" => {
                let all: i32 = self.inside(it).iter().map(|one| self.long(one, thick).max(0)).sum();
                return if all > 0 { all + 2 * it.room() } else { 0 };
            }
            _ => {}
        }
        let (text, sign, pad) = (self.words(it), self.sign(it), scaled(it.pad));
        if text.is_empty() && (!it.text.is_empty() || sign.is_empty()) {
            return 0;
        }
        let sign_size = if sign.is_empty() { 0 } else { self.signs(it, 1.3).1 };
        let (has_text, has_sign) = (!text.is_empty(), !sign.is_empty());
        let mut n = 2 * pad;
        if self.upright && !it.rotate {
            n = pad;
            if has_text {
                n += self.line_height(it) * text.split('\n').count() as i32;
            }
            return if has_sign { n + sign_size + scaled(4) } else { n };
        }
        if has_text {
            n += self.wide_text(&text, self.font(it, 1.0));
        }
        n += match () {
            _ if !has_sign => 0,
            _ if it.rotate => sign_size + scaled(8),
            _ if has_text => sign_size + scaled(6),
            _ => sign_size,
        };
        if it.width > 0 {
            n.min(scaled(it.width))
        } else {
            n
        }
    }

    /// Gives the height that an item needs in a panel, if it is so wide.
    pub fn tall(&self, it: &Item, wide: i32) -> i32 {
        if self.absent(it) {
            return 0;
        }
        if it.height > 0 {
            return scaled(it.height);
        }
        let count = |usual: i32| if it.shown < 1 { usual } else { it.shown };
        match it.kind {
            "ring" | "picture" | "cover" => return wide.min(scaled(120)),
            "slider" | "line" => return scaled(26),
            "option" => return scaled(if it.slides() { OPTION_HIGH.1 } else { OPTION_HIGH.0 }),
            "apps" => return self.app_line(it) * self.app_lines(it, count(7)) + self.search_height(it) + scaled(10),
            "wallpapers" => return (wide / count(5) - scaled(8)) * 9 / 16 + scaled(30),
            "space" => return scaled(10),
            "workspaces" | "windows" | "start" | "tray" => return scaled(34),
            "networks" | "devices" | "notifications" | "messages" => return self.app_line(it) * self.list_count(it),
            "group" => {
                let part = wide / (it.inside.len() as i32).max(1);
                let most = self.inside(it).iter().map(|one| self.tall(one, part)).max().unwrap_or(0);
                return most.max(0) + 2 * it.room();
            }
            "column" => {
                let part = wide - 2 * it.room();
                let list: Vec<i32> = self.inside(it).iter().map(|one| self.tall(one, part)).filter(|high| *high > 0).collect();
                return list.iter().sum::<i32>() + (list.len() as i32 - 1).max(0) * scaled(it.gap) + 2 * it.room();
            }
            "calendar" => return 7 * self.line_height(it) * 3 / 2 + 2 * scaled(it.pad),
            "program" => return scaled(600),
            "overview" => {
                let screen = about_monitor(primary_monitor()).full;
                return wide / it.shown.max(5) * screen.height() / screen.width().max(1) + scaled(16);
            }
            _ => {}
        }
        let (text, pad) = (self.words(it), scaled(it.pad));
        if text.is_empty() && !it.text.is_empty() {
            return 0;
        }
        let mut n = 2 * pad;
        if !text.is_empty() {
            n += self.line_height(it) * text.split('\n').count() as i32;
        }
        if !self.sign(it).is_empty() {
            let size = self.signs(it, 1.3).1;
            n = if it.stack && !text.is_empty() { n + size + scaled(5) } else { n.max(size + 2 * pad) };
        }
        n
    }

    /// Notes that an item can be clicked there.
    pub fn spot(&mut self, it: &Rc<Item>, at: Rect, more: Spot) {
        self.spots.push(Spot { at, item: Some(it.clone()), ..more });
    }

    /// Puts an item in its place.
    pub fn draw(&mut self, it: &Rc<Item>, r: Rect) {
        if r.is_empty() || self.panel.is_none() && PANEL_ONLY.contains(&it.kind) || self.absent(it) {
            return;
        }
        let mut it = it.clone();
        if !it.active.is_empty() && !self.conf.expand(&it, &it.active).is_empty() {
            // it is on
            let mut lit = Item::clone(&it);
            lit.col_back = Some(self.colours(&it).active);
            if it.col_here.is_some() {
                (lit.col_text, lit.col_icon) = (it.col_here, it.col_here);
            }
            it = Rc::new(lit);
        }
        let (it, on) = (&it, self.colours(&it));
        if it.col_back.is_some() {
            self.plate(it, r, on.back);
        }
        if it.clickable() && self.is_hot(r) {
            let under = self.under(it);
            self.plate(it, r, blend(under, on.text, 26));
        }
        if !matches!(it.kind, "option" | "program" | "space" | "overview" | "workspaces" | "windows" | "tray" | "apps" | "wallpapers")
            && !LIST_KINDS.contains(&it.kind)
        {
            self.spot(it, r, Spot::default());
        }
        match it.kind {
            "option" => self.option(it, r, on),
            "program" => {
                it.place.set(r); // its window goes over that
                self.plain(it, r, on);
            }
            "space" => {}
            "column" => self.column(it, r),
            "calendar" => self.calendar(it, r, on),
            "picture" => self.photo(it, r, on.text),
            "cover" => self.cover(it, r, on),
            "overview" => self.overview(it, r, on),
            "start" => self.start_sign(r, on.text),
            "workspaces" => self.workspaces(it, r, on),
            "windows" => self.windows(it, r),
            "tray" => self.tray(it, r),
            "networks" | "devices" | "notifications" | "messages" => self.list(it, r, on),
            "ring" if it.style == "double" => self.double(it, r, on),
            "ring" => self.ring_item(it, r, on),
            "slider" | "line" => self.slider(it, r, on),
            "apps" => self.apps(it, r, on),
            "wallpapers" => self.wallpapers(it, r, on),
            "group" => self.group(it, r),
            _ => self.plain(it, r, on),
        }
    }

    /// Draws a sign and words.
    fn plain(&mut self, it: &Item, mut r: Rect, on: Colours) {
        let (words, sign) = (self.words(it), self.sign(it));
        if words.is_empty() && !it.text.is_empty() {
            return;
        }
        let (mark, text, font) = (it.col_icon.unwrap_or(on.text), on.text, self.font(it, 1.0));
        let (sign_font, size) = if sign.is_empty() { (0, 0) } else { self.signs(it, 1.3) };
        let ((x, y), pad, high) = (r.middle(), scaled(it.pad), self.line_height(it));
        if it.rotate {
            let mut at = r.top + pad;
            if !sign.is_empty() {
                self.c.text(Rect::new(r.left, at, r.right, at + size), &sign, sign_font, mark, TEXT_CENTRE);
                at += size + scaled(8);
            }
            let words = self.shorten(&plain_words(&words), font, r.bottom - at - pad / 2);
            let key = FontKey { turned: true, ..FontKey::new(self.face(it), self.size_of(it), self.weight_of(it)) };
            self.c.turned(x + high / 2, at, &words, font_for(key), text);
        } else if sign.is_empty() {
            let mut how = TEXT_CENTRE;
            if self.panel.is_some() && it.align != "center" {
                (r.left, r.right) = (r.left + pad, r.right - pad);
                how = if it.align == "right" { TEXT_RIGHT } else { TEXT_LEFT };
            }
            self.lines(r, &words, font, text, high, how);
        } else if words.is_empty() {
            self.c.text(r, &sign, sign_font, mark, TEXT_CENTRE);
        } else if it.stack || self.upright && self.panel.is_none() {
            let high_all = high * words.split('\n').count() as i32;
            let top = y - (size + scaled(4) + high_all) / 2;
            self.c.text(Rect::new(r.left, top, r.right, top + size), &sign, sign_font, mark, TEXT_CENTRE);
            let below = top + size + scaled(4);
            self.lines(Rect::new(r.left, below, r.right, below + high_all), &words, font, text, high, TEXT_CENTRE);
        } else {
            let wide = self.wide_text(&words, font).min(r.width() - 2 * pad - size - scaled(6));
            let left = match it.align {
                "left" => r.left + pad,
                "right" => r.right - pad - wide - size - scaled(6),
                _ => x - (wide + size + scaled(6)) / 2,
            };
            self.c.text(Rect::new(left - scaled(2), r.top, left + size + scaled(2), r.bottom), &sign, sign_font, mark, TEXT_CENTRE);
            self.c.text(Rect::new(left + size + scaled(6), r.top, r.right - pad / 2, r.bottom), &words, font, text, TEXT_LEFT);
        }
    }

    fn lines(&mut self, r: Rect, text: &str, font: usize, colour: u32, high: i32, how: u32) {
        let mut top = r.middle().1 - high * text.split('\n').count() as i32 / 2;
        for line in text.split('\n') {
            self.c.text(Rect::new(r.left, top, r.right, top + high), line, font, colour, how);
            top += high;
        }
    }

    /// Cuts a text off with three dots.
    pub fn shorten(&self, text: &str, font: usize, room: i32) -> String {
        if self.c.width(text, font) <= room {
            return text.to_string();
        }
        let mut list: Vec<char> = text.chars().collect();
        loop {
            let short: String = list.iter().chain(&['…']).collect();
            if list.is_empty() || self.c.width(&short, font) <= room {
                return short;
            }
            list.pop();
        }
    }

    fn group(&mut self, it: &Item, r: Rect) {
        if self.panel.is_some() {
            self.across(&it.inside, r.shrink(it.room()), scaled(it.gap));
            return;
        }
        let r = if self.upright { r.flip() } else { r }; // along the bar
        let mut from = r.left + it.room();
        for one in self.inside(it) {
            let n = self.long(&one, r.height());
            if n <= 0 || from >= r.right {
                continue;
            }
            let part = Rect::new(from, r.top, r.right.min(from + n), r.bottom);
            self.draw(&one, if self.upright { part.flip() } else { part });
            from += n;
        }
    }

    /// Divides a row of a panel. Items with a width of their own get that, and
    /// the others share the rest.
    pub fn across(&mut self, names: &[String], r: Rect, gap: i32) {
        let list: Vec<Rc<Item>> =
            names.iter().filter_map(|name| self.item(name)).filter(|one| !self.absent(one) && (one.grow || self.tall(one, r.width()) != 0)).collect();
        let fixed: i32 = list.iter().map(|one| scaled(one.width)).sum();
        let free = list.iter().filter(|one| one.width == 0).count() as i32;
        let rest = (r.width() - fixed - gap * (list.len() as i32 - 1)).max(0);
        let mut x = r.left + if free == 0 { rest / 2 } else { 0 };
        for one in &list {
            let n = if one.width == 0 { rest / free } else { scaled(one.width).max(1) };
            self.draw(one, Rect::new(x, r.top, r.right.min(x + n), r.bottom));
            x += n + gap;
        }
    }

    pub fn part(&self, name: &str) -> f64 {
        if name.is_empty() {
            return 0.0;
        }
        fact_of(name).part.clamp(0.0, 1.0)
    }

    fn ring_item(&mut self, it: &Item, r: Rect, on: Colours) {
        /// The part of the circle that is open, at the bottom.
        const OPEN: f64 = 0.18;
        const FROM: f64 = 0.5 + OPEN / 2.0;
        let ((x, y), size) = (r.middle(), r.width().min(r.height()) as f64);
        let (middle, thick) = ((x as f64, y as f64), (size * 0.075).max(2.0));
        let radius = size / 2.0 - thick / 2.0 - 1.0;
        self.c.ring(middle, radius, thick, FROM, 1.0 - OPEN, on.track);
        let part = self.part(&it.value);
        if part > 0.005 {
            self.c.ring(middle, radius, thick, FROM, (1.0 - OPEN) * part, on.active);
        }
        let sign = if it.text.is_empty() { glyph(&it.icon).unwrap_or_default() } else { String::new() };
        if !sign.is_empty() {
            let (font, _) = self.signs(it, 1.3);
            self.c.text(r, &sign, font, on.text, TEXT_CENTRE);
            return;
        }
        let words = self.words(it);
        if words.is_empty() {
            return;
        }
        if it.label.is_empty() {
            let font = self.font(it, 1.0);
            self.c.text(r, &words, font, on.text, TEXT_CENTRE);
            return;
        }
        let (high, big, small) = (self.line_height(it), self.font(it, 1.5), self.font(it, 0.85));
        let muted = blend(self.panel_back(), on.text, 180);
        let label = self.conf.expand(it, &it.label);
        self.c.text(Rect::new(r.left, y - high * 3 / 2, r.right, y + high / 2), &words, big, on.text, TEXT_CENTRE);
        self.c.text(Rect::new(r.left, y + high * 2 / 5, r.right, y + high * 7 / 5), &label, small, muted, TEXT_CENTRE);
    }

    fn slider(&mut self, it: &Item, mut r: Rect, on: Colours) {
        let (part, sign) = (self.part(&it.value), self.sign(it));
        let (mark, knob) = (it.col_icon.unwrap_or(on.text), it.col_knob.unwrap_or(on.active));
        if r.height() > r.width() {
            // upright
            let wide = scaled(if it.thick > 0 { it.thick } else { 34 }).min(r.width());
            let radius = wide as f64 / 2.0;
            r.left = r.middle().0 - wide / 2;
            r.right = r.left + wide;
            it.place.set(r);
            self.c.curve(r, radius, on.track);
            let top = r.bottom - wide.max((part * r.height() as f64) as i32);
            self.c.curve(Rect { top, ..r }, radius, on.active);
            let end = Rect::new(r.left, top, r.right, top + wide);
            if it.col_knob.is_some() {
                self.c.curve(end, radius, knob);
            }
            if !sign.is_empty() {
                let (font, _) = self.signs(it, 1.2);
                self.c.text(end, &sign, font, mark, TEXT_CENTRE);
            }
            return;
        }
        if !sign.is_empty() {
            let (font, size) = self.signs(it, 1.3);
            self.c.text(Rect::new(r.left, r.top, r.left + size + scaled(6), r.bottom), &sign, font, mark, TEXT_CENTRE);
            r.left += size + scaled(12);
        }
        it.place.set(r);
        let y = r.middle().1;
        let high = scaled(match () {
            _ if it.thick > 0 => it.thick,
            _ if it.kind == "line" => 5,
            _ => 8,
        });
        let radius = high as f64 / 2.0;
        let bar = Rect::new(r.left, y - high / 2, r.right, y - high / 2 + high);
        if it.style == "handle" {
            // a small upright bar, with room around it
            let (slim, room) = (scaled(6), scaled(5));
            let at = r.left + (part * (r.width() - slim) as f64) as i32;
            for (side, colour) in [(Rect { right: at - room, ..bar }, on.active), (Rect { left: at + slim + room, ..bar }, on.track)] {
                if side.width() > 1 {
                    self.c.curve(side, radius, colour);
                }
            }
            let tall = (high * 3).min(r.height());
            self.c.curve(Rect::new(at, y - tall / 2, at + slim, y - tall / 2 + tall), slim as f64 / 2.0, knob);
            return;
        }
        self.c.curve(bar, radius, on.track);
        let end = r.left + (part * r.width() as f64) as i32;
        if end - r.left >= high {
            self.c.curve(Rect { right: end, ..bar }, radius, on.active);
        }
        if it.kind == "slider" {
            let size = scaled(16).max(high);
            let at = (end - size / 2).max(r.left).min(r.right - size);
            self.c.curve(Rect::new(at, y - size / 2, at + size, y - size / 2 + size), size as f64 / 2.0, knob);
        }
    }

    fn start_sign(&mut self, r: Rect, colour: u32) {
        let ((x, y), size, gap) = (r.middle(), scaled(6), scaled(1));
        for (left, top) in [(x - size - gap, y - size - gap), (x + gap, y - size - gap), (x - size - gap, y + gap), (x + gap, y + gap)] {
            self.c.fill(Rect::new(left, top, left + size, top + size), colour);
        }
    }

    /// Draws the background of an item. With corners = top, only those are round,
    /// so that several of them look like one.
    pub fn plate(&mut self, it: &Item, r: Rect, colour: u32) {
        self.plate_with(it.corners, self.corner(it, r), r, colour);
    }

    pub fn plate_with(&mut self, corners: &str, big: f64, r: Rect, colour: u32) {
        let (small, middle) = (big.min(scaled(4) as f64), r.middle().1);
        match corners {
            "none" => {
                self.c.curve(r, small, colour);
                return;
            }
            "top" => self.c.curve(Rect { top: middle - small as i32 - 1, ..r }, small, colour),
            "bottom" => self.c.curve(Rect { bottom: middle + small as i32 + 1, ..r }, small, colour),
            _ => {
                self.c.curve(r, big, colour);
                return;
            }
        }
        self.c.curve(r, big, colour);
        self.c.fill(Rect::new(r.left, middle - scaled(2), r.right, middle + scaled(2)), colour);
    }
}

/// Leaves out small pictures, such as emoji. Turned text can't take them from
/// another font, and would show an empty box.
fn plain_words(text: &str) -> String {
    let picture = |c: &char| matches!(*c as u32, 0x2190..=0x2E7F | 0xFE00..=0xFE0F | 0x1F000.. | 0x200D);
    text.chars().filter(|c| !picture(c)).collect::<String>().trim().to_string()
}

impl Config {
    /// How often items have to be drawn again, in seconds. Nothing means only
    /// when something happens, 60 is for the clock.
    pub fn uses(&self, names: &[String], deep: u32) -> Option<i32> {
        if deep > 5 {
            return None;
        }
        names.iter().filter_map(|name| self.items.get(name)).filter_map(|it| self.pace(it, deep)).min()
    }

    fn pace(&self, it: &Item, deep: u32) -> Option<i32> {
        let mut soonest = if it.is_group() { self.uses(&it.inside, deep + 1) } else { None };
        let mut sooner = |n: i32| soonest = Some(soonest.map_or(n, |now| now.min(n)));
        match it.kind {
            "cover" => sooner(1),
            "networks" | "devices" | "notifications" => sooner(5),
            _ => {}
        }
        if it.setting.starts_with("windows.") {
            sooner(2);
        }
        let mut fact = |name: &str, more: &str| match name {
            "time" if more.contains("%S") => sooner(1),
            "clock" if self.clock.contains("%S") => sooner(1),
            "time" | "clock" => sooner(60),
            "artist" | "playing" => sooner(it.every.min(5)),
            _ if name.starts_with("song") => sooner(it.every.min(5)),
            _ if !crate::facts::is_quiet(name) => sooner(it.every),
            _ => {}
        };
        for text in [&it.active, &it.text, &it.side, &it.label, &it.text2, &it.label2, &it.when, &it.icon] {
            for piece in split_up(text) {
                if let Piece::Fact { name, more, .. } = piece {
                    fact(name, more);
                }
            }
        }
        for name in [&it.value, &it.value2] {
            if !name.is_empty() {
                fact(name, "");
            }
        }
        soonest
    }

    /// Tells whether the bar or a panel has an item of some kind.
    pub fn uses_kind(&self, kind: &str) -> bool {
        self.bar == "own" && [&self.left, &self.centre, &self.right].into_iter().any(|names| self.has_kind(names, kind, 0))
            || self.panels.values().any(|panel| panel.tabs.iter().any(|page| page.rows.iter().any(|row| self.has_kind(row, kind, 0))))
    }

    pub fn has_kind(&self, names: &[String], kind: &str, deep: u32) -> bool {
        let mut list = names.iter().filter_map(|name| self.items.get(name));
        list.any(|it| it.kind == kind || it.is_group() && deep < 12 && self.has_kind(&it.inside, kind, deep + 1))
    }
}

/// Shows a change of something that isn't in a window of ours, such as an icon.
pub fn show_change(kind: &str) {
    if shell::has_open(kind) {
        shell::fresh();
    } else {
        crate::bar::redraw();
    }
}
