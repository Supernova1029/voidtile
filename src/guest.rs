//! A panel can have a real program in it. Its window goes where the panel is,
//! over it, so the two look like one. While the panel moves, Windows shows a live
//! picture of the window, and the window itself is hidden in the same way as a new
//! one is, see veil. So it never has to hurry, and it stays as it is meanwhile.

use crate::app::{app, EVENT_FRONT, EVENT_MINIMIZE};
use crate::canvas::paint;
use crate::desk::*;
use crate::item::Item;
use crate::layout::Rect;
use crate::manager::placement_of;
use crate::panel::{Panel, GUEST};
use crate::slide::{drop_picture, picture_size, place_picture, register_picture};
use crate::spaces::rounded;
use crate::tile::*;
use crate::veil::{cloak, is_veiled, set_veiled, unstow};
use crate::win32::*;
use crate::{call, is, shell};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::thread::sleep;
use std::time::Duration;

#[derive(Default)]
pub struct Guests {
    list: RefCell<Vec<Rc<Guest>>>,
    /// What shows their pictures, for each panel.
    stages: RefCell<BTreeMap<String, Stage>>,
    /// When each program was started for its panel.
    called: RefCell<BTreeMap<String, Moment>>,
    /// When the last panel with one was closed.
    closed: Moment,
    /// When a panel with one was opened.
    opened: Moment,
}

/// A program that belongs in a panel.
struct Guest {
    tile: Rc<Tile>,
    /// Its item.
    item: String,
    came: Moment,
    /// It can be seen itself, and not only its picture.
    out: Cell<bool>,
    landed: Moment,
    /// Whether Windows shows it again by now.
    answer: RefCell<Option<Receiver<bool>>>,
    /// Since when the panel stands still.
    still: Moment,
    asked: Moment,
}

struct Stage {
    window: usize,
    thumb: usize,
}

thread_local! {
    static BACK: Cell<u32> = const { Cell::new(0) };
}

extern "system" fn stage_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    if id == WM_PAINT {
        paint(window, |c| c.fill(c.area, BACK.get()));
        return 0;
    }
    otherwise(window, id, w, l)
}

impl Stage {
    fn new(back: u32, guest: usize) -> Stage {
        BACK.set(back);
        let extra = EX_TOOL | EX_TOP | EX_NO_ACTIVATE | EX_LAYERED | EX_THROUGH;
        let window = new_window("voidtile.stage", "", stage_proc, WS_POPUP, extra, Rect::default());
        call!(SetLayeredWindowAttributes, window, 0, 255, 2);
        set_attribute(window, NO_FADING, 1);
        let thumb = if pretending() { 0 } else { register_picture(window, guest) };
        Stage { window, thumb }
    }

    fn drop(self) {
        drop_picture(self.thumb);
        call!(DestroyWindow, self.window);
    }
}

fn guests() -> &'static Guests {
    &app().guests
}

fn all() -> Vec<Rc<Guest>> {
    guests().list.borrow().clone()
}

fn of_item(name: &str) -> Option<Rc<Guest>> {
    all().into_iter().find(|g| g.item == name)
}

fn of_window(window: usize) -> Option<Rc<Guest>> {
    all().into_iter().find(|g| g.tile.window == window)
}

fn stage_of(p: &Panel) -> Option<usize> {
    guests().stages.borrow().get(&p.name).map(|one| one.window)
}

fn drop_stage(panel: &str) {
    let stage = guests().stages.borrow_mut().remove(panel);
    if let Some(stage) = stage {
        stage.drop();
    }
}

/// Tells whether the first window lies over the second.
fn above(one: usize, other: usize) -> bool {
    all_windows().into_iter().find(|window| *window == one || *window == other) == Some(one)
}

fn hide(g: &Guest) {
    g.out.set(false);
    g.still.set(None);
    g.answer.replace(None);
    set_veiled(g.tile.window, true);
    app().manager.save(); // before it happens, for the helper
    if g.tile.is_iconic() && !pretending() {
        unfold(g.tile.window);
    } else {
        let _ = cloak(g.tile.window, true);
    }
}

/// Hides a minimized window too, but not as it is: the desktop of Windows would
/// remember that, and minimize it again as soon as it is shown. And it has no
/// picture. So it comes back behind all others first.
fn unfold(window: usize) {
    beside(move || {
        if cloak_of(window) != 0 {
            let _ = cloak(window, false).recv_timeout(Duration::from_millis(500));
            set_veiled(window, true);
        }
        put_after(window, 1, 0);
        call!(SetWindowPlacement, window, &Placement { show: SW_SHOW_NO_FOCUS, ..placement_of(window) });
        sleep(Duration::from_millis(80)); // until the desktop knows
        if is_veiled(window) {
            let _ = cloak(window, true);
        }
    });
}

