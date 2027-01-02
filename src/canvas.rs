//! Draws to memory first and then to a window at once, so that nothing flickers.
//! The smooth shapes are drawn right into the memory of the picture: GDI has no
//! smooth edges, and the parts of Windows that do would cost megabytes.

use crate::call;
use crate::layout::{Point, Rect};
use crate::win32::*;
use crate::words::swapped;
use std::f64::consts::TAU;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

/// How large everything is, in percent. It comes from the settings.
pub static ZOOM: AtomicI32 = AtomicI32::new(100);

/// Draws text without the coloured edges that Windows gives it.
pub static GREY_TEXT: AtomicBool = AtomicBool::new(false);

pub fn dots() -> i32 {
    (call!(GetDpiForSystem) as i32 * ZOOM.load(Ordering::Relaxed) + 50) / 100
}

/// Turns a size from the settings into pixels of this screen.
pub fn scaled(n: i32) -> i32 {
    n * dots() / 96
}

// One line, in the middle of the height, cut off with ...
pub const TEXT_LEFT: u32 = 0x8824;
pub const TEXT_CENTRE: u32 = 0x8825;
pub const TEXT_RIGHT: u32 = 0x8826;

#[repr(C)]
#[derive(Default)]
struct BitmapInfo {
    size: u32,
    wide: i32,
    high: i32,
    planes: u16,
    bits: u16,
    rest: [u32; 6],
    colours: u32,
}

impl BitmapInfo {
    fn new(wide: i32, high: i32) -> BitmapInfo {
        BitmapInfo { size: 40, wide, high: -high, planes: 1, bits: 32, ..BitmapInfo::default() }
    }
}

/// What Windows tells about the part of a window to paint.
#[repr(C)]
#[derive(Default)]
struct PaintInfo {
    dc: usize,
    erase: i32,
    area: Rect,
    rest: [i32; 2],
    filler: [u32; 8],
}

pub struct Canvas {
    pub dc: usize,
    bitmap: usize,
    old: usize,
    pub area: Rect,
    /// The picture itself, or nothing if Windows had no memory for it.
    raw: *mut u32,
    /// Text goes to the screen by way of another picture, see `ink`.
    inked: bool,
}

impl Drop for Canvas {
    fn drop(&mut self) {
        call!(SelectObject, self.dc, self.old);
        call!(DeleteObject, self.bitmap);
        call!(DeleteDC, self.dc);
    }
}

/// Paints a window, as it asked for.
pub fn paint(window: usize, draw: impl FnOnce(&mut Canvas)) {
    let mut info = PaintInfo::default();
    let screen = call!(BeginPaint, window, &mut info);
    let mut area = Rect::default();
    call!(GetClientRect, window, &mut area);
    let mut c = Canvas::new(area.right, area.bottom);
    draw(&mut c);
    call!(BitBlt, screen, 0, 0, area.right, area.bottom, c.dc, 0, 0, 0x00CC0020);
    drop(c);
    call!(EndPaint, window, &info);
}

/// Puts one colour over another, part of 256.
pub fn blend(under: u32, over: u32, part: u32) -> u32 {
    if part >= 256 {
        return over;
    }
    let rest = 256 - part;
    let mix = |mask: u32| ((under & mask).wrapping_mul(rest).wrapping_add((over & mask).wrapping_mul(part))) >> 8 & mask;
    mix(0xff00ff) | mix(0xff00)
}

/// Turns the distance to an edge into how much of a pixel is inside.
pub fn covered(distance: f64) -> u32 {
    if distance <= -0.5 {
        256
    } else if distance >= 0.5 {
        0
    } else {
        ((0.5 - distance) * 256.0) as u32
    }
}

/// How far a pixel is in the corner of a box, in one direction.
fn inward(from: i32, to: i32, radius: f64, at: i32) -> f64 {
    (from as f64 + radius - at as f64 - 0.5).max(at as f64 + 0.5 - to as f64 + radius)
}

/// Puts a colour that is already multiplied by how solid it is over another.
fn lay(under: u32, one: u32, part: u32) -> u32 {
    let mut alpha = one >> 24;
    alpha += alpha >> 7;
    let rest = 256 - ((alpha * part) >> 8);
    let mix = |mask: u32| ((under & mask).wrapping_mul(rest).wrapping_add((one & mask).wrapping_mul(part))) >> 8 & mask;
    mix(0xff00ff) | mix(0xff00)
}

impl Canvas {
    /// Makes a picture in memory.
    pub fn new(wide: i32, high: i32) -> Canvas {
        let area = Rect::new(0, 0, wide.max(1), high.max(1));
        let dc = call!(CreateCompatibleDC, 0);
        let mut raw: *mut u32 = std::ptr::null_mut();
        let bitmap = call!(CreateDIBSection, dc, &BitmapInfo::new(area.right, area.bottom), 0, &mut raw, 0, 0);
        let old = call!(SelectObject, dc, bitmap);
        call!(SetBkMode, dc, 1);
        Canvas { dc, bitmap, old, area, raw, inked: false }
    }

