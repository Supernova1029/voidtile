//! Changing windows with Alt+Tab, and all windows at once with Win+Tab. The
//! windows are shown with live pictures. It never takes the focus: the keys come
//! from the one who listens to them, so nothing is different for the window in use
//! until the user has chosen.

use crate::app::{app, TIMER_SWITCH};
use crate::canvas::*;
use crate::desk::*;
use crate::item::Item;
use crate::items::Pen;
use crate::keyboard::*;
use crate::layout::{Point, Rect};
use crate::shell;
use crate::slide::*;
use crate::special::FIRST_SPECIAL;
use crate::tile::{mark, since, Moment, Tile};
use crate::win32::*;
use crate::{call, is};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

/// Quick ones don't see anything.
const DELAY: usize = 90;
const FADE: Duration = Duration::from_millis(110);

struct Switcher {
    list: RefCell<Vec<Rc<Choice>>>,
    /// Below 0 if the desktop is in use.
    chosen: Cell<i32>,
    window: Cell<usize>,
    dim: Cell<usize>,
    cells: RefCell<Vec<Rect>>,
    shown: Moment,
    mouse: Cell<Option<Point>>,
}

/// A window to choose.
struct Choice {
    window: usize,
    /// Nothing if the settings say that we leave it alone.
    tile: Option<Rc<Tile>>,
    title: Rc<str>,
    icon: usize,
    thumb: Cell<usize>,
}

impl Drop for Choice {
    fn drop(&mut self) {
        drop_picture(self.thumb.get());
    }
}

thread_local! {
    static SWITCHER: RefCell<Option<Rc<Switcher>>> = const { RefCell::new(None) };
}

fn open_one() -> Option<Rc<Switcher>> {
    SWITCHER.with_borrow(Clone::clone)
}

/// Lists all windows, the ones used last first.
fn choices() -> Vec<Rc<Choice>> {
    let m = &app().manager;
    let mut tiles = m.list();
    tiles.retain(|t| is!(IsWindow, t.window));
    tiles.sort_by_key(|t| -t.used.get());
    let ours = tiles.into_iter().map(|t| Choice { window: t.window, title: t.title(), icon: t.icon.get(), tile: Some(t), thumb: Cell::default() });
    let mut list: Vec<Choice> = ours.collect();
    let skip = m.skip.borrow().clone();
    let others = all_windows().into_iter().filter(|window| skip.contains(window) && m.program(*window));
    list.extend(others.map(|window| Choice { window, tile: None, title: text_of(window).into(), icon: icon_of(window), thumb: Cell::default() }));
    let front = in_front();
    if let Some(at) = list.iter().position(|one| one.window == front) {
        list[..=at].rotate_right(1); // the one in use is always the first
    }
    list.into_iter().map(Rc::new).collect()
}

/// Is the action: next, previous or all.
pub fn switch_windows(how: &str) {
    if SWITCH_STATE.load(Relaxed) == 0 {
        // not from the keyboard, so nothing is held
        SWITCH_STATE.store(if pretending() && how != "all" { SWITCH_HELD } else { SWITCH_STAYS }, Relaxed);
    }
    let step = if how == "previous" { -1 } else { 1 };
    if let Some(s) = open_one() {
        if how == "all" {
            s.end(false);
        } else {
            s.turn(step);
        }
        return;
    }
    let list = choices();
    if list.is_empty() {
        SWITCH_STATE.store(0, Relaxed);
        return;
    }
    for p in shell::panels() {
        if !p.conf().message && !p.conf().volume {
            p.close();
        }
    }
    // With the desktop in use, the first one is next.
    let chosen = if in_front() == list[0].window || how != "next" { 0 } else { -1 };
    let s = Rc::new(Switcher {
        list: RefCell::new(list),
        chosen: Cell::new(chosen),
        window: Cell::default(),
        dim: Cell::default(),
        cells: RefCell::default(),
        shown: Cell::default(),
        mouse: Cell::default(),
    });
    SWITCHER.replace(Some(s.clone()));
    if how != "all" {
        s.turn(step);
    }
    set_timer(TIMER_SWITCH, if SWITCH_STATE.load(Relaxed) == SWITCH_STAYS { 1 } else { DELAY });
}