/// Takes a window out of the tiling, because it belongs in a panel.
pub fn take(tile: Rc<Tile>) {
    let (m, window) = (&app().manager, tile.window);
    let Some((panel, item)) = m.config().host_of(&tile.exe.borrow(), &tile.title()) else { return };
    m.skip.borrow_mut().insert(window);
    m.veils.borrow_mut().remove(&window);
    unstow(window);
    m.awaited.borrow_mut().remove(&window);
    if of_item(&item).is_some() {
        // There is room for one. Another window of it floats, as it is.
        set_veiled(window, false);
        let _ = cloak(window, false);
        return;
    }
    set_attribute(window, NO_FADING, 1);
    set_attribute(window, BORDER, NO_BORDER);
    set_attribute(window, CORNERS, 1);
    tile.glide.set(None);
    tile.slot.set(Rect::default());
    m.away(&tile, true);
    let g = Guest {
        tile,
        item: item.clone(),
        came: Moment::default(),
        out: Cell::default(),
        landed: Moment::default(),
        answer: RefCell::default(),
        still: Moment::default(),
        asked: Moment::default(),
    };
    mark(&g.came);
    let g = Rc::new(g);
    hide(&g);
    guests().list.borrow_mut().push(g.clone());
    guests().called.borrow_mut().remove(&item);
    match shell::panel(&panel) {
        Some(p) if p.to.get() == 1.0 => opening(&p),
        // The user started it somewhere else, and wants to see it.
        _ if m.ready.get() && !g.tile.is_iconic() => _ = shell::show(&panel, false, Rect::default(), true),
        _ => {}
    }
}

/// Forgets a window. If it is still there, it is an ordinary one again.
fn release(g: &Guest) {
    let (m, window) = (&app().manager, g.tile.window);
    guests().list.borrow_mut().retain(|one| one.tile.window != window);
    m.skip.borrow_mut().remove(&window);
    if is!(IsWindow, window) {
        plain(window);
        set_top(g, false);
        m.away(&g.tile, false);
        let _ = cloak(window, false);
    } else {
        set_veiled(window, false);
    }
    m.save();
}

/// Gives all of them back, at the end.
pub fn end() {
    all().iter().for_each(|g| release(g));
}

/// Is for when the settings were read again. The list of what to skip is empty
/// then.
pub fn sort() {
    let c = app().config();
    for g in all() {
        let host = c.host_of(&g.tile.exe.borrow(), &g.tile.title());
        if host.is_some_and(|(_, item)| item == g.item) && c.treat(&g.tile.exe.borrow(), &g.tile.title()) == "guest" {
            app().manager.skip.borrow_mut().insert(g.tile.window);
        } else {
            release(&g);
            let (m, t) = (&app().manager, &g.tile);
            if is!(IsWindow, t.window) {
                m.tiles.borrow_mut().push(t.clone()); // in the workspace where it was
                if !m.on(t) {
                    m.away(t, true);
                    m.ask(t, SW_HIDE);
                }
            }
        }
    }
}

fn set_top(g: &Guest, on: bool) {
    app().manager.change_first(g.tile.window, |one| std::mem::replace(&mut one.top, on) != on); // before it happens, for the helper
    keep_over(g.tile.window, on);
}

/// Where the window belongs when the panel is open.
fn seat(p: &Panel, it: &Item) -> Rect {
    let (body, r) = (p.body.get(), it.place.get());
    Rect::new(body.left + r.left, body.top + r.top, body.left + r.right, body.top + r.bottom)
}

/// Is for a panel that is about to open.
pub fn opening(p: &Panel) {
    let Some(it) = p.guest_item() else { return };
    p.timer(GUEST, 15);
    mark(&guests().opened);
    if let Some(g) = of_item(&it.name) {
        let at = seat(p, &it);
        g.still.set(None);
        if g.out.get() {
            set_top(&g, true); // the panel is a new one, and lies over it
        } else if !at.is_empty() && !g.tile.is_iconic() && !g.tile.is_zoomed() {
            g.tile.slot.set(at);
            app().manager.put(&g.tile, at); // it has the time of the movement for that
        }
        return;
    }
    let recent = guests().called.borrow().get(&it.name).is_some_and(|at| within(at, 10000));
    if !it.start.is_empty() && !recent {
        let now = Moment::default();
        mark(&now);
        guests().called.borrow_mut().insert(it.name.clone(), now);
        app().open_app(&it.start);
    }
}

