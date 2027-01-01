//! What items can show: words, and for some also how full something is.

use crate::app::{app, without_ending, MSG_FRESH};
use crate::choices::game_mode;
use crate::config::Config;
use crate::desk::*;
use crate::item::Item;
use crate::media::now_playing;
use crate::sensors::*;
use crate::when::*;
use crate::words::{filled, split_up, Piece};
use crate::{call, connect, notices, shell, sound};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fact {
    pub text: String,
    /// From 0 to 1.
    pub part: f64,
}

/// Those that change by an event, so nobody has to look now and then.
const QUIET: [&str; 10] = ["title", "app", "workspace", "user", "computer", "system", "game_mode", "light", "caps_lock", "num_lock"];

/// These are known already, so there is nothing to keep.
const LIVE: [&str; 10] = ["wifi_on", "bluetooth_on", "game_mode", "do_not_disturb", "light", "caps_lock", "num_lock", "notifications", "networks", "devices"];

pub fn is_quiet(name: &str) -> bool {
    QUIET.contains(&name)
}

/// These cost some time to find out, and don't change that often.
fn slow(name: &str) -> u64 {
    match name {
        "cpu" => 900,
        "gpu" | "cpu_speed" => 1000,
        "gpu_temp" | "cpu_temp" => 2000,
        "disk" | "disk_free" | "disk_used" => 10_000,
        _ => 0,
    }
}

thread_local! {
    static CACHE: RefCell<BTreeMap<String, (Instant, Fact)>> = const { RefCell::new(BTreeMap::new()) };
    static CPU: Cell<([i64; 2], f64)> = const { Cell::new(([0; 2], 0.0)) };
}

pub fn fact_of(name: &str) -> Fact {
    let slow = slow(name);
    if !QUIET.contains(&name) && !LIVE.contains(&name) {
        let known = CACHE.with_borrow(|cache| cache.get(name).cloned());
        let limit = Duration::from_millis(slow.max(400));
        if let Some((_, fact)) = known.filter(|(at, fact)| at.elapsed() < limit && (slow == 0 || !fact.text.is_empty())) {
            return fact;
        }
    }
    let now = look_up(name);
    CACHE.with_borrow_mut(|cache| cache.insert(name.to_string(), (Instant::now(), now.clone())));
    now
}

/// Is for what was changed just now.
pub fn forget(name: &str) {
    CACHE.with_borrow_mut(|cache| cache.remove(name));
}

pub fn percent(part: f64) -> Fact {
    Fact { text: format!("{:.0}", part * 100.0), part }
}

fn words(text: impl Into<String>) -> Fact {
    Fact { text: text.into(), part: 0.0 }
}

fn yes(on: bool) -> Fact {
    if on {
        Fact { text: "yes".into(), part: 1.0 }
    } else {
        Fact::default()
    }
}

fn amount(n: usize) -> Fact {
    if n == 0 {
        return Fact::default();
    }
    Fact { text: n.to_string(), part: 1.0 }
}

fn size(bytes: f64) -> String {
    let gigabytes = bytes / (1u64 << 30) as f64;
    if gigabytes < 100.0 {
        format!("{gigabytes:.1} GB")
    } else {
        format!("{gigabytes:.0} GB")
    }
}

fn look_up(name: &str) -> Fact {
    let sized = |bytes: f64, part: f64| Fact { text: size(bytes), part };
    let memory = |work: &dyn Fn(f64, f64) -> Fact| {
        let (used, all) = memory_now();
        work(used, all)
    };
    let disk = |work: &dyn Fn(f64, f64) -> Fact| {
        let (free, all) = disk_now();
        work(free, all)
    };
    // What is private stays out of the pictures of a test.
    let private = |other: &str, real: &str| words(if pretending() { other.into() } else { std::env::var(real).unwrap_or_default() });
    let in_use = || app().manager.find(shell::in_use());
    match name {
        "cpu" => percent(processor_use()),
        "ram" => memory(&|used, all| percent(used / all)),
        "ram_used" => memory(&|used, all| sized(used, used / all)),
        "ram_free" => memory(&|used, all| sized(all - used, 1.0 - used / all)),
        "disk" => disk(&|free, all| percent(1.0 - free / all)),
        "disk_free" => disk(&|free, all| sized(free, free / all)),
        "disk_used" => disk(&|free, all| sized(all - free, 1.0 - free / all)),
        "battery" => match power_now() {
            power if power.has_battery() => percent(power.percent as f64 / 100.0),
            _ => Fact::default(),
        },
        "charging" => match power_now() {
            power if power.has_battery() && power.plugged == 1 => Fact { text: "+".into(), part: 1.0 },
            _ => Fact::default(),
        },
        "volume" => match sound::read() {
            Some(sound) => percent(if sound.muted { 0.0 } else { sound.level }),
            None => Fact::default(),
        },
        "muted" => yes(sound::read().is_some_and(|sound| sound.muted)),
        "brightness" => brightness(),
        "cpu_temp" => processor_heat(),
        "cpu_speed" => processor_speed(),
        "gpu" => graphics_use(),
        "gpu_temp" => graphics_heat(),
        "network" => words(connect::network_name()),
        "bluetooth" => words(connect::connected_devices()),
        "system" => words(system_name()),
        "title" => words(in_use().map(|t| t.title().to_string()).unwrap_or_default()),
        "app" => words(in_use().map(|t| without_ending(&t.exe.borrow()).to_string()).unwrap_or_default()),
        "workspace" => words(app().manager.workspace.get().to_string()),
        "user" => private("Sam", "USERNAME"),
        "computer" => private("PC", "COMPUTERNAME"),
        "uptime" => {
            let minutes = call!(GetTickCount64) / 60_000;
            words(format!("{}:{:02}", minutes / 60, minutes % 60))
        }
        "uptime_words" => words(spoken(Duration::from_millis(call!(GetTickCount64) as u64))),
        "wifi_on" => yes(connect::radios_now().wifi_on),
        "bluetooth_on" => yes(connect::radios_now().blue_on),
        "microphone_on" => yes(sound::microphone_muted() == Some(false)),
        "game_mode" => yes(game_mode()),
        "do_not_disturb" => yes(notices::quiet_now()),
        "light" => yes(app().config().light),
        "caps_lock" => yes(notices::lock_on(0)),
        "num_lock" => yes(notices::lock_on(1)),
        "notifications" => amount(notices::notices_now().list.len()),
        "networks" => amount(connect::networks_now().list.len()),
        "devices" => amount(connect::devices_now().len()),
        _ => song(name),
    }
}

