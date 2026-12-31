//! Our own taskbar.

use crate::app::app;
use crate::canvas::*;
use crate::config::{Bind, Config};
use crate::desk::*;
use crate::facts::set_fact;
use crate::item::{Item, PANEL_ONLY};
use crate::items::*;
use crate::layout::{Point, Rect};
use crate::panel::part_at;
use crate::spaces::Slide;
use crate::taskbar::*;
use crate::win32::*;
use crate::{call, shell, tray};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

/// What Windows tells a taskbar.
pub const BAR_CALLBACK: u32 = WM_APP + 10;

pub struct Bar {
    pub window: usize,
    /// A game or video covers the screen.
    below: Cell<bool>,
    spots: RefCell<Vec<Spot>>,
    /// The panel of the item under the mouse.
    over: RefCell<String>,
    /// Marks the workspace on the screen.
    pill: Slide,
}

extern "system" fn bar_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    let bar = app().bar.borrow().clone().filter(|b| b.window == window);
    match bar.and_then(|b| b.handle(id, w, l)) {
        Some(answer) => answer,
        None => otherwise(window, id, w, l),
    }
}

/// Says after which window ours belong: over all others, or right behind the game
/// in front. Never at the very bottom. Windows puts what is minimized just then
/// behind the last window, and if that is ours and comes to the front again, it
/// takes the other one along. That would stay over all others.
pub fn layer(below: bool) -> usize {
    let front = in_front();
    match () {
        _ if !below => OVER_ALL,
        _ if front == 0 || process_of(front) == std::process::id() => LAST, // a panel of ours, over the game
        _ if extra_style_of(front) & EX_TOP != 0 => NOT_OVER_ALL,           // under all that is always on top
        _ => front,
    }
}

/// How long it takes until something on the bar has to change, such as the clock.
pub fn next_change(c: &Config) -> usize {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let step = if c.clock.contains("%S") { 1000 } else { 60_000 };
    let wait = step - now.as_millis() % step;
    let names = [&c.left[..], &c.centre[..], &c.right[..]].concat();
    let every = c.uses(&names, 0).map_or(u128::MAX, |every| every.max(1) as u128 * 1000);
    wait.min(every) as usize
}

pub fn redraw() {
    if let Some(bar) = app().bar.borrow().as_ref() {
        bar.redraw();
    }
}

/// Works things out along the bar, whichever way it stands.
#[derive(Clone, Copy)]
struct Along {
    upright: bool,
    thick: i32,
    edge: i32,
}

impl Along {
    fn at(&self, from: i32, to: i32) -> Rect {
        let r = Rect::new(from, self.edge, to, self.thick - self.edge);
        if self.upright {
            r.flip()
        } else {
            r
        }
    }

    /// The room inside of it.
    fn room(&self) -> i32 {
        self.thick - 2 * self.edge
    }
}

impl Bar {
    pub fn new() -> Rc<Bar> {
        let window = new_window("voidtile.bar", "voidtile bar", bar_proc, WS_POPUP, EX_TOOL | EX_TOP | EX_NO_ACTIVATE, Rect::new(0, 0, 10, 10));
        let b = Rc::new(Bar { window, below: Cell::default(), spots: RefCell::default(), over: RefCell::default(), pill: Slide::default() });
        b.join();
        b.settle();
        call!(ShowWindow, window, SW_SHOW_NO_FOCUS);
        b
    }

    /// Tells Windows that this is a taskbar.
    pub fn join(&self) {
        if !pretending() {
            app_bar_message(0, &mut AppBar { window: self.window, callback: BAR_CALLBACK, ..AppBar::default() });
        }
    }

    pub fn close(&self) {
        if !pretending() {
            app_bar_message(1, &mut AppBar { window: self.window, ..AppBar::default() });
        }
        call!(DestroyWindow, self.window);
    }

    /// Asks Windows for room at the edge of the screen and moves there. Maximized
    /// windows then stay clear of the bar.
    pub fn settle(&self) {
        let c = app().config();
        let size = scaled(c.size);
        let edge = match c.position {
            "left" => 0,
            "top" => 1,
            "right" => 2,
            _ => 3,
        };
        let mut data = AppBar { window: self.window, edge, area: about_monitor(primary_monitor()).full, ..AppBar::default() };
        let cut = |r: &mut Rect| match edge {
            0 => r.right = r.left + size,
            1 => r.bottom = r.top + size,
            2 => r.left = r.right - size,
            _ => r.top = r.bottom - size,
        };
        cut(&mut data.area);
        if !pretending() {
            app_bar_message(2, &mut data);
            cut(&mut data.area);
            app_bar_message(3, &mut data);
        }
        let r = data.area;
        call!(SetWindowPos, self.window, layer(self.below.get()), r.left, r.top, r.width(), r.height(), POS_NO_ACTIVATE);
        self.redraw();
    }

