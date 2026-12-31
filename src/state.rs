//! What is needed to put the desktop back as it was. It is on disk while the
//! program runs, so that it can be used after a crash too.

use crate::desk::*;
use crate::json::{save, Json};
use crate::layout::{Point, Rect};
use crate::taskbar::*;
use crate::veil::cloak;
use crate::win32::*;
use crate::{call, is};
use std::thread::sleep;
use std::time::Duration;

#[derive(Default)]
pub struct Saved {
    pub process: u32,
    /// The Windows taskbar was hidden, was set like this before, and left this
    /// room for windows.
    pub hidden: bool,
    pub taskbar: u32,
    pub room: Rect,
    /// The shortcuts on the wallpaper were hidden.
    pub icons: bool,
    pub windows: Vec<SavedWindow>,
    /// Hidden until they are in their place.
    pub veiled: Vec<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SavedWindow {
    pub window: usize,
    pub process: u32,
    pub place: Placement,
    /// We hid or minimized it.
    pub away: bool,
    /// We put it over all others.
    pub top: bool,
    /// Where it really was, if it was a normal window.
    pub at: Rect,
}

fn numbers(r: Rect) -> Json {
    Json::of_numbers(&[r.left, r.top, r.right, r.bottom])
}

fn rect(from: &Json) -> Rect {
    let [left, top, right, bottom] = from.numbers();
    Rect::new(left, top, right, bottom)
}

fn point(from: &Json) -> Point {
    let [x, y] = from.numbers();
    Point { x, y }
}

impl Saved {
    pub fn write(&self) {
        let number = |n: u32| Json::Whole(n as i64);
        let windows = self.windows.iter().map(|one| {
            let p = one.place;
            let place = Json::object([
                ("Size", number(p.size)),
                ("Flags", number(p.flags)),
                ("Show", number(p.show)),
                ("Min", Json::of_numbers(&[p.min.x, p.min.y])),
                ("Max", Json::of_numbers(&[p.max.x, p.max.y])),
                ("Normal", numbers(p.normal)),
            ]);
            Json::object([
                ("Window", Json::Whole(one.window as i64)),
                ("Process", number(one.process)),
                ("Place", place),
                ("Away", Json::Bool(one.away)),
                ("Top", Json::Bool(one.top)),
                ("At", numbers(one.at)),
            ])
        });
        let all = Json::object([
            ("Process", number(self.process)),
            ("Hidden", Json::Bool(self.hidden)),
            ("Taskbar", number(self.taskbar)),
            ("Room", numbers(self.room)),
            ("Icons", Json::Bool(self.icons)),
            ("Windows", Json::List(windows.collect())),
            ("Veiled", Json::List(self.veiled.iter().map(|one| Json::Whole(*one as i64)).collect())),
        ]);
        let name = state_file();
        if !save(&name, &all.write()) {
            let _ = name.parent().map(std::fs::create_dir_all);
            save(&name, &all.write());
        }
    }

    pub fn read() -> Option<Saved> {
        let all = Json::read(&std::fs::read_to_string(state_file()).ok()?)?;
        let windows = all.get("Windows").list().iter().map(|one| {
            let p = one.get("Place");
            let place = Placement {
                size: p.get("Size").whole() as u32,
                flags: p.get("Flags").whole() as u32,
                show: p.get("Show").whole() as u32,
                min: point(p.get("Min")),
                max: point(p.get("Max")),
                normal: rect(p.get("Normal")),
            };
            SavedWindow {
                window: one.get("Window").whole() as usize,
                process: one.get("Process").whole() as u32,
                place,
                away: one.get("Away").is_true(),
                top: one.get("Top").is_true(),
                at: rect(one.get("At")),
            }
        });
        Some(Saved {
            process: all.get("Process").whole() as u32,
            hidden: all.get("Hidden").is_true(),
            taskbar: all.get("Taskbar").whole() as u32,
            room: rect(all.get("Room")),
            icons: all.get("Icons").is_true(),
            windows: windows.collect(),
            veiled: all.get("Veiled").list().iter().map(|one| one.whole() as usize).collect(),
        })
    }
}

/// Restores the taskbar and all windows, and forgets about them.
pub fn put_back() {
    let Some(s) = Saved::read() else { return };
    if s.hidden {
        show_taskbar(s.taskbar);
        // When it is back, Windows moves some windows by itself. So wait for
        // that, or they would end up a bit beside their old place.
        for _ in 0..30 {
            sleep(Duration::from_millis(50));
            if about_monitor(primary_monitor()).work == s.room {
                break;
            }
        }
        sleep(Duration::from_millis(200));
    }
    if s.icons {
        show_icons(true);
    }
    for window in s.veiled {
        if is!(IsWindow, window) && hidden_by_system(window) {
            let _ = cloak(window, false).recv_timeout(Duration::from_secs(5));
        }
    }
    for one in s.windows {
        // The number may belong to another window by now.
        if is!(IsWindow, one.window) && process_of(one.window) == one.process {
            put_window_back(&one);
        }
    }
    let _ = std::fs::remove_file(state_file());
}

fn put_window_back(one: &SavedWindow) {
    let window = one.window;
    plain(window);
    if one.top {
        put_after(window, NOT_OVER_ALL, POS_ASYNC);
    }
    if is!(IsIconic, window) && !one.away {
        return;
    }
    if full_screen(window) && style_of(window) & WS_CAPTION != WS_CAPTION {
        if one.away {
            call!(ShowWindow, window, SW_SHOW_AS_IS); // a game stays as large as it is
        }
        return;
    }
    let mut place = one.place;
    let visible = one.away || is!(IsWindowVisible, window);
    if !visible {
        place.show = SW_HIDE; // its program hid it, so leave it hidden
    }
    call!(SetWindowPlacement, window, &place);
    // Windows moves a window that was partly outside of the screen.
    let r = one.at;
    if !r.is_empty() && outer_rect(window) != r {
        call!(SetWindowPos, window, 0, r.left, r.top, r.width(), r.height(), POS_NO_ORDER | POS_NO_ACTIVATE);
    }
    if visible && !is!(IsWindowVisible, window) {
        // The first window that a program shows can be hidden by the way the
        // program itself was started.
        call!(ShowWindow, window, SW_SHOW_NO_FOCUS);
    }
}
