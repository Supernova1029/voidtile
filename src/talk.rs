//! Answers voidctl, and notices what happens: for those who listen, and for the
//! lines with `on` in the settings. Nothing is looked at while nobody wants to
//! know it.

use crate::app::*;
use crate::ask::{pipe_name, BETWEEN};
use crate::config::*;
use crate::desk::*;
use crate::json::Json;
use crate::manager::*;
use crate::special::FIRST_SPECIAL;
use crate::tile::Tile;
use crate::win32::*;
use crate::words::Done;
use crate::{call, facts, notices, shell};
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::FromRawHandle;
use std::rc::Rc;
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

enum Reply {
    Text(Result<String, String>),
    /// Line after line, for as long as both are there.
    Lines(Receiver<String>),
}

/// What was asked, for the thread of the windows.
static ASKED: Mutex<VecDeque<(Vec<String>, Sender<Reply>)>> = Mutex::new(VecDeque::new());

// ---- The line to voidctl, beside the thread of the windows

/// Waits for somebody who asks something. Only the same user can.
pub fn serve() {
    #[repr(C)]
    struct Security {
        size: u32,
        about: usize,
        inherit: i32,
    }
    let mut about = Security { size: size_of::<Security>() as u32, about: 0, inherit: 0 };
    let only_owner = wide("D:P(A;;GA;;;OW)");
    call!(ConvertStringSecurityDescriptorToSecurityDescriptorW, only_owner.as_ptr(), 1, &mut about.about, 0);
    if about.about == 0 {
        return; // or others could ask too
    }
    let (name, mut first) = (wide(&pipe_name(std::process::id())), 0x80000);
    loop {
        // For both ways, and not from another computer.
        let pipe = call!(CreateNamedPipeW, name.as_ptr(), 3 | first, 8, 255, 4096, 4096, 0, &about);
        if pipe == usize::MAX {
            if first != 0 {
                return; // somebody else has that name, which can't be right
            }
            sleep(Duration::from_millis(200));
            continue;
        }
        first = 0;
        if is_done(call!(ConnectNamedPipe, pipe, 0)) || last_error() == 535 {
            beside(move || answer(pipe));
        } else {
            call!(CloseHandle, pipe);
        }
    }
}

fn answer(pipe: usize) {
    // SAFETY: the pipe was just made for this, and nobody else closes it.
    let pipe = unsafe { File::from_raw_handle(pipe as *mut _) };
    let mut raw = Vec::new();
    if BufReader::new(&pipe).take(64 << 10).read_until(b'\n', &mut raw).is_err() || !raw.ends_with(b"\n") {
        return;
    }
    let words = String::from_utf8_lossy(&raw[..raw.len() - 1]).split(BETWEEN).map(String::from).collect();
    let (send, receive) = channel();
    lock(&ASKED).push_back((words, send));
    post(MSG_ASKED, 0, 0);
    let reply = receive.recv_timeout(Duration::from_secs(10)).unwrap_or(Reply::Text(Err("voidtile is busy.".into())));
    let tell = |text: &str| (&pipe).write_all(text.as_bytes());
    let _ = match reply {
        Reply::Text(Ok(text)) if text.is_empty() => tell("ok\n"),
        Reply::Text(Ok(text)) => tell(&format!("ok\n{text}\n")),
        Reply::Text(Err(why)) => tell(&format!("no\n{why}\n")),
        Reply::Lines(lines) => tell("ok\n").and_then(|_| lines.iter().try_for_each(|line| tell(&line))),
    };
    let _ = pipe.sync_all(); // until it was read
}

// ---- What can be asked

/// Is for the thread of the windows.
pub fn handle() {
    loop {
        let Some((words, to)) = lock(&ASKED).pop_front() else { return };
        let reply = match words[0].as_str() {
            "events" => Reply::Lines(listen()),
            _ => Reply::Text(reply(&words[0], &words[1..])),
        };
        let _ = to.send(reply);
    }
}

