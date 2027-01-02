//! Decides where the windows go. They are never kept by anything but their
//! number, because they can be gone at any moment.

use crate::app::*;
use crate::canvas::scaled;
use crate::config::{parse_which, Config};
use crate::desk::*;
use crate::expect::{Expected, Habit};
use crate::layout::*;
use crate::mouse::Held;
use crate::rounds::Backdrop;
use crate::slide::{Slider, Sliding};
use crate::special::FIRST_SPECIAL;
use crate::state::*;
use crate::taskbar::find_window;
use crate::tile::*;
use crate::tree::{anew, Id, Leaf, Tree, GOOD_ENOUGH};
use crate::veil::{self, Veil};
use crate::win32::*;
use crate::words::Done;
use crate::{call, guest, is, lids};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::rc::Rc;
use std::time::Instant;

/// What we remember for each monitor in each workspace.
#[derive(Clone, Copy, Default)]
pub struct Screen {
    /// The last window in use there.
    pub focus: usize,
    /// The big window is on the right (or at the bottom).
    pub at_end: bool,
}

/// A monitor and a workspace.
pub type Key = (usize, i32);

/// The places of the windows that have one.
pub type Slots = BTreeMap<usize, Rect>;

#[derive(Default)]
pub struct Manager {
    pub config: RefCell<Rc<Config>>,
    pub tiles: RefCell<Vec<Rc<Tile>>>,
    pub screens: RefCell<BTreeMap<Key, Screen>>,
    /// For the dwindle layout.
    pub trees: RefCell<BTreeMap<Key, Tree>>,
    /// What `better` looked at last.
    pub tried: RefCell<BTreeMap<Key, String>>,
    /// The newest window, and the one it was opened from.
    pub near: RefCell<BTreeMap<Key, (usize, usize)>>,
    /// New windows that nobody can see yet.
    pub veils: RefCell<BTreeMap<usize, Veil>>,
    /// New windows that the watcher takes care of.
    pub awaited: RefCell<BTreeSet<usize>>,
    /// Where we put windows, for each program, and how many got a size from us.
    pub given: RefCell<BTreeMap<String, Vec<Rect>>>,
    pub odd: Cell<i32>,
    /// Windows that Windows won't let us move.
    pub skip: RefCell<BTreeSet<usize>>,
    /// Where windows were at first. A window that hides for a while, as on
    /// another virtual desktop, leaves the list of tiles but not this one.
    pub first: RefCell<BTreeMap<usize, SavedWindow>>,
    /// The one on the screen.
    pub workspace: Cell<i32>,
    /// The one before that, or 0.
    pub last: Cell<i32>,
    /// The one that lies over it, or 0.
    pub special: Cell<i32>,
    /// Their names, the first is number 101.
    pub specials: RefCell<Vec<String>>,
    /// When the programs of one were started.
    pub called: RefCell<BTreeMap<String, Instant>>,
    /// A window of the special one had the focus.
    pub lived: Cell<bool>,
    /// The dark window under the special one.
    pub behind: Cell<usize>,
    pub backdrop: Backdrop,
    /// Workspaces are changing just now.
    pub slide: RefCell<Option<Rc<Slider>>>,
    /// Windows that come now are new.
    pub ready: Cell<bool>,
    /// Moves that Windows didn't allow.
    pub refused: RefCell<Vec<String>>,
    /// The user is resizing, so no gliding.
    pub live: Cell<bool>,
    pub expected: RefCell<BTreeMap<usize, Expected>>,
    pub habits: RefCell<BTreeMap<String, Habit>>,
    pub held: RefCell<Option<Held>>,
    /// How often settle still has to look.
    pub pending: Cell<u32>,
    /// When the workspace changed.
    pub switched: Moment,
    /// Counts how often a window got the focus.
    pub uses: Cell<i64>,
    /// Changed with the resize shortcut or the mouse.
    pub share: Cell<f64>,
    /// What the taskbar left for windows.
    pub room: Cell<Rect>,
    pub paused: Cell<bool>,
    pub dragging: Cell<bool>,
    /// We hid the taskbar, and how it was set.
    pub hidden: Cell<bool>,
    pub taskbar: Cell<u32>,
    /// We hid the shortcuts on the wallpaper.
    pub no_icons: Cell<bool>,
    /// In tests: leave all windows alone except these.
    pub only: String,
}

/// What a window looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Normal,
    Large,
    Full,
    Small,
}

pub fn shape_of(window: usize) -> Shape {
    if is!(IsIconic, window) {
        Shape::Small
    } else if is!(IsZoomed, window) {
        Shape::Large
    } else if full_screen(window) {
        Shape::Full
    } else {
        Shape::Normal
    }
}

impl Manager {
    pub fn new(config: Rc<Config>) -> Manager {
        Manager {
            share: Cell::new(config.share),
            config: RefCell::new(config),
            workspace: Cell::new(1),
            only: std::env::var("VOIDTILE_ONLY").unwrap_or_default(),
            ..Manager::default()
        }
    }

    pub fn config(&self) -> Rc<Config> {
        self.config.borrow().clone()
    }

    /// The windows as they are now. The list can change while one goes through it.
    pub fn list(&self) -> Vec<Rc<Tile>> {
        self.tiles.borrow().clone()
    }

    pub fn find(&self, window: usize) -> Option<Rc<Tile>> {
        self.tiles.borrow().iter().find(|t| t.window == window).cloned()
    }

    pub fn screen(&self, key: Key) -> Screen {
        self.screens.borrow().get(&key).copied().unwrap_or_default()
    }

    pub fn change_screen(&self, key: Key, change: impl FnOnce(&mut Screen)) {
        change(self.screens.borrow_mut().entry(key).or_default());
    }

    pub fn tree(&self, key: Key) -> Tree {
        self.trees.borrow().get(&key).cloned().unwrap_or_default()
    }

    /// Changes the tree with a window in it, and gives what the change says. It
    /// gives nothing if there is none.
    pub fn with_leaf<T>(&self, t: &Tile, change: impl FnOnce(&mut Tree, Id) -> T) -> Option<T> {
        if self.config().layout != "dwindle" {
            return None;
        }
        let mut trees = self.trees.borrow_mut();
        let tree = trees.get_mut(&key_of(t))?;
        let leaf = tree.find(t.window)?;
        Some(change(tree, leaf))
    }

    /// Tells normal program windows from menus, tooltips, pop-ups, parts of
    /// Windows itself and the like.
    pub fn wanted(&self, window: usize) -> bool {
        !self.skip.borrow().contains(&window) && self.program(window)
    }

