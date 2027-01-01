//! Panels come out of an edge of the screen, as if they belonged to it, or up in
//! the middle. What is in them, and how they look, stands in the settings.

use crate::app::{app, MSG_FRESH, MSG_TIDY};
use crate::bar::{clicked, notches, scrolled};
use crate::canvas::*;
use crate::config::{Bind, Config};
use crate::desk::*;
use crate::facts::set_fact;
use crate::item::*;
use crate::items::*;
use crate::launcher::Entry;
use crate::layout::{Point, Rect};
use crate::look::Mover;
use crate::motion::Curve;
use crate::option;
use crate::panel_conf::{PanelConf, Tab};
use crate::spaces::{rounded, Slide};
use crate::tile::{mark, since, Moment};
use crate::win32::*;
use crate::words::{glyph, swapped};
use crate::{call, guest, is, notices, pictures, programs, shell};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub struct Panel {
    pub name: String,
    pub config: Rc<Config>,
    pub window: Cell<usize>,
    /// The one of the bar, for a panel that belongs to an item.
    pub edge: &'static str,
    round: i32,
    /// On the screen.
    pub body: Cell<Rect>,
    content: RefCell<Canvas>,
    pub out: RefCell<Canvas>,
    spots: RefCell<Vec<Spot>>,
    movers: RefCell<Vec<Mover>>,
    pub mouse: Cell<Point>,
    drag: RefCell<Option<Rc<Item>>>,

    /// How far it is open.
    pub depth: Cell<f64>,
    from: Cell<f64>,
    pub to: Cell<f64>,
    began: Moment,

    /// Opened by the mouse, so it goes when the mouse goes.
    pub hovered: Cell<bool>,
    /// Where the mouse may be, besides in the panel.
    pub near: Rect,
    left: Moment,
    pub until: Moment,
    pub focus: Cell<bool>,
    /// The window that was in use.
    pub before: Cell<usize>,

    pub tab: Cell<usize>,
    pub query: RefCell<String>,
    pub chosen: Cell<usize>,
    pub scroll: Cell<usize>,
    /// Of the lists.
    scrolls: RefCell<BTreeMap<String, usize>>,
    pub entries: RefCell<Vec<Entry>>,

    /// Before it got another size.
    was: Cell<Rect>,
    grew: Moment,
    /// Of the window on the screen.
    pub at: Cell<Point>,
    /// Under the name of the open page.
    mark: Slide,
    /// Something in it never stands still.
    moving: Cell<bool>,
}

// The timers of a panel.
const MOVE: usize = 1;
pub const LOOK: usize = 2;
const REFRESH: usize = 3;
const FILM: usize = 4;
pub const GUEST: usize = 5;

const NOWHERE: Point = Point { x: -1, y: -1 };

/// Finds the place of a panel on the screen.
pub fn place_of(c: &Config, conf: &PanelConf, edge: &str, near: Rect, (wide, high): (i32, i32)) -> Rect {
    let (space, round) = (shell::inner(c), scaled(conf.round));
    let along = |from: i32, to: i32, size: i32, near: Option<i32>| {
        let at = match near {
            Some(middle) => middle - size / 2,
            None if conf.align == "start" => from + round,
            None if conf.align == "end" => to - size - round,
            None => (from + to) / 2 - size / 2,
        };
        let free = round.min((to - from - size) / 2);
        at.max(from + free).min(to - size - free)
    };
    let near = Some(near).filter(|near| !near.is_empty()).map(|near| near.middle());
    let (x, y);
    if edge == "left" || edge == "right" {
        y = along(space.top, space.bottom, high, near.map(|near| near.1));
        x = if edge == "right" { space.right - wide } else { space.left };
    } else {
        x = along(space.left, space.right, wide, near.map(|near| near.0));
        y = match edge {
            "top" => space.top,
            "bottom" => space.bottom - high,
            _ => space.middle().1 - high / 2,
        };
    }
    Rect::new(x, y, x + wide, y + high)
}

/// How dark the shadow is at some distance, from 0 to 1.
pub fn dusk(distance: f64, size: i32) -> f64 {
    if size <= 0 || distance >= size as f64 {
        return 0.0;
    }
    let rest = 1.0 - distance.max(0.0) / size as f64;
    0.36 * rest * rest
}

/// Puts a colour and how solid it is together, as Windows wants that.
pub fn see_through(colour: u32, part: f64, alpha: f64) -> u32 {
    blend(0, colour, (part * 256.0) as u32) & 0xffffff | ((alpha * 256.0) as u32).min(255) << 24
}

