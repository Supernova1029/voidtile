//! The program itself: what Windows tells us, and what happens then.

use crate::bar::Bar;
use crate::canvas::{GREY_TEXT, ZOOM};
use crate::choices::GAME_MODE;
use crate::config::*;
use crate::desk::*;
use crate::keyboard::*;
use crate::layout::Rect;
use crate::manager::*;
use crate::notices::say;
use crate::state::put_back;
use crate::taskbar::*;
use crate::tile::Tile;
use crate::win32::*;
use crate::words::{cut, filled, Done};
use crate::*;
use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::Duration;

/// To look at the windows again.
pub const TIMER_UPDATE: usize = 1;
pub const TIMER_CLOCK: usize = 2;
pub const TIMER_MOUSE: usize = 3;
pub const TIMER_TITLE: usize = 4;
pub const TIMER_RELOAD: usize = 5;
pub const TIMER_SETTLE: usize = 6;
pub const TIMER_GLIDE: usize = 7;
pub const TIMER_LOCK: usize = 8;
pub const TIMER_TRAY: usize = 9;
pub const TIMER_SLIDE: usize = 10;
pub const TIMER_PAPER: usize = 11;
pub const TIMER_SWITCH: usize = 12;
pub const TIMER_VEIL: usize = 13;
const TIMER_LOCK_2: usize = TIMER_LOCK + 100;

const MSG_TRAY: u32 = WM_APP + 1;
pub const MSG_RELOAD: u32 = WM_APP + 2;
pub const MSG_QUIT: u32 = WM_APP + 3;
/// Only for tests, as the next one.
const MSG_FRONT: u32 = WM_APP + 4;
const MSG_REPORT: u32 = WM_APP + 5;
/// The mouse holds a window, moves, and lets go.
pub const MSG_GRAB: u32 = WM_APP + 6;
pub const MSG_HELD: u32 = WM_APP + 7;
pub const MSG_LET_GO: u32 = WM_APP + 8;
/// Only for tests.
const MSG_MOUSE: u32 = WM_APP + 9;
/// Something new to show.
pub const MSG_FRESH: u32 = WM_APP + 11;
/// Give back memory.
pub const MSG_TIDY: u32 = WM_APP + 12;
/// Only for tests.
const MSG_PICTURE: u32 = WM_APP + 13;
/// There are messages to show.
pub const MSG_SAY: u32 = WM_APP + 14;
/// Caps Lock or Num Lock was pressed.
pub const MSG_LOCK: u32 = WM_APP + 15;
/// It is known how bright the screen is.
const MSG_LIGHT: u32 = WM_APP + 16;
/// The next step when workspaces change.
pub const MSG_SLIDE: u32 = WM_APP + 17;
/// The wallpaper behind the corners is known.
pub const MSG_BACKDROP: u32 = WM_APP + 18;
/// A key while the user changes windows.
pub const MSG_SWITCH: u32 = WM_APP + 19;
/// A new window is there.
const MSG_NOW: u32 = WM_APP + 20;
/// And it is hidden until it is in its place.
pub const MSG_VEIL: u32 = WM_APP + 21;

/// Somebody asks something, see talk.
pub const MSG_ASKED: u32 = WM_APP + 22;
/// There is something to do because of what happened.
pub const MSG_DUE: u32 = WM_APP + 23;

/// Go to a window in another workspace.
pub const MSG_GO: u32 = WM_APP + 24;

const MENU_SETTINGS: usize = 1;
const MENU_FILE: usize = 2;
const MENU_PAUSE: usize = 3;
const MENU_QUIT: usize = 4;

pub const EVENT_FRONT: u32 = 0x0003;
const EVENT_DRAG: u32 = 0x000A;
const EVENT_DROP: u32 = 0x000B;
pub const EVENT_MINIMIZE: u32 = 0x0016;
const EVENT_BACK: u32 = 0x0017;
pub const EVENT_CREATE: u32 = 0x8000;
const EVENT_DESTROY: u32 = 0x8001;
pub const EVENT_SHOW: u32 = 0x8002;
const EVENT_HIDE: u32 = 0x8003;
const EVENT_MOVE: u32 = 0x800B;
const EVENT_TITLE: u32 = 0x800C;
const EVENT_CLOAK: u32 = 0x8017;
pub const EVENT_UNCLOAK: u32 = 0x8018;

/// Everything that belongs to the thread of the windows.
pub struct App {
    path: PathBuf,
    pub manager: Manager,
    pub bar: RefCell<Option<Rc<Bar>>>,
    pub shell: shell::Shell,
    pub guests: guest::Guests,
    pub window: Cell<usize>,
    hooks: RefCell<Vec<usize>>,
    /// How many shortcuts Windows knows.
    keys: Cell<usize>,
    /// The message that Windows made a new taskbar.
    pub new_bar: Cell<u32>,
    /// The window under the mouse.
    over: Cell<usize>,
    loaded: Cell<bool>,
    fonts: RefCell<Vec<PathBuf>>,
    dragged: Cell<usize>,
    /// How often we tried to read the settings.
    tries: Cell<u32>,
    /// Say that they were read.
    tell: Cell<bool>,
    /// Whether the power was.
    plugged: Cell<u8>,
    /// How bright the screen should be, once it is known.
    light: RefCell<Vec<String>>,
    /// Settings that only count until the file is read again: what they are for,
    /// and how they are written.
    extra: RefCell<Vec<(String, String)>>,
    // The window in front is watched more closely, see watch.
    watcher: Cell<usize>,
    watched: Cell<usize>,
    shape: Cell<Shape>,
}