    /// Takes a picture of a part of the screen.
    pub fn photo(part: Rect) -> Canvas {
        let c = Canvas::new(part.width(), part.height());
        let screen = call!(GetDC, 0);
        call!(BitBlt, c.dc, 0, 0, c.area.right, c.area.bottom, screen, part.left, part.top, 0x00CC0020);
        call!(ReleaseDC, 0, screen);
        c
    }

    /// Makes this what a window shows, also while it is hidden.
    pub fn fill_window(&self, window: usize, at: Point) {
        let (size, zero) = (Point { x: self.area.right, y: self.area.bottom }, Point::default());
        call!(UpdateLayeredWindow, window, 0, &at, &size, self.dc, &zero, 0, 0, 4);
    }

    pub fn is_ready(&self) -> bool {
        !self.raw.is_null()
    }

    /// All pixels, row by row. It is empty if Windows had no memory.
    pub fn bits(&mut self) -> &mut [u32] {
        call!(GdiFlush); // so that Windows is done with it
        self.pixels()
    }

    fn pixels(&mut self) -> &mut [u32] {
        if self.raw.is_null() {
            return &mut [];
        }
        // SAFETY: Windows made the picture with exactly this size, it stays there
        // until this is dropped, and nobody else has it.
        unsafe { std::slice::from_raw_parts_mut(self.raw, self.area.right as usize * self.area.bottom as usize) }
    }

    pub fn row(&mut self, y: i32) -> &mut [u32] {
        let wide = self.area.right as usize;
        &mut self.pixels()[y as usize * wide..(y as usize + 1) * wide]
    }

    pub fn clip(&self, r: Rect) -> Rect {
        Rect::new(r.left.max(0), r.top.max(0), r.right.min(self.area.right), r.bottom.min(self.area.bottom))
    }

    /// Goes through the rows of a part of the picture, from its left to its right.
    pub fn each_row(&mut self, r: Rect, mut draw: impl FnMut(i32, &mut [u32])) {
        let r = self.clip(r);
        if r.is_empty() || self.raw.is_null() {
            return;
        }
        call!(GdiFlush);
        for y in r.top..r.bottom {
            draw(y, &mut self.row(y)[r.left as usize..r.right as usize]);
        }
    }

    pub fn fill(&mut self, r: Rect, colour: u32) {
        let colour = swapped(colour);
        self.each_row(r, |_, row| row.fill(colour));
    }

    /// Fills a rectangle with round corners.
    pub fn curve(&mut self, r: Rect, radius: f64, colour: u32) {
        let radius = radius.min(r.width() as f64 / 2.0).min(r.height() as f64 / 2.0);
        if radius < 1.0 {
            self.fill(r, colour);
            return;
        }
        let (colour, left) = (swapped(colour), r.left.max(0));
        self.each_row(r, |y, row| {
            let dy = inward(r.top, r.bottom, radius, y);
            if dy <= 0.0 {
                row.fill(colour);
                return;
            }
            for (x, one) in (left..).zip(row) {
                let dx = inward(r.left, r.right, radius, x);
                let part = if dx <= 0.0 { 256 } else { covered(dx.hypot(dy) - radius) };
                if part > 0 {
                    *one = blend(*one, colour, part);
                }
            }
        });
    }

    pub fn round(&mut self, r: Rect, corner: i32, colour: u32) {
        self.curve(r, corner as f64 / 2.0, colour);
    }

    /// Draws a part of a circle with round ends. Angles go with the clock, from
    /// the top, in turns.
    pub fn ring(&mut self, at: (f64, f64), radius: f64, thick: f64, from: f64, turns: f64, colour: u32) {
        if turns <= 0.0 {
            return;
        }
        let ((x, y), colour) = (at, swapped(colour));
        let end = |turn: f64| (x + radius * (turn * TAU).sin(), y - radius * (turn * TAU).cos());
        let ((x1, y1), (x2, y2)) = (end(from), end(from + turns));
        let far = (radius + thick / 2.0 + 2.0) as i32;
        let (cx, cy) = (x as i32, y as i32);
        let r = Rect::new(cx - far, cy - far, cx + far + 1, cy + far + 1);
        let left = r.left.max(0);
        self.each_row(r, |py, row| {
            for (px, one) in (left..).zip(row) {
                let (dx, dy) = (px as f64 + 0.5 - x, py as f64 + 0.5 - y);
                let mut away = (dx.hypot(dy) - radius).abs() - thick / 2.0;
                if away > 0.5 {
                    continue;
                }
                let turn = dx.atan2(-dy) / TAU - from;
                if turn - turn.floor() > turns {
                    away = (dx + x - x1).hypot(dy + y - y1).min((dx + x - x2).hypot(dy + y - y2)) - thick / 2.0;
                }
                let part = covered(away);
                if part > 0 {
                    *one = blend(*one, colour, part);
                }
            }
        });
    }

