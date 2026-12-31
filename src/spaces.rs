//! The workspaces and the windows, on the bar and in the panels.

use crate::canvas::*;
use crate::config::Config;
use crate::is;
use crate::item::Item;
use crate::items::*;
use crate::layout::Rect;
use crate::shell;
use crate::tile::{mark, since, Moment, Tile};
use crate::win32::*;
use crate::words::glyph;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// Where something begins and how long it is.
type Part = [f64; 2];

/// Something that goes from one place to another.
#[derive(Default)]
pub struct Slide {
    ends: Cell<Option<(Part, Part)>>,
    began: Moment,
}

impl Slide {
    /// Gives where it is now, if it should go there.
    pub fn now(&self, to: Part, c: &Config) -> Part {
        let part = c.along(since(&self.began));
        let (from, last) = self.ends.get().unwrap_or((to, to));
        let at = std::array::from_fn(|i| from[i] + (last[i] - from[i]) * part);
        if last != to {
            self.ends.set(Some((at, to)));
            mark(&self.began);
        } else {
            self.ends.set(Some((from, to)));
        }
        at
    }

    pub fn is_moving(&self, c: &Config) -> bool {
        self.ends.get().is_some() && c.motion && since(&self.began) < c.panel_time() + Duration::from_millis(20)
    }
}

pub fn rounded(f: f64) -> i32 {
    (f + 0.5).floor() as i32
}

/// A square around a point.
fn around(x: i32, y: i32, size: i32) -> Rect {
    Rect::new(x - size / 2, y - size / 2, x - size / 2 + size, y - size / 2 + size)
}

/// The room of one sign.
fn step_of(it: &Item) -> i32 {
    scaled(if it.line > 0 { it.line } else { 28 })
}