    /// That without what the settings say.
    pub fn program(&self, window: usize) -> bool {
        if !is!(IsWindowVisible, window) || hidden_by_system(window) || !shaped(window) {
            return false;
        }
        let title = text_of(window);
        !title.is_empty() && title.starts_with(&self.only) && !of_windows(window)
    }

    /// Tells programs that fill the whole screen. They look different from normal
    /// windows, but belong to a workspace just the same.
    fn game(&self, window: usize) -> bool {
        if self.skip.borrow().contains(&window) || !is!(IsWindowVisible, window) || hidden_by_system(window) || !full_screen(window) {
            return false;
        }
        let extra = extra_style_of(window);
        if extra & (EX_TOOL | EX_NO_ACTIVATE | EX_THROUGH) != 0 || owned(window) && extra & EX_APP_WINDOW == 0 {
            return false; // drawn over the screen by other programs
        }
        let title = text_of(window);
        process_of(window) != std::process::id() && !title.is_empty() && title.starts_with(&self.only)
    }

    /// Brings the list of windows up to date.
    pub fn refresh(&self) {
        let now = all_windows();
        let exists: BTreeSet<usize> = now.iter().copied().collect();
        self.skip.borrow_mut().retain(|one| exists.contains(one));
        self.awaited.borrow_mut().retain(|one| exists.contains(one) || veil::forget(*one));
        self.expected.borrow_mut().retain(|one, _| exists.contains(one));
        let before = self.first.borrow().len();
        self.first.borrow_mut().retain(|one, _| exists.contains(one));
        let mut changed = self.first.borrow().len() != before;
        let mut kept = self.list();
        kept.retain(|t| {
            // Those in another workspace are hidden, but not gone. And after a
            // switch it takes a moment until they can be seen.
            let stays = exists.contains(&t.window) && (!self.on(t) || self.coming(t) || t.is_visible() && !hidden_by_system(t.window));
            if !stays {
                if veil::unstow(t.window) {
                    veil::set_veiled(t.window, false); // another one may get its number
                }
                t.trim.drop_pieces();
                t.lid.open();
                lids::forget(t.window);
                changed = true;
            }
            stays
        });
        self.tiles.replace(kept);
        // The order is from front to back. New windows join at the end.
        self.uses.set(self.uses.get() + now.len() as i64);
        for (i, &window) in now.iter().enumerate() {
            if self.find(window).is_none() && (self.wanted(window) || self.game(window)) {
                changed |= self.take_in(window, self.uses.get() - i as i64);
            }
        }
        self.ready.set(true);
        if changed {
            self.save();
        }
    }

    /// Adds a new window, if the settings don't say otherwise.
    fn take_in(&self, window: usize, used: i64) -> bool {
        let c = self.config();
        let (process, title) = (process_of(window), text_of(window));
        let exe = program_in(window, process);
        let how = c.treat(&exe, &title);
        if how == "ignore" {
            self.skip.borrow_mut().insert(window);
            return false;
        }
        let workspace = match (self.home(&exe, &title), self.special.get()) {
            (0, 0) => self.workspace.get(),
            (0, special) => special,
            (home, _) => home,
        };
        let t = Tile { window, process, exe: exe.into(), title: RefCell::new(title.into()), ..Tile::default() };
        t.workspace.set(workspace);
        t.used.set(used);
        t.floating.set(how == "float");
        t.fresh.set(self.ready.get());
        if self.ready.get() {
            mark(&t.opened);
        }
        t.icon.set(icon_of(window));
        let old = self.first.borrow().get(&window).copied().filter(|old| old.process == process);
        if let Some(old) = old {
            t.before.set(old.place);
        } else {
            let mut place = placement_of(window);
            let mut r = outer_rect(window);
            if let Some((before, at)) = self.origin(window) {
                (place, r) = (before, at);
            }
            if self.ready.get() {
                self.natural(&t, &mut place, &mut r);
            }
            t.before.set(place);
            let at = if place.show == 1 { r } else { Rect::default() };
            self.first.borrow_mut().insert(window, SavedWindow { window, process, place, at, ..SavedWindow::default() });
            self.save(); // before it is touched, for the helper
        }
        let t = Rc::new(t);
        if how == "guest" {
            guest::take(t);
            return true;
        }
        self.tiles.borrow_mut().push(t.clone());
        self.lid_early(&t);
        if !self.on(&t) {
            self.away(&t, true);
            self.ask(&t, SW_HIDE);
            let title = t.title();
            if self.follows(&t.exe.borrow(), &title) {
                post(MSG_GO, window, 0); // not in the middle of this
            }
        }
        true
    }

    pub fn save(&self) {
        Saved {
            process: std::process::id(),
            hidden: self.hidden.get(),
            taskbar: self.taskbar.get(),
            room: self.room.get(),
            icons: self.no_icons.get(),
            windows: self.first.borrow().values().copied().collect(),
            veiled: veil::all_veiled(), // also those that are about to be shown
        }
        .write();
    }

    /// Gives the windows of a monitor that have a place there now.
    pub fn placed(&self, key: Key) -> Vec<Rc<Tile>> {
        let mut list = self.list();
        list.retain(|t| key_of(t) == key && !t.slot.get().is_empty());
        list
    }

    /// Tells a window of this workspace that hasn't shown itself yet since we
    /// asked for it. A busy program takes its time.
    pub fn coming(&self, t: &Tile) -> bool {
        within(&self.switched, 3000) && self.on(t) && !t.is_visible()
    }

    /// Is that for one that has a place, and doesn't wait for room.
    fn late(&self, t: &Tile) -> bool {
        self.coming(t) && !t.waiting.get() && !t.is_iconic()
    }

    /// Reports whether a window wants a place. A window that the user minimized
    /// doesn't, and one that waits for room does.
    pub fn takes_part(&self, t: &Tile) -> bool {
        if !self.on(t) || t.floating.get() || t.is_iconic() && !t.waiting.get() {
            return false;
        }
        if self.late(t) {
            return true; // or it would lose its place, and get another one later
        }
        if t.lent.get() {
            if !framed(t.window) {
                return true;
            }
            self.keep(t); // it became a normal window by itself
        }
        if t.whole.get() || t.back.get() > 0 || t.full() {
            t.was_full.set(true); // so that settle notices when it stops
            return !t.slot.get().is_empty(); // its place stays free for when it is done
        }
        within(&t.loose, 2000) || self.wanted(t.window)
    }