thread_local! {
    static APP: OnceCell<&'static App> = const { OnceCell::new() };
}

/// The program. Only the thread of the windows may ask for it.
pub fn app() -> &'static App {
    APP.with(|app| *app.get().expect("only for the thread of the windows"))
}

/// The other files that belong to the settings.
static WATCHED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// Tells the one who watches them that the settings were read again.
static REREAD: AtomicUsize = AtomicUsize::new(0);
/// A test may not end while this is true.
static ENDING: AtomicBool = AtomicBool::new(false);

pub fn run(path: PathBuf) {
    let config = Rc::new(load_config(&path));
    let app: &'static App = Box::leak(Box::new(App {
        path,
        manager: Manager::new(config),
        bar: RefCell::default(),
        shell: shell::Shell::default(),
        guests: guest::Guests::default(),
        window: Cell::default(),
        hooks: RefCell::default(),
        keys: Cell::default(),
        new_bar: Cell::default(),
        over: Cell::default(),
        loaded: Cell::default(),
        fonts: RefCell::default(),
        dragged: Cell::default(),
        tries: Cell::default(),
        tell: Cell::default(),
        plugged: Cell::default(),
        light: RefCell::default(),
        extra: RefCell::default(),
        watcher: Cell::default(),
        watched: Cell::default(),
        shape: Cell::default(),
    }));
    APP.with(|one| _ = one.set(app));
    app.run();
}

extern "system" fn main_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    if APP.with(|app| app.get().is_none_or(|app| app.window.get() != window)) {
        return otherwise(window, id, w, l); // it isn't ready yet
    }
    app().handle(id, w, l)
}

extern "system" fn event_proc(_hook: usize, event: u32, window: usize, object: i32, child: i32, _thread: u32, _time: u32) {
    if object == 0 && child == 0 && window != 0 {
        app().event(event, window);
    }
}

impl App {
    pub fn config(&self) -> Rc<Config> {
        self.manager.config()
    }

    fn bar(&self) -> Option<Rc<Bar>> {
        self.bar.borrow().clone()
    }

    fn run(&self) {
        let m = &self.manager;
        self.window.set(new_window("voidtile.main", "voidtile", main_proc, 0, EX_TOOL, Rect::new(0, 0, 1, 1)));
        MAIN.store(self.window.get(), Relaxed);
        self.new_bar.set(call!(RegisterWindowMessageW, wide("TaskbarCreated").as_ptr()) as u32);
        veil::watch_new();
        m.read_given();
        m.save();
        self.plugged.set(sensors::power_now().plugged);
        start_guard();
        self.apply();
        self.listen();
        REREAD.store(call!(CreateEventW, 0, 0, 0, 0), Relaxed);
        let path = self.path.clone();
        beside(move || watch_file(path));
        beside(talk::serve);
        for line in &self.config().start {
            self.exec(line);
        }

        let mut message = Message::default();
        loop {
            match call!(GetMessageW, &mut message, 0, 0, 0) as i32 {
                0 => break,
                got if got < 0 => sleep(Duration::from_millis(10)), // something went wrong, but that is no reason to stop
                _ => {
                    call!(TranslateMessage, &message);
                    call!(DispatchMessageW, &message);
                }
            }
        }
        ENDING.store(true, Relaxed);
        talk::end();
        for hook in self.hooks.take().into_iter().chain([self.watcher.get()]).filter(|hook| *hook != 0) {
            call!(UnhookWinEvent, hook);
        }
        m.end_slide();
        guest::end();
        m.unveil_all();
        m.keep_given();
        shell::end();
        if let Some(bar) = self.bar.take() {
            bar.close();
        }
        self.tray(2);
        tray::end();
        put_back();
    }

    /// Is called when the list of windows or the focus changed.
    pub fn changed(&self) {
        guest::overlook();
        let front = shell::in_use();
        let below = full_screen(front) && monitor_of(front) == primary_monitor();
        shell::make_way(below);
        if let Some(bar) = self.bar() {
            bar.make_way(below);
            bar.redraw();
        }
        talk::notice();
    }

    pub fn redraw_bar(&self) {
        if let Some(bar) = self.bar() {
            bar.redraw();
        }
    }

