//! A new window gets its place before anybody can see it. Programs make their
//! window first and show it a moment later, when they are ready. In between we
//! work out where it will be, and put it there.

use crate::canvas::scaled;
use crate::desk::*;
use crate::json::Json;
use crate::layout::{Point, Rect};
use crate::manager::*;
use crate::tile::*;
use crate::veil::await_window;
use crate::win32::*;
use crate::{call, is};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// A window that isn't on the screen yet.
#[derive(Clone, Copy)]
pub struct Expected {
    /// As the program made it.
    before: Placement,
    at: Rect,
    /// Where we put it, on the outside.
    sent: Rect,
}

/// What we learned about the windows of a program, so that we don't have to ask
/// the next one.
#[derive(Clone, Copy, Default)]
pub struct Habit {
    pub least: Point,
    /// How far its invisible edge goes on each side, if known.
    edge: Option<Rect>,
}

fn habit_name(t: &Tile) -> String {
    format!("{}|{}", t.exe.borrow(), class_of(t.window))
}

impl Manager {
    pub fn habit(&self, t: &Tile) -> Habit {
        self.habits.borrow().get(&habit_name(t)).copied().unwrap_or_default()
    }

    /// Is called when a window was made. It may never be shown: many programs
    /// have some that nobody sees. For those it changes nothing.
    pub fn expect(&self, window: usize) {
        if !self.ready.get()
            || self.paused.get()
            || self.dragging.get()
            || self.skip.borrow().contains(&window)
            || self.find(window).is_some()
            || self.expected.borrow().contains_key(&window)
        {
            return;
        }
        let style = style_of(window);
        if style & WS_CAPTION != WS_CAPTION || style & 0x20000000 != 0 || !shaped(window) || of_windows(window) {
            return; // or it starts minimized
        }
        if is!(IsWindowVisible, window) && !hidden_by_system(window) {
            return; // too late
        }
        let title = text_of(window);
        if !title.starts_with(&self.only) {
            return;
        }
        let (c, process) = (self.config(), process_of(window));
        let exe = program_in(window, process);
        let how = c.treat(&exe, &title);
        if how == "guest" {
            self.awaited.borrow_mut().insert(window); // nobody should see it before its panel does
            await_window(window, Rect::default());
        }
        if !how.is_empty() {
            return;
        }
        let workspace = if self.special.get() != 0 { self.special.get() } else { self.workspace.get() };
        let home = self.home(&exe, &title);
        if home != 0 && home != workspace {
            // Nobody should see it before it goes there.
            self.awaited.borrow_mut().insert(window);
            await_window(window, Rect::default());
            return;
        }
        if self.covered(0) {
            return;
        }
        if self.slide.borrow().is_some() {
            self.awaited.borrow_mut().insert(window); // its place isn't known yet
            await_window(window, Rect::default());
            return;
        }
        let t = Tile { window, process, exe: exe.into(), title: RefCell::new(title.into()), ..Tile::default() };
        t.workspace.set(workspace);
        t.monitor.set(monitor_of(window));
        t.used.set(self.uses.get() + 1);
        let known = self.habit(&t);
        t.least.set(known.least);
        if known.least == Point::default() {
            t.least.set(Point { x: scaled(c.least_wide), y: scaled(c.least_high) });
            // it is too busy now to be asked
        }
        let t = Rc::new(t);
        let mut slot = self.guess(&t);
        if slot.is_empty() {
            return;
        }
        if style & 0x01000000 != 0 {
            self.awaited.borrow_mut().insert(window);
            await_window(window, Rect::default()); // maximized, so it can't be moved before it shows
            return;
        }
        let how = c.move_of("windowsIn");
        if how.ms > 0 && !crate::curtain::has_entrances() {
            slot = how.start(slot);
        }
        let edge = known.edge.unwrap_or(Rect::new(scaled(7), 0, scaled(7), scaled(7))); // as Windows makes it
        let sent = Rect::new(slot.left - edge.left, slot.top - edge.top, slot.right + edge.right, slot.bottom + edge.bottom);
        let before = Placement { show: 1, ..placement_of(window) };
        self.expected.borrow_mut().insert(window, Expected { before, at: outer_rect(window), sent });
        self.awaited.borrow_mut().insert(window);
        self.gave(&t, sent);
        await_window(window, sent);
        call!(SetWindowPos, window, 0, sent.left, sent.top, sent.width(), sent.height(), POS_NO_ORDER | POS_NO_ACTIVATE | POS_ASYNC);
    }