    pub fn text(&mut self, mut r: Rect, text: &str, font: usize, colour: u32, how: u32) {
        if GREY_TEXT.load(Ordering::Relaxed) && self.is_ready() && !self.inked && !r.is_empty() {
            self.ink(r, colour, |on| on.text(on.area, text, font, 0xffffff, how));
            return;
        }
        let old = call!(SelectObject, self.dc, font);
        call!(SetTextColor, self.dc, colour);
        let list = wide(text);
        call!(DrawTextW, self.dc, list.as_ptr(), list.len() - 1, &mut r, how);
        call!(SelectObject, self.dc, old);
    }

    /// Writes from top to bottom.
    pub fn turned(&mut self, x: i32, y: i32, text: &str, font: usize, colour: u32) {
        if GREY_TEXT.load(Ordering::Relaxed) && self.is_ready() && !self.inked {
            let high = scaled(60);
            let r = Rect::new(x - high, y, x, self.area.bottom.min(y + self.width(text, font) + high));
            self.ink(r, colour, |on| on.turned(on.area.right, 0, text, font, 0xffffff));
            return;
        }
        let old = call!(SelectObject, self.dc, font);
        call!(SetTextColor, self.dc, colour);
        let list = wide(text);
        call!(TextOutW, self.dc, x, y, list.as_ptr(), list.len() - 1);
        call!(SelectObject, self.dc, old);
    }

    /// Draws text by hand, first in white on black. Windows makes dark text on
    /// something light thinner than the other way around, and this way both are
    /// the same.
    fn ink(&mut self, r: Rect, colour: u32, draw: impl FnOnce(&mut Canvas)) {
        let mut on = Canvas::new(r.width(), r.height());
        if !on.is_ready() {
            return;
        }
        on.inked = true; // so that this doesn't call itself
        draw(&mut on);
        let dark = (colour >> 8 & 0xff) < 110;
        let (colour, skip) = (swapped(colour), (r.left.max(0) - r.left) as usize);
        self.each_row(r, |y, row| {
            if y - r.top >= on.area.bottom {
                return;
            }
            for (one, from) in row.iter_mut().zip(&on.row(y - r.top)[skip..]) {
                let mut n = from & 0xff;
                if n > 0 {
                    if dark {
                        n = (n * n / 255 + 2 * n) / 3; // a little of that difference looks right
                    }
                    *one = blend(*one, colour, n + (n >> 7));
                }
            }
        });
    }

    pub fn width(&self, text: &str, font: usize) -> i32 {
        let old = call!(SelectObject, self.dc, font);
        let (list, mut size) = (wide(text), Point::default());
        call!(GetTextExtentPoint32W, self.dc, list.as_ptr(), list.len() - 1, &mut size);
        call!(SelectObject, self.dc, old);
        size.x
    }

    pub fn icon(&mut self, icon: usize, x: i32, y: i32, size: i32) {
        call!(DrawIconEx, self.dc, x, y, icon, size, size, 0, 0, 3);
    }

    /// Draws an image so that it fills a place, with round corners.
    pub fn picture(&mut self, i: &Image, r: Rect, radius: f64) {
        if r.is_empty() {
            return;
        }
        let (wide, high) = (i.wide as f64, i.high as f64);
        let scale = (wide / r.width() as f64).min(high / r.height() as f64);
        let (left, top) = ((wide - scale * r.width() as f64) / 2.0, (high - scale * r.height() as f64) / 2.0);
        let first = r.left.max(0);
        self.each_row(r, |y, row| {
            let sy = ((top + ((y - r.top) as f64 + 0.5) * scale) as i32).min(i.high - 1);
            let from = &i.bits[(sy * i.wide) as usize..];
            let dy = inward(r.top, r.bottom, radius, y);
            for (x, under) in (first..).zip(row) {
                let one = from[((left + ((x - r.left) as f64 + 0.5) * scale) as i32).min(i.wide - 1) as usize];
                let part = corner_part(r, radius, x, dy);
                if one >> 24 != 0 && part != 0 {
                    *under = lay(*under, one, part);
                }
            }
        });
    }