    /// Goes behind a game or video, or comes back.
    pub fn make_way(&self, below: bool) {
        if self.below.replace(below) != below {
            put_after(self.window, layer(below), 0);
        }
    }

    pub fn redraw(&self) {
        call!(InvalidateRect, self.window, 0, 0);
    }

    fn handle(&self, id: u32, w: usize, l: usize) -> Option<usize> {
        let at = mouse_at(l);
        match id {
            WM_PAINT => paint(self.window, |c| self.draw(c)),
            WM_TIMER => self.redraw(),
            WM_ERASE => return Some(1),
            BAR_CALLBACK => match w {
                1 => self.settle(), // something else took room at this edge
                2 => app().soon(1), // a game or video covers the screen, or no longer
                _ => {}
            },
            WM_LEFT_UP => self.click(at, Button::Left),
            WM_MIDDLE_UP => self.click(at, Button::Middle),
            WM_RIGHT_UP => {
                let spots = self.spots.borrow().clone();
                if !spots.iter().any(|s| s.at.has(at.x, at.y) && s.item.is_some() && clicked(s, Button::Right)) {
                    app().menu();
                }
            }
            WM_MOUSE_MOVE => self.mouse(at),
            WM_MOUSE_LEAVE => self.over.borrow_mut().clear(),
            WM_WHEEL => {
                let on = outer_rect(self.window);
                let at = Point { x: at.x - on.left, y: at.y - on.top };
                notches(w, |up| {
                    let spots = self.spots.borrow().clone();
                    if !scrolled(&spots, at, up) {
                        self.wheel(at, up);
                    }
                });
            }
            _ => return None,
        }
        Some(0)
    }

    fn click(&self, at: Point, which: Button) {
        let spots = self.spots.borrow().clone();
        // The last one drawn is on top.
        for s in spots.iter().rev().filter(|s| s.at.has(at.x, at.y)) {
            let Some(it) = &s.item else {
                app().open_wrong();
                return;
            };
            if it.kind == "slider" {
                set_fact(&it.value, part_at(it, at));
                return;
            }
            if clicked(s, which) {
                return;
            }
        }
    }

    /// Does what the settings say for the bar itself. With two things, the first
    /// half of the bar is for the first one.
    fn wheel(&self, at: Point, up: bool) {
        let c = app().config();
        let r = outer_rect(self.window);
        let (at, long) = if is_upright(&c) { (at.y, r.height()) } else { (at.x, r.width()) };
        let which = at.max(0) as usize * c.scroll.len() / long.max(1) as usize;
        let Some(what) = c.scroll.get(which.min(c.scroll.len().saturating_sub(1))).copied() else { return };
        let (action, more) = match (what, up) {
            ("workspaces", true) => ("workspace", "-1"), // up is back, as on a page
            ("workspaces", false) => ("workspace", "+1"),
            (what, true) => (what, "+5"),
            (what, false) => (what, "-5"),
        };
        app().act(&Bind { action, more: more.into(), ..Bind::default() });
    }

    /// Opens the panel that belongs to the item under the mouse.
    fn mouse(&self, at: Point) {
        let (mut name, mut place) = (String::new(), Rect::default());
        for s in self.spots.borrow().iter().filter(|s| s.at.has(at.x, at.y)) {
            if let Some(it) = s.item.as_ref().filter(|it| !it.hover.is_empty()) {
                (name, place) = (it.hover.clone(), s.at);
            }
        }
        if *self.over.borrow() == name {
            return;
        }
        self.over.replace(name.clone());
        track_leaving(self.window);
        if !name.is_empty() && !self.below.get() {
            let on = outer_rect(self.window);
            let near = Rect::new(place.left + on.left, place.top + on.top, place.right + on.left, place.bottom + on.top);
            shell::show_at(&name, true, near, false, Some(app().config().position));
        }
    }