    /// Gives the place that a window would get if it came now. Nothing changes.
    fn guess(&self, t: &Rc<Tile>) -> Rect {
        let key = key_of(t);
        let mut all = self.list();
        all.retain(|t| key_of(t) == key && self.takes_part(t));
        all.push(t.clone());
        let area = self.area_for(key, all.len());
        if area.is_empty() {
            return Rect::default();
        }
        let tree = self.trees.borrow().get(&key).cloned();
        let tried = self.tried.borrow().get(&key).cloned();
        let near = self.near.borrow().get(&key).copied();
        let screen = self.screen(key);
        self.change_screen(key, |s| s.focus = t.window);
        let slot = self.slots(&all, area, key).get(&t.window).copied().unwrap_or_default();
        self.change_screen(key, |s| *s = screen);
        restore(&self.trees, key, tree);
        restore(&self.tried, key, tried);
        restore(&self.near, key, near);
        slot
    }

    /// Gives what a window was like before we put it somewhere, now that it is on
    /// the screen.
    pub fn origin(&self, window: usize) -> Option<(Placement, Rect)> {
        let one = self.expected.borrow_mut().remove(&window)?;
        (outer_rect(window) == one.sent).then_some((one.before, one.at)) // or it has chosen another place since
    }

    /// Gives a window a size of its own, for when it is no longer tiled. What it
    /// had can be nonsense: some programs begin as a strip, and only then think of
    /// their size. Others begin with the size of their last window, and that was a
    /// place of ours. And one that hangs over the edge of the screen moves inside.
    /// No others are changed.
    pub fn natural(&self, t: &Tile, before: &mut Placement, at: &mut Rect) {
        if before.show != 1 || t.floating.get() {
            return;
        }
        let (c, name) = (self.config(), habit_name(t));
        let screen = about_monitor(monitor_of(t.window));
        let work = screen.work;
        let mut odd = at.width() < scaled(c.least_wide) || at.height() < scaled(c.least_high);
        // Programs save the size that we gave them. Some, such as Notepad, open a bit
        // further along each time, so only the size counts.
        let size = |r: &Rect| (r.width(), r.height());
        odd |= self.given.borrow().get(&name).is_some_and(|list| list.iter().any(|one| size(one) == size(at)));
        if name.ends_with("|CabinetWClass") {
            // Folders may remember a place from long ago.
            odd |= at.width() < work.width() / 2 || at.height() < work.height() / 2;
        }
        if odd {
            let (wide, high) = (work.width() * 7 / 10, work.height() * 3 / 4);
            let off = scaled(24) * (self.odd.get() % 4);
            let (x, y) = (work.left + (work.width() - wide) / 2 + off, work.top + (work.height() - high) / 2 + off);
            self.odd.set(self.odd.get() + 1);
            *at = Rect::new(x, y, x + wide, y + high);
        } else {
            let inside = at.within(work.shrink(-scaled(8))); // with the invisible edges
            if inside == *at {
                return;
            }
            *at = inside;
        }
        // These count from where the taskbar of Windows ends.
        let (left, top) = (work.left - screen.full.left, work.top - screen.full.top);
        before.normal = Rect::new(at.left - left, at.top - top, at.right - left, at.bottom - top);
    }

    /// The places are kept for the next time, because programs keep them too.
    pub fn read_given(&self) {
        let Some(Json::Object(all)) = std::fs::read_to_string(beside_state(".places")).ok().and_then(|text| Json::read(&text)) else { return };
        let mut given = self.given.borrow_mut();
        for (name, list) in all {
            given.entry(name).or_default().extend(list.list().iter().map(|one| {
                let [left, top, right, bottom] = one.numbers();
                Rect::new(left, top, right, bottom)
            }));
        }
    }

    pub fn keep_given(&self) {
        let one = |r: &Rect| Json::of_numbers(&[r.left, r.top, r.right, r.bottom]);
        let all = self.given.borrow().iter().map(|(name, list)| (name.clone(), Json::List(list.iter().map(one).collect()))).collect();
        let _ = std::fs::write(beside_state(".places"), Json::Object(all).write());
    }

    /// Writes down where we put the windows of a program.
    pub fn gave(&self, t: &Tile, place: Rect) {
        let mut given = self.given.borrow_mut();
        let list = given.entry(habit_name(t)).or_default();
        list.retain(|one| *one != place); // the latest ones are at the end
        if list.len() > 30 {
            list.remove(0);
        }
        list.push(place);
    }

    /// Remembers what the windows of a program are like.
    pub fn learn(&self, t: &Tile) {
        let (outer, seen) = (outer_rect(t.window), seen_rect(t.window));
        let edge = Rect::new(seen.left - outer.left, seen.top - outer.top, outer.right - seen.right, outer.bottom - seen.bottom);
        let sides = [edge.left, edge.top, edge.right, edge.bottom];
        // Otherwise it was measured at different moments.
        let right = outer != seen && sides.iter().all(|side| (0..=scaled(40)).contains(side));
        self.habits.borrow_mut().insert(habit_name(t), Habit { least: t.least.get(), edge: right.then_some(edge) });
    }
}

fn restore<T>(all: &RefCell<BTreeMap<Key, T>>, key: Key, one: Option<T>) {
    match one {
        Some(one) => all.borrow_mut().insert(key, one),
        None => all.borrow_mut().remove(&key),
    };
}