fn reply(name: &str, more: &[String]) -> Result<String, String> {
    let m = &app().manager;
    let nothing = |done: Done| done.map(|_| String::new());
    match name {
        "dispatch" => nothing(dispatch(more)),
        "keyword" => match more.split_first() {
            Some((name, value)) if !value.is_empty() => nothing(app().keyword(name, &value.join(" "))),
            _ => Err("It needs a setting and a value, such as: keyword general:gaps_in 20".into()),
        },
        "getoption" => app().option_now(&more.join(" ")).ok_or_else(|| format!("{:?} isn't set.", more.join(" "))),
        "notify" => {
            let (title, words) = more.split_first().ok_or("It needs the words to show.")?;
            notices::say("notify", "bell", title, &words.join(" "));
            Ok(String::new())
        }
        "reload" => {
            post(MSG_RELOAD, 0, 0);
            Ok(String::new())
        }
        "clients" => Ok(lines(m.list().iter().map(|t| about(t)).collect())),
        "activewindow" => Ok(m.find(shell::in_use()).map_or(Json::Null, |t| about(&t)).write()),
        "workspaces" => {
            let mut all: Vec<i32> = m.list().iter().map(|t| t.workspace.get()).chain([m.workspace.get()]).collect();
            all.sort();
            all.dedup();
            Ok(lines(all.into_iter().map(space).collect()))
        }
        "activeworkspace" => Ok(space(if m.special.get() != 0 { m.special.get() } else { m.workspace.get() }).write()),
        "monitors" => Ok(lines((1..).zip(all_monitors()).map(|(n, one)| screen(n, one)).collect())),
        "configerrors" => Ok(Json::of_texts(&app().config().problems.borrow()).write()),
        "version" => Ok(env!("CARGO_PKG_VERSION").into()),
        _ => Err(format!("There is no command {name:?}. See: voidctl help")),
    }
}

/// Does what a shortcut can do.
fn dispatch(words: &[String]) -> Done {
    let m = &app().manager;
    let (mut target, mut words) = (None, words.to_vec());
    if words.first().is_some_and(|one| one.starts_with("window:") || one.starts_with("exe:")) {
        let which = words.remove(0);
        target = Some(m.matching(&which).into_iter().next().ok_or_else(|| format!("There is no window {which}."))?);
    }
    if words.len() == 1 {
        // all in one
        words = words[0].split_once(' ').map_or(words.clone(), |(name, more)| vec![name.into(), more.trim().into()]);
    }
    let (name, more) = words.split_first().ok_or("It needs an action, such as: dispatch workspace 2")?;
    let name = name.trim_end_matches(',');
    let b = action(name, &joined(name, more)).map_err(|why| format!("It {why}."))?;
    if b.action == "panel" && !app().config().panels.contains_key(&b.more) {
        return Err(format!("There is no panel {:?}.", b.more));
    }
    app().try_act(&b, target.as_deref())
}

/// The terminal took the quotes away. A command needs them.
fn joined(name: &str, more: &[String]) -> String {
    if more.len() < 2 || name != "exec" && name != "run" {
        return more.join(" ");
    }
    more.iter().map(|one| if one.contains(' ') && !one.contains('"') { format!("\"{one}\"") } else { one.clone() }).collect::<Vec<_>>().join(" ")
}

fn text(text: &str) -> Json {
    Json::Text(text.to_string())
}

/// How a workspace is called in an action.
pub fn name_of(workspace: i32) -> String {
    if workspace < FIRST_SPECIAL {
        return workspace.to_string();
    }
    let all = app().manager.specials.borrow();
    format!("special:{}", all.get((workspace - FIRST_SPECIAL) as usize).map_or("", String::as_str))
}

/// 1 covers the other windows, and 2 the whole screen.
fn cover_of(t: &Tile) -> i64 {
    match () {
        _ if t.whole.get() || t.full() => 2,
        _ if t.big.get() => 1,
        _ => 0,
    }
}

fn about(t: &Tile) -> Json {
    let (r, monitor) = (seen_rect(t.window), all_monitors().iter().position(|one| *one == t.monitor.get()));
    Json::object([
        ("window", Json::Whole(t.window as i64)),
        ("exe", text(&t.exe.borrow())),
        ("title", text(&t.title())),
        ("workspace", text(&name_of(t.workspace.get()))),
        ("monitor", Json::Whole(monitor.map_or(0, |at| at as i64 + 1))),
        ("at", Json::of_numbers(&[r.left, r.top])),
        ("size", Json::of_numbers(&[r.width(), r.height()])),
        ("floating", Json::Bool(t.floating.get())),
        ("fullscreen", Json::Whole(cover_of(t))),
        ("pinned", Json::Bool(t.pinned.get())),
        ("minimized", Json::Bool(t.is_iconic())),
        ("active", Json::Bool(t.window == shell::in_use())),
        ("process", Json::Whole(t.process as i64)),
    ])
}