impl Panel {
    pub fn new(config: Rc<Config>, conf: &PanelConf, edge: &'static str, near: Rect, hovered: bool) -> Panel {
        Panel {
            name: conf.name.clone(),
            round: scaled(conf.round),
            config,
            window: Cell::default(),
            edge,
            body: Cell::default(),
            content: RefCell::new(Canvas::new(1, 1)),
            out: RefCell::new(Canvas::new(1, 1)),
            spots: RefCell::default(),
            movers: RefCell::default(),
            mouse: Cell::new(NOWHERE),
            drag: RefCell::default(),
            depth: Cell::default(),
            from: Cell::default(),
            to: Cell::default(),
            began: Cell::default(),
            hovered: Cell::new(hovered),
            near,
            left: Cell::default(),
            until: Cell::default(),
            focus: Cell::default(),
            before: Cell::default(),
            tab: Cell::default(),
            query: RefCell::default(),
            chosen: Cell::default(),
            scroll: Cell::default(),
            scrolls: RefCell::default(),
            entries: RefCell::default(),
            was: Cell::default(),
            grew: Cell::default(),
            at: Cell::default(),
            mark: Slide::default(),
            moving: Cell::default(),
        }
    }

    pub fn conf(&self) -> &PanelConf {
        &self.config.panels[&self.name]
    }

    pub fn back(&self) -> u32 {
        self.conf().back.unwrap_or(self.config.back)
    }

    pub fn timer(&self, which: usize, ms: usize) {
        call!(SetTimer, self.window.get(), which, ms, 0);
    }

    pub fn stop(&self, which: usize) {
        call!(KillTimer, self.window.get(), which);
    }

    fn page(&self) -> Option<&Tab> {
        self.conf().tabs.get(self.tab.get())
    }

    fn rows(&self) -> &[Vec<String>] {
        self.page().map_or(&[], |page| &page.rows)
    }

    /// Tells whether an item of some kind can be seen now.
    pub fn has(&self, kind: &str) -> bool {
        self.rows().iter().any(|row| self.config.has_kind(row, kind, 0))
    }

    /// The program that is on the page that is open now.
    pub fn guest_item(&self) -> Option<Rc<Item>> {
        self.rows().iter().find_map(|row| self.config.guest_in(row))
    }

    /// Tells whether an item is on any of the pages.
    pub fn hosts(&self, item: &str) -> bool {
        self.config.in_panel(self.conf(), item)
    }

    /// Tells whether it is open, and nothing of it moves.
    pub fn is_still(&self) -> bool {
        self.to.get() == 1.0 && self.depth.get() == 1.0 && self.present() == self.body.get()
    }

    /// Prepares for what is on the page that is open now.
    pub fn arrive(&self) {
        if self.has("apps") || self.has("cover") {
            programs::load();
        }
        self.stop(REFRESH);
        if self.rows().iter().any(|row| self.config.uses(row, 0).is_some()) {
            self.timer(REFRESH, 1000);
        }
    }

    /// Tells whether the pages stand in a list at the left.
    fn side(&self) -> bool {
        self.conf().list > 0 && self.conf().tabs.len() > 1
    }

    fn tab_height(&self) -> i32 {
        match self.conf().tab_size {
            _ if self.conf().tabs.len() < 2 || self.side() => 0,
            size if size > 0 => scaled(size),
            _ => scaled(52),
        }
    }

    /// Where a list begins, not further down than it can.
    pub fn scrolled_to(&self, name: &str, most: usize) -> usize {
        let mut scrolls = self.scrolls.borrow_mut();
        let at = scrolls.entry(name.to_string()).or_default();
        *at = most.min(*at);
        *at
    }