    pub fn draw(&self, c: &mut Canvas) {
        let conf = app().config();
        let (area, on) = (c.area, outer_rect(self.window));
        c.fill(area, conf.back);
        let mut pen = Pen::new(c, conf.clone(), &app().manager);
        (pen.upright, pen.pill, pen.place) = (is_upright(&conf), Some(&self.pill), Point { x: on.left, y: on.top });
        let (long, thick) = if pen.upright { (area.bottom, area.right) } else { (area.right, area.bottom) };
        let line = Along { upright: pen.upright, thick, edge: scaled(conf.margin) };
        let edge = line.edge;
        let mut windows = None;
        if tray::window() != 0 {
            pen.most = Some(places_of_tray(&mut pen, line, long)); // its icons get what the others leave
        }
        let mut to = put_back_to_front(&mut pen, line, &conf.right, long - edge, &mut windows) - edge;
        let mut from = put(&mut pen, line, &conf.left, edge, to, &mut windows);
        if conf.has_problems() {
            to -= problem(&mut pen, line, from, to) + edge;
        }
        if !conf.centre.is_empty() {
            let mut all = 0;
            for it in conf.centre.iter().filter_map(|name| conf.items.get(name)).filter(|it| it.kind != "windows") {
                let n = pen.long(it, line.room());
                all += if n > 0 { n + edge } else { 0 };
            }
            let x = if conf.between { from.max((from + to - all) / 2) } else { from.max(((long - all) / 2).min(to - all)) };
            put(&mut pen, line, &conf.centre, x, to, &mut windows);
            if conf.right.iter().any(|name| name == "windows") {
                from = x + all;
            } else {
                to = x - edge;
            }
        }
        if let Some(it) = windows.filter(|_| to > from) {
            pen.windows(&it, line.at(from, to));
        }
        let spots = std::mem::take(&mut pen.spots);
        self.spots.replace(spots);
        if self.pill.is_moving(&conf) {
            call!(SetTimer, self.window, 1, 10, 0);
        } else {
            call!(KillTimer, self.window, 1);
        }
    }
}

fn is_upright(c: &Config) -> bool {
    c.position == "left" || c.position == "right"
}

type Windows = Option<Rc<Item>>;

/// Draws items from the start of the bar on, and gives where the next one would
/// begin.
fn put(pen: &mut Pen, line: Along, names: &[String], mut x: i32, end: i32, windows: &mut Windows) -> i32 {
    for it in names.iter().filter_map(|name| pen.item(name)).collect::<Vec<_>>() {
        if it.kind == "windows" {
            *windows = Some(it);
            continue;
        }
        let mut n = pen.long(&it, line.room());
        if it.kind == "workspaces" && x + n > end - 2 * line.thick {
            pen.few = true; // only the signs of the programs on the screen
            n = pen.long(&it, line.room());
        }
        if x + n > end {
            n = end - x;
            if n < line.room() {
                n = 0; // there is no room for it
            }
        }
        if n > 0 {
            pen.draw(&it, line.at(x, x + n));
            x += n + line.edge;
        }
    }
    x
}

/// The same from the end of the bar.
fn put_back_to_front(pen: &mut Pen, line: Along, names: &[String], mut x: i32, windows: &mut Windows) -> i32 {
    for it in names.iter().rev().filter_map(|name| pen.item(name)).collect::<Vec<_>>() {
        if it.kind == "windows" {
            *windows = Some(it);
            continue;
        }
        let n = pen.long(&it, line.room());
        if n > 0 {
            pen.draw(&it, line.at(x - n, x));
            // Plain text has enough room around it by itself.
            x -= n + if it.col_back.is_some() || it.kind != "text" { scaled(4) } else { 0 };
        }
    }
    x
}

/// Tells how many icons there is room for.
fn places_of_tray(pen: &mut Pen, line: Along, long: i32) -> i32 {
    pen.most = Some(0);
    let conf = pen.conf.clone();
    let (mut used, mut step) = (2 * line.edge, scaled(26));
    for (names, centre) in [(&conf.left, false), (&conf.right, false), (&conf.centre, true)] {
        for it in names.iter().filter_map(|name| conf.items.get(name)).filter(|it| !PANEL_ONLY.contains(&it.kind)) {
            let n = match pen.long(it, line.room()) {
                _ if it.kind == "windows" => long / 4,
                n if centre => n.min(3 * line.thick), // the title can be shorter
                n => n,
            };
            used += n + line.edge;
        }
    }
    for it in conf.items.values().filter(|it| it.kind == "tray") {
        step = step.max(tray::step_of(it));
        used += 2 * it.room();
    }
    ((long - used) / step).max(2)
}