fn space(n: i32) -> Json {
    let m = &app().manager;
    let count = m.list().iter().filter(|t| t.workspace.get() == n).count();
    let shown = n == m.workspace.get() || n == m.special.get();
    Json::object([("workspace", text(&name_of(n))), ("windows", Json::Whole(count as i64)), ("shown", Json::Bool(shown))])
}

fn screen(n: i64, monitor: usize) -> Json {
    let (one, main) = (about_monitor(monitor), monitor == primary_monitor());
    let (full, work) = (one.full, one.work);
    Json::object([
        ("monitor", Json::Whole(n)),
        ("at", Json::of_numbers(&[full.left, full.top])),
        ("size", Json::of_numbers(&[full.width(), full.height()])),
        ("free_at", Json::of_numbers(&[work.left, work.top])),
        ("free_size", Json::of_numbers(&[work.width(), work.height()])),
        ("main", Json::Bool(main)),
    ])
}

/// A list with a line for each, so that people can read it too.
fn lines(all: Vec<Json>) -> String {
    if all.is_empty() {
        return "[]".into();
    }
    let all: Vec<String> = all.iter().map(|one| format!("  {}", one.write())).collect();
    format!("[\n{}\n]", all.join(",\n"))
}

// ---- What happens

#[derive(Clone, Debug, PartialEq)]
struct Window {
    exe: String,
    title: Rc<str>,
    workspace: String,
    floating: bool,
    cover: i64,
    pinned: bool,
}

/// How everything was when we last looked.
#[derive(Clone, Debug, Default, PartialEq)]
struct Seen {
    workspace: String,
    special: String,
    front: usize,
    paused: bool,
    light: bool,
    windows: BTreeMap<usize, Window>,
}

#[derive(Clone, Debug, PartialEq)]
struct Event {
    name: &'static str,
    window: Option<(usize, Window)>,
    value: String,
}

impl Seen {
    fn now() -> Seen {
        let m = &app().manager;
        let windows = m.list().into_iter().map(|t| {
            let (exe, workspace) = (t.exe.borrow().clone(), name_of(t.workspace.get()));
            (t.window, Window { exe, title: t.title(), workspace, floating: t.floating.get(), cover: cover_of(&t), pinned: t.pinned.get() })
        });
        Seen {
            workspace: name_of(m.workspace.get()),
            special: if m.special.get() == 0 { String::new() } else { name_of(m.special.get()).split_off("special:".len()) },
            front: shell::in_use(),
            paused: m.paused.get(),
            light: app().config().light,
            windows: windows.collect(),
        }
    }

    /// What must have happened since then.
    fn until(&self, new: &Seen) -> Vec<Event> {
        let on = |on: bool| on_off(on).to_string();
        let mut all = Vec::new();
        let mut add = |name, window, value| all.push(Event { name, window, value });
        for (n, one) in self.windows.iter().filter(|(n, _)| !new.windows.contains_key(n)) {
            add("closewindow", Some((*n, one.clone())), String::new());
        }
        for (n, one) in &new.windows {
            let this = || Some((*n, one.clone()));
            let Some(old) = self.windows.get(n) else {
                add("openwindow", this(), String::new());
                continue;
            };
            if old.workspace != one.workspace {
                add("movewindow", this(), one.workspace.clone());
            }
            if old.floating != one.floating {
                add("changefloatingmode", this(), on(one.floating));
            }
            if old.cover != one.cover {
                add("fullscreen", this(), one.cover.to_string());
            }
            if old.pinned != one.pinned {
                add("pin", this(), on(one.pinned));
            }
            if old.title != one.title {
                add("windowtitle", this(), String::new());
            }
        }
        if self.workspace != new.workspace {
            add("workspace", None, new.workspace.clone());
        }
        if self.special != new.special {
            add("activespecial", None, new.special.clone());
        }
        let front = |seen: &Seen| seen.windows.get(&seen.front).map(|one| (seen.front, one.clone()));
        let now = front(new);
        if front(self).map(|(n, _)| n) != now.as_ref().map(|(n, _)| *n) {
            add("activewindow", now, String::new());
        }
        if self.paused != new.paused {
            add("pause", None, on(new.paused));
        }
        if self.light != new.light {
            add("colors", None, if new.light { "light" } else { "dark" }.into());
        }
        all
    }
}