/// A key that was pressed while this is open.
pub fn key(key: usize, back: bool) {
    if let Some(s) = open_one() {
        s.key(key, back);
    } else if key == SWITCH_DONE {
        SWITCH_STATE.store(0, Relaxed); // or it would take the keys forever
    }
}

/// Looks whether windows came or went.
pub fn again() {
    if let Some(s) = open_one() {
        s.again();
    }
}

/// Shows it, and lets it come up softly.
pub fn step() {
    match open_one() {
        Some(s) => s.step(),
        None => kill_timer(TIMER_SWITCH),
    }
}

extern "system" fn switcher_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    open_one().and_then(|s| s.handle(id, l)).unwrap_or_else(|| otherwise(window, id, w, l))
}

extern "system" fn dark_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    match id {
        WM_PAINT => paint(window, |c| c.fill(c.area, 0)),
        WM_LEFT_UP | WM_RIGHT_UP => {
            if let Some(s) = open_one() {
                s.end(false);
            }
        }
        _ => return otherwise(window, id, w, l),
    }
    0
}

impl Switcher {
    fn count(&self) -> i32 {
        self.list.borrow().len() as i32
    }

    fn at(&self, which: i32) -> Option<Rc<Choice>> {
        self.list.borrow().get(usize::try_from(which).ok()?).cloned()
    }

    fn turn(&self, step: i32) {
        self.chosen.set((self.chosen.get() + step).rem_euclid(self.count().max(1)));
        self.redraw();
    }

    fn key(&self, key: usize, back: bool) {
        // How many are next to each other.
        let row = {
            let cells = self.cells.borrow();
            cells.iter().take_while(|one| one.top == cells[0].top).count().max(1) as i32
        };
        let (chosen, count) = (self.chosen.get(), self.count());
        match key {
            SWITCH_DONE => {
                if SWITCH_STATE.load(Relaxed) != SWITCH_STAYS {
                    self.end(true);
                }
            }
            0x09 => self.turn(if back { -1 } else { 1 }),
            0x25 => self.turn(-1),
            0x27 => self.turn(1),
            0x26 if chosen >= row => self.turn(-row),
            0x28 if chosen / row < (count - 1) / row => self.turn(row.min(count - 1 - chosen)),
            0x0D | 0x20 => self.end(true),
            0x1B => self.end(false),
            0x2E => self.shut(chosen),
            _ => {}
        }
    }

    /// Closes one of the windows.
    fn shut(&self, which: i32) {
        if let Some(one) = self.at(which) {
            call!(PostMessageW, one.window, WM_CLOSE, 0, 0);
        }
    }

    /// Closes it, and goes to the window that was chosen.
    fn end(&self, choose: bool) {
        kill_timer(TIMER_SWITCH);
        SWITCHER.take();
        SWITCH_STATE.store(0, Relaxed);
        let chosen = self.at(self.chosen.get());
        self.list.take();
        for window in [self.window.take(), self.dim.take()] {
            if window != 0 {
                call!(DestroyWindow, window);
            }
        }
        let Some(one) = chosen.filter(|one| choose && is!(IsWindow, one.window)) else { return };
        let m = &app().manager;
        if let Some(t) = m.find(one.window) {
            if !m.on(&t) && !m.paused.get() {
                m.go_to(t.workspace.get());
            }
        }
        activate(one.window);
    }

    fn again(&self) {
        let (list, now) = (choices(), self.at(self.chosen.get()).map(|one| one.window));
        if list.iter().map(|one| one.window).eq(self.list.borrow().iter().map(|one| one.window)) {
            return;
        }
        if list.is_empty() {
            self.end(false);
            return;
        }
        let at = list.iter().position(|one| Some(one.window) == now);
        self.chosen.set(at.map_or(self.chosen.get().clamp(0, list.len() as i32 - 1), |at| at as i32));
        self.list.replace(list);
        if self.window.get() != 0 {
            self.settle();
        }
    }