    /// Draws what is in the panel, and finds its size.
    pub fn render(&self) {
        let Ok(mut content) = self.content.try_borrow_mut() else {
            post(MSG_FRESH, 0, 0); // it is being drawn right now, so again
            return;
        };
        let (conf, page) = (self.conf(), self.page());
        let (pad, gap) = (scaled(conf.pad), scaled(conf.gap));
        let size = |own: i32, usual: i32| scaled(if own > 0 { own } else { usual });
        let (mut wide, fixed) = page.map_or((scaled(conf.width), scaled(conf.height)), |one| (size(one.width, conf.width), size(one.height, conf.height)));
        let space = shell::inner(&self.config);
        wide = wide.min(space.width());
        if self.has("apps") {
            self.find();
        }
        let mut pen = Pen::new(&mut content, self.config.clone(), &app().manager);
        pen.panel = Some(self);
        let mut high = 2 * pad + self.tab_height();
        let (mut left, mut right) = (pad, wide - pad); // where the rows are
        if self.side() {
            (left, right) = (3 * pad + scaled(conf.list), wide - 2 * pad);
            high += 2 * pad;
        }
        let mut rows: Vec<(&Vec<String>, i32)> = Vec::new();
        for row in self.rows() {
            let share = (right - left - gap * (row.len() as i32 - 1)) / (row.len() as i32).max(1);
            let part = |it: &Item| if it.width > 0 { (right - left).min(scaled(it.width)) } else { share };
            let most = row.iter().filter_map(|name| pen.item(name)).map(|it| pen.tall(&it, part(&it))).max().unwrap_or(0);
            if most > 0 {
                high += most + if rows.is_empty() { 0 } else { gap };
                rows.push((row, most));
            }
        }
        if self.side() {
            high = high.max(self.list_high() + 2 * pad);
        }
        if fixed > 0 {
            high = fixed;
        }
        high = high.min(space.height());
        if (pen.c.area.right, pen.c.area.bottom) != (wide, high) {
            *pen.c = Canvas::new(wide, high);
        }
        let last = self.present();
        self.body.set(place_of(&self.config, conf, self.edge, self.near, (wide, high)));
        pen.place = Point { x: self.body.get().left, y: self.body.get().top };
        let changes = last != self.body.get() && !last.is_empty();
        if self.depth.get() > 0.0 && changes && (self.was.get().is_empty() || since(&self.grew) > self.config.panel_time() || last != self.present()) {
            self.was.set(last);
            mark(&self.grew);
            self.timer(MOVE, 10);
        } else if self.depth.get() == 0.0 {
            self.was.set(self.body.get());
        }
        let area = pen.c.area;
        pen.c.fill(area, self.back());
        let mut top = pad;
        if self.tab_height() > 0 {
            self.draw_tabs(&mut pen, Rect::new(pad, scaled(6), wide - pad, self.tab_height()));
            top += self.tab_height() - if conf.tab_size == 0 { scaled(6) } else { 0 };
        }
        if self.side() {
            if let Some(colour) = conf.col_page {
                let radius = ((self.round - self.round.min(pad)) / 2) as f64;
                pen.c.curve(Rect::new(left - pad, pad, wide - pad, high - pad), radius, colour);
            }
            self.draw_list(&mut pen, Rect::new(pad, pad, pad + scaled(conf.list), high - pad));
            top += pad;
        }
        if let ([row], true) = (&mut rows[..], fixed > 0) {
            row.1 = high - top - pad; // it may take all of it
        }
        for (row, size) in rows {
            pen.across(row, Rect::new(left, top, right, high.min(top + size)), gap);
            top += size + gap;
        }
        let (spots, movers) = (std::mem::take(&mut pen.spots), std::mem::take(&mut pen.movers));
        let moves = !movers.is_empty();
        self.spots.replace(spots);
        self.movers.replace(movers);
        if self.moving.replace(moves) != moves {
            if moves {
                self.timer(FILM, 33);
            } else {
                self.stop(FILM);
            }
        }
    }

    /// An item for the names of the pages.
    fn tab_item(&self) -> Item {
        let mut it = Item::new("tab");
        (it.font_size, it.icon_size) = (self.conf().tab_font.max(0), self.conf().tab_icon);
        it
    }

    fn draw_tabs(&self, pen: &mut Pen, r: Rect) {
        let (conf, plain) = (self.conf(), self.tab_item());
        let on = pen.colours(&plain);
        let line = conf.col_line.unwrap_or(blend(self.back(), on.track, 200));
        pen.c.fill(Rect::new(r.left, r.bottom - 1, r.right, r.bottom), line);
        let count = conf.tabs.len() as i32;
        for (i, one) in (0..).zip(&conf.tabs) {
            let at = Rect::new(r.left + r.width() * i / count, r.top, r.left + r.width() * (i + 1) / count, r.bottom);
            let here = i as usize == self.tab.get();
            let mut colour = conf.col_tab.unwrap_or(blend(self.back(), on.text, 170));
            if here {
                colour = on.active;
                let half = if conf.tab_font > 0 { pen.c.width(&one.name, pen.font(&plain, 1.0)) / 2 + scaled(4) } else { scaled(26) };
                let [from, long] = self.mark.now([(at.middle().0 - half) as f64, (half * 2) as f64], &self.config);
                pen.c.curve(Rect::new(rounded(from), r.bottom - scaled(3), rounded(from + long), r.bottom), scaled(2) as f64, on.active);
            } else if pen.is_hot(at) {
                pen.c.curve(at, scaled(8) as f64, blend(self.back(), on.text, 22));
            }
            let icon = if here && !one.open.is_empty() { &one.open } else { &one.icon };
            let it = Item { text: one.name.clone(), icon: icon.clone(), stack: true, col_text: Some(colour), pad: 2, ..plain.clone() };
            let before = pen.spots.len();
            pen.draw(&Rc::new(it), at);
            if let Some(spot) = pen.spots[before..].last_mut() {
                spot.number = -1 - i;
            }
        }
    }