/// Shows the first mistake in the settings, and gives how much room that took.
fn problem(pen: &mut Pen, line: Along, from: i32, to: i32) -> i32 {
    let conf = pen.conf.clone();
    let (mut text, count) = {
        let problems = conf.problems.borrow();
        (problems.first().cloned().unwrap_or_default(), problems.len())
    };
    if conf.wrong_file().is_none() {
        text = format!("voidtile.conf {text}");
    }
    if count > 1 {
        text += &format!(" (and {} more)", count - 1);
    }
    let key = FontKey::new(&conf.font, conf.font_size, 600);
    let bold = font_for(key.clone());
    let mut size = (pen.c.width(&text, bold) + scaled(24)).min((to - from).max(0) * 3 / 5);
    let little = size < scaled(70);
    if little {
        size = line.room(); // a click on it still opens the file
    }
    let r = line.at(to - size, to);
    pen.c.curve(r, (scaled(conf.bar_round) as f64 / 2.0).min(line.room() as f64 / 2.0), 0x2a2ab8);
    pen.spots.push(Spot { at: r, ..Spot::default() });
    if little {
        pen.c.text(r, "!", bold, 0xffffff, TEXT_CENTRE);
    } else if line.upright {
        let text = pen.shorten(&text, bold, size - scaled(20));
        pen.c.turned(r.middle().0 + line_of(conf.font_size) / 2, r.top + scaled(10), &text, font_for(FontKey { turned: true, ..key }), 0xffffff);
    } else {
        pen.c.text(Rect { left: r.left + scaled(10), right: r.right - scaled(10), ..r }, &text, bold, 0xffffff, TEXT_LEFT);
    }
    size
}

/// Does what belongs to an item, and reports whether there was something.
pub fn clicked(s: &Spot, which: Button) -> bool {
    let act = |b: Option<&Bind>| {
        let b = b.filter(|b| !b.action.is_empty());
        if let Some(b) = b {
            app().act(b);
        }
        b.is_some()
    };
    match which {
        _ if s.act.is_some() => s.act.iter().for_each(|act| act(which)),
        Button::Middle if s.window != 0 => _ = call!(PostMessageW, s.window, WM_CLOSE, 0, 0),
        Button::Left if s.window != 0 => activate(s.window),
        Button::Left if s.number > 0 => app().manager.switch_to(&s.number.to_string()),
        Button::Right => return act(s.item.as_ref().map(|it| &it.right_click)),
        Button::Left => return act(s.item.as_ref().map(|it| &it.click)),
        _ => return false,
    }
    true
}

/// Counts the steps of the wheel. A touchpad sends many small parts.
pub fn notches(w: usize, mut step: impl FnMut(bool)) {
    thread_local! {
        static REST: Cell<i32> = const { Cell::new(0) };
    }
    let turned = (w >> 16) as u16 as i16 as i32;
    let mut rest = REST.get();
    if (turned > 0) != (rest > 0) {
        rest = 0;
    }
    rest += turned;
    for _ in 0..8 {
        if rest.abs() < 120 {
            break;
        }
        let up = rest > 0;
        rest -= 120 * rest.signum();
        REST.set(rest);
        step(up);
    }
    REST.set(rest);
}

/// Does what an item has for the wheel, and reports whether there was something.
pub fn scrolled(spots: &[Spot], at: Point, up: bool) -> bool {
    let under = spots.iter().rev().filter(|s| s.at.has(at.x, at.y)).filter_map(|s| s.item.as_ref());
    let act = under.map(|it| if up { &it.up } else { &it.down }).find(|act| !act.action.is_empty());
    if let Some(act) = act {
        app().act(act);
    }
    act.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_touchpad_sends_small_parts() {
        let (mut ups, mut downs) = (0, 0);
        for turned in [60, 60, 30, -120, -40, -40, -40, 240i16] {
            notches((turned as u16 as usize) << 16, |up| if up { ups += 1 } else { downs += 1 });
        }
        assert_eq!((ups, downs), (3, 2));
    }
}