    /// Puts the settings into use, at the start and whenever they change.
    fn apply(&self) {
        let (m, c) = (&self.manager, self.config());
        option::forget_trial();
        pictures::write_colours(&c);
        m.skip.borrow_mut().clear();
        m.habits.borrow_mut().clear(); // the smallest size may be another one now
        guest::sort();
        let (mut kept, mut come) = (m.list(), Vec::new());
        kept.retain(|t| {
            t.known.set(false);
            t.least.set(Default::default());
            match c.treat(&t.exe.borrow(), &t.title()) {
                "ignore" => {
                    plain(t.window);
                    t.trim.drop_pieces();
                    t.lid.open();
                    if m.first.borrow().get(&t.window).is_some_and(|one| one.away) {
                        if veil::unstow(t.window) {
                            let _ = veil::cloak(t.window, false);
                        }
                        call!(ShowWindowAsync, t.window, SW_SHOW_NO_FOCUS);
                        m.away(t, false);
                    }
                    return false;
                }
                "float" => t.floating.set(true),
                "guest" => {
                    t.trim.drop_pieces();
                    t.lid.open();
                    come.push(t.clone());
                    return false;
                }
                _ => {}
            }
            true
        });
        m.tiles.replace(kept);
        come.into_iter().for_each(guest::take);
        if !self.loaded.replace(true) {
            // Remember where the windows are before the taskbar changes, because
            // Windows moves some of them then.
            m.refresh();
        }

        if let Some(bar) = self.bar.take() {
            bar.close();
        }
        if m.only.is_empty() {
            self.set_taskbar(c.bar != "windows");
            // If they were hidden before we came, they stay as they were.
            let (hide, list) = (!c.icons, icon_list());
            if hide != m.no_icons.get() && (!hide || list != 0 && is!(IsWindowVisible, list)) {
                m.no_icons.set(hide);
                m.save();
                show_icons(!hide);
            }
        }
        let open = shell::close_for_now(); // they stay open
        items::drop_fonts();
        self.set_fonts(&c);
        ZOOM.store(c.zoom, Relaxed);
        GREY_TEXT.store(c.grey, Relaxed);
        _ = WATCHED.lock().map(|mut all| all.clone_from(&c.files));
        if REREAD.load(Relaxed) != 0 {
            call!(SetEvent, REREAD.load(Relaxed));
        }
        if c.bar == "own" {
            self.bar.replace(Some(Bar::new()));
        }
        shell::build(&c);
        shell::open_again(open);
        tray::set_use(c.uses_kind("tray"));
        self.tray(0);
        notices::watch_changes(&c);
        notices::prime(&c);
        self.set_keys(&c);
        self.set_clock();
        if c.follow_mouse {
            set_timer(TIMER_MOUSE, 80);
        } else {
            kill_timer(TIMER_MOUSE);
        }
        if c.has_problems() && self.bar.borrow().is_none() {
            tell(&format!("There is a mistake in voidtile.conf:\n\n{}", c.problems.borrow().join("\n")));
        }
        settings::update();
        self.soon(1);
    }

    fn set_taskbar(&self, hide: bool) {
        let m = &self.manager;
        if hide == m.hidden.get() {
            return;
        }
        m.hidden.set(hide);
        if hide {
            m.taskbar.set(taskbar_state());
            m.room.set(about_monitor(primary_monitor()).work);
            m.save(); // before it happens, for the helper
            hide_taskbar();
        } else {
            show_taskbar(m.taskbar.get());
            m.save();
        }
    }

    /// Registers the shortcuts. Windows doesn't give us one that another program
    /// already has.
    fn set_keys(&self, c: &Config) {
        for i in 0..self.keys.get() {
            call!(UnregisterHotKey, self.window.get(), i);
        }
        self.keys.set(c.binds.len());
        let mut keys = Keys::default();
        for (i, b) in c.binds.iter().enumerate() {
            let which = (b.mods, b.key);
            if b.key == WHEEL_UP || b.key == WHEEL_DOWN {
                keys.wheels.insert(which, i);
                continue;
            }
            if b.key == KEY_SUPER {
                keys.taken.insert(SUPER_ALONE, i);
                continue;
            }
            // These may repeat while held down.
            let again = matches!(b.action, "resize" | "resizeactive") || matches!(b.action, "volume" | "brightness") && b.more != "mute";
            if !b.part.is_empty() || b.action == "switch" {
                // Windows has its own for these.
                let how = match b.action {
                    "switch" if b.more == "all" => SWITCHES | SWITCHES_ALL,
                    "switch" => REPEATS | SWITCHES,
                    _ if again => REPEATS,
                    _ => 0,
                };
                keys.taken.insert(which, i | how);
                continue;
            }
            let once = if again { 0 } else { 0x4000 };
            if !is_done(call!(RegisterHotKey, self.window.get(), i, b.mods | once, b.key)) {
                if b.mods & MOD_SUPER != 0 {
                    keys.taken.insert(which, i | if again { REPEATS } else { 0 });
                } else {
                    c.problem(format!("{}: another program already uses this shortcut", b.place));
                }
            }
        }
        keys.grabs = c.grabs.iter().map(|b| ((b.mods, b.key), b.action == "resizewindow")).collect();
        if self.manager.only.is_empty() {
            catch(keys);
        }
    }

    /// Wakes up when the clock on the bar has to change, and not before.
    fn set_clock(&self) {
        kill_timer(TIMER_CLOCK);
        if self.bar.borrow().is_some() {
            set_timer(TIMER_CLOCK, bar::next_change(&self.config()) + 20);
        }
    }

    /// Loads the fonts from the settings, only for this program.
    fn set_fonts(&self, c: &Config) {
        let before = self.fonts.replace(c.font_list.clone());
        let name = |one: &Path| wide(&one.to_string_lossy());
        for one in before.iter().filter(|one| !c.font_list.contains(one)) {
            call!(RemoveFontResourceExW, name(one).as_ptr(), 0x10, 0);
        }
        for one in c.font_list.iter().filter(|one| !before.contains(one)) {
            call!(AddFontResourceExW, name(one).as_ptr(), 0x10, 0);
        }
    }

    pub fn soon(&self, ms: i32) {
        set_timer(TIMER_UPDATE, ms.max(1) as usize);
    }

    /// Asks Windows to tell us when something happens to a window. In between,
    /// the program sleeps.
    fn listen(&self) {
        let ranges = [
            (EVENT_FRONT, EVENT_FRONT),
            (EVENT_DRAG, EVENT_DROP),
            (EVENT_MINIMIZE, EVENT_BACK),
            (EVENT_CREATE, EVENT_HIDE),
            (EVENT_TITLE, EVENT_TITLE),
            (EVENT_CLOAK, EVENT_UNCLOAK),
        ];
        self.hooks.replace(ranges.iter().map(|(from, to)| call!(SetWinEventHook, *from, *to, 0, event_proc as *const (), 0, 0, 2)).collect());
        self.watch(in_front());
    }

