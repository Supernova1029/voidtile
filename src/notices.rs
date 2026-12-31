//! Two things: the notifications that Windows keeps, and short messages of our
//! own, such as Caps Lock is on. Nothing of a notification is stored or sent.

use crate::app::{app, on_off, shell_open, MSG_SAY};
use crate::com::*;
use crate::config::Config;
use crate::connect::SWITCHING;
use crate::desk::*;
use crate::keyboard::WATCH_LOCKS;
use crate::layout::Rect;
use crate::panel::LOOK;
use crate::programs::path_of;
use crate::watch::Watch;
use crate::when::local;
use crate::win32::*;
use crate::{call, shell, sound};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

const IS_LISTENER: Guid = Guid(0xFF6123CF, 0x4386, 0x4AA3, [0xB7, 0x3D, 0xB8, 0x04, 0xE5, 0xB6, 0x3B, 0x23]);
const ID_QUIET: Guid = Guid(0xF53321FA, 0x34F8, 0x4B7F, [0xB9, 0xA3, 0x36, 0x18, 0x77, 0xCB, 0x94, 0xCF]);
const IS_QUIET: Guid = Guid(0x6BFF4732, 0x81EC, 0x4FFB, [0xAE, 0x67, 0xB6, 0xC1, 0xBC, 0x29, 0x63, 0x1F]);

/// A notification.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notice {
    pub id: u32,
    pub app: String,
    pub app_id: String,
    pub title: String,
    pub text: String,
    /// As Windows counts it.
    pub when: i64,
    pub hour: u16,
    pub minute: u16,
}

#[derive(Clone, Default, PartialEq)]
pub struct Notices {
    pub list: Vec<Notice>,
    pub denied: bool,
}

static NOTICES: Watch<Notices> = Watch::new();

thread_local! {
    /// Those of a test that weren't dismissed yet.
    static PRETENDED: Cell<[bool; 3]> = const { Cell::new([true; 3]) };
}

pub fn notices_now() -> Notices {
    if !pretending() {
        return NOTICES.get(3000, read_notices);
    }
    if BARE.load(Relaxed) {
        return Notices::default();
    }
    let one = |id, app: &str, title: &str, text: &str| Notice { id, app: app.into(), title: title.into(), text: text.into(), ..Notice::default() };
    let list = [
        one(3, "Chat", "Somebody", "Are you coming tonight? We start at eight, and there is food for everybody who brings something to drink"),
        one(2, "Mail", "Your order is on its way", "It arrives tomorrow"),
        one(1, "Store", "Updates are ready", ""),
    ];
    let there = PRETENDED.get();
    Notices { list: list.into_iter().filter(|one| there[one.id as usize - 1]).collect(), denied: false }
}

/// Asks Windows for what keeps them, if the user allows that.
fn keeper() -> Option<Object> {
    let keeper = factory_of("Windows.UI.Notifications.Management.UserNotificationListener", &IS_LISTENER)?.get(6)?;
    let mut may = keeper.number(7);
    if may == 0 {
        may = finished(keeper.get(6)); // nobody asked yet
    }
    (may == 1).then_some(keeper)
}

/// Lists what is kept, with its number and its time.
fn kept(keeper: &Object) -> Vec<(u32, i64, Object)> {
    let mut work = 0usize;
    ask!(keeper, 10, 1, &mut work);
    let list = wait_for(Object::from(work));
    list.map_or(Vec::new(), |list| list.each().map(|one| (one.number(8), one.long(9), one)).collect())
}

fn read_notices() -> Notices {
    /// The ones that were read before.
    static NOTICED: Mutex<BTreeMap<u32, Notice>> = Mutex::new(BTreeMap::new());
    let Some(keeper) = keeper() else { return Notices { denied: true, ..Notices::default() } };
    let mut noticed = lock(&NOTICED);
    let mut list: Vec<Notice> = kept(&keeper)
        .into_iter()
        .map(|(id, when, one)| match noticed.get(&id) {
            Some(known) if known.when == when => known.clone(),
            _ => read_notice(id, when, &one), // or another one took its place
        })
        .collect();
    *noticed = list.iter().map(|one| (one.id, one.clone())).collect();
    list.sort_by_key(|one| -one.when);
    list.truncate(60);
    Notices { list, denied: false }
}