    /// The list of pages: how high one is, the room above a new group, and
    /// between the others.
    fn list_sizes(&self) -> (i32, i32, i32) {
        let size = self.conf().tab_size;
        (scaled(if size > 0 { size } else { 54 }), scaled(12), scaled(3))
    }

    fn list_high(&self) -> i32 {
        let ((one, room, gap), tabs) = (self.list_sizes(), &self.conf().tabs);
        let apart = tabs.iter().skip(1).filter(|t| t.apart).count() as i32;
        tabs.len() as i32 * (one + gap) - gap + apart * room
    }

    /// Draws the pages below each other. Those that belong together look like one
    /// piece.
    fn draw_list(&self, pen: &mut Pen, r: Rect) {
        let (conf, it, (one, room, gap)) = (self.conf(), Rc::new(self.tab_item()), self.list_sizes());
        let on = pen.colours(&it);
        let back = conf.col_list.unwrap_or(on.track);
        let open = conf.col_open.unwrap_or(blend(on.track, on.active, 90));
        let small = conf.col_tab.unwrap_or(blend(back, on.text, 170));
        let mut top = r.top;
        for (i, t) in conf.tabs.iter().enumerate() {
            if i > 0 && t.apart {
                top += room;
            }
            let at = Rect::new(r.left, top, r.right, top + one);
            top += one + gap;
            if at.bottom > r.bottom {
                return;
            }
            let here = i == self.tab.get();
            let (first, last) = (i == 0 || t.apart, conf.tabs.get(i + 1).is_none_or(|next| next.apart));
            let corners = match (first, last) {
                _ if here => "all",
                (true, true) => "all",
                (true, false) => "top",
                (false, true) => "bottom",
                _ => "none",
            };
            let (mut colour, circle, sign) = if here { (open, on.active, self.back()) } else { (back, open, on.text) };
            if pen.is_hot(at) {
                colour = blend(colour, on.text, 20);
            }
            let radius = scaled(conf.round).min(at.width() / 2).min(at.height() / 2) as f64;
            pen.plate_with(corners, radius, at, colour);
            let (size, x, y) = (one - 2 * scaled(10), at.left + scaled(12), at.top + scaled(10));
            let place = Rect::new(x, y, x + size, y + size);
            pen.c.curve(place, size as f64 / 2.0, circle);
            let icon = if here && !t.open.is_empty() { &t.open } else { &t.icon };
            if let Some(mark) = glyph(icon).ok().filter(|mark| !mark.is_empty()) {
                let (font, _) = pen.signs(&it, 1.2);
                pen.c.text(place, &mark, font, sign, TEXT_CENTRE);
            }
            let words = Rect::new(x + size + scaled(12), at.top, at.right - scaled(10), at.bottom);
            let font = pen.font(&it, 1.0);
            let name = pen.shorten(&t.name, font, words.width());
            if t.more.is_empty() {
                pen.c.text(words, &name, font, on.text, TEXT_LEFT);
            } else {
                let low = (pen.size_of(&it).max(6) * 8 / 10).max(6);
                let (h1, h2, tiny) = (pen.line_height(&it), line_of(low), pen.font_sized(&it, low, 1.0));
                let y = at.middle().1 - (h1 + h2) / 2;
                let more = pen.shorten(&self.config.expand(&it, &t.more), tiny, words.width());
                pen.c.text(Rect::new(words.left, y, words.right, y + h1), &name, font, on.text, TEXT_LEFT);
                pen.c.text(Rect::new(words.left, y + h1, words.right, y + h1 + h2), &more, tiny, small, TEXT_LEFT);
            }
            pen.spot(&it, at, Spot { number: -1 - i as i32, ..Spot::default() });
        }
    }