    /// Looks at all windows again and gives each its place.
    pub fn update(&self) {
        self.look_again();
        self.trims();
        app().changed();
    }

    fn look_again(&self) {
        let front = in_front();
        self.refresh();
        if self.paused.get() || self.dragging.get() {
            return;
        }
        let mut monitors = BTreeSet::new();
        for t in self.list() {
            if t.fixed.get() {
                t.workspace.set(self.workspace.get());
                t.floating.set(true);
                t.waiting.set(false);
                self.away(&t, false);
            }
            if !self.on(&t) && self.slide.borrow().is_none() && !within(&self.switched, 300) {
                if !t.is_visible() {
                    t.stays.set(0);
                } else {
                    self.ask(&t, SW_HIDE); // it showed itself again
                    if !within(&self.switched, 3000) && !is_hung(t.window) && answers(t.window) {
                        t.stays.set(t.stays.get() + 1);
                    }
                    if t.stays.get() > 14 {
                        t.fixed.set(true); // or we would try that for ever
                    }
                }
            }
            if !t.is_iconic() || t.monitor.get() == 0 || about_monitor(t.monitor.get()).full.is_empty() {
                t.monitor.set(monitor_of(t.window)); // or its screen is gone
            }
            monitors.insert(t.monitor.get());
        }
        let used = self.find(front);
        if self.overlook(used.as_deref()) {
            return; // that looked at everything again
        }
        if let Some(t) = used.filter(|t| self.on(t)) {
            for other in self.list() {
                if other.whole.get() && other.window != t.window && other.workspace == t.workspace && !t.floating.get() {
                    self.uncover(&other);
                }
            }
            self.use_now(&t);
            if t.waiting.get() && !t.is_iconic() {
                // The user went to it. It may be about to be minimized, so ask
                // for the opposite.
                self.stop_waiting(&t);
            }
            if !t.floating.get() {
                let at_end = self.is_at_end(t.monitor.get(), t.slot.get());
                self.change_screen(key_of(&t), |s| {
                    if s.focus != t.window && !t.slot.get().is_empty() {
                        s.at_end = at_end; // it grows on the side where it is
                    }
                    s.focus = t.window;
                });
            }
            if t.lent.get() {
                self.fill_again(&t);
            }
            if t.back.get() > 0 || t.full() {
                t.was_full.set(true);
                return; // nothing moves behind a game
            }
            if !t.floating.get() && !t.whole.get() && !t.big.get() {
                self.lend(&t);
            }
        }
        for monitor in monitors {
            self.place((monitor, self.workspace.get()));
            if self.special.get() != 0 {
                self.place((monitor, self.special.get()));
            }
        }
        self.borders(front);
    }

    /// Gives the games behind the window in use a place beside it, or it would
    /// cover them.
    fn lend(&self, used: &Tile) {
        for t in self.list() {
            let can = t.window != used.window && key_of(&t) == key_of(used) && !t.stubborn.get() && !t.lent.get();
            // Or it is just on its way to the whole screen.
            let fills = t.back.get() > 0 || t.full();
            if t.opened.get().is_some() && within(&t.opened, 3000) {
                continue; // it only just opened, and will be in front soon. See settle
            }
            if !can || !fills || t.whole.get() || t.floating.get() || t.is_iconic() || framed(t.window) {
                continue;
            }
            t.back.set(0);
            t.lent.set(true);
            t.there.set(false);
            t.misses.set(0);
            t.glide.set(None);
            t.sent.set(Rect::default());
            let full = about_monitor(t.monitor.get()).full;
            self.change_first(t.window, |one| {
                t.at_first.set(std::mem::replace(&mut one.at, full)); // or it would stay small in the end
                true
            });
        }
    }

    /// Ends that, and leaves the window where it is.
    fn keep(&self, t: &Tile) {
        t.lent.set(false);
        self.change_first(t.window, |one| {
            one.at = t.at_first.get();
            true
        });
    }

    /// Lets such a game fill the screen again.
    fn fill_again(&self, t: &Tile) {
        self.keep(t);
        t.back.set(20);
        t.glide.set(None);
        self.pending.set(10);
        self.fill_screen(t);
    }

    /// It reports whether to look again.
    fn is_coming_back(&self, t: &Tile) -> bool {
        if t.back.get() == 0 {
            return false;
        }
        t.back.set(if full_screen(t.window) || framed(t.window) { 0 } else { t.back.get() - 1 });
        if t.back.get() == 0 {
            app().changed(); // the bar goes behind it
        } else if !t.is_iconic() && answers(t.window) {
            self.fill_screen(t);
        }
        true
    }

    pub fn use_now(&self, t: &Tile) {
        self.uses.set(self.uses.get() + 1);
        t.used.set(self.uses.get());
        t.opened.set(None);
    }

    fn stop_waiting(&self, t: &Tile) {
        t.waiting.set(false);
        self.away(t, false);
        self.ask(t, SW_SHOW_NO_FOCUS);
    }

    pub fn is_at_end(&self, monitor: usize, r: Rect) -> bool {
        let work = about_monitor(monitor).work;
        let ((x, y), (across, down)) = (r.middle(), work.middle());
        if is_tall(work) {
            y > down
        } else {
            x > across
        }
    }

    pub fn place(&self, key: Key) {
        let s = self.screen(key);
        let here: Vec<_> = self.list().into_iter().filter(|t| key_of(t) == key).collect();
        for t in here.iter().filter(|t| t.big.get()) {
            if t.window == s.focus && !t.is_iconic() && (t.is_zoomed() || within(&t.asked, 400)) {
                return; // it covers the rest until they go on
            }
            t.big.set(false);
        }
        let (all, others): (Vec<_>, Vec<_>) = here.into_iter().partition(|t| self.takes_part(t));
        others.iter().for_each(|t| t.slot.set(Rect::default()));
        let area = self.area_for(key, all.len());
        if !area.is_empty() && !all.is_empty() {
            self.show(&all, &self.slots(&all, area, key));
        }
    }