/// Shows the picture of the window where the panel is now.
fn show_picture(p: &Panel, g: &Guest, it: &Item) {
    let (now, body, depth) = (p.present(), p.body.get(), p.depth.get());
    let (wide, high) = (rounded(now.width() as f64 * depth), rounded(now.height() as f64 * depth));
    let (x, y) = match p.edge {
        "right" => (now.right - wide, now.top),
        "left" => (now.left + wide - body.width(), now.top),
        "bottom" => (now.left, now.bottom - high),
        "top" => (now.left, now.top + high - body.height()),
        _ => (now.left, now.top),
    };
    let (r, space) = (it.place.get(), shell::inner(&p.config));
    let at = Rect::new(x + r.left, y + r.top, x + r.right, y + r.bottom);
    let part = Rect::new(at.left.max(space.left), at.top.max(space.top), at.right.min(space.right), at.bottom.min(space.bottom));
    let mut stages = guests().stages.borrow_mut();
    let stage = stages.entry(p.name.clone()).or_insert_with(|| Stage::new(p.back(), g.tile.window));
    if part.is_empty() {
        call!(ShowWindow, stage.window, SW_HIDE);
        return;
    }
    if p.edge == "middle" {
        call!(SetLayeredWindowAttributes, stage.window, 0, rounded(depth.clamp(0.0, 1.0) * 255.0), 2);
    }
    // In its own size, without the invisible edge. It may have another one still.
    let (size, outer, seen) = (picture_size(stage.thumb), outer_rect(g.tile.window), seen_rect(g.tile.window));
    if size.x > 0 {
        let whole = (size.x, size.y) == (outer.width(), outer.height());
        let (left, top) = (at.left - part.left, at.top - part.top);
        let (left, top) = if whole { (left + outer.left - seen.left, top + outer.top - seen.top) } else { (left, top) };
        place_picture(stage.thumb, Rect::new(left, top, left + size.x, top + size.y), Rect::default(), 1.0);
    }
    call!(SetWindowPos, stage.window, 0, part.left, part.top, part.width(), part.height(), POS_NO_ORDER | POS_NO_ACTIVATE);
    call!(ShowWindow, stage.window, SW_SHOW_NO_FOCUS);
    if !above(stage.window, p.window.get()) {
        put_after(stage.window, OVER_ALL, 0); // the panel got the focus, and came to the front with it
    }
}

/// Is called whenever the panel was drawn, and while something has to be waited
/// for.
pub fn follow(p: &Panel) {
    let Some(it) = p.guest_item() else {
        // another page is open
        for g in all().iter().filter(|g| g.out.get() && p.hosts(&g.item)) {
            hide(g);
            set_top(g, false);
        }
        drop_stage(&p.name);
        return;
    };
    let Some(g) = of_item(&it.name) else { return };
    if it.place.get().is_empty() {
        return;
    }
    if !p.is_still() {
        show_picture(p, &g, &it);
        if g.out.get() {
            stage_of(p).into_iter().for_each(|stage| put_after(stage, OVER_ALL, 0));
            hide(&g);
        }
        p.timer(GUEST, 15);
        return;
    }
    if settle(p, &g, seat(p, &it)) && !is_new(Some(&g)) {
        p.stop(GUEST);
        overlook(); // the user may have gone elsewhere meanwhile
    } else {
        p.timer(GUEST, 15);
    }
}

/// Some programs minimize themselves once more when they are shown for the first
/// time, and the focus goes back and forth. So at first that says nothing about
/// what the user wants.
fn is_new(g: Option<&Guest>) -> bool {
    within(&guests().opened, 1300) && g.is_none_or(|g| !g.out.get() || within(&g.landed, 400))
}