    /// Asks to hear when the window in front moves. Only then do we notice that it
    /// was maximized or fills the screen. For all windows at once, we would wake
    /// up with every movement of the mouse.
    fn watch(&self, window: usize) {
        if self.watched.get() == window || self.hooks.borrow().is_empty() {
            return;
        }
        let before = self.watcher.replace(0);
        if before != 0 {
            call!(UnhookWinEvent, before);
        }
        self.watched.set(window);
        self.shape.set(shape_of(window));
        if window == 0 || process_of(window) == std::process::id() {
            return;
        }
        let mut process = 0u32;
        let thread = call!(GetWindowThreadProcessId, window, &mut process) as u32;
        self.watcher.set(call!(SetWinEventHook, EVENT_MOVE, EVENT_MOVE, 0, event_proc as *const (), process, thread, 2));
    }

    pub fn event(&self, event: u32, window: usize) {
        let m = &self.manager;
        if guest::event(event, window) {
            return;
        }
        match event {
            EVENT_CREATE => m.expect(window),
            EVENT_FRONT => {
                if !is!(IsWindowVisible, window) {
                    m.expect(window); // folders say so before they show themselves
                }
                if m.hidden.get() {
                    keep_taskbar_hidden(); // Windows sometimes brings it back
                }
                tray::raise();
                if m.no_icons.get() {
                    show_icons(false);
                }
                if let Some(bar) = self.bar() {
                    bar.redraw();
                }
                self.watch(window);
                m.follow(window);
                m.lid_again(window);
                let c = self.config();
                self.soon(if c.layout == "follow" { c.delay } else { 1 });
            }
            EVENT_MOVE => {
                let shape = shape_of(window);
                if window == self.watched.get() && shape != self.shape.get() {
                    m.reshaped(window, self.shape.replace(shape), shape);
                    self.soon(50);
                }
                if m.dragging.get() {
                    m.lids(); // they go along
                }
            }
            EVENT_DRAG => {
                let t = m.find(window);
                m.dragging.set(t.is_some());
                self.dragged.set(window);
                if let Some(t) = t {
                    t.glide.set(None);
                }
            }
            EVENT_DROP => {
                if m.dragging.replace(false) {
                    m.dropped(window);
                    self.soon(1);
                }
            }
            EVENT_TITLE => {
                if m.find(window).is_some() {
                    set_timer(TIMER_TITLE, 300);
                } else if self.is_new(window) {
                    self.now(); // it had no title until now, so it could have been anything
                }
            }
            EVENT_DESTROY | EVENT_HIDE | EVENT_CLOAK | EVENT_MINIMIZE => {
                if window == self.dragged.get() {
                    m.dragging.set(false); // it went away while the user held it
                    m.held.replace(None);
                }
                if let Some(t) = m.find(window) {
                    if event == EVENT_MINIMIZE && t.wish.get() == Some(SW_SHOW_NO_FOCUS) {
                        t.wish.set(None); // the user minimized it, so don't bring it back
                    }
                    self.soon(30);
                }
            }
            EVENT_SHOW | EVENT_UNCLOAK | EVENT_BACK => self.appeared(event, window),
            _ => {}
        }
    }

    fn appeared(&self, event: u32, window: usize) {
        let m = &self.manager;
        if event != EVENT_BACK {
            notices::popup(window);
        }
        if m.hidden.get() && event == EVENT_SHOW {
            // Windows shows its taskbar again now and then.
            let name = class_of(window);
            if (name == "Shell_TrayWnd" || name == "Shell_SecondaryTrayWnd") && window != tray::window() {
                call!(ShowWindowAsync, window, SW_HIDE);
                return;
            }
        }
        if event != EVENT_BACK && self.is_new(window) {
            m.hide(window);
            self.now();
        } else if style_of(window) & WS_CHILD == 0 {
            self.soon(60);
        }
    }

    pub fn handle(&self, id: u32, w: usize, l: usize) -> usize {
        let m = &self.manager;
        match id {
            WM_HOTKEY => {
                if let Some(b) = self.config().binds.get(w) {
                    self.act(b);
                }
            }
            WM_TIMER => self.timer(w),
            WM_DISPLAY | WM_SETTING => {
                self.surroundings(id == WM_DISPLAY, w == 0x14);
                return otherwise(self.window.get(), id, w, l);
            }
            WM_END_SESSION => {
                // The user turns the PC off or logs out. Windows remembers how its
                // taskbar was, so that has to be right now.
                if w != 0 {
                    put_back();
                    std::process::exit(0);
                }
            }
            MSG_TRAY => {
                if matches!(l as u32 & 0xffff, WM_RIGHT_UP | WM_LEFT_UP) {
                    self.menu();
                }
            }
            MSG_RELOAD => {
                self.tell.set(true);
                self.extra.take();
                set_timer(TIMER_RELOAD, 80);
            }
            MSG_FRONT if pretending() => activate(l),
            MSG_GRAB => m.grab(unpack(l), w == 1),
            MSG_HELD => {
                mouse::MOVED.store(false, Relaxed);
                m.drag(unpack(l));
            }
            MSG_LET_GO => {
                m.let_go(unpack(l));
                self.soon(1);
            }
            MSG_MOUSE if pretending() => _ = MOUSE.lock().map(|mut at| *at = Some(unpack(l))),
            MSG_PICTURE if pretending() => preview::draw(),
            MSG_FRESH => shell::fresh(),
            MSG_SLIDE => {
                slide::STEP_ASKED.store(false, Relaxed);
                m.slide_step();
            }
            MSG_VEIL => {
                m.veil(w, true);
                self.now();
            }
            MSG_NOW => self.timer(TIMER_UPDATE),
            MSG_ASKED => talk::handle(),
            MSG_DUE => talk::do_due(),
            MSG_GO => {
                if let Some(t) = m.find(w).filter(|t| !m.on(t)) {
                    m.go_to(t.workspace.get());
                    activate(w);
                }
            }
            MSG_SWITCH => switcher::key(w, l == 1),
            MSG_BACKDROP => m.arrived(),
            MSG_SAY => notices::say_changes(),
            MSG_LIGHT => {
                for how in self.light.take() {
                    if sensors::brightness_fresh() {
                        self.brightness(&how);
                    }
                }
            }
            MSG_LOCK => {
                notices::pretend_locks(l);
                set_timer(if w == 0x90 { TIMER_LOCK_2 } else { TIMER_LOCK }, 40);
                // Windows counts it after us
            }
            WM_POWER => {
                self.power_changed(w == 0xA);
                return otherwise(self.window.get(), id, w, l);
            }
            MSG_TIDY => tidy(),
            MSG_REPORT if pretending() => m.report(),
            MSG_QUIT => _ = call!(PostQuitMessage, 0),
            MSG_FRONT | MSG_MOUSE | MSG_PICTURE | MSG_REPORT => {}
            _ if id == self.new_bar.get() => {
                if !tray::is_ours() {
                    self.taskbar_is_new();
                    return otherwise(self.window.get(), id, w, l);
                }
            }
            _ => return otherwise(self.window.get(), id, w, l),
        }
        0
    }