    /// Draws an image in a circle or a round box, and mixes the pixels next to
    /// each other when it has another size. With `whole` all of it can be seen,
    /// and there may be room beside it.
    pub fn smooth(&mut self, i: &Image, r: Rect, radius: f64, whole: bool) {
        if r.is_empty() {
            return;
        }
        let (across, down) = (i.wide as f64 / r.width() as f64, i.high as f64 / r.height() as f64);
        let scale = if whole { across.max(down) } else { across.min(down) };
        let (left, top) = ((i.wide as f64 - scale * r.width() as f64) / 2.0, (i.high as f64 - scale * r.height() as f64) / 2.0);
        let at = |x: i32, y: i32| {
            if whole && (x < 0 || y < 0 || x >= i.wide || y >= i.high) {
                return 0;
            }
            i.bits[(y.clamp(0, i.high - 1) * i.wide + x.clamp(0, i.wide - 1)) as usize]
        };
        let mix = |a: u32, b: u32, part: u32| {
            let rest = 256 - part;
            let two = |a: u32, b: u32| (a & 0xff00ff).wrapping_mul(rest).wrapping_add((b & 0xff00ff).wrapping_mul(part));
            two(a, b) >> 8 & 0xff00ff | two(a >> 8, b >> 8) & 0xff00ff00
        };
        let first = r.left.max(0);
        self.each_row(r, |y, row| {
            let fy = top + ((y - r.top) as f64 + 0.5) * scale - 0.5;
            let (ny, py) = (fy.floor() as i32, ((fy - fy.floor()) * 256.0) as u32);
            let dy = inward(r.top, r.bottom, radius, y);
            for (x, under) in (first..).zip(row) {
                let part = corner_part(r, radius, x, dy);
                if part == 0 {
                    continue;
                }
                let fx = left + ((x - r.left) as f64 + 0.5) * scale - 0.5;
                let (nx, px) = (fx.floor() as i32, ((fx - fx.floor()) * 256.0) as u32);
                let one = mix(mix(at(nx, ny), at(nx + 1, ny), px), mix(at(nx, ny + 1), at(nx + 1, ny + 1), px), py);
                if one >> 24 != 0 {
                    *under = lay(*under, one, part);
                }
            }
        });
    }

    /// Shows the picture in a window that can be seen through.
    pub fn show_in(&self, window: usize, at: Point) {
        let (size, zero, mode) = (Point { x: self.area.right, y: self.area.bottom }, Point::default(), 0x01ff0000u32);
        call!(UpdateLayeredWindow, window, 0, &at, &size, self.dc, &zero, 0, &mode, 2);
    }
}

fn corner_part(r: Rect, radius: f64, x: i32, dy: f64) -> u32 {
    if radius > 0.0 && dy > 0.0 {
        let dx = inward(r.left, r.right, radius, x);
        if dx > 0.0 {
            return covered(dx.hypot(dy) - radius);
        }
    }
    256
}

/// A small picture with see-through parts, ready to draw.
pub struct Image {
    pub wide: i32,
    pub high: i32,
    pub bits: Vec<u32>,
}

/// Takes a bitmap of Windows over, and deletes it.
pub fn read_image(bitmap: usize) -> Option<Image> {
    #[repr(C)]
    #[derive(Default)]
    struct About {
        kind: i32,
        wide: i32,
        high: i32,
        bytes: i32,
        planes: u16,
        bits: u16,
        at: usize,
    }
    let mut about = About::default();
    let known = call!(GetObjectW, bitmap, size_of::<About>(), &mut about) as u32 != 0;
    let sizes = 1..=4096;
    let image = (known && sizes.contains(&about.wide) && sizes.contains(&about.high)).then(|| {
        let mut i = Image { wide: about.wide, high: about.high, bits: vec![0; about.wide as usize * about.high as usize] };
        let dc = call!(CreateCompatibleDC, 0);
        call!(GetDIBits, dc, bitmap, 0, i.high, i.bits.as_mut_ptr(), &mut BitmapInfo::new(i.wide, i.high), 0);
        call!(DeleteDC, dc);
        if i.bits.iter().all(|one| one >> 24 == 0) {
            i.bits.iter_mut().for_each(|one| *one |= 0xff000000); // it has nothing see-through
        }
        i
    });
    call!(DeleteObject, bitmap);
    image
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct FontKey {
    pub name: String,
    pub size: i32,
    pub weight: i32,
    pub turned: bool,
    pub signs: bool,
}

impl FontKey {
    pub fn new(name: &str, size: i32, weight: i32) -> FontKey {
        FontKey { name: name.to_string(), size, weight, turned: false, signs: false }
    }

    pub fn make(&self) -> usize {
        let angle = if self.turned { 2700 } else { 0 };
        let smooth = if self.signs || GREY_TEXT.load(Ordering::Relaxed) { 4 } else { 5 };
        let name = if self.signs && self.name.is_empty() { "Segoe Fluent Icons" } else { &self.name };
        call!(CreateFontW, -self.size * dots() / 72, 0, angle, angle, self.weight, 0, 0, 0, 1, 0, 0, smooth, 0, wide(name).as_ptr())
    }
}
