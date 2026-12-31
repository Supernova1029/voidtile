//! The items with more in them: columns, the calendar, pictures, the cover of a
//! song and double rings.

use crate::canvas::*;
use crate::item::Item;
use crate::items::*;
use crate::layout::Rect;
use crate::listen::{heard, BARS};
use crate::media::now_playing;
use crate::pictures::film_of;
use crate::spaces::rounded;
use crate::when::*;
use crate::words::swapped;
use std::cell::Cell;
use std::f64::consts::{PI, TAU};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// A part of a panel that moves by itself: what is below it, and how to draw it
/// again. That tells whether it changed.
pub struct Mover {
    at: Rect,
    under: Vec<u32>,
    again: Box<dyn Fn(&mut Canvas) -> bool>,
}

impl Mover {
    /// Draws it again, and gives its place if it changed.
    pub fn go_on(&self, c: &mut Canvas) -> Option<Rect> {
        let before = c.copy(self.at);
        c.paste(self.at, &self.under);
        if (self.again)(c) {
            return Some(self.at);
        }
        c.paste(self.at, &before);
        None
    }
}

/// How long the pictures that move have been moving.
fn since_start() -> Duration {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed()
}

/// How large something round gets: its own height, or what fits.
fn round_size(it: &Item, r: Rect) -> f64 {
    let size = r.width().min(r.height());
    (if it.height > 0 { size.min(scaled(it.height)) } else { size }) as f64
}

impl Canvas {
    fn copy(&mut self, r: Rect) -> Vec<u32> {
        self.bits(); // which waits for Windows
        (r.top..r.bottom).flat_map(|y| self.row(y)[r.left as usize..r.right as usize].to_vec()).collect()
    }

    fn paste(&mut self, r: Rect, from: &[u32]) {
        self.bits();
        for (y, row) in (r.top..r.bottom).zip(from.chunks_exact(r.width().max(1) as usize)) {
            self.row(y)[r.left as usize..r.right as usize].copy_from_slice(row);
        }
    }

    /// Draws a line with round ends.
    pub fn stroke(&mut self, from: (f64, f64), to: (f64, f64), thick: f64, colour: u32) {
        let ((x1, y1), (x2, y2), half) = (from, to, thick / 2.0 + 1.0);
        let r = Rect::new((x1.min(x2) - half) as i32, (y1.min(y2) - half) as i32, (x1.max(x2) + half) as i32 + 1, (y1.max(y2) + half) as i32 + 1);
        let (dx, dy) = (x2 - x1, y2 - y1);
        let long = (dx * dx + dy * dy).max(0.0001);
        let (colour, left) = (swapped(colour), r.left.max(0));
        self.each_row(r, |y, row| {
            for (x, one) in (left..).zip(row) {
                let (px, py) = (x as f64 + 0.5 - x1, y as f64 + 0.5 - y1);
                let part = ((px * dx + py * dy) / long).clamp(0.0, 1.0);
                let (ox, oy) = (px - part * dx, py - part * dy);
                let away = ox * ox + oy * oy;
                if away < half * half {
                    let n = covered(away.sqrt() - thick / 2.0);
                    if n > 0 {
                        *one = blend(*one, colour, n);
                    }
                }
            }
        });
    }
}