impl Pen<'_> {
    /// The workspaces to show: those with windows, the one on the screen, and the
    /// first few if the user wants that.
    fn spaces(&self, it: &Item) -> Vec<i32> {
        let tiles = self.m.list();
        (1..=9).filter(|n| *n <= it.shown || *n == self.m.workspace.get() || tiles.iter().any(|t| t.workspace.get() == *n)).collect()
    }

    fn in_space(&self, n: i32) -> Vec<Rc<Tile>> {
        self.m.list().into_iter().filter(|t| t.workspace.get() == n && t.icon.get() != 0).take(5).collect()
    }

    /// The ones that get a sign of their own.
    fn signs_in(&self, it: &Item, n: i32) -> Vec<Rc<Tile>> {
        if self.few && n != self.m.workspace.get() {
            return Vec::new();
        }
        let mut list = self.in_space(n);
        if it.per_space > 0 && list.len() > it.per_space as usize {
            list.sort_by_key(|t| -t.used.get());
            list.truncate(it.per_space as usize);
        }
        list
    }

    fn cell(&self, it: &Item, n: i32) -> i32 {
        match it.style {
            "signs" => {
                let (step, count) = (step_of(it), self.signs_in(it, n).len() as i32);
                step + scaled(2) + if count > 0 { count * step + scaled(7) } else { 0 }
            }
            "icons" => scaled(20) + (self.in_space(n).len() as i32 - 1).max(0) * scaled(20),
            "dots" => scaled(20),
            _ => scaled(26),
        }
    }

    pub fn long_spaces(&self, it: &Item) -> i32 {
        let spaces = self.spaces(it);
        let all: i32 = spaces.iter().map(|n| self.cell(it, *n)).sum();
        if it.style == "signs" {
            return all + 2 * it.room();
        }
        all + (spaces.len() as i32 - 1).max(0) * scaled(4)
    }

    pub fn workspaces(&mut self, it: &Rc<Item>, r: Rect, on: Colours) {
        if it.style == "signs" {
            self.signed(it, r, on);
            return;
        }
        let mut from = if self.upright { r.top } else { r.left };
        let font = font_for(FontKey::new(&self.conf.font, self.conf.font_size, 600));
        for n in self.spaces(it) {
            let size = self.cell(it, n);
            let at = if self.upright { Rect::new(r.left, from, r.right, from + size) } else { Rect::new(from, r.top, from + size, r.bottom) };
            from += size + scaled(4);
            let here = n == self.m.workspace.get();
            if it.style == "dots" || it.style == "icons" {
                self.dotted(it, n, at, on);
            } else {
                let radius = self.corner(it, at);
                self.c.curve(at, radius, if here { on.active } else { on.track });
                self.c.text(at, &n.to_string(), font, on.text, TEXT_CENTRE);
            }
            self.spot(it, at, Spot { number: n, ..Spot::default() });
        }
    }

    fn dotted(&mut self, it: &Item, n: i32, at: Rect, on: Colours) {
        let (here, windows, (x, y), slim) = (n == self.m.workspace.get(), self.in_space(n), at.middle(), scaled(20));
        if here {
            let pill = around(x, y, slim);
            let pill = if self.upright { Rect { top: at.top, bottom: at.bottom, ..pill } } else { Rect { left: at.left, right: at.right, ..pill } };
            self.c.curve(pill, slim as f64 / 2.0, on.active);
        }
        if it.style == "icons" && !windows.is_empty() {
            for (i, t) in (0..).zip(&windows) {
                let along = scaled(2) + i * scaled(20);
                let (x, y) = if self.upright { (x - scaled(8), at.top + along) } else { (at.left + along, y - scaled(8)) };
                self.c.icon(t.icon.get(), x, y, scaled(16));
            }
            return;
        }
        let (dot, colour) = if here || !windows.is_empty() { (scaled(8), on.text) } else { (scaled(6), on.track) };
        self.c.curve(around(x, y, dot), dot as f64 / 2.0, colour);
    }

    /// Draws a sign for each workspace and for the programs in it. What marks the
    /// one on the screen slides from the last one.
    fn signed(&mut self, it: &Rc<Item>, r: Rect, on: Colours) {
        let (step, upright, (x, y)) = (step_of(it), self.upright, r.middle());
        let place = |from: i32, size: i32| {
            if upright {
                Rect::new(x - step / 2, from, x - step / 2 + step, from + size)
            } else {
                Rect::new(from, y - step / 2, from + size, y - step / 2 + step)
            }
        };
        let (font, _) = self.signs(it, 1.3);
        let (mut from, mut marks, mut pill) = (it.room() + if upright { r.top } else { r.left }, Vec::new(), [0.0; 2]);
        for n in self.spaces(it) {
            let (size, one) = (self.cell(it, n), from + scaled(1));
            let (mut first, mut colour) = if self.in_space(n).is_empty() { (&it.empty, on.track) } else { (&it.full, on.text) };
            if n == self.m.workspace.get() {
                colour = it.col_here.unwrap_or(on.text);
                if !it.here.is_empty() {
                    first = &it.here;
                }
                pill = [one as f64, (size - scaled(2)) as f64];
            }
            marks.push((place(one, step), glyph(first).unwrap_or_default(), colour));
            for (i, t) in (1..).zip(self.signs_in(it, n)) {
                marks.push((place(one + step * i, step), self.conf.sign_of(&t.exe.borrow()), colour));
            }
            self.spot(it, place(from, size), Spot { number: n, ..Spot::default() });
            from += size;
        }
        if let Some(slide) = self.pill {
            pill = slide.now(pill, &self.conf);
        }
        if pill[1] > 0.0 {
            self.c.curve(place(rounded(pill[0]), rounded(pill[1])), step as f64 / 2.0, on.active);
        }
        for (at, sign, colour) in marks {
            if !sign.is_empty() {
                self.c.text(at, &sign, font, colour, TEXT_CENTRE);
            } else if colour != 0 {
                let ((x, y), dot) = (at.middle(), scaled(8));
                self.c.curve(around(x, y, dot), dot as f64 / 2.0, colour);
            }
        }
    }

    /// The windows of this workspace that get a button: those that are minimized
    /// or wait for room. The others are in front of the user anyway.
    fn listed(&self, it: &Item) -> Vec<Rc<Tile>> {
        let mut tiles = self.m.list();
        tiles.retain(|t| t.workspace.get() == self.m.workspace.get() && (it.all || t.waiting.get() || t.is_iconic()));
        tiles
    }

    /// Draws a button for every window. The one in use is the widest, like on the
    /// screen itself.
    pub fn windows(&mut self, it: &Rc<Item>, r: Rect) {
        let tiles = self.listed(it);
        if tiles.is_empty() {
            return;
        }
        let (on, upright, front) = (self.colours(it), self.upright, shell::in_use());
        let along = if upright { r.flip() } else { r };
        let (mut from, thick, edge, others) = (along.left, along.height(), scaled(4), tiles.len() as i32 - 1);
        let (mut small, mut big) = if upright { (thick, thick * 3 / 2) } else { (scaled(150), scaled(280)) };
        let (need, free) = (small * others + big + edge * others, along.width());
        if need > free {
            big = thick.max(big * free / need);
            small = scaled(10).max((free - big - edge * others) / others.max(1));
        }
        let icon = scaled(16);
        for t in tiles {
            let (size, back, weight) = match () {
                _ if t.window == front => (big, on.active, 600),
                // minimized, or waiting for room
                _ if it.all && t.is_iconic() => (small, self.panel_back(), 400),
                _ => (small, on.track, 400),
            };
            if from + size > along.right + edge {
                return; // no room for more
            }
            let at = Rect::new(from, along.top, from + size, along.bottom);
            let at = if upright { at.flip() } else { at };
            let radius = self.corner(it, at);
            self.c.curve(at, radius, back);
            self.spot(it, at, Spot { window: t.window, ..Spot::default() });
            from += size + edge;
            let (mut x, y) = at.middle();
            if !upright && at.width() > scaled(60) {
                x = at.left + scaled(8) + icon / 2;
                let words = Rect::new(x + icon / 2 + scaled(7), at.top, at.right - scaled(8), at.bottom);
                let font = font_for(FontKey::new(&self.conf.font, self.conf.font_size, weight));
                self.c.text(words, &t.title(), font, on.text, TEXT_LEFT);
            }
            if t.icon.get() != 0 {
                self.c.icon(t.icon.get(), x - icon / 2, y - icon / 2, icon);
            }
        }
    }

    /// Draws the workspaces as small screens, with their windows.
    pub fn overview(&mut self, it: &Rc<Item>, r: Rect, on: Colours) {
        let count = if it.shown < 1 { 5 } else { it.shown };
        let (screen, gap, y) = (about_monitor(primary_monitor()).full, scaled(it.gap.max(8)), r.middle().1);
        let wide = (r.width() - gap * (count - 1)) / count;
        let high = wide * screen.height() / screen.width().max(1);
        let (tiles, font) = (self.m.list(), self.font(it, 1.0));
        for n in 1..=count {
            let left = r.left + (wide + gap) * (n - 1);
            let at = Rect::new(left, y - high / 2, left + wide, y - high / 2 + high);
            if n == self.m.workspace.get() {
                self.c.curve(at.shrink(-scaled(3)), scaled(14) as f64, on.active);
            }
            let back = if self.is_hot(at) { blend(on.track, on.text, 20) } else { on.track };
            self.c.curve(at, scaled(12) as f64, back);
            let mut empty = true;
            for t in &tiles {
                if t.workspace.get() != n || t.waiting.get() || t.monitor.get() != primary_monitor() || is!(IsIconic, t.window) {
                    continue;
                }
                let mut spot = t.slot.get();
                if spot.is_empty() {
                    spot = outer_rect(t.window); // it floats, or was just sent there
                }
                let spot = Rect::new(
                    spot.left.max(screen.left) - screen.left,
                    spot.top.max(screen.top) - screen.top,
                    spot.right.min(screen.right) - screen.left,
                    spot.bottom.min(screen.bottom) - screen.top,
                );
                if spot.is_empty() {
                    continue;
                }
                empty = false;
                let (x, y) = (|v: i32| at.left + v * wide / screen.width().max(1), |v: i32| at.top + v * high / screen.height().max(1));
                let one = Rect::new(x(spot.left), y(spot.top), x(spot.right), y(spot.bottom));
                self.c.curve(one.shrink(1), scaled(6) as f64, blend(back, on.active, 70));
                let ((ix, iy), size) = (one.middle(), scaled(20).min(one.width() - 2).min(one.height() - 2));
                if size > 6 && t.icon.get() != 0 {
                    self.c.icon(t.icon.get(), ix - size / 2, iy - size / 2, size);
                }
            }
            if empty {
                self.c.text(at, &n.to_string(), font, blend(back, on.text, 110), TEXT_CENTRE);
            }
            self.spot(it, at, Spot { number: n, ..Spot::default() });
        }
    }
}

impl Config {
    /// Gives the sign that the user chose for a program.
    pub fn sign_of(&self, exe: &str) -> String {
        let name = crate::app::without_ending(exe).to_lowercase();
        self.signs.get(&name).or_else(|| self.signs.get("default")).and_then(|sign| glyph(sign).ok()).unwrap_or_default()
    }
}
