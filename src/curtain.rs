//! Windows lets us hide a new window only once its desktop has heard of it. By
//! then it was on the screen for a picture or two. So for that time a window of
//! our own lies over it, with live pictures of what was there before.

use crate::call;
use crate::desk::*;
use crate::layout::Rect;
use crate::slide::{drop_picture, picture_size, place_picture, register_picture, slide_proc};
use crate::taskbar::find_window;
use crate::win32::*;
use std::cell::{Cell, RefCell};

thread_local! {
    static WINDOW: Cell<usize> = const { Cell::new(0) };
    static PICTURES: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// Makes the window, so that it's there in time. It belongs to this thread.
pub fn prepare() {
    if pretending() {
        return; // an invisible desktop has no pictures
    }
    let window = new_window("voidtile.curtain", "", slide_proc, WS_POPUP, EX_TOOL | EX_TOP | EX_NO_ACTIVATE | EX_LAYERED | EX_THROUGH, Rect::default());
    if window != 0 {
        call!(SetLayeredWindowAttributes, window, 0, 255, 2);
        set_attribute(window, NO_FADING, 1);
    }
    WINDOW.set(window);
}

/// Covers a new window with what lies behind it.
pub fn draw(new: usize) {
    let (window, at, full) = (WINDOW.get(), outer_rect(new), about_monitor(monitor_of(new)).full);
    let area = Rect::new(at.left.max(full.left), at.top.max(full.top), at.right.min(full.right), at.bottom.min(full.bottom));
    let desktop = find_window("Progman");
    if window == 0 || area.is_empty() || desktop == 0 {
        return;
    }
    let (mut last, mut list) = (OVER_ALL, vec![desktop]);
    let mut under = Vec::new();
    for one in all_windows() {
        if one == new || one == window || !crate::is!(IsWindowVisible, one) || crate::is!(IsIconic, one) || cloak_of(one) != 0 {
            continue;
        }
        if extra_style_of(one) & EX_TOP != 0 {
            last = one; // it stays over this
            continue;
        }
        let r = outer_rect(one);
        let apart = r.is_empty() || r.right <= area.left || r.left >= area.right || r.bottom <= area.top || r.top >= area.bottom;
        if apart || of_windows(one) {
            continue;
        }
        if class_of(one) == "voidtile.behind" {
            return; // it makes the rest darker, and a picture can't show that
        }
        under.push(one);
        if seen_rect(one) == full || under.len() > 30 {
            break; // nothing behind it can be seen
        }
    }
    list.extend(under.into_iter().rev());
    drop_pictures();
    for one in list {
        let thumb = register_picture(window, one);
        let (size, outer) = (picture_size(thumb), outer_rect(one));
        let r = if (size.x, size.y) == (outer.width(), outer.height()) { outer } else { seen_rect(one) };
        place_picture(thumb, Rect::new(r.left - area.left, r.top - area.top, r.right - area.left, r.bottom - area.top), Rect::default(), 1.0);
        PICTURES.with_borrow_mut(|all| all.push(thumb));
    }
    call!(SetWindowPos, window, last, area.left, area.top, area.width(), area.height(), POS_NO_ACTIVATE | POS_SHOW);
}

/// Takes it away, now that the new window can't be seen any more.
pub fn lift() {
    if PICTURES.with_borrow(Vec::is_empty) {
        return;
    }
    call!(DwmFlush); // the picture with the hidden window has to be on the screen first
    call!(ShowWindow, WINDOW.get(), SW_HIDE);
    drop_pictures();
}

fn drop_pictures() {
    PICTURES.take().into_iter().for_each(drop_picture);
}