    /// Gives each window its place. Those that aren't in there have to wait.
    pub fn slots(&self, all: &[Rc<Tile>], area: Rect, key: Key) -> Slots {
        let (c, s) = (self.config(), self.screen(key));
        if c.layout == "dwindle" {
            return self.plan(all, area, s.focus, key);
        }
        // The one in use comes first, then the others, the last used ones first.
        // Those that no longer fit have to wait on the bar.
        let mut turn: Vec<&Rc<Tile>> = all.iter().collect();
        turn.sort_by_key(|t| (t.window != s.focus, std::cmp::Reverse(t.used.get())));
        let first = turn[0].window;
        let (mut inside, mut slots) = (BTreeSet::new(), Slots::new());
        for t in turn {
            inside.insert(t.window);
            let some: Vec<_> = all.iter().filter(|t| inside.contains(&t.window)).collect(); // in their own order
            let least: Vec<_> = some.iter().map(|t| self.least_of(t)).collect();
            let how = Follow {
                focus: some.iter().position(|t| t.window == first).unwrap_or(0),
                at_end: s.at_end,
                share: self.share.get(),
                gap: scaled(c.gaps_in),
                deep: c.column as usize,
            };
            match fit(area, &least, how) {
                Some(places) => slots = some.iter().map(|t| t.window).zip(places).collect(),
                None => _ = inside.remove(&t.window),
            }
        }
        slots
    }

    /// Brings the tree of a screen up to date, and gives the places.
    fn plan(&self, all: &[Rc<Tile>], area: Rect, focus: usize, key: Key) -> Slots {
        let (mut root, gap) = (self.tree(key), scaled(self.config().gaps_in));
        let used: BTreeMap<usize, i64> = all.iter().map(|t| (t.window, t.used.get())).collect();
        for t in all {
            root.set_least(t.window, self.least_of(t));
        }
        let last_use = |root: &Tree, leaf: Id| used.get(&window_in(root, leaf)).copied().unwrap_or(0);
        let mut changed = false;
        for leaf in root.leaves() {
            if !used.contains_key(&window_in(&root, leaf)) {
                root.remove(leaf);
                changed = true;
            }
        }
        // If there is no room for all, the one that wasn't used for the longest
        // time has to wait on the bar.
        let give_up = |root: &mut Tree, before: i64| {
            let others = root.leaves().into_iter().filter(|&leaf| window_in(root, leaf) != focus && last_use(root, leaf) < before);
            let last = others.min_by_key(|&leaf| last_use(root, leaf));
            last.map(|leaf| root.remove(leaf)).is_some()
        };
        if changed || !root.fits(area, gap) {
            while !root.turn(area, gap) && give_up(&mut root, self.uses.get() + 1) {}
        }
        root.place(area, gap);

        let mut missing: Vec<_> = all.iter().filter(|t| root.find(t.window).is_none()).collect();
        missing.sort_by_key(|t| std::cmp::Reverse(t.used.get()));
        let mut last = 0;
        for t in missing {
            let before = root.clone();
            loop {
                // It shares the place of the last one in use, or else of the
                // nearest one where it fits.
                let mut targets = root.leaves();
                let from = if last != 0 {
                    root.find(last)
                } else {
                    targets.iter().copied().reduce(|best, leaf| if last_use(&root, leaf) > last_use(&root, best) { leaf } else { best })
                };
                let near = from.map_or(0, |from| window_in(&root, from));
                if let Some(from) = from {
                    root.nearest_first(from, &mut targets);
                }
                if root.add(Leaf { window: t.window, least: t.least.get() }, &targets, area, gap, GOOD_ENOUGH, near) {
                    if last == 0 && near != 0 {
                        self.near.borrow_mut().insert(key, (near, t.window));
                    }
                    last = t.window;
                    root.place(area, gap);
                    break;
                }
                // A window that waits only comes back by itself if there is room.
                if t.waiting.get() && t.window != focus || !give_up(&mut root, t.used.get()) {
                    root = before; // so the others don't have to go for nothing
                    break;
                }
            }
        }
        root.place(area, gap);
        let root = self.better(root, all, area, gap, key);
        let slots = root.leaves().into_iter().map(|leaf| (window_in(&root, leaf), root.node(leaf).area)).collect();
        self.trees.borrow_mut().insert(key, root);
        slots
    }

    /// Looks for a wholly different arrangement if this one has windows that are
    /// very small or don't fit. It leaves alone what the user arranged.
    fn better(&self, root: Tree, all: &[Rc<Tile>], area: Rect, gap: i32, key: Key) -> Tree {
        let inside: Vec<Leaf> = root.leaves().into_iter().filter_map(|leaf| root.leaf(leaf)).collect();
        let now = root.balance(area);
        if all.len() > 9 || inside.len() == all.len() && now >= GOOD_ENOUGH || root.touched() {
            return root;
        }
        // It takes a moment, so only once for the same windows.
        let everyone: Vec<Leaf> = all.iter().map(|t| Leaf { window: t.window, least: t.least.get() }).collect();
        let tried = format!("{area:?} {} {} {everyone:?}", inside.len(), (now * 100.0) as i32);
        if self.tried.borrow_mut().insert(key, tried.clone()).is_some_and(|before| before == tried) {
            return root;
        }
        let near = self.near.borrow().get(&key).copied().unwrap_or_default();
        let mut next = anew(&everyone, area, gap, near);
        if next.is_none() && inside.len() < all.len() {
            next = anew(&inside, area, gap, near);
        }
        match next {
            Some((next, score)) if next.leaves().len() != inside.len() || score >= now + 0.1 => next,
            _ => root,
        }
    }

    /// Moves the windows to their places. Those without one have to wait.
    fn show(&self, all: &[Rc<Tile>], slots: &Slots) {
        for t in all {
            let Some(&slot) = slots.get(&t.window) else { continue };
            if t.whole.get() || t.full() {
                t.slot.set(slot);
                continue;
            }
            let small = t.is_iconic();
            if small && !t.waiting.get() {
                continue; // the user minimized it just now
            }
            if small || t.is_zoomed() {
                // It gets its place when it is back to normal, see settle.
                t.slot.set(slot);
                t.misses.set(0);
                if t.waiting.replace(false) {
                    self.away(t, false);
                }
                self.ask(t, SW_SHOW_NO_FOCUS);
                continue;
            }
            if t.waiting.get() {
                self.stop_waiting(t);
            }
            self.move_to(t, slot);
        }
        for t in all.iter().filter(|t| !slots.contains_key(&t.window)) {
            let full = t.whole.get() || t.full();
            t.slot.set(Rect::default());
            if !full && (!t.waiting.get() || !t.is_iconic()) {
                t.waiting.set(true);
                self.away(t, true);
                self.ask(t, SW_MINIMIZE);
            }
        }
    }