    /// The body with the parts beside it that round off the corner with the edge.
    fn whole(&self) -> Rect {
        let (was, body) = (self.was.get(), self.body.get());
        let mut r = Rect::new(was.left.min(body.left), was.top.min(body.top), was.right.max(body.right), was.bottom.max(body.bottom));
        if was.is_empty() {
            r = body;
        }
        let mut far = scaled(self.config.shadow);
        let side = self.round + far;
        if self.config.curve != Curve::default() {
            far += r.width().max(r.height()) / 10; // it may go too far for a moment
        }
        match self.edge {
            "left" => Rect::new(r.left, r.top - side, r.right + far, r.bottom + side),
            "right" => Rect::new(r.left - far, r.top - side, r.right, r.bottom + side),
            "top" => Rect::new(r.left - side, r.top, r.right + side, r.bottom + far),
            "bottom" => Rect::new(r.left - side, r.top - far, r.right + side, r.bottom),
            _ => r.shrink(-far),
        }
    }

    /// The body while it goes from one size to another.
    pub fn present(&self) -> Rect {
        let (was, body) = (self.was.get(), self.body.get());
        if was.is_empty() || was == body {
            return body;
        }
        let part = self.config.along(since(&self.grew));
        let at = |a: i32, b: i32| a + rounded((b - a) as f64 * part);
        Rect::new(at(was.left, body.left), at(was.top, body.top), at(was.right, body.right), at(was.bottom, body.bottom))
    }

    /// Draws what never stands still, and puts it on the screen. If the panel
    /// stands still, that is only copying.
    fn film(&self) {
        let (Ok(mut content), Ok(mut out)) = (self.content.try_borrow_mut(), self.out.try_borrow_mut()) else { return };
        let places: Vec<Rect> = self.movers.borrow().iter().filter_map(|one| one.go_on(&mut content)).collect();
        let Some(all) = places.iter().copied().reduce(|a, b| Rect::new(a.left.min(b.left), a.top.min(b.top), a.right.max(b.right), a.bottom.max(b.bottom)))
        else {
            return;
        };
        let (body, at) = (self.body.get(), self.at.get());
        let (wide, high) = (body.width(), body.height());
        // The round corners need more than that.
        let clear = |r: &Rect| r.left >= self.round && r.right <= wide - self.round || r.top >= self.round && r.bottom <= high - self.round;
        let still = self.depth.get() == 1.0 && self.present() == body && self.conf().solid == 100 && out.is_ready();
        if !still || (content.area.right, content.area.bottom) != (wide, high) || !places.iter().all(clear) {
            drop((content, out));
            self.compose();
            return;
        }
        let (left, top) = (body.left - at.x, body.top - at.y);
        call!(GdiFlush);
        for r in places {
            for y in r.top..r.bottom {
                let from = &content.row(y)[r.left as usize..r.right as usize];
                let to = &mut out.row(y + top)[(left + r.left) as usize..];
                to.iter_mut().zip(from).for_each(|(to, one)| *to = one & 0xffffff | 0xff000000);
            }
        }
        self.put(&out, Some(Rect::new(all.left + left, all.top + top, all.right + left, all.bottom + top)));
    }