    /// Is for another resolution, or another setting of Windows.
    fn surroundings(&self, display: bool, wallpaper: bool) {
        if let Some(bar) = self.bar().filter(|_| display) {
            bar.settle();
        }
        self.soon(200);
        if display || wallpaper {
            self.manager.redecorate();
            set_timer(TIMER_PAPER, 1500); // Windows fades to the new one
        }
        let c = self.config();
        if wallpaper && !display && c.colours == "wallpaper" {
            set_timer(TIMER_RELOAD, 200); // new wallpaper, new colours
        }
        if display && self.loaded.get() {
            shell::build(&c);
            shell::fresh();
        }
    }

    fn power_changed(&self, matters: bool) {
        let state = sensors::power_now();
        if !matters || self.plugged.replace(state.plugged) == state.plugged {
            return;
        }
        if state.percent <= 100 {
            if state.plugged == 1 {
                say("charging", "battery", "Charging", &format!("{}% full", state.percent));
            } else {
                say("charging", "battery", "On battery", &format!("{}% left", state.percent));
            }
        }
        shell::fresh();
    }

    fn taskbar_is_new(&self) {
        tray::raise();
        set_timer(TIMER_TRAY, 1500);
        self.tray(0);
        if self.manager.hidden.get() {
            hide_taskbar();
        }
        // The new one doesn't know about the room that we took.
        if let Some(bar) = self.bar() {
            bar.join();
            bar.settle();
        }
        shell::build(&self.config());
        self.soon(500);
    }

    fn is_new(&self, window: usize) -> bool {
        let m = &self.manager;
        m.ready.get() && m.find(window).is_none() && m.wanted(window)
    }

    /// Looks at everything as soon as the rest of this message is done. A timer
    /// would take 10 milliseconds or more, and begins anew with each other event.
    fn now(&self) {
        post(MSG_NOW, 0, 0);
    }

    fn timer(&self, which: usize) {
        let m = &self.manager;
        match which {
            TIMER_VEIL => {
                if !m.lift() {
                    kill_timer(which);
                }
            }
            TIMER_UPDATE => {
                kill_timer(which);
                m.update();
                switcher::again();
                if m.hidden.get() {
                    keep_taskbar_hidden();
                }
                set_timer(TIMER_SETTLE, 150);
                curtain::arm(in_front(), false);
            }
            TIMER_GLIDE => {
                if !m.glide_step() {
                    kill_timer(which);
                }
            }
            TIMER_SETTLE => {
                match m.settle() {
                    0 => kill_timer(which),
                    wait => set_timer(which, wait),
                }
                curtain::arm(in_front(), false);
            }
            TIMER_CLOCK => {
                if let Some(bar) = self.bar() {
                    bar.redraw();
                }
                self.set_clock();
            }
            TIMER_TITLE => {
                kill_timer(which);
                for t in m.list() {
                    t.title.replace(text_of(t.window).into());
                    t.icon.set(icon_of(t.window));
                    if t.exe.borrow().eq_ignore_ascii_case(STORE_FRAME) {
                        t.exe.replace(program_in(t.window, t.process)); // what is in it may come later
                    }
                }
                self.redraw_bar();
                talk::notice();
            }
            TIMER_RELOAD => {
                kill_timer(which);
                self.reload();
            }
            TIMER_LOCK | TIMER_LOCK_2 => {
                kill_timer(which);
                notices::say_lock(which == TIMER_LOCK_2);
            }
            TIMER_TRAY => {
                // the new taskbar is ready
                kill_timer(which);
                tray::ask_again();
            }
            TIMER_MOUSE => self.follow_mouse(),
            TIMER_PAPER => {
                kill_timer(which);
                m.redecorate();
                m.trims();
            }
            TIMER_SWITCH => switcher::step(),
            TIMER_SLIDE => m.slide_step(),
            _ => {}
        }
    }

