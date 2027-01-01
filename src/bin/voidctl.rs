//! Talks to voidtile from a terminal. voidtile.exe can do the same, but terminals
//! don't wait for a program with windows.

#[path = "../ask.rs"]
mod ask;

#[link(name = "user32")]
extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> usize;
    fn GetWindowThreadProcessId(window: usize, process: *mut u32) -> u32;
}

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let (class, mut process): (Vec<u16>, u32) = ("voidtile.main\0".encode_utf16().collect(), 0);
    // SAFETY: the name ends with a zero, and both live longer than the calls. With
    // no such window, the number stays 0.
    unsafe { GetWindowThreadProcessId(FindWindowW(class.as_ptr(), std::ptr::null()), &mut process) };
    std::process::exit(ask::run(process, &words));
}