fn read_notice(id: u32, when: i64, from: &Object) -> Notice {
    let mut n = Notice { id, when, ..Notice::default() };
    if when > 0 {
        let at = local(when);
        (n.hour, n.minute) = (at.hour, at.minute);
    }
    if let Some(about) = from.get(7) {
        n.app_id = about.text(7);
        n.app = about.get(8).map(|show| show.text(6)).unwrap_or_default();
    }
    let words = from.get(6).and_then(|inside| inside.get(8)).and_then(|visual| {
        let mut words = 0usize;
        ask!(visual, 9, Name::new("ToastGeneric").0, &mut words);
        Object::from(words)?.get(11)
    });
    if let Some(list) = words {
        let mut texts = list.each().map(|one| one.text(6).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect::<String>());
        let mut next = || texts.by_ref().find(|text| !text.is_empty()).unwrap_or_default();
        (n.title, n.text) = (next(), next());
    }
    n
}

/// Takes a notification away, and 0 is all of them.
pub fn dismiss(id: u32) {
    if pretending() {
        let there = PRETENDED.get();
        PRETENDED.set(std::array::from_fn(|i| there[i] && id != 0 && i + 1 != id as usize));
        return;
    }
    with_objects(move || {
        if let Some(keeper) = keeper() {
            if id == 0 {
                ask!(keeper, 12);
            } else {
                ask!(keeper, 13, id);
            }
        }
        NOTICES.again();
    });
}

impl Notice {
    /// Goes to the program that it came from.
    pub fn open(&self) {
        if pretending() {
            did(&format!("notice {}", self.app));
        } else if !self.app_id.is_empty() {
            shell_open(&path_of(&self.app_id), "");
        }
        dismiss(self.id);
    }
}

/// Do not disturb is that of Windows itself.
static QUIET: Watch<bool> = Watch::new();
static PRETENDED_QUIET: AtomicBool = AtomicBool::new(false);

const QUIET_OFF: &str = "Microsoft.QuietHoursProfile.Unrestricted";
const QUIET_ON: &str = "Microsoft.QuietHoursProfile.PriorityOnly";

pub fn quiet_now() -> bool {
    if pretending() {
        return PRETENDED_QUIET.load(Relaxed);
    }
    QUIET.get(4000, read_quiet)
}

fn read_quiet() -> bool {
    let mut raw = 0usize;
    if let Some(hours) = create(&ID_QUIET, 4, &IS_QUIET) {
        ask!(hours, 3, &mut raw);
    }
    let name = take_text(raw);
    !name.is_empty() && name != QUIET_OFF
}

/// Turns it on or off, and says what came of it.
pub fn switch_quiet() {
    let tell = |on: bool| Said::new("do_not_disturb", "quiet", &format!("Do not disturb is {}", on_off(on)), "");
    if pretending() {
        show(tell(!PRETENDED_QUIET.fetch_xor(true, Relaxed)));
        return;
    }
    with_objects(move || {
        let _only = lock(&SWITCHING);
        let name = if read_quiet() { QUIET_OFF } else { QUIET_ON }; // what is known may be old
        if let Some(hours) = create(&ID_QUIET, 4, &IS_QUIET) {
            ask!(hours, 4, wide(name).as_ptr());
        }
        QUIET.again();
        say_later([tell(read_quiet())]);
    });
}

/// A short message that goes away by itself.
#[derive(Clone, Default)]
pub struct Said {
    kind: &'static str,
    pub icon: &'static str,
    /// Where it comes from.
    pub head: String,
    pub title: String,
    pub more: String,
    until: Option<Instant>,
    /// It is one of Windows.
    pub note: Option<Notice>,
    /// Tells it apart from the others.
    pub number: u32,
}

impl Said {
    fn new(kind: &'static str, icon: &'static str, title: &str, more: &str) -> Said {
        Said { kind, icon, title: title.into(), more: more.into(), ..Said::default() }
    }
}

thread_local! {
    static MESSAGES: RefCell<Vec<Said>> = const { RefCell::new(Vec::new()) };
    static COUNT: Cell<u32> = const { Cell::new(0) };
}

/// The messages that are to be seen now, the newest first.
pub fn messages() -> Vec<Said> {
    MESSAGES.with_borrow(Vec::clone)
}

/// Shows a message, if there is a panel for that and the user wants it.
pub fn say(kind: &'static str, icon: &'static str, title: &str, more: &str) {
    show(Said::new(kind, icon, title, more));
}