    fn reload(&self) {
        // Some editors take the file away for a moment while they save it.
        let Ok(text) = read_text(&self.path) else {
            self.tries.set(self.tries.get() + 1);
            if self.tries.get() < 20 {
                set_timer(TIMER_RELOAD, 250);
            }
            return;
        };
        self.tries.set(0);
        self.put_to_use(config_from(&self.path, &text, &self.extra_text()));
        if self.tell.replace(false) {
            talk::settings_read();
            if !self.config().has_problems() {
                say("reload", "settings", "Settings read again", "");
            }
        }
    }

    fn put_to_use(&self, c: Config) {
        if c.share != self.config().share {
            self.manager.share.set(c.share);
        }
        self.manager.config.replace(Rc::new(c));
        self.apply();
    }

    fn extra_text(&self) -> String {
        self.extra.borrow().iter().map(|(_, text)| text.as_str()).collect()
    }

    /// Changes a setting until the file is read again: general:gaps_in, or a word
    /// that stands outside of the sections, such as bind.
    pub fn keyword(&self, name: &str, value: &str) -> Done {
        if name == "exec-once" {
            return Err("That only counts at the start. Use: dispatch exec".into());
        }
        let text = match name.rsplit_once(':') {
            Some((section, key)) => format!("{section} {{\n{key} = {value}\n}}\n"),
            None => format!("{name} = {value}\n"),
        };
        let file = read_text(&self.path).map_err(|why| why.to_string())?;
        let before = self.extra.borrow().clone();
        // The new value takes the place of the last one, but some can be there
        // more than once.
        let once = name.contains(':') && !["panel ", "animations:", "colors:"].iter().any(|one| name.starts_with(one));
        self.extra.borrow_mut().retain(|(one, _)| !once || one != name);
        self.extra.borrow_mut().push((name.to_string(), text));
        let c = config_from(&self.path, &file, &self.extra_text());
        let old = self.config();
        let wrong = c.problems.borrow().iter().find(|one| !old.problems.borrow().contains(one)).cloned();
        if let Some(wrong) = wrong {
            self.extra.replace(before);
            return Err(wrong.split_once(": ").map_or(wrong.clone(), |(_, why)| why.to_string()));
        }
        self.put_to_use(c);
        Ok(())
    }

    /// Gives the value of a setting, such as general:gaps_in.
    pub fn option_now(&self, name: &str) -> Option<String> {
        let text = read_text(&self.path).unwrap_or_default() + "\n" + &self.extra_text();
        parse_for(&text, self.path.parent().unwrap_or(Path::new("")), name).1
    }

    /// Gives the focus to the window under the mouse, once it stays there.
    fn follow_mouse(&self) {
        if self.manager.paused.get() || is_pressed(1) {
            return;
        }
        let window = window_at(cursor());
        if self.over.replace(window) == window && window != in_front() && self.manager.find(window).is_some() && !full_screen(in_front()) {
            activate(window);
        }
    }

    /// Does what belongs to a shortcut or a click.
    pub fn act(&self, b: &Bind) {
        let _ = self.try_act(b, None);
    }

    /// Does that, for the window in use or for another one, and tells what is in
    /// the way.
    pub fn try_act(&self, b: &Bind, target: Option<&Tile>) -> Done {
        let more = b.more.as_str();
        match b.action {
            "exec" => self.exec(more),
            "run" => facts::run_alone(more, Vec::new()),
            "app" => self.open_app(more),
            "terminal" => self.terminal(),
            "settings" => settings::open(),
            "reload" => post(MSG_RELOAD, 0, 0),
            "pause" => self.pause(),
            "panic" => _ = call!(PostQuitMessage, 0),
            "panel" => shell::toggle(more),
            "volume" => self.volume(more),
            "media" => self.media(more),
            "power" => power(more),
            "wallpaper" => pictures::next_wallpaper(&self.config(), more),
            "brightness" => self.brightness(more),
            "toggle" => self.toggle(more),
            "colors" => self.colors(more),
            "notifications" => {
                notices::dismiss(0);
                shell::fresh();
            }
            "startmenu" => self.start_menu(more),
            "switch" => switcher::switch_windows(more),
            _ if self.manager.paused.get() => return Err("Tiling is paused.".into()),
            _ => {
                let done = self.manager.act(b.action, more, target);
                set_timer(TIMER_SETTLE, 150);
                return done;
            }
        }
        Ok(())
    }

    fn media(&self, what: &str) {
        if pretending() {
            did(&format!("media {what}"));
            return;
        }
        match what {
            "play" => press(0xB3),
            "next" => press(0xB0),
            "previous" => press(0xB1),
            "stop" => press(0xB2),
            _ => self.player(what == "close"),
        }
    }

