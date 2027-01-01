//! Tells the voidtile that runs to do something, or asks it something. Both
//! programs do that: voidtile.exe, and voidctl.exe for a terminal.

use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, ErrorKind, IsTerminal, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::thread::sleep;
use std::time::Duration;

/// Between the words of a command.
pub const BETWEEN: char = '\u{1f}';

const HELP: &str = "\
voidctl tells voidtile what to do, or asks it something.

  dispatch ACTION [EXTRA]          do what a shortcut can do: dispatch workspace 2
  dispatch window:N ACTION [EXTRA] the same, for that window. Or exe:name.exe
  keyword SETTING VALUE            change a setting until the file is read again:
                                   keyword general:gaps_in 20
  getoption SETTING                what a setting is now
  notify TITLE [WORDS]             show a short message
  reload                           read the settings again

  clients                          all windows
  activewindow                     the one in use
  workspaces, activeworkspace      the workspaces, and the one on the screen
  monitors                         the screens
  configerrors                     mistakes in the settings
  version                          of the voidtile that runs
  events                           what happens, one line for each, until you stop it

The answers are JSON, except those of getoption and version.
All actions: https://github.com/Supernova1029/voidtile/blob/main/docs/configuration.md";

pub fn pipe_name(process: u32) -> String {
    format!(r"\\.\pipe\voidtile-{process}")
}

/// Does what the words say, and gives the number to end with.
pub fn run(process: u32, words: &[String]) -> i32 {
    if words.is_empty() || ["help", "-h", "--help", "/?"].contains(&words[0].as_str()) {
        let _ = writeln!(std::io::stdout(), "{HELP}");
        return 0;
    }
    match ask(process, words) {
        Ok(()) => 0,
        Err(why) => {
            let _ = writeln!(std::io::stderr(), "{why}");
            1
        }
    }
}

fn ask(process: u32, words: &[String]) -> Result<(), String> {
    if process == 0 {
        return Err("voidtile isn't running.".into());
    }
    let mut pipe = open(process)?;
    // A word can't have those in it, and nothing needs them.
    let words: Vec<String> = words.iter().map(|one| one.replace(char::is_control, " ")).collect();
    let gone = |why: std::io::Error| format!("voidtile doesn't answer: {why}");
    pipe.write_all(format!("{}\n", words.join(&BETWEEN.to_string())).as_bytes()).map_err(gone)?;
    let (mut answer, mut line) = (BufReader::new(pipe), Vec::new());
    answer.read_until(b'\n', &mut line).map_err(gone)?;
    let wrong = line.starts_with(b"no");
    let (mut out, mut why) = (std::io::stdout(), String::new());
    let plain = !out.is_terminal();
    loop {
        line.clear();
        if answer.read_until(b'\n', &mut line).map_err(gone)? == 0 {
            break;
        }
        let text = String::from_utf8_lossy(&line);
        if wrong {
            why += &text;
            continue;
        }
        let text = if plain { simple(&text) } else { text.into_owned() };
        if out.write_all(text.as_bytes()).and_then(|_| out.flush()).is_err() {
            break; // nobody reads it any more
        }
    }
    if wrong {
        return Err(why.trim_end().to_string());
    }
    Ok(())
}

fn open(process: u32) -> Result<std::fs::File, String> {
    for _ in 0..100 {
        // It may know who asks, but not act in their name.
        match OpenOptions::new().read(true).write(true).security_qos_flags(0x10000).open(pipe_name(process)) {
            Ok(pipe) => return Ok(pipe),
            Err(why) if why.kind() == ErrorKind::PermissionDenied => {
                return Err("voidtile runs as administrator, so this has to run as administrator too.".into())
            }
            Err(_) => sleep(Duration::from_millis(20)), // it is just starting, or talks to another one
        }
    }
    Err("voidtile doesn't answer.".into())
}

/// Writes letters that aren't English as \u and a number. PowerShell would read
/// them wrong. They are only ever in the texts of JSON, where that means the same.
fn simple(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            c.encode_utf16(&mut [0; 2]).iter().for_each(|one| out += &format!("\\u{one:04x}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn simple() {
        assert_eq!(super::simple("{\"a\":\"é 😀\"}\n"), "{\"a\":\"\\u00e9 \\ud83d\\ude00\"}\n");
    }
}