fn song(name: &str) -> Fact {
    let now = now_playing();
    match name {
        "playing" => yes(now.on),
        "song" => words(now.title),
        "album" => words(now.album),
        "artist" => words(now.artist),
        "player" => words(now.player),
        "song_at" if !now.title.is_empty() => words(minutes(now.at)),
        "song_length" if !now.length.is_zero() => words(minutes(now.length)),
        "song_time" if !now.length.is_zero() => {
            Fact { text: format!("{} / {}", minutes(now.at), minutes(now.length)), part: (now.at.as_secs_f64() / now.length.as_secs_f64()).min(1.0) }
        }
        _ => Fact::default(),
    }
}

fn processor_use() -> f64 {
    let (mut idle, mut kernel, mut user) = (0i64, 0i64, 0i64);
    call!(GetSystemTimes, &mut idle, &mut kernel, &mut user);
    let (all, (last, mut part)) = (kernel + user, CPU.get());
    if all > last[1] {
        part = 1.0 - (idle - last[0]) as f64 / (all - last[1]) as f64;
    }
    CPU.set(([idle, all], part));
    part
}

/// How much memory is used, and how much there is.
fn memory_now() -> (f64, f64) {
    #[repr(C)]
    #[derive(Default)]
    struct Memory {
        size: u32,
        load: u32,
        all: u64,
        free: u64,
        rest: [u64; 5],
    }
    let mut m = Memory { size: size_of::<Memory>() as u32, ..Memory::default() };
    call!(GlobalMemoryStatusEx, &mut m);
    ((m.all - m.free) as f64, (m.all as f64).max(1.0))
}

/// How much of the disk is free, and how much there is.
fn disk_now() -> (f64, f64) {
    let (mut mine, mut all, mut free) = (0u64, 0u64, 0u64);
    call!(GetDiskFreeSpaceExW, 0, &mut mine, &mut all, &mut free);
    (free as f64, (all as f64).max(1.0))
}

/// Gives Windows 10 or Windows 11.
fn system_name() -> &'static str {
    let mut about = [0u32; 70];
    about[0] = 276;
    call!(RtlGetVersion, &mut about);
    if about[3] >= 22000 {
        "Windows 11"
    } else {
        "Windows 10"
    }
}

/// Changes what can be changed.
pub fn set_fact(name: &str, part: f64) {
    match name {
        "volume" => {
            sound::write(sound::Sound { level: part, muted: false });
            if let Some(bar) = app().bar.borrow().as_ref() {
                bar.redraw();
            }
        }
        "brightness" => set_brightness(part),
        "song_time" if pretending() => {
            did(&format!("seek {part:.2}"));
            return;
        }
        "song_time" => crate::media::seek(part),
        _ => return,
    }
    forget(name);
}

impl Config {
    /// Fills in a text. It is empty if the first thing it asks for is, so that an
    /// item can hide.
    pub fn expand(&self, it: &Item, text: &str) -> String {
        if !text.contains(['{', '\\']) {
            return text.to_string();
        }
        let (mut out, mut first) = (String::new(), true);
        for piece in split_up(text) {
            let (name, more, other) = match piece {
                Piece::Text(text) => {
                    out += text;
                    continue;
                }
                Piece::Fact { name, more, other } => (name, more, other),
            };
            let mut value = match name {
                "time" => clock_text(if more.is_empty() { "%H:%M" } else { more }, &now()),
                "clock" => clock_text(&self.clock, &now()),
                "output" => {
                    let value = output_of(it);
                    match more.parse::<usize>() {
                        // only one line of it
                        Ok(n) => n.checked_sub(1).and_then(|n| value.split('\n').nth(n)).map(|line| line.trim().to_string()).unwrap_or_default(),
                        Err(_) => value,
                    }
                }
                _ => {
                    let value = fact_of(name).text;
                    match more.split_once(',') {
                        // one thing or the other
                        Some((yes, no)) => if value.is_empty() { no } else { yes }.trim().to_string(),
                        None => value,
                    }
                }
            };
            if value.is_empty() {
                value = other.to_string();
            }
            if std::mem::take(&mut first) && value.is_empty() {
                return String::new();
            }
            out += &value;
        }
        out.replace(r"\n", "\n")
    }
}