    /// Goes to the window of what is playing, or closes it.
    fn player(&self, end: bool) {
        /// These are not closed when the music should end: the other tabs are
        /// worth more than that.
        const BROWSERS: [&str; 10] = ["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "zen", "arc", "librewolf", "chromium"];
        let name = media::now_playing().player.to_lowercase();
        for t in self.manager.list() {
            let exe = without_ending(&t.exe.borrow()).to_lowercase();
            if name.is_empty() || exe.is_empty() || !name.contains(&exe) && !exe.contains(&name) {
                continue;
            }
            if end && BROWSERS.contains(&exe.as_str()) {
                press(0xB2);
            } else if end {
                call!(PostMessageW, t.window, WM_CLOSE, 0, 0);
            } else {
                if !self.manager.on(&t) {
                    self.manager.go_to(t.workspace.get());
                }
                activate(t.window);
            }
            return;
        }
    }

    fn volume(&self, how: &str) {
        let Some(mut s) = sound::read() else { return };
        if how == "mute" {
            s.muted = !s.muted;
        } else {
            (s.level, s.muted) = (changed_by(s.level, how), false);
        }
        sound::write(s);
        shell::volume_changed();
    }

    fn brightness(&self, how: &str) {
        let fresh = sensors::brightness_fresh();
        let now = sensors::brightness();
        if !fresh {
            // It may have been changed elsewhere.
            if self.light.borrow().is_empty() {
                beside(|| {
                    for _ in 0..60 {
                        if sensors::brightness_fresh() {
                            break;
                        }
                        sleep(Duration::from_millis(50));
                    }
                    post(MSG_LIGHT, 0, 0);
                });
            }
            self.light.borrow_mut().push(how.to_string());
        } else if !now.text.is_empty() {
            // or this screen can't do it
            sensors::set_brightness(changed_by(now.part, how).clamp(0.0, 1.0));
            shell::volume_changed();
        }
    }

    /// Turns one of the quick buttons on or off.
    pub fn toggle(&self, what: &str) {
        match what {
            "wifi" => connect::switch_wifi(),
            "bluetooth" => connect::switch_bluetooth(),
            "microphone" => {
                if let Some(muted) = sound::microphone_muted() {
                    sound::mute_microphone(!muted);
                    facts::forget("microphone_on");
                    let icon = if muted { "microphone" } else { "microphone_off" };
                    say("microphone", icon, &format!("The microphone is {}", on_off(muted)), "");
                }
            }
            "do_not_disturb" => notices::switch_quiet(),
            "game_mode" => {
                let on = !GAME_MODE.fetch_xor(true, Relaxed);
                say("game_mode", "game", &format!("Game mode is {}", on_off(on)), if on { "No movement, shadows and gaps" } else { "" });
                set_timer(TIMER_RELOAD, 1);
            }
            _ => {}
        }
        shell::fresh();
    }

    /// Goes to light or dark colours, and remembers that. `auto` is what the
    /// settings say.
    pub fn colors(&self, how: &str) {
        let how = match how {
            "toggle" if self.config().light => "dark",
            "toggle" => "light",
            how => how,
        };
        let (mode, icon, words) = match how {
            "light" => ("light", "sun", "Light colours"),
            "auto" => ("", "colours", "Colours as in the settings"),
            _ => ("dark", "moon", "Dark colours"),
        };
        choices::set_mode(mode);
        say("colors", icon, words, "");
        set_timer(TIMER_RELOAD, 1);
    }

    fn pause(&self) {
        self.manager.paused.set(!self.manager.paused.get());
        self.soon(1);
    }

    /// Opens our start menu, or that of Windows.
    fn start_menu(&self, which: &str) {
        if which.is_empty() && self.config().replace.contains(&"start") {
            shell::toggle("start");
        } else if pretending() {
            did("startmenu");
        } else {
            send_input(&[Input::key(0x5B, false).marked(NOT_FOR_US), Input::key(0x5B, true).marked(NOT_FOR_US)]);
        }
    }

    /// Starts a program. The name may be in quotes.
    pub fn exec(&self, line: &str) {
        let (name, more) = match line.strip_prefix('"') {
            Some(rest) => rest.split_once('"').unwrap_or((rest, "")),
            None => cut(line, ' '),
        };
        if !shell_open(&filled(name), &filled(more.trim())) {
            tell(&format!("This couldn't be started:\n\n{line}"));
        }
    }

    /// Opens the terminal from the settings. PowerShell and the old command prompt
    /// run in Windows Terminal, if that is there.
    fn terminal(&self) {
        let c = self.config();
        let own = match c.terminal.as_str() {
            "powershell" => Some("powershell.exe -NoLogo"),
            "cmd" => Some("cmd.exe"),
            _ => None,
        };
        let line = match own {
            None => c.terminal.clone(),
            Some(own) if std::fs::symlink_metadata(filled(r"%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe")).is_ok() => {
                format!(r#"wt.exe -w new -d "%USERPROFILE%" {own}"#)
            }
            Some(own) => own.to_string(),
        };
        if pretending() {
            did(&format!("terminal {line}"));
        } else {
            self.exec(&line);
        }
    }

    /// Starts a program by its name in the Start menu, or else as a command.
    pub fn open_app(&self, name: &str) {
        if pretending() {
            did(&format!("open {name}"));
        } else {
            let name = name.to_string();
            with_objects(move || {
                // Reading the list takes a moment.
                match programs::best_match(&name) {
                    Some(path) => _ = shell_open(&path, ""),
                    None => post_exec(&name),
                }
            });
        }
    }

    fn open_file(&self) {
        edit(&self.path);
    }

    /// Opens the file with the mistake that the bar shows.
    pub fn open_wrong(&self) {
        edit(self.config().wrong_file().unwrap_or(&self.path));
    }

    /// The file with the settings.
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn menu(&self) {
        let menu = call!(CreatePopupMenu);
        let add = |id: usize, text: &str| call!(AppendMenuW, menu, 0, id, wide(text).as_ptr());
        add(MENU_SETTINGS, "Settings");
        add(MENU_FILE, "Open voidtile.conf");
        add(MENU_PAUSE, if self.manager.paused.get() { "Continue tiling" } else { "Pause tiling" });
        call!(AppendMenuW, menu, 0x800, 0, 0);
        add(MENU_QUIT, "Put everything back and quit");
        let at = cursor();
        call!(SetForegroundWindow, self.window.get()); // or the menu wouldn't close by itself
        let chosen = call!(TrackPopupMenu, menu, 0x100 | 0x20, at.x, at.y, 0, self.window.get(), 0) as u32 as usize;
        call!(DestroyMenu, menu);
        match chosen {
            MENU_SETTINGS => settings::open(),
            MENU_FILE => self.open_file(),
            MENU_PAUSE => self.pause(),
            MENU_QUIT => _ = call!(PostQuitMessage, 0),
            _ => {}
        }
    }

    /// Adds (0) or removes (2) the icon next to the Windows clock.
    fn tray(&self, what: u32) {
        #[repr(C)]
        struct NotifyIcon {
            size: u32,
            window: usize,
            id: u32,
            flags: u32,
            callback: u32,
            icon: usize,
            tip: [u16; 128],
            rest: [u32; 170],
        }
        if !self.manager.only.is_empty() {
            return;
        }
        let mut n = NotifyIcon {
            size: size_of::<NotifyIcon>() as u32,
            window: self.window.get(),
            id: 1,
            flags: 7,
            callback: MSG_TRAY,
            icon: call!(LoadIconW, 0, 32512),
            tip: [0; 128],
            rest: [0; 170],
        };
        n.tip.iter_mut().zip(wide("voidtile")).for_each(|(to, one)| *to = one);
        call!(Shell_NotifyIconW, what, &n);
    }
}

/// Starts something as a double-click on it would, and tells whether that worked.
pub fn shell_open(name: &str, more: &str) -> bool {
    let home = filled("%USERPROFILE%");
    call!(ShellExecuteW, 0, 0, wide(name).as_ptr(), wide(more).as_ptr(), wide(&home).as_ptr(), 1) > 32
}

/// Runs a command from another thread.
fn post_exec(line: &str) {
    let (name, more) = cut(line, ' ');
    if !shell_open(&filled(name), &filled(more)) {
        tell(&format!("This couldn't be started:\n\n{line}"));
    }
}

/// Changes a level to a number in percent, or by one with + or - in front.
fn changed_by(level: f64, how: &str) -> f64 {
    let by = how.trim_start_matches('+').parse::<f64>().unwrap_or(0.0) / 100.0;
    if how.starts_with(['+', '-']) {
        level + by
    } else {
        by
    }
}

pub fn on_off(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

pub fn without_ending(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(name, _)| name)
}

fn edit(path: &Path) {
    if pretending() {
        did(&format!("edit {}", path.file_name().unwrap_or_default().to_string_lossy()));
        return;
    }
    call!(ShellExecuteW, 0, 0, wide("notepad.exe").as_ptr(), wide(&format!("\"{}\"", path.display())).as_ptr(), 0, 1);
}

fn power(how: &str) {
    if pretending() {
        did(&format!("power {how}"));
        return;
    }
    let run = |words: &str| _ = call!(ShellExecuteW, 0, 0, wide("shutdown.exe").as_ptr(), wide(words).as_ptr(), 0, 0);
    match how {
        "lock" => _ = call!(LockWorkStation),
        "sleep" => _ = call!(SetSuspendState, 0, 0, 0),
        "logout" => run("/l"),
        // Programs may still ask to save something.
        "restart" => run("/r /t 0"),
        "shutdown" => run("/s /t 0"),
        _ => {}
    }
}

/// Gives back the memory that isn't needed any more.
pub fn tidy() {
    call!(HeapCompact, call!(GetProcessHeap), 0);
}

fn start_guard() {
    let Ok(me) = std::env::current_exe() else { return };
    // Not hidden: Windows would then also hide the first window that the helper
    // puts back.
    let mut helper = std::process::Command::new(me);
    let _ = helper.args(["guard", &std::process::id().to_string()]).stdin(null()).stdout(null()).stderr(null()).spawn();
}

fn null() -> std::process::Stdio {
    std::process::Stdio::null()
}

/// Notices when the settings are saved, in any editor. The files that they name
/// can be in other folders.
fn watch_file(path: PathBuf) {
    use std::collections::{BTreeMap, BTreeSet};
    let reread = REREAD.load(Relaxed);
    let stamp = |path: &Path| std::fs::metadata(path).and_then(|about| about.modified()).ok();
    let mut known: BTreeMap<PathBuf, Option<std::time::SystemTime>> = BTreeMap::new();
    loop {
        let mut list = vec![path.clone()];
        list.extend(WATCHED.lock().map(|more| more.clone()).unwrap_or_default());
        let (mut handles, mut folders) = (vec![reread], BTreeSet::new());
        for one in &list {
            let folder = one.parent().unwrap_or(Path::new("")).to_string_lossy().to_lowercase();
            if handles.len() < 60 && folders.insert(folder.clone()) {
                let handle = call!(FindFirstChangeNotificationW, wide(&folder).as_ptr(), 0, 0x10 | 0x1);
                if handle != usize::MAX {
                    handles.push(handle);
                }
            }
        }
        loop {
            let mut changed = false;
            for one in &list {
                let now = stamp(one);
                match known.get(one) {
                    Some(Some(_)) if now.is_none() => {} // it is just being replaced
                    old => {
                        changed |= old.is_some_and(|old| *old != now);
                        known.insert(one.clone(), now);
                    }
                }
            }
            if changed {
                post(MSG_RELOAD, 0, 0);
            }
            let which = call!(WaitForMultipleObjects, handles.len(), handles.as_ptr(), 0, u32::MAX) as u32 as usize;
            if which == 0 {
                break; // other files may belong to it now
            }
            if which >= handles.len() || !is_done(call!(FindNextChangeNotification, handles[which])) {
                sleep(Duration::from_secs(1)); // the folder is gone
                break;
            }
        }
        for handle in &handles[1..] {
            call!(FindCloseChangeNotification, *handle);
        }
    }
}