    /// Changes how a window is shown. The program does that itself, when it has
    /// time. So settle has to look a few times whether it worked out. Asking again
    /// too soon would only make a queue, in which old wishes undo new ones.
    pub fn ask(&self, t: &Tile, how: u32) {
        self.pending.set(10);
        if t.wish.get() == Some(how) && within(&t.wished, 1000) {
            return;
        }
        t.wish.set(Some(how));
        mark(&t.wished);
        if how == SW_HIDE {
            self.stow(t.window);
            if in_front() == t.window {
                self.focus_here();
            }
            return;
        }
        if veil::unstow(t.window) {
            self.bring(t);
            if how == SW_SHOW_AS_IS && is!(IsWindowVisible, t.window) {
                return;
            }
        }
        if !is_done(call!(ShowWindowAsync, t.window, how)) && last_error() == ACCESS_DENIED {
            t.fixed.set(true); // it runs as administrator, and then we may not touch it
        }
    }

    /// Gives the focus to what is on the screen, because the window that has it
    /// was hidden.
    fn focus_here(&self) {
        let mut here = self.list();
        here.retain(|t| self.on(t));
        self.activate_last(&here);
    }

    /// Writes down that we took a window off the screen, before we do. So the
    /// helper can bring it back.
    pub fn away(&self, t: &Tile, away: bool) {
        self.change_first(t.window, |one| std::mem::replace(&mut one.away, away) != away);
    }

    /// Changes what we know about how a window was, and saves that if there is
    /// something new.
    pub fn change_first(&self, window: usize, change: impl FnOnce(&mut SavedWindow) -> bool) {
        let changed = self.first.borrow_mut().get_mut(&window).is_some_and(change);
        if changed {
            self.save();
        }
    }

    /// Gives the smallest size that a window can have, without its invisible
    /// edge. Programs can tell, but not all of them do.
    pub fn least_of(&self, t: &Tile) -> Point {
        if t.least.get() == Point::default() {
            t.least.set(self.habit(t).least);
        }
        if t.least.get() == Point::default() {
            let c = self.config();
            let (mut answer, mut result) = ([Point::default(); 5], 0usize);
            call!(SendMessageTimeoutW, t.window, 0x24, 0, &mut answer, 2, 50, &mut result);
            t.least.set(Point { x: (answer[3].x - scaled(14)).max(scaled(c.least_wide)), y: (answer[3].y - scaled(7)).max(scaled(c.least_high)) });
            self.learn(t);
        }
        t.least.get()
    }

    /// Checks whether the windows are where they were put. Some can't get so
    /// small. Then we learn that and make another plan. It gives the number of
    /// milliseconds after which to look again, or 0.
    pub fn settle(&self) -> usize {
        if self.paused.get() || self.dragging.get() {
            return 0;
        }
        let mut all = Settling::default();
        self.layers();
        for t in self.list() {
            self.settle_one(&t, &mut all);
        }
        if all.learned {
            self.update();
        } else {
            self.trims();
        }
        if self.pending.get() > 0 {
            self.pending.set(self.pending.get() - 1);
            all.again = true;
        }
        match all {
            Settling { again: true, .. } | Settling { learned: true, .. } => 150,
            Settling { games: true, .. } => 1000,
            _ => 0,
        }
    }

    fn settle_one(&self, t: &Tile, all: &mut Settling) {
        if self.give_back(t) || self.is_coming_back(t) {
            all.again = true;
            return;
        }
        if self.coming(t) {
            t.slow.set(true);
            all.again = true;
            return;
        } else if t.slow.replace(false) {
            all.learned = true; // it is here, or it won't come
        }
        if t.whole.get() {
            all.again |= self.stretch(t);
            all.games = true;
            return;
        }
        if self.on(t) {
            // Windows doesn't tell when one in the background stops filling the
            // screen.
            let full = t.full();
            all.games |= full || t.lent.get();
            if full && t.opened.get().is_some() && !within(&t.opened, 3000) {
                t.opened.set(None);
                all.learned = true; // it stayed behind, so it gets a place now
            }
            all.learned |= t.was_full.replace(full) && !full || t.waiting.get() && !t.is_iconic();
        } else if self.slide.borrow().is_none() && t.is_visible() {
            all.learned = true;
        }
        if t.wish.get() == Some(SW_SHOW_NO_FOCUS) && !within(&t.wished, 1000) && !t.is_iconic() && !t.is_zoomed() {
            t.wish.set(None); // that worked out, and if it is minimized now, then the user did it
        }
        let slot = t.slot.get();
        if !self.on(t) || slot.is_empty() || t.floating.get() || is_hung(t.window) || t.full() || t.big.get() {
            return;
        }
        let large = t.is_zoomed();
        if large || t.is_iconic() {
            t.coming.set(t.coming.get() + 1);
            if t.coming.get() < 30 {
                all.again = true; // still on its way
                if large || t.wish.get() == Some(SW_SHOW_NO_FOCUS) {
                    self.ask(t, SW_SHOW_NO_FOCUS); // which waits a second in between
                }
            }
            return;
        }
        if t.coming.replace(0) > 0 {
            t.misses.set(0);
        }
        if t.gliding() {
            all.again = true;
            return;
        }
        let seen = seen_rect(t.window);
        if seen == slot {
            t.misses.set(0);
            t.there.set(true);
            return;
        }
        if t.lent.get() && full_screen(t.window) && t.there.replace(false) {
            t.fights.set(t.fights.get() + 1);
        }
        // The first times it may just be slow.
        if !answers(t.window) {
            // It is still busy with what we asked before. More would only make it
            // later.
            t.busy.set(t.busy.get() + 1);
            all.again |= t.busy.get() < 200;
            return;
        }
        t.busy.set(0);
        t.misses.set(t.misses.get() + 1);
        let still = t.last_seen.replace(seen) == seen;
        let misses = t.misses.get();
        if t.lent.get() && (misses >= 12 || t.fights.get() > 3) {
            t.stubborn.set(true); // then it stays behind, and its place is free
            self.fill_again(t);
            all.again = true;
            return;
        }
        if misses < 12 {
            all.again = true;
            self.put(t, slot);
        }
        // It can't get so small if it did what we asked, as far as it could, and
        // has nothing left to do.
        if (3..12).contains(&misses) && still && seen.left == slot.left && seen.top == slot.top {
            let mut least = t.least.get();
            if seen.width() - slot.width() > 2 {
                least.x = least.x.max(seen.width());
            }
            if seen.height() - slot.height() > 2 {
                least.y = least.y.max(seen.height());
            }
            if t.least.replace(least) != least {
                all.learned = true;
                self.learn(t);
            }
            all.again = true;
        }
    }

