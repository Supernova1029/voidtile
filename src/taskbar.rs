//! The taskbar of Windows, and the shortcuts on the wallpaper.

use crate::layout::Rect;
use crate::tray;
use crate::win32::*;
use crate::{call, is};
use std::cell::Cell;

#[repr(C)]
#[derive(Default)]
pub struct AppBar {
    pub size: u32,
    pub window: usize,
    pub callback: u32,
    pub edge: u32,
    pub area: Rect,
    pub l: usize,
}

pub fn app_bar_message(id: u32, data: &mut AppBar) -> usize {
    thread_local! {
        static ASKING: Cell<bool> = const { Cell::new(false) };
    }
    if ASKING.replace(true) {
        return 0; // the question came to us, and it would again
    }
    data.size = size_of::<AppBar>() as u32;
    let answer = tray::aside(|| call!(SHAppBarMessage, id, data));
    ASKING.set(false);
    answer
}

/// The next window with a name, without the ones before.
pub fn find_next(inside: usize, after: usize, name: &str) -> usize {
    call!(FindWindowExW, inside, after, wide(name).as_ptr(), 0)
}

pub fn find_window(name: &str) -> usize {
    call!(FindWindowW, wide(name).as_ptr(), 0)
}

fn taskbars() -> Vec<usize> {
    let mut list: Vec<usize> = Some(tray::real_taskbar()).filter(|one| *one != 0).into_iter().collect();
    let mut other = 0;
    loop {
        other = find_next(0, other, "Shell_SecondaryTrayWnd");
        if other == 0 {
            return list;
        }
        list.push(other);
    }
}

pub fn taskbar_state() -> u32 {
    app_bar_message(4, &mut AppBar::default()) as u32
}

/// Hides the Windows taskbar. It has to hide itself first, or Windows would keep
/// the room for it.
pub fn hide_taskbar() {
    app_bar_message(10, &mut AppBar { l: 1, ..AppBar::default() });
    keep_taskbar_hidden();
}

pub fn keep_taskbar_hidden() {
    for one in taskbars() {
        if is!(IsWindowVisible, one) {
            call!(ShowWindow, one, SW_HIDE);
        }
    }
}

pub fn show_taskbar(before: u32) {
    for one in taskbars() {
        call!(ShowWindow, one, SW_SHOW_NO_FOCUS);
    }
    app_bar_message(10, &mut AppBar { l: before as usize, ..AppBar::default() });
}

/// Finds the shortcuts on the wallpaper.
pub fn icon_list() -> usize {
    let mut view = find_next(find_window("Progman"), 0, "SHELLDLL_DefView");
    let mut worker = 0;
    while view == 0 {
        // With some wallpapers they are in another window.
        worker = find_next(0, worker, "WorkerW");
        if worker == 0 {
            return 0;
        }
        view = find_next(worker, 0, "SHELLDLL_DefView");
    }
    find_next(view, 0, "SysListView32")
}

pub fn show_icons(show: bool) {
    let list = icon_list();
    if list != 0 && is!(IsWindowVisible, list) != show {
        call!(ShowWindowAsync, list, if show { SW_SHOW_NO_FOCUS } else { SW_HIDE });
    }
}