    /// Shows the panel as far as it is open now.
    pub fn compose(&self) {
        let (Ok(mut content), Ok(mut out)) = (self.content.try_borrow_mut(), self.out.try_borrow_mut()) else { return };
        let (r, depth) = (self.whole(), self.depth.get());
        self.at.set(Point { x: r.left, y: r.top });
        if (out.area.right, out.area.bottom) != (r.width(), r.height()) {
            *out = Canvas::new(r.width(), r.height());
        }
        if !out.is_ready() || !content.is_ready() {
            return;
        }
        let (now, content_size) = (self.present(), content.area);
        let bits = content.bits();
        let mut solid = self.conf().solid as f64 / 100.0;
        let upright = self.edge == "left" || self.edge == "right";
        let turned = |a: i32, b: i32| if upright { (b, a) } else { (a, b) };
        let (long, deep) = turned(now.width(), now.height()); // along the edge, and away from it
        let (all_long, all_deep) = turned(content_size.right, content_size.bottom);
        let mut shown = rounded(deep as f64 * depth);
        let free = self.edge == "middle";
        if free {
            // it only fades in
            (shown, solid) = (deep, solid * depth.clamp(0.0, 1.0));
        }
        let shadow = scaled(self.config.shadow);
        let framed = self.config.frame > 0 && shadow > 0;
        let curve = self.round.min(long / 2).min(shown.max(0) / 2) as f64;
        let (back, reach) = (swapped(self.back()), shadow as f64 + 1.0);
        for y in 0..r.height() {
            let sy = y + r.top;
            for (sx, to) in (r.left..).zip(out.row(y)) {
                let (at, v) = match self.edge {
                    "bottom" => (sx - now.left, now.bottom - 1 - sy),
                    "left" => (sy - now.top, sx - now.left),
                    "right" => (sy - now.top, now.right - 1 - sx),
                    _ => (sx - now.left, sy - now.top),
                };
                // How far this is from the shape. Below 0 is inside.
                let (inside, down, mut distance) = (at >= 0 && at < long, v as f64 + 0.5, -1.0);
                if !inside || down >= shown as f64 - curve || free && down <= curve {
                    let qx = (-(at as f64) - 0.5).max(at as f64 + 0.5 - long as f64) + curve;
                    let mut qy = down - shown as f64 + curve;
                    if free {
                        qy = qy.max(curve - down);
                    }
                    distance = match () {
                        _ if shown <= 0 && !free => reach,
                        _ if qx <= 0.0 => qy - curve,
                        _ if qy <= 0.0 => qx - curve,
                        _ => qx.hypot(qy) - curve,
                    };
                    if !inside && !free {
                        // Beside the body it runs into the edge with a curve.
                        let away = qx - curve;
                        if away < curve && down < curve {
                            distance = distance.min(curve - (curve - away).hypot(curve - down));
                        } else if framed {
                            distance = distance.min(down);
                        }
                    }
                }
                if distance >= reach || down < 0.0 {
                    *to = 0;
                    continue;
                }
                let (part, mut colour) = (covered(distance) as f64 / 256.0, back);
                if part > 0.0 && inside {
                    let along = at - (long - all_long) / 2;
                    let away = if free { v - (deep - all_deep) / 2 } else { v + all_deep - shown };
                    if (0..all_long).contains(&along) && (0..all_deep).contains(&away) {
                        let (cx, cy) = match self.edge {
                            "bottom" => (along, all_deep - 1 - away),
                            "left" => (away, along),
                            "right" => (all_deep - 1 - away, along),
                            _ => (along, away),
                        };
                        colour = bits[cy as usize * content_size.right as usize + cx as usize];
                    }
                }
                let mut alpha = part;
                if part < 1.0 && shadow > 0 {
                    let mut dark = dusk(distance, shadow);
                    if framed && !free {
                        // the one of the frame is there already
                        dark = (1.0 - (1.0 - dark) / (1.0 - dusk(down, shadow))).max(0.0);
                    }
                    alpha += (1.0 - part) * dark;
                }
                alpha *= solid;
                *to = if alpha <= 0.002 { 0 } else { see_through(colour, part * solid, alpha) };
            }
        }
        self.put(&out, None);
    }

    /// Shows what is composed. If only a part of it changed, that is enough.
    fn put(&self, out: &Canvas, changed: Option<Rect>) {
        let Some(changed) = changed else {
            out.show_in(self.window.get(), self.at.get());
            return;
        };
        #[repr(C)]
        struct How {
            bytes: u32,
            screen: usize,
            at: *const Point,
            size: *const Point,
            from: usize,
            zero: *const Point,
            key: u32,
            mode: *const u32,
            flags: u32,
            changed: *const Rect,
        }
        let (at, size, zero, mode) = (self.at.get(), Point { x: out.area.right, y: out.area.bottom }, Point::default(), 0x01ff0000u32);
        let how = How {
            bytes: size_of::<How>() as u32,
            screen: 0,
            at: &at,
            size: &size,
            from: out.dc,
            zero: &zero,
            key: 0,
            mode: &mode,
            flags: 2,
            changed: &changed,
        };
        call!(UpdateLayeredWindowIndirect, self.window.get(), &how);
    }

    pub fn fresh(&self) {
        self.render();
        self.compose();
        guest::follow(self);
    }

    pub fn move_to(&self, to: f64) {
        self.from.set(self.depth.get());
        self.to.set(to);
        mark(&self.began);
        self.step();
        if self.window.get() != 0 && self.depth.get() != self.to.get() {
            self.timer(MOVE, 10);
        }
    }