    fn step(&self) {
        if self.window.get() == 0 {
            self.open();
            mark(&self.shown);
        }
        let (time, mut strong) = (since(&self.shown), 1.0);
        if app().config().motion && time < FADE {
            strong = time.as_secs_f64() / FADE.as_secs_f64();
        }
        call!(SetLayeredWindowAttributes, self.window.get(), 0, (30.0 + 225.0 * strong) as u32, 2);
        if strong < 1.0 {
            set_timer(TIMER_SWITCH, 10);
        } else {
            kill_timer(TIMER_SWITCH);
        }
    }

    fn open(&self) {
        const OURS: u32 = EX_TOOL | EX_TOP | EX_NO_ACTIVATE | EX_LAYERED;
        if SWITCH_STATE.load(Relaxed) == SWITCH_STAYS {
            let dim = new_window("voidtile.dark", "", dark_proc, WS_POPUP, OURS, about_monitor(primary_monitor()).full);
            self.dim.set(dim);
            call!(SetLayeredWindowAttributes, dim, 0, 120, 2);
            call!(ShowWindow, dim, SW_SHOW_NO_FOCUS);
        }
        let window = new_window("voidtile.switcher", "voidtile switcher", switcher_proc, WS_POPUP, OURS, Rect::new(0, 0, 10, 10));
        self.window.set(window);
        let c = app().config();
        set_attribute(window, CORNERS, 2);
        set_attribute(window, NO_FADING, 1);
        set_attribute(window, BORDER, blend(c.back, c.text, 60));
        self.settle();
        call!(ShowWindow, window, SW_SHOW_NO_FOCUS);
        call!(UpdateWindow, window);
    }

    /// Finds a size at which all of them fit.
    fn settle(&self) {
        let (screen, count) = (about_monitor(primary_monitor()).work, self.count());
        let (gap, pad, head, mut wide) = (scaled(10), scaled(16), scaled(30), scaled(250));
        let (mut row, mut lines, mut high);
        loop {
            high = head + wide * 9 / 16 + scaled(8);
            row = ((screen.width() * 9 / 10 - 2 * pad + gap) / (wide + gap)).min(count).max(1);
            lines = (count + row - 1) / row;
            if lines * (high + gap) + 2 * pad < screen.height() * 9 / 10 || wide < scaled(90) {
                break;
            }
            wide = wide * 9 / 10;
        }
        let (all_wide, all_high) = (row * (wide + gap) - gap + 2 * pad, lines * (high + gap) - gap + 2 * pad);
        let (x, y) = screen.middle();
        call!(SetWindowPos, self.window.get(), 0, x - all_wide / 2, y - all_high / 2, all_wide, all_high, POS_NO_ACTIVATE);
        let cells = (0..count).map(|i| {
            let mut left = pad + i % row * (wide + gap);
            if i / row == lines - 1 {
                // the last line stands in the middle
                left += (row - (count - (lines - 1) * row)) * (wide + gap) / 2;
            }
            let top = pad + i / row * (high + gap);
            Rect::new(left, top, left + wide, top + high)
        });
        self.cells.replace(cells.collect());
        for (one, cell) in self.list.borrow().iter().zip(self.cells.borrow().iter()) {
            self.picture(one, *cell, head);
        }
        self.redraw();
    }