/// What the command of an item printed last.
#[derive(Clone, Default)]
struct Output {
    text: String,
    /// When it is time for it again.
    next: Option<Instant>,
    busy: bool,
}

static OUTPUTS: Mutex<BTreeMap<String, Output>> = Mutex::new(BTreeMap::new());

/// Gives what the command of an item printed, and runs it again beside the rest
/// when it is time.
fn output_of(it: &Item) -> String {
    let mut outputs = lock(&OUTPUTS);
    if !outputs.contains_key(&it.run) {
        outputs.insert(it.run.clone(), Output::default());
    }
    let Some(o) = outputs.get_mut(&it.run) else { return String::new() };
    if !o.busy && !it.run.is_empty() && o.next.is_none_or(|next| Instant::now() >= next) {
        o.busy = true;
        let (line, every) = (it.run.clone(), Duration::from_secs(it.every.max(1) as u64));
        beside(move || {
            let answer = run(&line);
            if let Some(o) = lock(&OUTPUTS).get_mut(&line) {
                let wait = if answer.is_some() { every } else { every.min(Duration::from_secs(60)) }; // it failed, so don't wait that long
                (o.busy, o.next) = (false, Some(Instant::now() + wait - Duration::from_millis(200)));
                if let Some(text) = answer {
                    o.text = text;
                }
            }
            post(MSG_FRESH, 0, 0);
        });
    }
    o.text.clone()
}

/// A command that nobody sees.
fn command(line: &str) -> Command {
    let mut work = Command::new("cmd.exe");
    work.raw_arg(format!("/s /c \"{line}\"")).creation_flags(0x08000000).stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::null());
    work
}

/// Starts a command and lets it go on by itself. It finds more to know in its
/// environment.
pub fn start_alone(line: &str, known: &[(&'static str, String)]) {
    let _ = command(line).current_dir(filled("%USERPROFILE%")).envs(known.iter().map(|(name, value)| (*name, value))).spawn();
}

/// The same, without making anybody wait.
pub fn run_alone(line: &str, known: Vec<(&'static str, String)>) {
    let line = line.to_string();
    beside(move || start_alone(&line, &known));
}

/// Runs a command, and gives what it prints. It has 20 seconds for that.
fn run(line: &str) -> Option<String> {
    let mut child = command(line).stdout(Stdio::piped()).spawn().ok()?;
    let mut from = child.stdout.take()?;
    // What it started may still hold the line when it is done itself, so another
    // thread reads.
    let (send, receive) = mpsc::channel();
    beside(move || {
        let mut part = [0u8; 2000];
        while let Ok(n @ 1..) = from.read(&mut part) {
            if send.send(part[..n].to_vec()).is_err() {
                return;
            }
        }
    });
    let (end, mut raw, mut worked) = (Instant::now() + Duration::from_secs(20), Vec::new(), None);
    loop {
        match receive.recv_timeout(Duration::from_millis(50)) {
            Ok(part) => raw.extend(part),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) if worked.is_some() => break,
            Err(_) => {
                worked = child.try_wait().ok().flatten();
                if worked.is_none() && Instant::now() > end {
                    let _ = child.kill();
                    break;
                }
            }
        }
    }
    drop(receive);
    let worked = worked.or_else(|| child.wait().ok()).is_some_and(|status| status.success());
    raw.truncate(2000);
    let text = String::from_utf8_lossy(&raw).replace('\r', "").trim().to_string();
    worked.then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_run() {
        assert_eq!(run(r#"echo one& echo "two words""#).as_deref(), Some("one\n\"two words\""));
        assert_eq!(run("exit 3"), None);
        // It is done at once, but what it started goes on for a while.
        let began = Instant::now();
        assert_eq!(run("start /b ping -n 6 127.0.0.1 >nul & echo done").as_deref(), Some("done"));
        assert!(began.elapsed() < Duration::from_secs(4), "{:?}", began.elapsed());
    }

    #[test]
    fn sizes_are_short() {
        assert_eq!((size(1.5 * (1u64 << 30) as f64), size(200.0 * (1u64 << 30) as f64)), ("1.5 GB".into(), "200 GB".into()));
        assert!(system_name() == "Windows 11" || system_name() == "Windows 10");
        let (used, all) = memory_now();
        assert!(used > 0.0 && used < all);
    }
}
