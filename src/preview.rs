//! Puts the whole screen together in one picture. Only for tests: on their
//! invisible desktop there is nothing to see otherwise.

use crate::app::app;
use crate::canvas::*;
use crate::desk::*;
use crate::layout::{Point, Rect};
use crate::pictures::{read_file, wallpaper};
use crate::shell::{corners, inner, panels};
use crate::win32::*;

/// Lays a picture with see-through parts over another one.
fn over(c: &mut Canvas, from: &mut Canvas, at: Point) {
    let (wide, all) = (from.area.right, c.area);
    let to = c.bits();
    for (i, one) in (0..).zip(from.bits().iter()) {
        let (x, y) = (at.x + i % wide, at.y + i / wide);
        if !all.has(x, y) {
            continue;
        }
        let under = &mut to[(y * all.right + x) as usize];
        let mut rest = 255 - (one >> 24);
        rest += rest >> 7;
        let part = |mask: u32| (((*under & mask) * rest) >> 8) & mask;
        *under = (part(0xff00ff) + part(0xff00)).wrapping_add(one & 0xffffff);
    }
}

pub fn draw() {
    let (conf, full) = (app().config(), about_monitor(primary_monitor()).full);
    let mut c = Canvas::new(full.width(), full.height());
    let area = c.area;
    c.fill(area, 0x806040);
    if let Some(film) = read_file(&wallpaper(), full.width()) {
        c.smooth(&film.frames[0], area, 0.0, false);
    }
    let font = FontKey::new("Segoe UI", 14, 400).make();
    let m = &app().manager;
    for t in m.list() {
        let slot = t.slot.get();
        if t.workspace.get() == m.workspace.get() && !slot.is_empty() {
            c.curve(slot, 9.0, if t.window == in_front() { conf.active } else { conf.passive });
            c.curve(slot.shrink(1), 8.0, 0x302820);
            c.text(slot, &t.title(), font, 0xc0c0c0, TEXT_CENTRE);
        }
    }
    crate::call!(DeleteObject, font);
    let space = inner(&conf);
    if conf.frame > 0 {
        for r in
            [Rect { bottom: space.top, ..full }, Rect { top: space.bottom, ..full }, Rect { right: space.left, ..full }, Rect { left: space.right, ..full }]
        {
            c.fill(r, conf.frame_colour());
        }
        corners(&conf, |mut one, at| over(&mut c, &mut one, at));
    }
    let bar = app().bar.borrow().clone();
    if let Some(bar) = bar {
        let at = outer_rect(bar.window);
        let mut one = Canvas::new(at.width(), at.height());
        bar.draw(&mut one);
        one.bits().iter_mut().for_each(|one| *one |= 0xff000000);
        over(&mut c, &mut one, Point { x: at.left, y: at.top });
    }
    for p in panels() {
        let dim = p.conf().dim as u32 * 256 / 100;
        if dim > 0 {
            c.bits().iter_mut().for_each(|one| *one = blend(*one, 0, dim));
        }
    }
    for p in panels() {
        over(&mut c, &mut p.out.borrow_mut(), p.at.get());
    }
    let raw: Vec<u8> = c.bits().iter().flat_map(|one| one.to_le_bytes()).collect();
    let (name, before) = (beside_state(".raw"), beside_state(".raw~"));
    let _ = std::fs::write(&before, raw).and_then(|()| std::fs::rename(&before, &name));
}