fn show(mut new: Said) {
    let c = app().config();
    if !c.messages.contains(&new.kind) || shell::is_below() {
        return;
    }
    unsay();
    let Some(conf) = c.panels.values().find(|conf| conf.message) else { return };
    let until = Some(Instant::now() + Duration::from_millis(c.message_time.max(0) as u64));
    (new.until, new.number) = (until, COUNT.get() + 1);
    COUNT.set(new.number);
    MESSAGES.with_borrow_mut(|messages| {
        // The newest of a kind is enough.
        messages.retain(|one| one.kind != new.kind || new.note.is_some());
        messages.insert(0, new);
        messages.truncate(8);
    });
    if let Some(p) = shell::show(&conf.name, false, Rect::default(), false) {
        p.until.set(until);
        p.timer(LOOK, 100);
        p.fresh();
    }
}

/// Removes the ones whose time is over, and reports whether there were.
pub fn unsay() -> bool {
    MESSAGES.with_borrow_mut(|messages| {
        let (before, now) = (messages.len(), Instant::now());
        messages.retain(|one| one.until.is_some_and(|until| now < until));
        before != messages.len()
    })
}

/// Takes a message away before its time.
pub fn forget(panel: &str, number: u32) {
    let next = MESSAGES.with_borrow_mut(|messages| {
        if messages.len() > 1 {
            messages.retain(|one| one.number != number);
            return messages.first().and_then(|one| one.until);
        }
        // The panel goes, and the message with it.
        let now = Some(Instant::now());
        messages.iter_mut().for_each(|one| one.until = now);
        now
    });
    if let Some(p) = shell::panel(panel) {
        p.until.set(next);
    }
}

/// What the other threads want to say.
static LATER: Mutex<Vec<Said>> = Mutex::new(Vec::new());

fn say_later(list: impl IntoIterator<Item = Said>) {
    lock(&LATER).extend(list);
    post(MSG_SAY, 0, 0);
}

pub fn say_changes() {
    let list = std::mem::take(&mut *lock(&LATER));
    list.into_iter().for_each(show);
}

/// Whether the changes below should be looked at, and whether somebody does.
static LOOK_AT: AtomicBool = AtomicBool::new(false);
static LOOKING: AtomicBool = AtomicBool::new(false);

/// What changes without telling anybody is looked at every two seconds, but
/// only if there is a panel for messages.
pub fn watch_changes(c: &Config) {
    let wants = c.panels.values().any(|conf| conf.message && conf.part.is_empty()); // Windows says none of these things
    let has = |kinds: &[&str]| wants && kinds.iter().any(|kind| c.messages.contains(kind));
    LOOK_AT.store(has(&["speakers", "microphone", "keyboard"]) && !pretending(), Relaxed);
    WATCH_LOCKS.store(has(&["caps_lock", "num_lock"]), Relaxed);
    if !LOOK_AT.load(Relaxed) || LOOKING.swap(true, Relaxed) {
        return;
    }
    with_objects(|| {
        let (mut ends, mut words) = (sound::names(), layout_now());
        while LOOK_AT.load(Relaxed) {
            sleep(Duration::from_secs(2));
            let (next, now) = (sound::names(), layout_now());
            let new =
                [("speakers", "headphones", "Sound now comes from", &ends[0], &next[0]), ("microphone", "microphone", "Microphone in use", &ends[1], &next[1])];
            let mut list: Vec<Said> = new
                .into_iter()
                .filter(|(.., old, new)| old != new && !new.is_empty())
                .map(|(kind, icon, title, _, new)| Said::new(kind, icon, title, new))
                .collect();
            if !now.is_empty() && now != words {
                if !words.is_empty() {
                    list.push(Said::new("keyboard", "keyboard", "Keyboard layout", &now));
                }
                words = now;
            }
            ends = next;
            if !list.is_empty() {
                say_later(list);
            }
        }
        LOOKING.store(false, Relaxed);
    });
}

/// Names the keyboard layout of the window in use.
fn layout_now() -> String {
    let thread = call!(GetWindowThreadProcessId, call!(GetForegroundWindow), 0);
    let (layout, mut raw) = (call!(GetKeyboardLayout, thread) & 0xffff, [0u16; 80]);
    if layout == 0 || call!(GetLocaleInfoW, layout, 0x72, &mut raw, raw.len()) as u32 == 0 {
        return String::new();
    }
    narrow(&raw)
}

