//! The settings window. It only exists while it is open.

use crate::app::app;
use crate::canvas::*;
use crate::config::Config;
use crate::desk::*;
use crate::layout::*;
use crate::option::{Choice, OPTIONS};
use crate::tree::{Leaf, Tree};
use crate::win32::*;
use crate::{call, is};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

struct Settings {
    window: usize,
    /// As they are shown now, which may be before they are saved.
    config: RefCell<Rc<Config>>,
    font: usize,
    bold: usize,
    /// The slider being moved.
    drag: Cell<Option<usize>>,
}

thread_local! {
    static SETTINGS: RefCell<Option<Rc<Settings>>> = const { RefCell::new(None) };
}

fn open_one() -> Option<Rc<Settings>> {
    SETTINGS.with_borrow(Clone::clone)
}

const WIDTH: i32 = 560;
const ROW: i32 = 38;
const TOP: i32 = 190;
const MARGIN: i32 = 24;

pub fn open() {
    if let Some(s) = open_one() {
        activate(s.window);
        return;
    }
    let (wide, high) = (scaled(WIDTH + 16), scaled(TOP + ROW * OPTIONS.len() as i32 + 70));
    let (x, y) = about_monitor(primary_monitor()).work.middle();
    let place = Rect::new(x - wide / 2, y - high / 2, x + wide / 2, y + high / 2);
    let window = new_window("voidtile.settings", "voidtile settings", settings_proc, WS_CAPTION | WS_SYS_MENU, EX_TOP, place);
    let font = |weight| FontKey::new("Segoe UI", 10, weight).make();
    let s = Settings { window, config: RefCell::new(app().config()), font: font(400), bold: font(600), drag: Cell::default() };
    SETTINGS.replace(Some(Rc::new(s)));
    set_attribute(window, 20, 1); // a dark title
    call!(ShowWindow, window, 1);
    activate(window);
}

/// Is for when the settings were read again.
pub fn update() {
    if let Some(s) = open_one().filter(|s| s.drag.get().is_none()) {
        s.show(app().config());
    }
}

extern "system" fn settings_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    open_one().filter(|s| s.window == window).and_then(|s| s.handle(id, l)).unwrap_or_else(|| otherwise(window, id, w, l))
}

/// The place of the slider or the choices in a line.
fn control(i: usize) -> Rect {
    let top = scaled(TOP + ROW * i as i32);
    Rect::new(scaled(230), top + scaled(7), scaled(WIDTH - MARGIN), top + scaled(ROW - 7))
}

/// The part of it that can be dragged. Beside it stands the number.
fn track(r: Rect) -> Rect {
    Rect { right: r.right - scaled(64), ..r }
}

impl Settings {
    fn handle(&self, id: u32, l: usize) -> Option<usize> {
        let at = mouse_at(l);
        match id {
            WM_PAINT => paint(self.window, |c| self.draw(c)),
            WM_ERASE => return Some(1),
            WM_LEFT_DOWN => self.press(at),
            WM_MOUSE_MOVE => self.slide(at.x),
            WM_LEFT_UP => {
                if let Some(i) = self.drag.take() {
                    call!(ReleaseCapture);
                    let value = (OPTIONS[i].now)(&self.config.borrow());
                    self.store(&OPTIONS[i], &value);
                }
            }
            WM_CAPTURE => self.drag.set(None),
            WM_DESTROY => {
                SETTINGS.take();
                call!(DeleteObject, self.font);
                call!(DeleteObject, self.bold);
            }
            _ => return None,
        }
        Some(0)
    }

    fn show(&self, c: Rc<Config>) {
        self.config.replace(c);
        if is!(IsWindow, self.window) {
            call!(InvalidateRect, self.window, 0, 0);
        }
    }

    fn press(&self, at: Point) {
        for (i, o) in OPTIONS.iter().enumerate() {
            let r = control(i);
            if !(Rect { left: r.left - scaled(8), ..r }).has(at.x, at.y) {
                continue;
            }
            if o.slides() {
                self.drag.set(Some(i));
                call!(SetCapture, self.window);
                self.slide(at.x);
                return;
            }
            let count = o.values.len() as i32;
            let value = o.values[((at.x - r.left) * count / r.width()).clamp(0, count - 1) as usize];
            self.try_out(o, value);
            self.store(o, value);
            return;
        }
    }

    fn slide(&self, x: i32) {
        if let Some(i) = self.drag.get() {
            let r = track(control(i));
            self.try_out(&OPTIONS[i], &OPTIONS[i].nearest((x - r.left) as f64 / r.width() as f64));
        }
    }

    /// Shows a value in the window, without saving it.
    fn try_out(&self, o: &Choice, value: &str) {
        let mut c = Config::clone(&self.config.borrow());
        c.try_value(o, value);
        self.show(Rc::new(c));
    }