impl Event {
    fn plain(name: &'static str) -> Event {
        Event { name, window: None, value: String::new() }
    }

    fn line(&self) -> String {
        let mut all = vec![("event".to_string(), text(self.name))];
        if !self.value.is_empty() || self.name == "activespecial" {
            all.push(("value".into(), text(&self.value)));
        }
        if let Some((n, one)) = &self.window {
            all.push(("window".into(), Json::Whole(*n as i64)));
            all.push(("exe".into(), text(&one.exe)));
            all.push(("title".into(), text(&one.title)));
            all.push(("workspace".into(), text(&one.workspace)));
        }
        Json::Object(all).write() + "\n"
    }

    /// What a command gets to know. It isn't put into the command itself: a web
    /// page chooses its title, and that could then be a command too.
    fn known(&self) -> Vec<(&'static str, String)> {
        let mut all = vec![("VOIDTILE_EVENT", self.name.to_string()), ("VOIDTILE_VALUE", self.value.clone())];
        if let Some((n, one)) = &self.window {
            all.push(("VOIDTILE_WINDOW", n.to_string()));
            all.push(("VOIDTILE_EXE", one.exe.clone()));
            all.push(("VOIDTILE_TITLE", one.title.to_string()));
            all.push(("VOIDTILE_WORKSPACE", one.workspace.clone()));
        }
        all
    }
}

impl Hook {
    fn fits(&self, e: &Event) -> bool {
        let any = self.which == Rule::default() || e.window.as_ref().is_some_and(|(_, one)| self.which.fits(&one.exe, &one.title));
        self.event == e.name && any && (self.value.is_empty() || self.value == e.value)
    }
}

thread_local! {
    static LAST: RefCell<Option<Seen>> = const { RefCell::new(None) };
    static LISTENERS: RefCell<Vec<SyncSender<String>>> = const { RefCell::new(Vec::new()) };
    static DUE: RefCell<VecDeque<(Hook, Event)>> = const { RefCell::new(VecDeque::new()) };
    /// When each line ran lately, and whether it was stopped.
    static RAN: RefCell<BTreeMap<String, (VecDeque<Instant>, bool)>> = const { RefCell::new(BTreeMap::new()) };
}

fn listen() -> Receiver<String> {
    // One that doesn't read any more must not fill our memory.
    let (send, receive) = sync_channel(500);
    notice();
    LISTENERS.with_borrow_mut(|all| all.push(send));
    LAST.with_borrow_mut(|last| _ = last.get_or_insert_with(Seen::now));
    receive
}

/// Looks for what is different now. It is called when something may have changed.
pub fn notice() {
    if app().config().hooks.is_empty() && LISTENERS.with_borrow(Vec::is_empty) {
        LAST.take();
        return;
    }
    let new = Seen::now();
    if let Some(old) = LAST.replace(Some(new.clone())) {
        old.until(&new).into_iter().for_each(happened);
    }
}

pub fn settings_read() {
    happened(Event::plain("configreloaded"));
}

fn happened(e: Event) {
    LISTENERS.with_borrow_mut(|all| {
        if !all.is_empty() {
            let line = e.line();
            all.retain(|one| one.try_send(line.clone()).is_ok());
        }
    });
    let c = app().config();
    for hook in c.hooks.iter().filter(|hook| hook.fits(&e)) {
        // Not now: we may be in the middle of moving windows.
        DUE.with_borrow_mut(|due| due.push_back((hook.clone(), e.clone())));
        post(MSG_DUE, 0, 0);
    }
}

/// Does what the lines with `on` say.
pub fn do_due() {
    while let Some((hook, e)) = DUE.with_borrow_mut(VecDeque::pop_front) {
        if !may_run(&hook) {
            continue;
        }
        let target = e.window.as_ref().and_then(|(n, _)| app().manager.find(*n));
        if hook.act.action == "run" {
            facts::run_alone(&hook.act.more, e.known());
        } else if target.is_some() || e.window.is_none() || !of_window(hook.act.action) {
            let _ = app().try_act(&hook.act, target.as_deref());
        }
    }
}