// Caps Lock and Num Lock.
static LOCKS: AtomicUsize = AtomicUsize::new(0);

/// Only for tests.
pub fn pretend_locks(l: usize) {
    if pretending() && l != 0 {
        LOCKS.store(l, Relaxed);
    }
}

pub fn lock_on(which: usize) -> bool {
    if pretending() {
        return LOCKS.load(Relaxed) & [2, 4][which] != 0;
    }
    call!(GetKeyState, [0x14, 0x90][which]) & 1 != 0
}

pub fn say_lock(num: bool) {
    let (name, kind, icon) = if num { ("Num Lock", "num_lock", "numlock") } else { ("Caps Lock", "caps_lock", "capslock") };
    shell::fresh();
    say(kind, icon, &format!("{name} is {}", on_off(lock_on(num as usize))), "");
}

// The pop-ups of Windows. When one comes, we hide it, read what it says and show
// that in our own way. If we can't, it comes back.

/// The ones that were there, with the time, because one can take the place of
/// another.
static KNOWN: Mutex<Option<BTreeMap<u32, i64>>> = Mutex::new(None);
/// The ones from before are known, and Windows lets us.
static READY: AtomicBool = AtomicBool::new(false);
/// The one that is being read.
static POPUP: AtomicUsize = AtomicUsize::new(0);

impl Config {
    /// Reports whether we show the notifications.
    fn takes_popups(&self) -> bool {
        self.replace.contains(&"notifications") && self.messages.contains(&"notifications") && self.panels.values().any(|p| p.message)
    }
}

/// Learns what is there already, so that only new ones come up.
pub fn prime(c: &Config) {
    if !app().manager.only.is_empty() || !c.takes_popups() || READY.load(Relaxed) {
        return;
    }
    with_objects(|| {
        if new_notices().is_some() {
            READY.store(true, Relaxed);
        }
    });
}

/// Gives those that weren't there before, the oldest first.
fn new_notices() -> Option<Vec<Notice>> {
    let mut known = lock(&KNOWN);
    let list = kept(&keeper()?);
    let next = list.iter().map(|(id, when, _)| (*id, *when)).collect();
    let before = known.replace(next);
    let is_new = |id: &u32, when: &i64| before.as_ref().is_some_and(|before| before.get(id) != Some(when));
    Some(list.iter().filter(|(id, when, _)| is_new(id, when)).map(|(id, when, one)| read_notice(*id, *when, one)).collect())
}

/// Tells the window in which Windows shows a notification. Its title depends on
/// the language, so this goes by the program and the place: the notification
/// center is as high as the screen, and jump lists aren't at the edge.
fn is_popup(window: usize) -> bool {
    if class_of(window) != "Windows.UI.Core.CoreWindow" || !program_of(process_of(window)).eq_ignore_ascii_case("ShellExperienceHost.exe") {
        return false;
    }
    if text_of(window) == "New notification" {
        return true;
    }
    let (r, full) = (outer_rect(window), about_monitor(primary_monitor()).full);
    let (wide, high) = (r.width(), r.height());
    r.right == full.right && wide > full.width() / 8 && wide < full.width() / 2 && high > 20 && high < full.height() * 3 / 4
}

/// Is called when a window of Windows itself comes up.
pub fn popup(window: usize) {
    if !READY.load(Relaxed) || !app().manager.only.is_empty() || !app().config().takes_popups() || shell::is_below() || !is_popup(window) {
        return;
    }
    call!(ShowWindowAsync, window, SW_HIDE);
    if POPUP.swap(window, Relaxed) != 0 {
        return; // it is being read
    }
    with_objects(move || {
        if !take_popup() && !hidden_by_system(window) {
            call!(ShowWindowAsync, window, SW_SHOW_NO_FOCUS); // so the user still sees it
        }
        POPUP.store(0, Relaxed);
    });
}

/// Reads what is new and shows it, or tells that there is nothing.
fn take_popup() -> bool {
    for _ in 0..12 {
        let Some(fresh) = new_notices() else {
            READY.store(false, Relaxed);
            return false;
        };
        if !fresh.is_empty() {
            let said = |one: Notice| Said { head: one.app.clone(), note: Some(one.clone()), ..Said::new("notifications", "bell", &one.title, &one.text) };
            say_later(fresh.into_iter().map(said));
            NOTICES.again();
            return true;
        }
        sleep(Duration::from_millis(80));
    }
    false
}