    /// Writes one value to the file. The program notices and applies it.
    fn store(&self, o: &Choice, value: &str) {
        if let Err(why) = o.store(app().path(), value) {
            tell(&format!("The settings couldn't be saved.\n\n{why}"));
        }
    }

    fn draw(&self, c: &mut Canvas) {
        let conf = self.config.borrow().clone();
        let area = c.area;
        c.fill(area, conf.back);
        preview(c, &conf, Rect::new(scaled(MARGIN), scaled(20), scaled(WIDTH - MARGIN), scaled(TOP - 16)));
        for (i, o) in OPTIONS.iter().enumerate() {
            let (r, value) = (control(i), (o.now)(&conf));
            c.text(Rect::new(scaled(MARGIN), r.top, r.left - scaled(8), r.bottom), o.label, self.font, conf.text, TEXT_LEFT);
            if o.slides() {
                let t = track(r);
                let (y, n) = (t.middle().1, value.parse::<i32>().unwrap_or(0));
                let x = t.left + (t.width() as f64 * (n - o.low) as f64 / (o.high - o.low) as f64) as i32;
                let x = x.max(t.left).min(t.right);
                let line = Rect::new(t.left, y - scaled(2), t.right, y + scaled(2));
                c.round(line, scaled(4), conf.bar_off);
                c.round(Rect { right: x, ..line }, scaled(4), conf.active);
                c.round(Rect::new(x, y, x, y).shrink(-scaled(8)), scaled(16), conf.text);
                c.text(Rect { left: t.right, ..r }, &format!("{value}{}", o.unit), self.bold, conf.text, TEXT_RIGHT);
                continue;
            }
            for (j, choice) in o.choices.iter().enumerate() {
                let (left, right) = split(r.left, r.right, scaled(4), o.choices.len() as i32, j as i32);
                let one = Rect { left, right, ..r };
                c.round(one, scaled(8), if value == o.values[j] { conf.bar_on } else { conf.bar_off });
                c.text(one, choice, self.font, conf.text, TEXT_CENTRE);
            }
        }
        let foot = scaled(TOP + ROW * OPTIONS.len() as i32);
        let words = "Colours, shortcuts and everything else are in voidtile.conf.";
        c.text(Rect::new(scaled(MARGIN), foot, scaled(WIDTH - MARGIN), foot + scaled(28)), words, self.font, conf.text, TEXT_LEFT);
    }
}

/// Draws a small screen with the settings as they are now.
fn preview(c: &mut Canvas, conf: &Config, room: Rect) {
    let (x, wide) = (room.middle().0, room.height() * 16 / 9);
    let screen = Rect::new(x - wide / 2, room.top, x + wide / 2, room.bottom);
    c.round(screen, scaled(6), conf.passive);
    let mut inside = screen.shrink(scaled(2));
    c.fill(inside, conf.bar_off);
    let small = |n: i32| (scaled(n) + 5) / 6; // about the scale of the picture
    if conf.bar != "none" {
        let (position, size) = if conf.bar == "windows" { ("bottom", small(48)) } else { (conf.position, small(conf.size).max(3)) };
        let mut strip = inside;
        match position {
            "left" => (strip.right, inside.left) = (strip.left + size, strip.left + size),
            "right" => (strip.left, inside.right) = (strip.right - size, strip.right - size),
            "top" => (strip.bottom, inside.top) = (strip.top + size, strip.top + size),
            _ => (strip.top, inside.bottom) = (strip.bottom - size, strip.bottom - size),
        }
        c.fill(strip, conf.back);
    }
    let (area, gap) = (inside.shrink(small(conf.gaps_out)), small(conf.gaps_in));
    let list: Vec<Rect> = if conf.layout == "dwindle" {
        let mut tree = Tree::default();
        let leaf = |window| Leaf { window, least: Point::default() };
        let mut at = tree.plant(leaf(1));
        for window in 2..=3 {
            tree.turn(area, gap);
            at = tree.split(at, leaf(window), false);
        }
        tree.turn(area, gap);
        tree.place(area, gap);
        tree.leaves().into_iter().map(|id| tree.node(id).area).collect()
    } else {
        arrange(area, 3, Follow { focus: 0, at_end: false, share: conf.share, gap, deep: conf.column.max(1) as usize })
    };
    for (i, mut r) in list.into_iter().enumerate() {
        let (edge, back) = if i == 0 { (conf.active, conf.bar_on) } else { (conf.passive, conf.back) };
        if conf.border {
            c.round(r, scaled(4), edge);
            r = r.shrink(scaled(1).max(1));
        }
        c.round(r, scaled(4), back);
    }
}