/// Brings the window to its place and shows it there. It reports whether all is
/// done.
fn settle(p: &Panel, g: &Guest, at: Rect) -> bool {
    let (m, t) = (&app().manager, &g.tile);
    if g.still.get().is_none() {
        mark(&g.still);
        t.misses.set(0);
    }
    t.slot.set(at);
    let bent = t.is_iconic() || t.is_zoomed();
    if bent {
        if !within(&g.asked, 500) {
            mark(&g.asked);
            // Some minimize themselves again if they get the focus only later.
            call!(ShowWindowAsync, t.window, if p.focus.get() { SW_RESTORE } else { SW_SHOW_NO_FOCUS });
        }
        return false;
    }
    let seen = seen_rect(t.window);
    let right = seen == at;
    if !right && t.misses.get() < 20 && !t.waits(seen, 300) {
        t.misses.set(t.misses.get() + 1);
        t.sent.set(Rect::default());
        m.put(t, at);
    }
    let tried = t.misses.get() >= 20; // it can't get that size, so as it is
    if !g.out.get() {
        if !(right || tried || !within(&g.still, 400)) {
            return false;
        }
        if !above(t.window, p.window.get()) {
            if !within(&g.asked, 100) {
                mark(&g.asked);
                set_top(g, true);
            }
            return false;
        }
        stage_of(p).into_iter().for_each(|stage| put_after(stage, OVER_ALL, 0));
        g.answer.replace(Some(cloak(t.window, false)));
        g.out.set(true);
        mark(&g.landed);
        if p.focus.get() {
            activate(t.window);
        }
        return false;
    }
    if p.focus.get() && is_new(Some(g)) && in_front() != t.window && process_of(in_front()) != t.process && !within(&g.asked, 200) {
        mark(&g.asked);
        activate(t.window);
    }
    if stage_of(p).is_some() {
        let there = g.answer.borrow().as_ref().is_none_or(|answer| answer.try_recv() != Err(std::sync::mpsc::TryRecvError::Empty));
        if there {
            g.answer.replace(None);
        }
        // It needs a moment to draw itself.
        if within(&g.landed, 80) || !there && within(&g.landed, 1500) {
            return false;
        }
        drop_stage(&p.name);
        m.save();
    }
    if !above(t.window, p.window.get()) {
        set_top(g, true);
        return false;
    }
    right || tried
}

/// Is for a panel that begins to close. It reports whether its program was in use.
pub fn closing(p: &Panel) -> bool {
    let Some(g) = p.guest_item().and_then(|it| of_item(&it.name)) else { return false };
    mark(&guests().closed);
    follow(p); // `to` is 0 by now, so that takes the picture
    set_top(&g, false);
    in_front() == g.tile.window
}

/// Is for a panel that is gone.
pub fn gone(panel: &str) {
    drop_stage(panel);
}

/// Tells whether the focus may go to this window without closing the panel.
fn is_part(p: &Panel, it: &Item, front: usize) -> bool {
    if front == 0 || front == p.window.get() {
        return true;
    }
    let m = &app().manager;
    match of_item(&it.name) {
        // Its own small windows too, such as menus, but not one that has a tile.
        Some(g) => front == g.tile.window || process_of(front) == g.tile.process && m.find(front).is_none(),
        // It is about to come, and nobody went elsewhere.
        None => m.find(front).is_none() && guests().called.borrow().get(&it.name).is_some_and(|at| within(at, 20000)),
    }
}

/// Closes panels when the user goes on elsewhere, and opens one when its program
/// wants to be seen.
pub fn overlook() {
    let front = in_front();
    for p in shell::panels() {
        let Some(it) = p.guest_item() else { continue };
        if p.to.get() == 1.0 && !p.hovered.get() && !is_new(of_item(&it.name).as_deref()) && !is_part(&p, &it, front) {
            p.close();
        }
    }
    let Some(g) = of_window(front).filter(|_| !within(&guests().closed, 700)) else { return };
    let c = app().config();
    let Some((panel, _)) = c.host_of(&g.tile.exe.borrow(), &g.tile.title()) else { return };
    if shell::panel(&panel).is_none_or(|p| p.to.get() == 0.0) {
        shell::show(&panel, false, Rect::default(), true);
    }
}

/// Tells whether a window is in this panel now.
pub fn is_in(p: &Panel, window: usize) -> bool {
    of_window(window).is_some_and(|g| p.hosts(&g.item))
}

/// Is called with everything that happens to windows. It reports whether that
/// was about one of these.
pub fn event(event: u32, window: usize) -> bool {
    let Some(g) = of_window(window) else { return false };
    let c = app().config();
    let panel = c.panels.values().find(|conf| c.in_panel(conf, &g.item)).and_then(|conf| shell::panel(&conf.name));
    if !is!(IsWindowVisible, window) {
        // It went away by itself, perhaps to the icons beside the clock.
        let early = within(&g.came, 3000);
        release(&g);
        drop_stage(panel.as_ref().map_or("", |p| &p.name));
        if let Some(p) = panel.filter(|_| !early) {
            p.close();
        }
        return true;
    }
    if event != EVENT_FRONT {
        match panel {
            Some(p) if event == EVENT_MINIMIZE && g.out.get() && !(stage_of(&p).is_some() && within(&g.landed, 300)) => p.close(),
            Some(p) => p.timer(GUEST, 15),
            None => {}
        }
        return true;
    }
    false
}
