//! Texts in the settings: values, lists, and what stands between { and }.

pub type Done = Result<(), String>;

pub fn whole(value: &str, low: i32, high: i32) -> Result<i32, String> {
    value.parse().ok().filter(|n| (low..=high).contains(n)).ok_or_else(|| format!("must be a whole number from {low} to {high}"))
}

pub fn yes_no(value: &str) -> Result<bool, String> {
    match value.to_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Ok(true),
        "false" | "no" | "off" | "0" => Ok(false),
        _ => Err("must be true or false".into()),
    }
}

pub fn one_of(value: &str, choices: &[&'static str]) -> Result<&'static str, String> {
    choices.iter().find(|one| **one == value).copied().ok_or_else(|| format!("must be one of: {}", choices.join(", ")))
}

pub fn filled_in(value: &str) -> Result<String, String> {
    if value.is_empty() {
        return Err("can't be empty".into());
    }
    Ok(value.to_string())
}

/// Turns rgb(rrggbb) into a number, in the order that Windows wants.
pub fn colour(value: &str) -> Result<u32, String> {
    let rest = ["rgb(", "#", "0x"].iter().find_map(|start| value.strip_prefix(start));
    let digits = rest.map(|rest| rest.strip_suffix(')').unwrap_or(rest));
    match digits {
        Some(digits) if digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()) => Ok(swapped(u32::from_str_radix(digits, 16).unwrap_or(0))),
        _ => Err("must be a colour like rgb(4c9aff)".into()),
    }
}

/// Changes between the order of colours in GDI and in memory.
pub fn swapped(colour: u32) -> u32 {
    colour >> 16 & 0xff | colour & 0xff00 | (colour & 0xff) << 16
}

pub fn pieces(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|one| !one.is_empty()).map(String::from).collect()
}