    fn step(&self) {
        let (since_then, time, motion) = (since(&self.began), self.config.panel_time(), self.config.motion);
        let mut done = !motion || since_then >= time;
        let mut depth = self.from.get() + (self.to.get() - self.from.get()) * self.config.along(since_then);
        if self.to.get() == 0.0 {
            depth = depth.max(0.0); // it leaves without a bounce
        }
        if done {
            depth = self.to.get();
        }
        self.depth.set(depth);
        let marks = self.mark.is_moving(&self.config);
        if done {
            if depth == 0.0 {
                self.stop(MOVE);
                self.destroy();
                return;
            }
            done = !(!self.was.get().is_empty() && motion && since(&self.grew) < time || marks);
            if done {
                self.was.set(self.body.get());
            }
        }
        if done {
            self.stop(MOVE);
        } else if marks {
            self.render();
        }
        self.compose();
        guest::follow(self);
    }

    pub fn take_focus(&self) {
        if !self.focus.replace(true) {
            self.before.set(in_front());
        }
        if pretending() {
            pretend_front(self.window.get());
        } else {
            activate(self.window.get());
        }
    }

    pub fn close(&self) {
        if self.to.get() != 1.0 {
            return;
        }
        self.to.set(0.0);
        let used = guest::closing(self);
        if self.focus.replace(false) && in_front() == self.window.get() || used {
            let before = self.before.get();
            if before != 0 && is!(IsWindow, before) {
                activate(before);
            } else if pretending() {
                pretend_front(0);
            }
        }
        self.move_to(0.0);
    }

    /// Is gone at once.
    pub fn destroy(&self) {
        shell::remove(&self.name);
        guest::gone(&self.name);
        call!(DestroyWindow, self.window.replace(0));
        if shell::panels().is_empty() {
            pictures::drop_all();
            self.config.items.values().for_each(|it| it.month.set(0));
            post(MSG_TIDY, 0, 0);
        }
    }

    pub fn handle(&self, id: u32, w: usize, l: usize) -> Option<usize> {
        let (body, corner) = (self.body.get(), self.at.get());
        let at = Point { x: mouse_at(l).x - body.left + corner.x, y: mouse_at(l).y - body.top + corner.y };
        match id {
            WM_TIMER => match w {
                MOVE => self.step(),
                LOOK => self.look(),
                REFRESH => self.fresh(),
                FILM => self.film(),
                GUEST => guest::follow(self),
                _ => {}
            },
            WM_MOUSE_MOVE => {
                if self.mouse.replace(at) == NOWHERE {
                    track_leaving(self.window.get());
                }
                match self.dragged() {
                    Some(it) => self.slide(&it, at),
                    None => self.fresh(),
                }
            }
            WM_MOUSE_LEAVE => {
                self.mouse.set(NOWHERE); // nothing is lit up any more
                self.fresh();
            }
            WM_LEFT_DOWN => {
                let found = self.spots.borrow().iter().rev().filter(|s| s.at.has(at.x, at.y)).find_map(|s| s.item.clone().filter(|it| it.drags()));
                if let Some(it) = found {
                    self.drag.replace(Some(it.clone()));
                    call!(SetCapture, self.window.get());
                    self.slide(&it, at);
                }
            }
            WM_LEFT_UP | WM_RIGHT_UP => match self.drag.take() {
                Some(it) => {
                    call!(ReleaseCapture);
                    if option::slid(&it) {
                        self.fresh();
                    }
                }
                None => self.click(at, id == WM_RIGHT_UP),
            },
            WM_WHEEL => {
                let at = Point { x: mouse_at(l).x - body.left, y: mouse_at(l).y - body.top };
                notches(w, |up| self.wheel(at, up));
            }
            WM_CAPTURE => {
                if let Some(it) = self.drag.take() {
                    option::forget_one(&it.setting);
                }
            }
            WM_KEY_DOWN => self.key(w),
            WM_CHAR => self.typed(char::from_u32(w as u32)?),
            WM_ACTIVATE => {
                if w & 0xffff == 0 && !pretending() && self.guest_item().is_none() && self.focus.replace(false) {
                    self.close();
                    shell::left(&self.name);
                }
            }
            _ => return None,
        }
        Some(0)
    }

    fn dragged(&self) -> Option<Rc<Item>> {
        self.drag.borrow().clone()
    }