impl Pen<'_> {
    /// Puts items above each other. The ones that can grow share what is left;
    /// without any, all of it stands in the middle.
    pub fn column(&mut self, it: &Item, r: Rect) {
        let (r, gap) = (r.shrink(it.room()), scaled(it.gap));
        let mut list = Vec::new();
        for one in self.inside(it) {
            if !self.absent(&one) {
                let high = if one.grow { 0 } else { self.tall(&one, r.width()) };
                if one.grow || high != 0 {
                    list.push((one, high));
                }
            }
        }
        let used: i32 = list.iter().map(|(_, high)| high).sum();
        let rest = (r.height() - used - gap * (list.len() as i32 - 1).max(0)).max(0);
        let grows = list.iter().filter(|(one, _)| one.grow).count() as i32;
        let mut y = r.top + if grows == 0 { rest / 2 } else { 0 };
        for (one, high) in list {
            let high = if one.grow { rest / grows } else { high };
            self.draw(&one, Rect::new(r.left, y, r.right, r.bottom.min(y + high)));
            y += high + gap;
        }
    }

    /// Draws a month. The wheel goes to another one.
    pub fn calendar(&mut self, it: &Item, r: Rect, on: Colours) {
        const ROWS: i32 = 7;
        let mut r = r.shrink(scaled(it.pad));
        let today = now();
        let today = (today.year as i32, today.month as i32, today.day as i32);
        let months = today.0 * 12 + today.1 - 1 + it.month.get();
        let (year, month) = (months.div_euclid(12), months.rem_euclid(12) + 1);
        let muted = blend(self.under(it), on.text, 130);
        let font = self.font(it, 1.0);
        let heavy = font_for(FontKey::new(self.face(it), self.size_of(it).max(5), it.weight.max(600)));
        if it.month.get() != 0 {
            let head = Rect { bottom: r.top + r.height() / 8, ..r };
            self.c.text(head, &format!("{} {year}", month_name(month)), heavy, on.active, TEXT_CENTRE);
            r.top = head.bottom;
        }
        let at = |column: i32, row: i32| {
            let (x, y) = (|n: i32| r.left + r.width() * n / 7, |n: i32| r.top + r.height() * n / ROWS);
            Rect::new(x(column), y(row), x(column + 1), y(row + 1))
        };
        for (i, name) in (0..).zip(["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]) {
            self.c.text(at(i, 0), name, heavy, on.text, TEXT_CENTRE);
        }
        let first = days(year, month, 1);
        let start = first - after_monday(first);
        for i in 0..42 {
            let (place, day) = (at(i % 7, i / 7 + 1), date(start + i));
            let mut colour = if day.1 == month { on.text } else { muted };
            if day == today {
                let ((x, y), half) = (place.middle(), (self.line_height(it) * 3 / 4).min(place.height() / 2));
                self.c.curve(Rect::new(x - half, y - half, x + half, y + half), half as f64, on.active);
                colour = it.col_track.unwrap_or_else(|| self.panel_back());
            }
            self.c.text(place, &day.2.to_string(), font, colour, TEXT_CENTRE);
        }
    }

    /// Remembers what is below something that moves, before it is drawn.
    fn keep(&mut self, r: Rect, again: impl Fn(&mut Canvas) -> bool + 'static) {
        let at = self.c.clip(r);
        if self.panel.is_some() && self.c.is_ready() && !at.is_empty() {
            self.movers.push(Mover { at, under: self.c.copy(at), again: Box::new(again) });
        }
    }

    /// Draws a picture from a file.
    pub fn photo(&mut self, it: &Item, r: Rect, text: u32) {
        let (mut r, mut radius) = (r.shrink(it.room()), 0.0);
        if it.round >= 0 {
            radius = self.corner(it, r);
            if it.round >= 100 {
                // a circle
                let ((x, y), half) = (r.middle(), r.width().min(r.height()) / 2);
                (r, radius) = (Rect::new(x - half, y - half, x + half, y + half), half as f64);
            }
        }
        if it.height > 0 && r.height() > scaled(it.height) {
            let (y, half) = (r.middle().1, scaled(it.height) / 2);
            (r.top, r.bottom) = (y - half, y + half);
        }
        let Some(film) = film_of(&it.file, r.width().max(r.height())).filter(|film| !film.frames.is_empty()) else {
            self.lone_sign(it, r, text);
            return;
        };
        let now = film.at(since_start());
        if film.frames.len() > 1 {
            let (film, shown) = (film.clone(), Cell::new(now));
            self.keep(r, move |c| {
                let next = film.at(since_start());
                if shown.replace(next) == next {
                    return false;
                }
                c.smooth(&film.frames[next], r, radius, radius == 0.0);
                true
            });
        }
        self.c.smooth(&film.frames[now], r, radius, radius == 0.0);
    }

    fn lone_sign(&mut self, it: &Item, r: Rect, colour: u32) {
        let sign = self.sign(it);
        if !sign.is_empty() {
            let (font, _) = self.signs(it, 1.0);
            self.c.text(r, &sign, font, colour, TEXT_CENTRE);
        }
    }

    /// Draws the picture of the song that plays, in a circle. Around it is how far
    /// the song is, or bars that move with the sound.
    pub fn cover(&mut self, it: &Item, r: Rect, on: Colours) {
        let ((x, y), size) = (r.middle(), round_size(it, r));
        let (middle, thick, gap) = ((x as f64, y as f64), scaled(it.thick.max(1)) as f64, scaled(it.gap) as f64);
        let most = if it.style == "bars" { size * 0.25 } else { 0.0 };
        if it.style != "bars" && !it.value.is_empty() {
            let part = self.part(&it.value);
            self.c.ring(middle, size / 2.0 - thick / 2.0, thick, 0.75, 0.5, on.track);
            self.c.ring(middle, size / 2.0 - thick / 2.0, thick, 0.75, (0.5 * part).max(0.001), on.active);
        }
        let half = size / 2.0 - thick - most - gap;
        let n = rounded(half);
        let place = Rect::new(x - n, y - n, x + n, y + n);
        match now_playing().cover.filter(|film| !film.frames.is_empty()) {
            Some(film) => self.c.smooth(&film.frames[0], place, half, false),
            None => {
                self.c.curve(place, half, on.track);
                self.lone_sign(it, place, on.text);
            }
        }
        let from = size / 2.0 - thick - most;
        if it.style != "bars" || from <= gap {
            return;
        }
        let bars = move |c: &mut Canvas| {
            for (i, one) in heard().into_iter().enumerate() {
                let (sin, cos) = (i as f64 / BARS as f64 * TAU - PI / 2.0).sin_cos();
                let end = |far: f64| (middle.0 + far * cos, middle.1 + far * sin);
                c.stroke(end(from), end(from + thick / 2.0 + one * most), thick, on.active);
            }
            true
        };
        let half = rounded(size / 2.0) + 1;
        self.keep(Rect::new(x - half, y - half, x + half, y + half), bars);
        bars(self.c);
    }

    /// Draws two measurements around one circle: the first along the bottom and
    /// the left, the second along the top.
    pub fn double(&mut self, it: &Rc<Item>, r: Rect, on: Colours) {
        /// Parts of the circle, from the top.
        const FIRST: (f64, f64) = (0.375, 0.487);
        const SECOND: (f64, f64) = (0.892, 0.358);
        let ((x, y), size, thick) = (r.middle(), round_size(it, r), scaled(it.thick.max(2)) as f64);
        let (middle, radius) = ((x as f64, y as f64), size / 2.0 - thick / 2.0);
        let (second, second_track) = (it.col_second.unwrap_or(on.text), it.col_second_track.unwrap_or(on.track));
        for ((from, turns), name, track, active) in [(FIRST, &it.value, on.track, on.active), (SECOND, &it.value2, second_track, second)] {
            let part = self.part(name);
            self.c.ring(middle, radius, thick, from, turns, track);
            self.c.ring(middle, radius, thick, from, (turns * part).max(0.001), active);
        }
        let small = if it.label_size < 1 { (it.font_size * 2 / 5).max(6) } else { it.label_size };
        let (big, low) = (self.line_height(it), line_of(small));
        let muted = blend(self.under(it), on.text, 185);
        let text = |text: &str| self.conf.expand(it, text);
        let (words, label, words2, label2) = (self.words(it), text(&it.label), text(&it.text2), text(&it.label2));
        let (font, below, side_font) = (self.font(it, 1.0), self.font_sized(it, small, 1.0), self.font_sized(it, small, 0.95));
        let at = y - big / 8;
        self.c.text(Rect::new(r.left, at - big * 2 / 3, r.right, at + big * 2 / 3), &words, font, on.text, TEXT_CENTRE);
        self.c.text(Rect::new(r.left, at + big / 2, r.right, at + big / 2 + low * 4 / 3), &label, below, muted, TEXT_CENTRE);
        let at = rounded(middle.0 + size / 2.0 * 0.975);
        let top = y + rounded(size / 2.0 * 0.22) - low * 2 / 3;
        let side = Rect::new(at - low * 4, top, at + low * 4, top + low * 4 / 3);
        self.c.text(side, &words2, side_font, on.text, TEXT_CENTRE);
        self.c.text(Rect::new(side.left, side.bottom - low / 4, side.right, side.bottom + low), &label2, side_font, muted, TEXT_CENTRE);
    }
}
