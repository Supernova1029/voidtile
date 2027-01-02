//! Voidtile is a window manager for Windows. Every window gets its place, and
//! everything about that can be changed.
#![windows_subsystem = "windows"]

mod app;
mod ask;
mod bar;
mod canvas;
mod choices;
mod com;
mod config;
mod connect;
mod curtain;
mod desk;
mod expect;
mod facts;
mod glide;
mod guest;
mod item;
mod items;
mod json;
mod keyboard;
mod launcher;
mod layout;
#[cfg(test)]
mod layout_test;
mod lids;
mod listen;
mod lists;
mod look;
mod manager;
mod media;
mod motion;
mod mouse;
mod notices;
mod option;
mod palette;
mod panel;
mod panel_conf;
mod pictures;
mod preview;
mod programs;
mod rounds;
mod sensors;
mod settings;
mod shell;
mod slide;
mod sound;
mod spaces;
mod special;
mod state;
mod switcher;
mod system;
mod talk;
mod taskbar;
mod tile;
mod tray;
mod tree;
mod veil;
mod watch;
mod when;
mod win32;
mod words;

use app::*;
use desk::*;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut path = config::config_file();
    if args.len() >= 2 && args[0] == "-config" {
        path = std::path::absolute(&args[1]).unwrap_or_else(|_| PathBuf::from(&args[1]));
        args.drain(..2);
    }
    if !args.is_empty() {
        command(&args, path);
        return;
    }
    let test = std::env::var_os("VOIDTILE_ONLY").is_some_and(|only| !only.is_empty());
    PRETEND.store(test, Relaxed);
    BARE.store(std::env::var_os("VOIDTILE_BARE").is_some_and(|bare| !bare.is_empty()), Relaxed);
    call!(SetProcessDpiAwarenessContext, -4);
    // The real one can start while the tests run.
    let name = win32::wide(if test { r"Local\voidtile test" } else { r"Local\voidtile" });
    call!(CreateMutexW, 0, 0, name.as_ptr());
    if win32::last_error() == 183 && !test {
        return; // it runs already
    }
    state::put_back(); // in case the last time ended badly
    note_crashes(path.with_file_name("crash.txt"));
    run(path);
}

/// Writes down what went wrong, if it does.
fn note_crashes(report: PathBuf) {
    if std::fs::metadata(&report).is_ok_and(|about| about.len() > 0) {
        let _ = std::fs::rename(&report, report.with_file_name("crash-before.txt"));
    }
    let _ = REPORT.set(report);
    std::panic::set_hook(Box::new(|why| write_crash(&why.to_string())));
    call!(SetUnhandledExceptionFilter, broken as *const () as usize);
}

static REPORT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn write_crash(why: &str) {
    let mut text = format!("{why}\n");
    if cfg!(debug_assertions) {
        text += &std::backtrace::Backtrace::force_capture().to_string();
    }
    if let Some(report) = REPORT.get() {
        let _ = std::fs::write(report, text);
    }
}

/// About how large the program is, in bytes.
const CODE_SIZE: usize = 0x180000;

/// Is for what isn't a mistake that Rust notices, but one that Windows does.
extern "system" fn broken(why: *const *const [usize; 3]) -> i32 {
    // SAFETY: Windows gives the address of a record that begins with the number of
    // the mistake, and has the place in the program as its third part.
    let [code, _, at] = unsafe { **why };
    let base = call!(GetModuleHandleW, 0);
    let mut text = format!("Windows stopped this with {:x} at {:+x}", code as u32, at as isize - base as isize);
    // The places in the program that are still noted on the stack tell how it got
    // there.
    let end: usize;
    // SAFETY: Windows keeps the end of the stack of each thread there.
    unsafe { std::arch::asm!("mov {}, gs:[8]", out(reg) end, options(nostack, readonly)) };
    let (mut at, mut found) = (&raw const base, 0);
    while (at as usize) < end && found < 200 {
        // SAFETY: It is within the stack.
        let one = unsafe { at.read_volatile() };
        if (base + 0x1000..base + CODE_SIZE).contains(&one) {
            text += &format!(" {:+x}", one - base);
            found += 1;
        }
        at = at.wrapping_add(1);
    }
    write_crash(&text);
    0 // and now it ends as usual
}

/// Handles: voidtile quit, toggle, reload, restore and guard, and all that voidctl
/// can do.
fn command(args: &[String], path: PathBuf) {
    let running = taskbar::find_window("voidtile.main");
    match args[0].as_str() {
        "toggle" if running == 0 => {
            // This is for a shortcut that turns it on and off. If it started us
            // itself, Windows would only bring us to the front the next time that
            // its key is pressed. So this starts another one, and goes.
            if let Ok(me) = std::env::current_exe() {
                let _ = std::process::Command::new(me).arg("-config").arg(path).spawn();
            }
        }
        "quit" | "toggle" => _ = call!(PostMessageW, running, MSG_QUIT, 0, 0),
        "reload" => _ = call!(PostMessageW, running, MSG_RELOAD, 0, 0),
        // While it runs, it needs what is written down for that. To end it puts
        // everything back too.
        "restore" if running != 0 => _ = call!(PostMessageW, running, MSG_QUIT, 0, 0),
        "restore" => state::put_back(),
        "guard" => {
            if let Some(id) = args.get(1).and_then(|id| id.parse().ok()) {
                guard(id);
            }
        }
        _ => {
            use_terminal();
            std::process::exit(ask::run(win32::process_of(running), args));
        }
    }
}

/// Lets the terminal that started this show the answer. What goes to a file or
/// another program still goes there.
fn use_terminal() {
    let before = [-11, -12].map(|which| (which, call!(GetStdHandle, which)));
    call!(AttachConsole, -1);
    for (which, handle) in before.into_iter().filter(|(_, handle)| *handle != 0 && *handle != usize::MAX) {
        call!(SetStdHandle, which, handle);
    }
}

/// Waits for the program to end. If it didn't clean up, because it crashed or was
/// killed, then this does it.
fn guard(id: u32) {
    let other = call!(OpenProcess, 0x100000, 0, id);
    call!(SetProcessDpiAwarenessContext, -4);
    call!(SetProcessWorkingSetSize, -1isize, -1isize, -1isize); // it only waits now
    if other != 0 {
        call!(WaitForSingleObject, other, u32::MAX);
    }
    if state::Saved::read().is_some_and(|s| s.process == id) {
        state::put_back();
    }
}