    fn wheel(&self, at: Point, up: bool) {
        if self.window.get() == 0 {
            return;
        }
        let step = if up { -1 } else { 1 };
        if self.has("apps") || self.has("wallpapers") {
            self.choose(step);
            return;
        }
        let spots = self.spots.borrow().clone();
        for it in spots.iter().filter(|s| s.at.has(at.x, at.y)).filter_map(|s| s.item.as_ref()) {
            if it.kind == "calendar" {
                it.month.set(it.month.get() + step);
            } else if LIST_KINDS.contains(&it.kind) {
                let mut scrolls = self.scrolls.borrow_mut();
                let from = scrolls.entry(it.name.clone()).or_default();
                *from = from.saturating_add_signed(step as isize);
            } else if it.kind == "slider" && it.up.action.is_empty() && (it.value == "volume" || it.value == "brightness") {
                let action = if it.value == "volume" { "volume" } else { "brightness" };
                app().act(&Bind { action, more: format!("{:+}", -5 * step), ..Bind::default() });
                return;
            } else {
                continue;
            }
            self.fresh();
            return;
        }
        scrolled(&spots, at, up);
    }

    /// Closes the panel once the mouse is away for a moment.
    fn look(&self) {
        if let Some(until) = self.until.get() {
            if Instant::now() > until {
                self.close();
            } else if self.conf().message && notices::unsay() {
                self.fresh();
            }
            return;
        }
        if !self.hovered.get() || self.dragged().is_some() {
            return;
        }
        let (at, space, mut zone) = (cursor(), about_monitor(primary_monitor()).full, self.body.get());
        match self.edge {
            // up to the edge of the screen
            "top" => zone.top = space.top,
            "bottom" => zone.bottom = space.bottom,
            "left" => zone.left = space.left,
            "right" => zone.right = space.right,
            _ => {}
        }
        if zone.has(at.x, at.y) || self.near.has(at.x, at.y) {
            self.left.set(None);
        } else if self.left.get().is_none() {
            mark(&self.left);
        } else if since(&self.left) > Duration::from_millis(200) {
            self.close();
        }
    }

    fn slide(&self, it: &Item, at: Point) {
        let part = part_at(it, at);
        if it.kind == "option" {
            option::slide(it, part);
        } else {
            set_fact(&it.value, part);
        }
        self.fresh();
    }

    fn click(&self, at: Point, right: bool) {
        let spots = self.spots.borrow().clone();
        let which = if right { Button::Right } else { Button::Left };
        for s in spots.iter().rev().filter(|s| s.at.has(at.x, at.y)) {
            if s.number < 0 {
                self.turn_to((-1 - s.number) as usize);
                return;
            }
            let Some(it) = &s.item else { continue };
            if it.kind == "apps" || it.kind == "wallpapers" {
                self.chosen.set(s.number as usize);
                if right && it.kind == "apps" {
                    self.turn_favorite();
                } else {
                    self.start();
                }
                return;
            }
            if clicked(s, which) {
                if !right && matches!(it.click.action, "power" | "exec" | "settings") {
                    self.close();
                }
                if s.act.is_some() && self.window.get() != 0 {
                    self.fresh();
                }
                return;
            }
        }
    }

    fn turn_to(&self, which: usize) {
        if which >= self.conf().tabs.len() || which == self.tab.get() {
            return;
        }
        self.tab.set(which);
        self.chosen.set(0);
        self.query.borrow_mut().clear();
        self.timer(MOVE, 10);
        self.arrive();
        self.fresh();
        guest::opening(self);
    }

    /// Goes to the page so many further on, around the end.
    fn turn_by(&self, step: i32) {
        let count = self.conf().tabs.len() as i32;
        self.turn_to((self.tab.get() as i32 + step).rem_euclid(count.max(1)) as usize);
    }

    fn key(&self, key: usize) {
        let step = if key == 0x26 || key == 0x25 { -1 } else { 1 };
        match key {
            0x1B => self.close(),
            0x0D => self.start(),
            0x26 | 0x28 if self.side() && !self.has("apps") => self.turn_by(step),
            0x26 | 0x28 => self.choose(step),
            0x25 | 0x27 if self.has("wallpapers") => self.choose(step),
            0x25 | 0x27 | 0x09 if self.conf().tabs.len() > 1 => self.turn_by(step),
            0x25 | 0x27 | 0x09 => self.choose(step),
            _ => {}
        }
    }
}

/// How far along the line of an item that is.
pub fn part_at(it: &Item, at: Point) -> f64 {
    let r = it.place.get();
    let part = if r.height() > r.width() { (r.bottom - at.y) as f64 / r.height().max(1) as f64 } else { (at.x - r.left) as f64 / r.width().max(1) as f64 };
    part.clamp(0.0, 1.0)
}
