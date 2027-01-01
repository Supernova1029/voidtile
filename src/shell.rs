//! Everything that isn't the bar: panels, the frame, and the places at the edge
//! that open a panel.

use crate::app::app;
use crate::bar::{layer, BAR_CALLBACK};
use crate::canvas::*;
use crate::config::Config;
use crate::desk::*;
use crate::facts;
use crate::layout::{Point, Rect};
use crate::panel::*;
use crate::taskbar::*;
use crate::win32::*;
use crate::words::swapped;
use crate::{bar, call, guest};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Shell {
    open: RefCell<BTreeMap<String, Rc<Panel>>>,
    /// The places that open a panel, and which one.
    edges: RefCell<Vec<(usize, String)>>,
    frame: RefCell<Vec<usize>>,
    dim: Cell<usize>,
    below: Cell<bool>,
    /// Panels that a click somewhere else closed.
    left: RefCell<BTreeMap<String, Instant>>,
}

const OURS: u32 = EX_TOOL | EX_TOP | EX_NO_ACTIVATE;

/// The panels that are open.
pub fn panels() -> Vec<Rc<Panel>> {
    app().shell.open.borrow().values().cloned().collect()
}

pub fn panel(name: &str) -> Option<Rc<Panel>> {
    app().shell.open.borrow().get(name).cloned()
}

/// Tells whether a panel with an item of some kind is open.
pub fn has_open(kind: &str) -> bool {
    panels().iter().any(|p| p.has(kind))
}

/// The window in front, or the one before if a panel is open.
pub fn in_use() -> usize {
    let front = in_front();
    panels().iter().find(|p| p.window.get() == front || guest::is_in(p, front)).map_or(front, |p| p.before.get())
}

/// A game or video covers the screen.
pub fn is_below() -> bool {
    app().shell.below.get()
}

/// The screen without the frame and the bar.
pub fn inner(c: &Config) -> Rect {
    let frame = scaled(c.frame);
    let mut r = about_monitor(primary_monitor()).full.shrink(frame);
    if c.bar == "own" {
        let more = scaled(c.size) - frame;
        match c.position {
            "left" => r.left += more,
            "top" => r.top += more,
            "right" => r.right -= more,
            _ => r.bottom -= more,
        }
    }
    r
}

/// Is for when a click somewhere else closed a panel.
pub fn left(name: &str) {
    app().shell.left.borrow_mut().insert(name.to_string(), Instant::now());
}

pub fn toggle(name: &str) {
    // A click on what opened it already closed it, when the button went down.
    let gone = app().shell.left.borrow_mut().remove(name);
    if gone.is_some_and(|gone| gone.elapsed() < Duration::from_millis(400)) && call!(GetAsyncKeyState, 1) & 1 != 0 {
        return;
    }
    match panel(name).filter(|p| p.to.get() == 1.0) {
        Some(p) => p.close(),
        None => _ = show(name, false, Rect::default(), true),
    }
}

/// Opens a panel. `near` is where the mouse is: an item on the bar, or the edge
/// of the screen.
pub fn show(name: &str, hovered: bool, near: Rect, focus: bool) -> Option<Rc<Panel>> {
    show_at(name, hovered, near, focus, None)
}

/// The same for one that comes out of another edge than its own.
pub fn show_at(name: &str, hovered: bool, near: Rect, focus: bool, edge: Option<&'static str>) -> Option<Rc<Panel>> {
    let (config, shell) = (app().config(), &app().shell);
    let conf = config.panels.get(name)?;
    if let Some(p) = panel(name) {
        p.hovered.set(p.hovered.get() && hovered);
        if p.to.get() == 0.0 {
            p.move_to(1.0);
        }
        if focus {
            p.take_focus();
        }
        return Some(p);
    }
    if !conf.message {
        for other in panels() {
            let its = other.conf(); // those with messages don't get in the way
            if !its.message && (its.edge == conf.edge || focus && !its.volume) {
                other.close();
            }
        }
    }
    let p = Rc::new(Panel::new(config.clone(), conf, edge.unwrap_or(conf.edge), near, hovered));
    if conf.dim > 0 && shell.dim.get() == 0 {
        let dim = new_window("voidtile.dim", "", dim_proc, WS_POPUP, OURS | EX_LAYERED, about_monitor(primary_monitor()).full);
        shell.dim.set(dim);
        call!(SetLayeredWindowAttributes, dim, 0, conf.dim * 255 / 100, 2);
        call!(ShowWindow, dim, SW_SHOW_NO_FOCUS);
    }
    let extra = EX_TOOL | EX_TOP | EX_LAYERED | if focus { 0 } else { EX_NO_ACTIVATE };
    p.window.set(new_window("voidtile.panel", &format!("voidtile {name}"), panel_proc, WS_POPUP, extra, Rect::new(0, 0, 1, 1)));
    shell.open.borrow_mut().insert(name.to_string(), p.clone());
    p.arrive();
    p.render();
    guest::opening(&p);
    p.move_to(1.0);
    call!(ShowWindow, p.window.get(), SW_SHOW_NO_FOCUS);
    if focus {
        p.take_focus();
    }
    if hovered {
        p.timer(LOOK, 100);
    }
    Some(p)
}

