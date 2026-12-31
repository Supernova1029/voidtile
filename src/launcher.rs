//! The search for programs and commands, and the choice of a wallpaper.

use crate::app::{app, shell_open};
use crate::canvas::*;
use crate::choices::holds;
use crate::config::Bind;
use crate::desk::*;
use crate::item::Item;
use crate::items::*;
use crate::layout::Rect;
use crate::panel::Panel;
use crate::pictures::*;
use crate::programs::{self, fits, path_of};
use crate::words::{filled, glyph};
use std::rc::Rc;

/// A line in the list of programs: one of them, or a command.
#[derive(Clone, Default)]
pub struct Entry {
    name: String,
    more: String,
    icon: String,
    id: String,
    favorite: bool,
    act: Bind,
}

impl Panel {
    /// Finds what fits to what was typed, the best first.
    pub fn find(&self) {
        let (query, c, mut found) = (self.query.borrow().clone(), &self.config, Vec::new());
        if let Some(query) = query.strip_prefix('>') {
            for one in &c.commands {
                let (name, more, icon, act) = (one.name.clone(), one.more.clone(), one.icon.clone(), one.act.clone());
                found.push((fits(&name, query), Entry { name, more, icon, act, ..Entry::default() }));
            }
        } else {
            programs::with_known(|list| {
                for one in list.iter().filter(|one| !holds(&c.hidden_apps, &one.name)) {
                    let score = fits(&one.name, &query) * 2;
                    if score > 0 {
                        let favorite = c.favorite(&one.name); // before others that fit as well
                        found.push((score + favorite as i32, Entry { name: one.name.clone(), id: one.id.clone(), favorite, ..Entry::default() }));
                    }
                }
            });
        }
        found.retain(|(score, _)| *score > 0);
        found.sort_by_key(|(score, _)| -score);
        self.chosen.set(self.chosen.get().min(found.len().saturating_sub(1)));
        self.entries.replace(found.into_iter().map(|(_, one)| one).collect());
    }

    pub fn typed(&self, letter: char) {
        if !self.has("apps") {
            return;
        }
        let mut query = self.query.borrow_mut();
        match letter {
            '\u{8}' => _ = query.pop(),
            '\u{7f}' => query.clear(), // ctrl and backspace
            ' '.. if query.chars().count() < 60 => query.push(letter),
            _ => return,
        }
        drop(query);
        self.chosen.set(0);
        self.scroll.set(0);
        self.fresh();
    }

    pub fn choose(&self, step: i32) {
        let count = if self.has("wallpapers") { wallpapers(&self.config).len() } else { self.entries.borrow().len() };
        if count > 0 {
            self.chosen.set(self.chosen.get().saturating_add_signed(step as isize).min(count - 1));
            self.fresh();
        }
    }

    pub fn turn_favorite(&self) {
        let one = self.entries.borrow().get(self.chosen.get()).cloned();
        if let Some(one) = one.filter(|one| !one.id.is_empty()) {
            self.config.turn_favorite(&one.name);
        }
        self.fresh();
    }

    /// Opens what is chosen.
    pub fn start(&self) {
        if self.has("wallpapers") {
            if let Some(one) = wallpapers(&self.config).get(self.chosen.get()) {
                set_wallpaper(&one.to_string_lossy());
                self.fresh();
            }
            return;
        }
        let Some(one) = self.entries.borrow().get(self.chosen.get()).cloned() else { return };
        self.close();
        if one.id.is_empty() {
            app().act(&one.act);
        } else if pretending() {
            did(&format!("start {}", one.name));
        } else {
            shell_open(&path_of(&one.id), "");
        }
    }
}