    /// Shows what is in a window, if it is on the screen.
    fn picture(&self, one: &Choice, cell: Rect, head: i32) {
        if pretending() || !is!(IsWindowVisible, one.window) || is!(IsIconic, one.window) || hidden_by_system(one.window) {
            drop_picture(one.thumb.take());
            return;
        }
        if one.thumb.get() == 0 {
            one.thumb.set(register_picture(self.window.get(), one.window));
        }
        let size = picture_size(one.thumb.get());
        if one.thumb.get() == 0 || size.x < 1 || size.y < 1 {
            return;
        }
        let edge = scaled(8);
        let room = Rect::new(cell.left + edge, cell.top + head, cell.right - edge, cell.bottom - edge);
        let part = (room.width() as f64 / size.x as f64).min(room.height() as f64 / size.y as f64);
        let (wide, high, (x, y)) = ((size.x as f64 * part) as i32, (size.y as f64 * part) as i32, room.middle());
        place_picture(one.thumb.get(), Rect::new(x - wide / 2, y - high / 2, x - wide / 2 + wide, y - high / 2 + high), Rect::default(), 1.0);
    }

    fn redraw(&self) {
        if self.window.get() != 0 {
            call!(InvalidateRect, self.window.get(), 0, 0);
        }
    }

    fn handle(&self, id: u32, l: usize) -> Option<usize> {
        let at = mouse_at(l);
        let over = self.cells.borrow().iter().position(|cell| cell.has(at.x, at.y)).map(|over| over as i32);
        match id {
            WM_PAINT => paint(self.window.get(), |c| self.draw(c)),
            WM_MOUSE_MOVE => {
                // It may have come up under the mouse, which is no reason to choose.
                let moved = self.mouse.replace(Some(at)).is_some_and(|before| before != at);
                if let Some(over) = over.filter(|over| moved && *over != self.chosen.get()) {
                    self.chosen.set(over);
                    self.redraw();
                }
            }
            WM_LEFT_UP => {
                if let Some(over) = over {
                    self.chosen.set(over);
                    self.end(true);
                }
            }
            WM_MIDDLE_UP => self.shut(over.unwrap_or(-1)),
            _ => return None,
        }
        Some(0)
    }

    fn draw(&self, c: &mut Canvas) {
        let conf = app().config();
        let plain = Item::new("");
        let area = c.area;
        let pen = Pen::new(c, conf.clone(), &app().manager);
        let (font, small) = (pen.font(&plain, 1.0), pen.font(&plain, 0.85));
        let (c, head, edge) = (pen.c, scaled(30), scaled(8));
        c.fill(area, conf.back);
        let (list, cells) = (self.list.borrow().clone(), self.cells.borrow().clone());
        for ((i, one), cell) in (0..).zip(&list).zip(cells) {
            let mut card = blend(conf.back, conf.text, 16);
            if i == self.chosen.get() {
                c.curve(cell.shrink(-scaled(2)), scaled(12) as f64, conf.active);
                card = blend(conf.back, conf.text, 40);
            }
            c.curve(cell, scaled(10) as f64, card);
            let mut words = Rect::new(cell.left + edge, cell.top, cell.right - edge, cell.top + head);
            if one.icon != 0 {
                let size = scaled(16);
                c.icon(one.icon, words.left, words.middle().1 - size / 2, size);
                words.left += size + edge;
            }
            let place = one.place();
            if !place.is_empty() {
                let wide = c.width(&place, small) + scaled(6);
                c.text(Rect { left: words.right - wide, ..words }, &place, small, blend(card, conf.text, 150), TEXT_RIGHT);
                words.right -= wide + scaled(4);
            }
            c.text(words, &one.title, font, conf.text, TEXT_LEFT);
            if one.thumb.get() == 0 && one.icon != 0 {
                // no picture, so its sign
                let big = scaled(48).min(cell.height() / 2);
                let (x, y) = Rect::new(cell.left, cell.top + head, cell.right, cell.bottom - edge).middle();
                c.icon(one.icon, x - big / 2, y - big / 2, big);
            }
        }
    }
}

impl Choice {
    /// Says in which workspace a window is, if it isn't this one.
    fn place(&self) -> String {
        match &self.tile {
            Some(t) if !app().manager.on(t) => match t.workspace.get() {
                n if n >= FIRST_SPECIAL => "special".into(),
                n => n.to_string(),
            },
            _ => String::new(),
        }
    }
}