    /// Shows another workspace. The text is 1 to 9, +1 or -1, previous or empty.
    pub fn switch_to(&self, text: &str) {
        let to = self.number(text);
        let back = to < self.workspace.get() && !text.starts_with('+') || text.starts_with('-');
        self.switch_now(to, if back { -1 } else { 1 });
    }

    /// Does that. `way` says from which side the new windows come, 1 is the right
    /// and 0 is whatever fits.
    pub fn switch_now(&self, to: i32, way: i32) {
        if to == self.workspace.get() && self.special.get() != 0 {
            self.close_special(true);
        }
        if to == self.workspace.get() || self.paused.get() {
            return;
        }
        let way = match way {
            0 if to < self.workspace.get() => -1,
            0 => 1,
            way => way,
        };
        self.end_slide();
        self.refresh(); // a game may have just started
        let before = self.shown();
        self.last.set(self.workspace.replace(to));
        self.special.set(0);
        mark(&self.switched);
        self.dim();
        let mut there = self.list();
        there.retain(|t| t.workspace.get() == to);
        let come: Vec<_> = there.iter().filter(|t| !t.pinned.get() && !t.waiting.get() && !t.is_iconic()).cloned().collect();
        self.slide_to(&before, &come, Sliding { way, ..Sliding::default() });
        // First show the new ones, so that the desktop doesn't flash.
        for t in &there {
            if t.waiting.get() {
                self.ask(t, SW_MINIMIZE);
            } else {
                self.away(t, false);
                self.ask(t, SW_SHOW_AS_IS);
            }
        }
        self.activate_last(&there);
        self.leave(None);
        self.update();
    }

    /// Goes to the one of these windows that was used last, or to the desktop.
    pub fn activate_last(&self, list: &[Rc<Tile>]) {
        let mut next: Option<&Rc<Tile>> = None;
        for t in list.iter().filter(|t| !t.waiting.get() && !t.is_iconic()) {
            if next.is_none_or(|next| t.used > next.used) {
                next = Some(t);
            }
        }
        activate(next.map_or_else(|| find_window("Progman"), |t| t.window));
    }

    pub fn number(&self, text: &str) -> i32 {
        if let Some(name) = text.strip_prefix("special") {
            let name = name.trim_start_matches(':');
            return self.special_of(if name.is_empty() { "special" } else { name });
        }
        let here = self.workspace.get();
        match text {
            "previous" => return if self.last.get() > 0 { self.last.get() } else { here },
            "empty" => {
                let tiles = self.tiles.borrow();
                return (1..=9).find(|n| tiles.iter().all(|t| t.workspace.get() != *n)).unwrap_or(here);
            }
            _ => {}
        }
        let n: i32 = text.trim_start_matches('+').parse().unwrap_or(0);
        if text.starts_with(['+', '-']) {
            return (here + n + 8) % 9 + 1;
        }
        n
    }

    /// Is called when the window in front was maximized with the mouse, or is
    /// normal again.
    pub fn reshaped(&self, window: usize, from: Shape, to: Shape) {
        let Some(t) = self.find(window).filter(|t| !within(&t.asked, 400)) else { return };
        if from == Shape::Normal && to == Shape::Large && !t.slot.get().is_empty() {
            t.big.set(true);
        } else if to == Shape::Normal {
            t.big.set(false);
        }
    }

    /// Goes to the workspace of a window that came to the front by itself, for
    /// example after a click on a notification.
    pub fn follow(&self, window: usize) {
        if let Some(t) = self.find(window) {
            if self.on(&t) || in_front() != window || within(&self.switched, 500) {
                return;
            }
            if t.wish.get() == Some(SW_HIDE) && within(&t.wished, 700) {
                self.focus_here(); // it only just opened, and doesn't know that nobody sees it
            } else {
                self.go_to(t.workspace.get());
            }
        }
    }

    pub fn borders(&self, front: usize) {
        let c = self.config();
        for t in self.list() {
            let colour = match () {
                _ if t.whole.get() => NO_BORDER,
                _ if !c.border => USUAL_BORDER,
                _ if t.window == front => c.active,
                _ => c.passive,
            };
            if t.known.get() && t.colour.get() == colour {
                continue;
            }
            let before = t.colour.replace(colour);
            if t.known.get() && c.move_of("border").ms > 0 && before <= 0xffffff && colour <= 0xffffff {
                t.tint.set(Some(Tint { from: before, began: Instant::now() }));
                set_timer(TIMER_GLIDE, 10);
                continue;
            }
            t.known.set(true);
            t.tint.set(None);
            set_attribute(t.window, BORDER, colour);
            set_attribute(t.window, CORNERS, if c.rounding && !t.whole.get() { 2 } else { 1 });
        }
    }

    /// Is called when the user let go of a window they moved or resized.
    pub fn dropped(&self, window: usize) {
        let Some(t) = self.find(window).filter(|t| !t.floating.get() && !t.slot.get().is_empty() && !self.paused.get()) else { return };
        let (c, now, slot) = (self.config(), seen_rect(window), t.slot.get());
        if now.width() == slot.width() && now.height() == slot.height() {
            self.dropped_at(&t, cursor());
            return;
        }
        let done = self.with_leaf(&t, |tree, leaf| {
            // Only the edges that were dragged move.
            let sides = [
                (Side::Left, now.left - slot.left),
                (Side::Right, now.right - slot.right),
                (Side::Up, now.top - slot.top),
                (Side::Down, now.bottom - slot.bottom),
            ];
            for (side, by) in sides.into_iter().filter(|(_, by)| *by != 0) {
                tree.edge(leaf, side, by, scaled(c.gaps_in));
            }
        });
        let key = key_of(&t);
        if done.is_none() && window == self.screen(key).focus && self.placed(key).len() > 1 {
            let work = about_monitor(key.0).work;
            let (size, all) = if is_tall(work) { (now.height(), work.height()) } else { (now.width(), work.width()) };
            self.set_share(size as f64 / (all - 2 * scaled(c.gaps_out)) as f64);
        }
    }