/// Forgets a panel that is gone, and the dark behind it.
pub fn remove(name: &str) {
    let shell = &app().shell;
    shell.open.borrow_mut().remove(name);
    if !panels().iter().any(|p| p.conf().dim > 0 && p.to.get() == 1.0) {
        let dim = shell.dim.replace(0);
        if dim != 0 {
            call!(DestroyWindow, dim);
        }
    }
}

extern "system" fn panel_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    let found = panels().into_iter().find(|p| p.window.get() == window);
    found.and_then(|p| p.handle(id, w, l)).unwrap_or_else(|| otherwise(window, id, w, l))
}

extern "system" fn dim_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    match id {
        WM_PAINT => paint(window, |c| c.fill(c.area, 0)),
        WM_LEFT_UP | WM_RIGHT_UP => close_all(),
        _ => return otherwise(window, id, w, l),
    }
    0
}

extern "system" fn frame_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    if id == WM_PAINT {
        paint(window, |c| c.fill(c.area, app().config().frame_colour()));
        return 0;
    }
    otherwise(window, id, w, l)
}

extern "system" fn edge_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    if id == WM_MOUSE_MOVE && !is_below() {
        let name = app().shell.edges.borrow().iter().find(|(one, _)| *one == window).map(|(_, name)| name.clone());
        if let Some(name) = name {
            if panel(&name).is_none() {
                show(&name, true, outer_rect(window), false);
            }
            return 0;
        }
    }
    otherwise(window, id, w, l)
}

fn close_all() {
    panels().iter().for_each(|p| p.close());
}

/// Shows the panels that are for the volume and the brightness.
pub fn volume_changed() {
    ["volume", "muted", "brightness"].into_iter().for_each(facts::forget);
    fresh();
    if is_below() {
        return;
    }
    for conf in app().config().panels.values().filter(|conf| conf.volume) {
        if let Some(p) = show(&conf.name, false, Rect::default(), false) {
            p.until.set(Some(Instant::now() + Duration::from_millis(conf.hide.max(0) as u64)));
            p.timer(LOOK, 100);
        }
    }
}

/// Draws everything again that is open.
pub fn fresh() {
    panels().iter().for_each(|p| p.fresh());
    bar::redraw();
}

/// Closes all panels at once, and gives those to open again.
pub fn close_for_now() -> Vec<Rc<Panel>> {
    let mut open = panels();
    open.iter().for_each(|p| p.destroy());
    open.retain(|p| p.to.get() == 1.0);
    open
}

/// Opens them as they were, with the new settings.
pub fn open_again(list: Vec<Rc<Panel>>) {
    for old in list {
        let edge = Some(old.edge).filter(|edge| *edge != old.conf().edge);
        let Some(p) = show_at(&old.name, old.hovered.get(), old.near, old.focus.get(), edge) else { continue };
        p.tab.set(old.tab.get().min(p.conf().tabs.len().saturating_sub(1)));
        p.query.swap(&old.query);
        p.chosen.set(old.chosen.get());
        p.before.set(old.before.get());
        p.until.set(old.until.get());
        if old.until.get().is_some() {
            p.timer(LOOK, 100);
        }
        p.depth.set(1.0);
        p.move_to(1.0);
        p.arrive();
        p.fresh();
    }
}

fn drop_frame(shell: &Shell) {
    for one in shell.frame.take() {
        if !pretending() {
            app_bar_message(1, &mut AppBar { window: one, ..AppBar::default() });
        }
        call!(DestroyWindow, one);
    }
}

const EDGES: [&str; 4] = ["left", "top", "right", "bottom"]; // in the order of Windows

/// Makes the frame and the places at the edge that open a panel.
pub fn build(c: &Config) {
    let shell = &app().shell;
    drop_frame(shell);
    for (one, _) in shell.edges.take() {
        call!(DestroyWindow, one);
    }
    let (full, size) = (about_monitor(primary_monitor()).full, scaled(c.frame));
    if size > 0 {
        for (edge, name) in (0..).zip(EDGES) {
            if c.bar == "own" && c.position == name {
                continue;
            }
            let r = edge_of(full, name, size);
            let one = new_window("voidtile.frame", "", frame_proc, WS_POPUP, OURS, r);
            if !pretending() {
                app_bar_message(0, &mut AppBar { window: one, callback: BAR_CALLBACK, ..AppBar::default() });
                let mut data = AppBar { window: one, edge, area: r, ..AppBar::default() };
                app_bar_message(2, &mut data);
                app_bar_message(3, &mut data);
                call!(SetWindowPos, one, OVER_ALL, r.left, r.top, r.width(), r.height(), POS_NO_ACTIVATE);
            }
            call!(ShowWindow, one, SW_SHOW_NO_FOCUS);
            shell.frame.borrow_mut().push(one);
        }
        corners(c, |picture, at| {
            let place = Rect::new(at.x, at.y, at.x + picture.area.right, at.y + picture.area.bottom);
            let one = new_window("voidtile.corner", "", idle_proc, WS_POPUP, OURS | EX_LAYERED | EX_THROUGH, place);
            picture.show_in(one, at);
            call!(ShowWindow, one, SW_SHOW_NO_FOCUS);
            shell.frame.borrow_mut().push(one);
        });
    }
    for conf in c.panels.values().filter(|conf| conf.hover && conf.edge != "middle") {
        let body = place_of(c, conf, conf.edge, Rect::default(), (scaled(conf.width), scaled(conf.height).max(scaled(200))));
        let mut r = edge_of(full, conf.edge, size.max(2));
        if conf.edge == "left" || conf.edge == "right" {
            (r.top, r.bottom) = (body.top, body.bottom);
        } else {
            (r.left, r.right) = (body.left, body.right);
        }
        let one = new_window("voidtile.edge", &format!("voidtile edge {}", conf.name), edge_proc, WS_POPUP, OURS | EX_LAYERED, r);
        call!(SetLayeredWindowAttributes, one, 0, 1, 2); // it can't be seen, but it feels the mouse
        call!(ShowWindow, one, SW_SHOW_NO_FOCUS);
        shell.edges.borrow_mut().push((one, conf.name.clone()));
    }
    shell.below.set(false);
}