impl Pen<'_> {
    /// The height of a line in a list.
    pub fn app_line(&self, it: &Item) -> i32 {
        scaled(if it.line > 0 { it.line } else { 46 })
    }

    pub fn search_height(&self, it: &Item) -> i32 {
        if it.line > 0 {
            scaled(it.line) * 11 / 16
        } else {
            scaled(38)
        }
    }

    /// Tells how many programs there is room for.
    pub fn app_lines(&self, it: &Item, count: i32) -> i32 {
        match self.panel {
            Some(p) if it.style == "fit" => count.min((p.entries.borrow().len() as i32).max(1)), // not more than were found
            _ => count,
        }
    }

    pub fn apps(&mut self, it: &Rc<Item>, r: Rect, on: Colours) {
        let Some(p) = self.panel else { return };
        let (row, tall) = (self.app_line(it), self.search_height(it));
        let count = ((r.height() - tall - scaled(10)) / row).max(0) as usize;
        let chosen = p.chosen.get();
        let scroll = p.scroll.get().min(chosen).max((chosen + 1).saturating_sub(count));
        p.scroll.set(scroll);
        let muted = blend(p.back(), on.text, 160);
        let font = self.font(it, 1.0);
        let mut search = Rect { top: r.bottom - tall, ..r };
        let mut list = Rect { bottom: search.top - scaled(10), ..r };
        if p.edge == "top" {
            // the search is always at the side of the edge
            search = Rect { bottom: r.top + tall, ..r };
            list = Rect { top: search.bottom + scaled(10), ..r };
        }
        let entries: Vec<Entry> = p.entries.borrow().iter().skip(scroll).take(count).cloned().collect();
        for (i, one) in entries.iter().enumerate() {
            let top = list.top + row * i as i32;
            self.app(it, Rect::new(list.left, top, list.right, top + row), scroll + i, one, on);
        }
        if entries.is_empty() {
            let words = if programs::are_awaited() { "Looking..." } else { "Nothing found" };
            self.c.text(list, words, font, muted, TEXT_CENTRE);
        }
        self.c.curve(search, search.height() as f64 / 2.0, on.track);
        // With a height of their own, the pictures have a size of their own too.
        let (signs, size) = if it.line > 0 { self.signs_sized(self.size_of(it), 0, 1.1) } else { self.signs(it, 1.2) };
        let mut x = search.left + scaled(14);
        self.c.text(Rect { left: x, right: x + size + scaled(4), ..search }, &glyph("search").unwrap_or_default(), signs, muted, TEXT_CENTRE);
        x += size + scaled(12);
        let query = p.query.borrow().clone();
        if query.is_empty() {
            self.c.text(Rect { left: x, ..search }, "Type to search, or > for commands", font, muted, TEXT_LEFT);
        } else {
            self.c.text(Rect { left: x, right: search.right - scaled(10), ..search }, &query, font, on.text, TEXT_LEFT);
            x += self.c.width(&query, font);
        }
        if p.focus.get() {
            let y = search.middle().1;
            self.c.fill(Rect::new(x, y - scaled(8), x + scaled(1), y + scaled(8)), on.active);
        }
    }

    fn app(&mut self, it: &Rc<Item>, at: Rect, number: usize, one: &Entry, on: Colours) {
        let Some(p) = self.panel else { return };
        let (row, gap) = (at.height(), scaled(if it.gap > 0 { it.gap } else { 4 }));
        let at = Rect { bottom: at.bottom - gap, ..at };
        let radius = if it.round >= 0 { scaled(it.round).min((row - gap) / 2) } else { scaled(12) } as f64;
        if number == p.chosen.get() {
            self.c.curve(at, radius, on.track);
        } else if self.is_hot(at) {
            self.c.curve(at, radius, blend(p.back(), on.track, 120));
        }
        self.spot(it, at, Spot { number: number as i32, ..Spot::default() });
        let (side, size) = if it.icon_size > 0 { (scaled(14), it.icon_size * dots() / 72) } else { (scaled(10), scaled(26)) };
        let y = at.middle().1;
        let icon = Rect::new(at.left + side, y - size / 2, at.left + side + size, y - size / 2 + size);
        let mut more = one.more.clone();
        if !one.id.is_empty() {
            let path = path_of(&one.id);
            if it.label_size > 0 {
                more = told(&path, &one.name);
            }
            if let Some(picture) = shelved(&path, size) {
                self.c.picture(&picture, icon, 0.0);
            }
        } else if let Ok(sign) = glyph(&one.icon) {
            let (signs, _) = self.signs(it, 1.6);
            self.c.text(icon, &sign, signs, on.text, TEXT_CENTRE);
        }
        let mut words = Rect::new(icon.right + scaled(12), at.top, at.right - scaled(10), at.bottom);
        if one.favorite {
            let (signs, size) = self.signs(it, 0.9);
            words.right -= size + scaled(10);
            self.c.text(Rect { left: words.right, right: at.right - scaled(6), ..at }, &glyph("star").unwrap_or_default(), signs, on.active, TEXT_CENTRE);
        }
        let font = self.font(it, 1.0);
        if more.is_empty() {
            self.c.text(words, &one.name, font, on.text, TEXT_LEFT);
            return;
        }
        let small = if it.label_size > 0 { self.font_sized(it, it.label_size, 1.0) } else { self.font(it, 0.85) };
        let (half, muted) = ((row - gap) * 2 / 5, blend(p.back(), on.text, 160));
        self.c.text(Rect { top: y - half, bottom: y + scaled(1), ..words }, &one.name, font, on.text, TEXT_LEFT);
        self.c.text(Rect { top: y - scaled(1), bottom: y + half, ..words }, &more, small, muted, TEXT_LEFT);
    }

    pub fn wallpapers(&mut self, it: &Rc<Item>, r: Rect, on: Colours) {
        let Some(p) = self.panel else { return };
        let list = wallpapers(&self.conf);
        if list.is_empty() {
            let font = self.font(it, 1.0);
            self.c.text(r, &format!("No pictures in {}", filled(&self.conf.pictures)), font, on.text, TEXT_CENTRE);
            return;
        }
        let count = if it.shown < 1 { 5 } else { it.shown as usize };
        p.chosen.set(p.chosen.get().min(list.len() - 1));
        let first = p.chosen.get().saturating_sub(count / 2).min(list.len().saturating_sub(count));
        let (wide, font) = (r.width() / count as i32, self.font(it, 0.85));
        for (i, one) in list.iter().enumerate().skip(first).take(count) {
            let left = r.left + wide * (i - first) as i32;
            let mut at = Rect::new(left + scaled(4), r.top + scaled(4), left + wide - scaled(4), r.bottom - scaled(26));
            if i == p.chosen.get() {
                at = at.shrink(-scaled(4));
                self.c.curve(at, scaled(12) as f64, on.active);
                at = at.shrink(scaled(2));
            } else {
                self.c.curve(at, scaled(10) as f64, on.track);
            }
            if let Some(picture) = shelved(&one.to_string_lossy(), 256) {
                self.c.picture(&picture, at, scaled(10) as f64);
            }
            self.spot(it, at, Spot { number: i as i32, ..Spot::default() });
            let name = one.file_stem().unwrap_or_default().to_string_lossy();
            self.c.text(Rect::new(at.left, r.bottom - scaled(20), at.right, r.bottom), &name, font, on.text, TEXT_CENTRE);
        }
    }
}