    /// Gives a window the place where the user let go of it.
    pub fn dropped_at(&self, t: &Tile, at: Point) {
        let key = key_of(t);
        if call!(MonitorFromPoint, pack(at), 2) != key.0 {
            t.slot.set(Rect::default()); // it goes to another screen
            return;
        }
        let Some(other) = self.placed(key).into_iter().find(|other| other.window != t.window && other.slot.get().has(at.x, at.y)) else { return };
        let slot = other.slot.get();
        let done = self.with_leaf(t, |tree, leaf| {
            let to = tree.find(other.window)?;
            let (x, y) = slot.middle();
            let part = |from: i32, length: i32| from as f64 * 2.0 / length as f64;
            tree.drop(leaf, to, part(at.x - x, slot.width()), part(at.y - y, slot.height()), scaled(self.config().gaps_in));
            Some(())
        });
        if done.flatten().is_some() {
            return;
        }
        if t.window == self.screen(key).focus {
            let at_end = self.is_at_end(key.0, slot);
            self.change_screen(key, |s| s.at_end = at_end);
        }
        self.swap(t, &other);
    }

    fn swap(&self, a: &Tile, b: &Tile) {
        let mut tiles = self.tiles.borrow_mut();
        let at = |which: &Tile| tiles.iter().position(|t| t.window == which.window);
        if let (Some(i), Some(j)) = (at(a), at(b)) {
            tiles.swap(i, j);
        }
    }

    pub fn set_share(&self, share: f64) {
        self.share.set(share.clamp(0.3, 0.9));
    }

    /// Gives the windows that a text such as exe:firefox.exe means, the last used
    /// ones first.
    pub fn matching(&self, text: &str) -> Vec<Rc<Tile>> {
        let (number, which) = (text.strip_prefix("window:").and_then(|n| n.parse().ok()), parse_which(text));
        let mut all = self.list();
        all.retain(|t| number == Some(t.window) || which.as_ref().is_some_and(|which| which.fits(&t.exe.borrow(), &t.title())));
        all.sort_by_key(|t| -t.used.get());
        all
    }

    /// Goes to a window, wherever it is. If it is the one in use, then to the next
    /// one of that kind.
    fn focus(&self, text: &str) -> Done {
        let all = self.matching(text);
        let t = all.iter().find(|t| t.window != in_front()).or(all.first()).ok_or_else(|| format!("There is no window {text}."))?;
        if !self.on(t) {
            self.go_to(t.workspace.get());
        }
        activate(t.window);
        Ok(())
    }

    /// Brings back the window that the user minimized, the last used one first. If
    /// there is none here, then one of another workspace.
    fn unminimize(&self) -> Done {
        let mut all = self.list();
        all.retain(|t| t.is_iconic() && !t.waiting.get() && !t.lent.get());
        all.sort_by_key(|t| (!self.on(t), -t.used.get()));
        let t = all.first().ok_or("No window is minimized.")?;
        if !self.on(t) {
            self.go_to(t.workspace.get());
        }
        activate(t.window);
        Ok(())
    }

    /// Carries out the action of a shortcut, as far as it is about windows: about
    /// the one in use, if no other is given.
    pub fn act(&self, action: &str, more: &str, target: Option<&Tile>) -> Done {
        match action {
            "workspace" => self.switch_to(more),
            "togglespecialworkspace" => self.toggle_special(if more.is_empty() { "special" } else { more }),
            "focuswindow" => return self.focus(more),
            "unminimize" => return self.unminimize(),
            _ => {
                let front = if target.is_none() { self.find(in_front()).filter(|t| self.on(t)) } else { None };
                let t = target.or(front.as_deref()).ok_or("No window is in use.")?;
                if !self.on(t) && !["movetoworkspace", "movetoworkspacesilent", "killactive"].contains(&action) {
                    return Err(format!("That window is in another workspace, where {action} doesn't work."));
                }
                self.act_on(t, action, more);
            }
        }
        Ok(())
    }

    fn act_on(&self, t: &Tile, action: &str, more: &str) {
        if t.lent.get() && !["movetoworkspace", "movetoworkspacesilent", "killactive"].contains(&action) {
            return; // the rest is only for one that is in use
        }
        match action {
            "movetoworkspace" | "movetoworkspacesilent" => self.send_to(t, self.number(more), action == "movetoworkspace"),
            "killactive" => _ = call!(PostMessageW, t.window, WM_CLOSE, 0, 0),
            "togglefloating" => self.toggle_floating(t),
            "pin" | "pip" => self.pin(t, action == "pip"),
            "centerwindow" => self.centre(t),
            "fullscreen" if more == "1" => self.enlarge(t),
            "fullscreen" => self.cover(t),
            "togglesplit" => {
                if self.with_leaf(t, |tree, leaf| tree.toggle(leaf)) == Some(true) {
                    self.update();
                }
            }
            "resizeactive" | "resize" => self.resize(t, action == "resize", more),
            "movefocus" | "movewindow" => {
                if let Some(side) = Side::named(more) {
                    self.go(t, side, action == "movewindow");
                }
            }
            _ => {}
        }
    }

    /// Moves a window to another workspace, and goes there too if wanted.
    fn send_to(&self, t: &Tile, to: i32, along: bool) {
        let from = t.workspace.get();
        if to == from || t.pinned.get() {
            return;
        }
        if t.whole.get() {
            self.uncover(t);
        }
        let hidden = !self.on(t);
        t.workspace.set(to);
        t.slot.set(Rect::default());
        if hidden && self.on(t) {
            // it comes here from a workspace that isn't on the screen
            self.away(t, false);
            self.ask(t, if t.waiting.replace(false) { SW_SHOW_NO_FOCUS } else { SW_SHOW_AS_IS });
            mark(&self.switched); // it may take a moment
            if along {
                activate(t.window);
            }
            self.update();
        } else if self.on(t) {
            // between this workspace and the special one over it
            self.use_now(t);
            if from == self.special.get() {
                self.close_special(false);
                activate(t.window);
            }
            self.update();
        } else if along {
            self.use_now(t); // so that it stays in use
            if t.waiting.replace(false) {
                self.ask(t, SW_SHOW_NO_FOCUS);
            }
            self.go_to(to);
        } else {
            self.away(t, true);
            self.ask(t, SW_HIDE);
            self.update();
        }
    }

    fn toggle_floating(&self, t: &Tile) {
        if t.whole.get() {
            self.uncover(t);
        }
        if t.pinned.get() {
            self.pin(t, false);
            return;
        }
        t.floating.set(!t.floating.get());
        if t.floating.get() {
            t.slot.set(Rect::default());
            let mut place = t.before.get();
            place.flags |= 4; // don't wait for a program that hangs
            call!(SetWindowPlacement, t.window, &place);
        }
        self.update();
    }