/// Takes some of the choices, or none.
pub fn list_of(value: &str, choices: &[&'static str]) -> Result<Vec<&'static str>, String> {
    if value == "none" {
        return Ok(Vec::new());
    }
    pieces(value)
        .iter()
        .map(|one| choices.iter().find(|choice| *choice == one).copied().ok_or_else(|| format!("doesn't know {one:?}, only {}", choices.join(", "))))
        .collect()
}

/// Cuts a text in two, and takes the spaces off.
pub fn cut(text: &str, at: char) -> (&str, &str) {
    let (first, rest) = text.split_once(at).unwrap_or((text, ""));
    (first.trim(), rest.trim())
}

/// A piece of the text of an item.
#[derive(Debug, PartialEq)]
pub enum Piece<'a> {
    Text(&'a str),
    /// Such as {time:%H|never}: a name, more about it, and what to say if there
    /// is nothing.
    Fact {
        name: &'a str,
        more: &'a str,
        other: &'a str,
    },
}

/// Finds what stands between { and }.
pub fn split_up(text: &str) -> Vec<Piece<'_>> {
    let (mut list, mut done, mut at) = (Vec::new(), 0, 0);
    while let Some(open) = text[at..].find('{').map(|i| i + at) {
        at = open + 1;
        let Some((fact, end)) = fact_at(text, at) else { continue };
        if open > done {
            list.push(Piece::Text(&text[done..open]));
        }
        list.push(fact);
        (done, at) = (end, end);
    }
    if done < text.len() {
        list.push(Piece::Text(&text[done..]));
    }
    list
}

fn fact_at(text: &str, from: usize) -> Option<(Piece<'_>, usize)> {
    let long = |rest: &str, stop: &dyn Fn(char) -> bool| rest.find(stop).unwrap_or(rest.len());
    let mut at = from + long(&text[from..], &|c| !(c.is_ascii_lowercase() || c == '_'));
    let name = &text[from..at];
    let (mut more, mut other) = ("", "");
    if text[at..].starts_with(':') {
        let end = at + 1 + long(&text[at + 1..], &|c| c == '}' || c == '|');
        (more, at) = (&text[at + 1..end], end);
    }
    if text[at..].starts_with('|') {
        let end = at + 1 + long(&text[at + 1..], &|c| c == '}');
        (other, at) = (&text[at + 1..end], end);
    }
    (!name.is_empty() && text[at..].starts_with('}')).then_some((Piece::Fact { name, more, other }, at + 1))
}

/// All names that can stand between { and }, besides time, clock and output.
pub const FACTS: &[&str] = &[
    "cpu",
    "ram",
    "ram_used",
    "ram_free",
    "disk",
    "disk_free",
    "battery",
    "charging",
    "volume",
    "brightness",
    "cpu_temp",
    "cpu_speed",
    "gpu",
    "gpu_temp",
    "disk_used",
    "network",
    "bluetooth",
    "system",
    "title",
    "app",
    "workspace",
    "user",
    "computer",
    "uptime",
    "uptime_words",
    "playing",
    "muted",
    "wifi_on",
    "bluetooth_on",
    "microphone_on",
    "game_mode",
    "do_not_disturb",
    "light",
    "caps_lock",
    "num_lock",
    "notifications",
    "networks",
    "devices",
    "song",
    "album",
    "player",
    "song_at",
    "song_length",
    "artist",
    "song_time",
];

/// Reports a name between { and } that doesn't exist.
pub fn check_text(text: &str) -> Done {
    for piece in split_up(text) {
        if let Piece::Fact { name, .. } = piece {
            if !FACTS.contains(&name) && !["time", "clock", "output"].contains(&name) {
                return Err(format!("doesn't know {{{name}}}"));
            }
        }
    }
    Ok(())
}

/// Names for signs in the icon font of Windows. Others can be given by their
/// number, such as e701.
pub const GLYPHS: &[(&str, u16)] = &[
    ("wifi", 0xE701),
    ("bluetooth", 0xE702),
    ("power", 0xE7E8),
    ("search", 0xE721),
    ("settings", 0xE713),
    ("volume", 0xE767),
    ("mute", 0xE74F),
    ("battery", 0xE83F),
    ("play", 0xE768),
    ("pause", 0xE769),
    ("next", 0xE893),
    ("previous", 0xE892),
    ("lock", 0xE72E),
    ("sleep", 0xE708),
    ("restart", 0xE777),
    ("logout", 0xF3B1),
    ("home", 0xE80F),
    ("calendar", 0xE787),
    ("clock", 0xE917),
    ("music", 0xEC4F),
    ("picture", 0xE8B9),
    ("folder", 0xE8B7),
    ("terminal", 0xE756),
    ("cpu", 0xE950),
    ("ram", 0xEEA0),
    ("disk", 0xEDA2),
    ("apps", 0xE71D),
    ("gauge", 0xEC4A),
    ("brightness", 0xE706),
    ("close", 0xE711),
    ("user", 0xE77B),
    ("game", 0xE7FC),
    ("chat", 0xE8BD),
    ("globe", 0xE774),
    ("heart", 0xEB51),
    ("star", 0xE734),
    ("desktop", 0xE7F4),
    ("moon", 0xE708),
    ("sun", 0xE706),
    ("download", 0xE896),
    ("camera", 0xE722),
    ("microphone", 0xE720),
    ("bell", 0xEA8F),
    ("keyboard", 0xE765),
    ("refresh", 0xE72C),
    ("wifi1", 0xE872),
    ("wifi2", 0xE873),
    ("wifi3", 0xE874),
    ("capslock", 0xE752),
    ("numlock", 0xE75F),
    ("headphones", 0xE7F6),
    ("speaker", 0xE7F5),
    ("phone", 0xE8EA),
    ("mouse", 0xE962),
    ("link", 0xE71B),
    ("unlink", 0xE8CD),
    ("microphone_off", 0xF781),
    ("quiet", 0xE7ED),
    ("add", 0xE710),
    ("clear", 0xE894),
    ("windows", 0xE782),
    ("dashboard", 0xF246),
    ("colours", 0xE790),
    ("menu", 0xE700),
];

/// Gives the sign with a name, as a text.
pub fn glyph(name: &str) -> Result<String, String> {
    if name.is_empty() || name == "none" {
        return Ok(String::new());
    }
    let known = GLYPHS.iter().find(|(one, _)| *one == name).map(|(_, sign)| *sign);
    let number = || (name.len() == 4 && name.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u16::from_str_radix(name, 16).ok()).flatten();
    known.or_else(number).map(|n| String::from_utf16_lossy(&[n])).ok_or_else(|| format!("doesn't know the icon {name:?}"))
}

/// Puts the folders of the user in place of names such as %APPDATA%.
pub fn filled(text: &str) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(open) = rest.find('%') {
        let after = &rest[open + 1..];
        let end = after.find(|c: char| !(c.is_ascii_alphanumeric() || "_()".contains(c))).unwrap_or(after.len());
        let name = &after[..end];
        let fits = after[end..].starts_with('%') && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
        match fits.then(|| std::env::var(name).ok()).flatten() {
            Some(value) => {
                out += &rest[..open];
                out += &value;
                rest = &after[end + 1..];
            }
            None if fits => {
                out += &rest[..open + end + 2];
                rest = &after[end + 1..];
            }
            None => {
                out += &rest[..open + 1];
                rest = after;
            }
        }
    }
    out + rest
}

/// Takes the remark off a line of the settings.
pub fn without_remark(line: &str) -> &str {
    if line.trim_start().starts_with('#') {
        return "";
    }
    let raw = line.as_bytes();
    for (i, _) in line.match_indices('#') {
        if raw[i - 1].is_ascii_whitespace() && matches!(raw.get(i + 1), None | Some(b' ' | b'#')) {
            return line[..i].trim();
        }
    }
    line.trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_filled_in() {
        std::env::set_var("VOIDTILE_TEST_NAME", r"C:\Some Folder");
        for (from, to) in [
            (r"%VOIDTILE_TEST_NAME%\a", r"C:\Some Folder\a"),
            ("100% of %NOTHING_LIKE_THAT% 5%", "100% of %NOTHING_LIKE_THAT% 5%"),
            ("5%%VOIDTILE_TEST_NAME%", r"5%C:\Some Folder"),
            (r"C:\$x", r"C:\$x"),
        ] {
            assert_eq!(filled(from), to);
        }
    }

    #[test]
    fn facts_are_found() {
        let list = split_up("a {cpu}% {time:%H|never}{ no} {é} {");
        assert_eq!(list.len(), 5, "{list:?}");
        assert_eq!(list[3], Piece::Fact { name: "time", more: "%H", other: "never" });
        assert!(check_text("{nothing}").is_err() && check_text("{Nothing} {}").is_ok());
    }
}