/// A line that causes itself would go on for ever, such as one that opens a
/// window whenever one is opened. That ends here.
fn may_run(hook: &Hook) -> bool {
    let most = if hook.event == "openwindow" { 12 } else { 60 };
    let name = format!("{hook:?}");
    let stopped = RAN.with_borrow_mut(|all| {
        let (times, stopped) = all.entry(name).or_default();
        times.retain(|at| at.elapsed() < Duration::from_secs(10));
        times.push_back(Instant::now());
        *stopped |= times.len() > most;
        *stopped
    });
    let why = format!("{}: on {} ran too often, so it was stopped", hook.act.place, hook.event);
    let c = app().config();
    if stopped && !c.problems.borrow().contains(&why) {
        c.problem(why);
        app().redraw_bar();
    }
    !stopped
}

/// The last things to do, before everything is put back.
pub fn end() {
    for hook in app().config().hooks.iter().filter(|hook| hook.event == "quit" && hook.act.action == "run") {
        facts::start_alone(&hook.act.more, &Event::plain("quit").known());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(windows: &[(usize, &str, &str)], front: usize) -> Seen {
        let one = |title: &str, workspace: &str| Window {
            exe: "A.exe".into(),
            title: title.into(),
            workspace: workspace.into(),
            floating: false,
            cover: 0,
            pinned: false,
        };
        let windows = windows.iter().map(|(n, title, space)| (*n, one(title, space))).collect();
        Seen { workspace: "1".into(), front, windows, ..Seen::default() }
    }

    fn told(old: &Seen, new: &Seen) -> Vec<String> {
        old.until(new).iter().map(|e| format!("{} {} {}", e.name, e.window.as_ref().map_or(0, |(n, _)| *n), e.value).trim_end().to_string()).collect()
    }

    #[test]
    fn what_happened() {
        let old = seen(&[(1, "a", "1"), (2, "b", "1")], 1);
        assert_eq!(told(&old, &old), Vec::<String>::new());
        assert_eq!(told(&old, &seen(&[(2, "b", "1"), (3, "c", "1")], 3)), ["closewindow 1", "openwindow 3", "activewindow 3"]);
        let mut new = seen(&[(1, "a", "1"), (2, "x", "special:chat")], 9);
        (new.workspace, new.special, new.paused, new.light) = ("2".into(), "chat".into(), true, true);
        new.windows.get_mut(&1).unwrap().cover = 2;
        let want = [
            "fullscreen 1 2",
            "movewindow 2 special:chat",
            "windowtitle 2",
            "workspace 0 2",
            "activespecial 0 chat",
            "activewindow 0",
            "pause 0 on",
            "colors 0 light",
        ];
        assert_eq!(told(&old, &new), want);
    }

    #[test]
    fn which_line_it_is_for() {
        let old = seen(&[], 0);
        let e = old.until(&seen(&[(1, "My chat", "1")], 0)).remove(0);
        let c = parse_in("on = openwindow, pin\non = openwindow exe:a.exe, pin\non = openwindow title:chat, pin\non = openwindow exe:b.exe, pin\non = closewindow, pin\non = workspace 2, pin", "".as_ref());
        assert_eq!(c.problems.borrow().len(), 0);
        assert_eq!(c.hooks.iter().map(|hook| hook.fits(&e)).collect::<Vec<_>>(), [true, true, true, false, false, false]);
        let e = Event { name: "workspace", window: None, value: "2".into() };
        assert!(c.hooks[5].fits(&e) && !c.hooks[5].fits(&Event { value: "3".into(), ..e }));
    }

    #[test]
    fn quotes_come_back() {
        let words = |all: &[&str]| all.iter().map(|one| one.to_string()).collect::<Vec<_>>();
        assert_eq!(joined("exec", &words(&["notepad.exe", "C:\\a b.txt"])), "notepad.exe \"C:\\a b.txt\"");
        assert_eq!(joined("exec", &words(&["notepad.exe C:\\b.txt"])), "notepad.exe C:\\b.txt");
        assert_eq!(joined("resizeactive", &words(&["40", "0"])), "40 0");
    }
}