    /// Maximizes a window, or makes it normal again.
    fn enlarge(&self, t: &Tile) {
        if t.whole.get() {
            self.uncover(t);
        }
        if t.full() {
            return; // more is not possible
        }
        // It can take a moment, so remember what was asked for.
        if !within(&t.asked, 400) {
            t.big.set(t.is_zoomed());
        }
        t.big.set(!t.big.get());
        mark(&t.asked);
        if t.big.get() {
            self.ask(t, 3);
        } else {
            self.ask(t, SW_RESTORE);
            self.update();
        }
    }

    /// Resizes by a part of the screen, or by some pixels in both directions.
    fn resize(&self, t: &Tile, part: bool, more: &str) {
        let (x, y) = more.split_once(' ').unwrap_or((more, "0"));
        let number = |text: &str| text.trim_start_matches('+').parse::<i32>().unwrap_or(0);
        let (x, y, gap) = (number(x), number(y), scaled(self.config().gaps_in));
        let done = self.with_leaf(t, |tree, leaf| {
            if !part {
                return tree.grow(leaf, scaled(x), scaled(y), gap);
            }
            let all = tree.area();
            let by = all.width() * x / 100;
            if !tree.edge(leaf, Side::Right, by, gap) && !tree.edge(leaf, Side::Left, -by, gap) {
                tree.grow(leaf, 0, all.height() * x / 100, gap);
            }
        });
        if done.is_none() {
            let of = if part { 100 } else { about_monitor(t.monitor.get()).work.width().max(1) };
            self.set_share(self.share.get() + x as f64 / of as f64);
        }
        self.update();
    }

    /// Goes to the window on one side, or changes places with it.
    fn go(&self, t: &Tile, side: Side, take_along: bool) {
        let key = key_of(t);
        let list = self.placed(key);
        let Some(from) = list.iter().position(|one| one.window == t.window) else { return };
        let places: Vec<Rect> = list.iter().map(|t| t.slot.get()).collect();
        let to = neighbour(&places, from, side).map(|to| list[to].window);
        if !take_along {
            if let Some(to) = to {
                activate(to);
            }
            return;
        }
        let done = self.with_leaf(t, |tree, leaf| to.and_then(|to| tree.find(to)).map(|to| tree.swap(leaf, to)).is_some());
        if let Some(moved) = done {
            if moved {
                self.update();
            }
            return;
        }
        let along = matches!(side, Side::Left | Side::Right) != is_tall(about_monitor(key.0).work);
        let forward = matches!(side, Side::Right | Side::Down);
        if along {
            self.change_screen(key, |s| s.at_end = forward); // the big window changes sides
        } else if let Some(other) = if forward { list.get(from + 1) } else { from.checked_sub(1).and_then(|at| list.get(at)) } {
            self.swap(t, other); // its place in the column, for when it is small again
        }
        self.update();
    }

    /// Writes down what we think of each window, for when a test fails.
    pub fn report(&self) {
        let r = |r: Rect| format!("{{{} {} {} {}}}", r.left, r.top, r.right, r.bottom);
        let mut text = format!(
            "workspace {}, special {}, sliding {}, pending {}, dragging {}, refused {:?}, volume {:.2} , light {:.2} \n",
            self.workspace.get(),
            self.special.get(),
            self.slide.borrow().is_some(),
            self.pending.get(),
            self.dragging.get(),
            self.refused.borrow(),
            crate::sound::pretended_level(),
            crate::sensors::brightness().part,
        );
        for t in self.list() {
            let _ = writeln!(
                text,
                "{}: workspace {} slot {} at {} floating {} fixed {} waiting {} big {} whole {} pinned {} full {} used {} misses {} coming {} least {{{} {}}} front {}",
                t.title(),
                t.workspace.get(),
                r(t.slot.get()),
                r(seen_rect(t.window)),
                t.floating.get(),
                t.fixed.get(),
                t.waiting.get(),
                t.big.get(),
                t.whole.get(),
                t.pinned.get(),
                t.full(),
                t.used.get(),
                t.misses.get(),
                t.coming.get(),
                t.least.get().x,
                t.least.get().y,
                t.window == in_front(),
            );
        }
        let _ = std::fs::write(beside_state(".txt"), text);
    }

    /// Gives the part of a screen that so many windows share.
    pub fn area_for(&self, key: Key, count: usize) -> Rect {
        let (c, about) = (self.config(), about_monitor(key.0));
        let work = if self.only.is_empty() { about.work } else { leaves(&c, about.full, about.work) }; // tests don't take room from the real screen
        let edge = match () {
            _ if key.1 >= FIRST_SPECIAL => c.gaps_special,
            _ if count == 1 && c.gaps_alone >= 0 => c.gaps_alone,
            _ => c.gaps_out,
        };
        work.shrink(scaled(edge))
    }
}

/// What settle found out about all windows.
#[derive(Default)]
struct Settling {
    again: bool,
    learned: bool,
    games: bool,
}

/// Tells whether an action is about one window.
pub fn of_window(action: &str) -> bool {
    const ALL: [&str; 13] = [
        "movefocus",
        "movewindow",
        "resize",
        "resizeactive",
        "togglesplit",
        "fullscreen",
        "pin",
        "pip",
        "centerwindow",
        "killactive",
        "movetoworkspace",
        "movetoworkspacesilent",
        "togglefloating",
    ];
    ALL.contains(&action)
}

pub fn key_of(t: &Tile) -> Key {
    (t.monitor.get(), t.workspace.get())
}

fn window_in(tree: &Tree, leaf: Id) -> usize {
    tree.leaf(leaf).map_or(0, |leaf| leaf.window)
}

pub fn is_tall(r: Rect) -> bool {
    r.height() > r.width()
}

pub fn is_done(answer: usize) -> bool {
    answer as u32 != 0
}

pub fn placement_of(window: usize) -> Placement {
    let mut place = Placement { size: size_of::<Placement>() as u32, ..Placement::default() };
    call!(GetWindowPlacement, window, &mut place);
    place
}

/// Takes our bar and the frame off the screen, as Windows does when it isn't a
/// test.
pub fn leaves(c: &Config, full: Rect, work: Rect) -> Rect {
    let room = |edge: &str| scaled(if c.bar == "own" && c.position == edge { c.size } else { c.frame });
    Rect::new(
        work.left.max(full.left + room("left")),
        work.top.max(full.top + room("top")),
        work.right.min(full.right - room("right")),
        work.bottom.min(full.bottom - room("bottom")),
    )
}