fn edge_of(r: Rect, name: &str, size: i32) -> Rect {
    match name {
        "left" => Rect { right: r.left + size, ..r },
        "top" => Rect { bottom: r.top + size, ..r },
        "right" => Rect { left: r.right - size, ..r },
        _ => Rect { top: r.bottom - size, ..r },
    }
}

/// Rounds off the inside of the frame.
pub fn corners(c: &Config, mut put: impl FnMut(Canvas, Point)) {
    let (shadow, curve) = (scaled(c.shadow), scaled(c.frame_round));
    let size = curve.max(shadow);
    if size < 2 {
        return;
    }
    let r = inner(c);
    if shadow > 0 {
        // between the corners
        for edge in EDGES {
            let mut at = edge_of(r, edge, shadow);
            if edge == "left" || edge == "right" {
                (at.top, at.bottom) = (at.top + size, at.bottom - size);
            } else {
                (at.left, at.right) = (at.left + size, at.right - size);
            }
            if at.is_empty() {
                continue;
            }
            let (mut strip, wide) = (Canvas::new(at.width(), at.height()), at.width());
            for (i, one) in (0..).zip(strip.bits()) {
                let (x, y) = (i % wide, i / wide);
                let away = match edge {
                    "left" => x,
                    "right" => wide - 1 - x,
                    "top" => y,
                    _ => at.height() - 1 - y,
                };
                *one = ((dusk(away as f64 + 0.5, shadow) * 255.0) as u32) << 24;
            }
            put(strip, Point { x: at.left, y: at.top });
        }
    }
    for (right, low) in [(false, false), (true, false), (false, true), (true, true)] {
        let at = Point { x: if right { r.right - size } else { r.left }, y: if low { r.bottom - size } else { r.top } };
        put(corner(size, curve, shadow, (right, low), c.frame_colour()), at);
    }
}

/// Draws what lies around a quarter of a circle.
fn corner(size: i32, curve: i32, shadow: i32, (right, low): (bool, bool), colour: u32) -> Canvas {
    let (mut c, colour, radius) = (Canvas::new(size, size), swapped(colour), curve as f64);
    for (i, one) in (0..).zip(c.bits()) {
        // How far it is from the frame. Below 0 is on it.
        let away = |n: i32, turned: bool| if turned { size as f64 - n as f64 - 0.5 } else { n as f64 + 0.5 };
        let (dx, dy) = (away(i % size, right), away(i / size, low));
        let mut distance = dx.min(dy);
        if dx < radius && dy < radius {
            distance = radius - (radius - dx).hypot(radius - dy);
        }
        let part = covered(distance) as f64 / 256.0;
        let alpha = part + (1.0 - part) * dusk(distance, shadow);
        if alpha > 0.0 {
            *one = see_through(colour, part, alpha);
        }
    }
    c
}

/// Goes behind a game or video, or comes back.
pub fn make_way(below: bool) {
    let shell = &app().shell;
    if shell.below.replace(below) == below {
        return;
    }
    let order = layer(below);
    if below {
        close_all();
    }
    let frame = shell.frame.borrow().clone();
    let edges: Vec<usize> = shell.edges.borrow().iter().map(|(one, _)| *one).collect();
    frame.into_iter().chain(edges).for_each(|one| put_after(one, order, 0));
}

/// The hindmost of our windows that lie over everything, or what means the very
/// front if there are none.
pub fn lowest() -> usize {
    if is_below() {
        return OVER_ALL;
    }
    let mut ours = app().shell.frame.borrow().clone();
    ours.extend(app().bar.borrow().as_ref().map(|bar| bar.window));
    all_windows().into_iter().rfind(|one| ours.contains(one)).unwrap_or(OVER_ALL)
}

pub fn end() {
    drop_frame(&app().shell);
}
