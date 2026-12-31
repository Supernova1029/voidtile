//! Which programs there are, and their pictures.

use crate::app::MSG_FRESH;
use crate::call;
use crate::canvas::{read_image, Image};
use crate::com::*;
use crate::desk::*;
use crate::sound::Property;
use crate::win32::*;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A program that can be started.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub name: String,
    pub id: String,
}

/// Where Windows has it.
pub fn path_of(id: &str) -> String {
    format!(r"shell:AppsFolder\{id}")
}

struct Programs {
    list: Vec<Installed>,
    busy: bool,
    at: Option<Instant>,
}

static PROGRAMS: Mutex<Programs> = Mutex::new(Programs { list: Vec::new(), busy: false, at: None });

const APPS_FOLDER: Guid = Guid(0x1E87508D, 0x89C2, 0x42F0, [0x8A, 0x7E, 0x64, 0x5A, 0x0F, 0x50, 0xCA, 0x58]);
const IS_ITEM: Guid = Guid(0x43826D1E, 0xE718, 0x42EE, [0xBC, 0x55, 0xA1, 0xE2, 0x61, 0xC3, 0x7B, 0xFE]);
const IS_ITEM_2: Guid = Guid(0x7E9FB0D3, 0x919F, 0x4307, [0xAB, 0x2E, 0x9B, 0x18, 0x60, 0x31, 0x0C, 0x93]);
const IS_PICTURE: Guid = Guid(0xBCC18B79, 0xBA16, 0x442F, [0x80, 0xC4, 0x8A, 0x59, 0xC3, 0x0C, 0x46, 0x3B]);
const ID_LIST: Guid = Guid(0x94F60519, 0x2850, 0x4924, [0xAA, 0x5A, 0xD1, 0x5E, 0x84, 0x86, 0x80, 0x39]);
const IS_LIST: Guid = Guid(0x70629033, 0xE363, 0x4A28, [0xA5, 0x67, 0x0D, 0xB7, 0x80, 0x06, 0xE6, 0xD7]);

/// Reads the list. It takes a moment.
fn installed() -> Vec<Installed> {
    let (mut folder, mut list, mut all) = (0usize, 0usize, Vec::new());
    call!(SHGetKnownFolderItem, &APPS_FOLDER, 0, 0, &IS_ITEM, &mut folder);
    let Some(folder) = Object::from(folder) else { return all };
    ask!(folder, 3, 0, &ID_LIST, &IS_LIST, &mut list);
    let Some(list) = Object::from(list) else { return all };
    while all.len() < 5000 {
        let (mut item, mut count) = (0usize, 0u32);
        let answer = ask!(list, 3, 1, &mut item, &mut count);
        let Some(item) = Object::from(item).filter(|_| answer == 0) else { break };
        let text = |kind: u32| {
            let mut raw = 0usize;
            ask!(item, 5, kind, &mut raw);
            take_text(raw)
        };
        let one = Installed { name: text(0), id: text(0x80018001) };
        if !one.name.is_empty() && !one.id.is_empty() && !one.id.starts_with("http") {
            all.push(one);
        }
    }
    all
}

/// Reads which programs there are, beside the rest.
pub fn load() {
    let mut programs = lock(&PROGRAMS);
    if programs.busy || programs.at.is_some_and(|at| at.elapsed() < Duration::from_secs(60)) {
        return;
    }
    programs.busy = true;
    with_objects(|| {
        let mut list = installed();
        list.sort_by_cached_key(|one| one.name.to_lowercase());
        *lock(&PROGRAMS) = Programs { list, busy: false, at: Some(Instant::now()) };
        post(MSG_FRESH, 0, 0);
    });
}

/// Does something with the list, as far as it is known.
pub fn with_known<T>(work: impl FnOnce(&[Installed]) -> T) -> T {
    work(&lock(&PROGRAMS).list)
}

/// Is true while nothing is known yet.
pub fn are_awaited() -> bool {
    let programs = lock(&PROGRAMS);
    programs.busy && programs.list.is_empty()
}

/// Tells how well a name fits to what was typed. 0 is not at all.
pub fn fits(name: &str, query: &str) -> i32 {
    let (name, query) = (name.to_lowercase(), query.trim().to_lowercase());
    match () {
        _ if query.is_empty() => return 1,
        _ if name == query => return 6,
        _ if name.starts_with(&query) => return 5,
        _ if name.contains(&format!(" {query}")) => return 4,
        _ if name.contains(&query) => return 3,
        _ => {}
    }
    // The letters in the right order, such as vsc for Visual Studio Code.
    let mut rest = query.chars().peekable();
    for (i, word) in name.split_whitespace().enumerate() {
        if rest.peek().is_some_and(|letter| word.starts_with(*letter)) {
            rest.next();
        } else if i == 0 {
            break;
        }
    }
    if rest.peek().is_none() {
        2
    } else {
        0
    }
}

/// Finds a program by its name in the Start menu. Not on the thread of the
/// windows.
pub fn best_match(name: &str) -> Option<String> {
    let mut best = (None, 3);
    for one in installed() {
        let score = fits(&one.name, name);
        if score > best.1 {
            best = (Some(path_of(&one.id)), score);
        }
    }
    best.0
}

/// Makes a name from what a program calls itself, such as Spotify.exe or
/// SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify.
pub fn name_of(id: &str) -> String {
    if let Some(name) = with_known(|list| list.iter().find(|one| one.id.eq_ignore_ascii_case(id)).map(|one| one.name.clone())) {
        return name;
    }
    let last = id.split_once('!').map(|(_, last)| last).filter(|last| !last.eq_ignore_ascii_case("app"));
    let id = last.unwrap_or(id).split('_').next().unwrap_or("");
    let id = id.rsplit(['\\', '/']).next().unwrap_or("");
    let id = id.strip_suffix(".exe").or_else(|| id.strip_suffix(".EXE")).unwrap_or(id);
    let id = id.rsplit('.').next().unwrap_or("");
    let mut letters = id.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

fn item_at(path: &str, which: &Guid) -> Option<Object> {
    let mut item = 0usize;
    call!(SHCreateItemFromParsingName, wide(path).as_ptr(), 0, which, &mut item);
    Object::from(item)
}

/// Gets the icon of a program or a small version of a picture, the way Explorer
/// shows it.
pub fn picture_of(name: &str, size: i32) -> Option<Image> {
    let (item, mut bitmap) = (item_at(name, &IS_PICTURE)?, 0usize);
    let both = size as u32 as usize | (size as u32 as usize) << 32;
    let answer = ask!(item, 3, both, 1, &mut bitmap);
    if answer != 0 || bitmap == 0 {
        return None;
    }
    read_image(bitmap)
}

const COMMENT: Property = Property { set: Guid(0xF29F85E0, 0x4FF9, 0x1068, [0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9]), id: 6 };
const TARGET: Property = Property { set: Guid(0xB9B4B3FC, 0x2B51, 0x4A42, [0xB5, 0xD8, 0x32, 0x41, 0x46, 0xAF, 0xCF, 0x25]), id: 2 };
const ABOUT: Property = Property { set: Guid(0x0CEF7D53, 0xFA64, 0x11D1, [0xA2, 0x03, 0x00, 0x00, 0xF8, 0x1F, 0xED, 0xEE]), id: 3 };
const COMPANY: Property = Property { set: Guid(0xD5CDD502, 0x2E9C, 0x101B, [0x93, 0x97, 0x08, 0x00, 0x2B, 0x2C, 0xF9, 0xAE]), id: 15 };

/// Gives a line about a program: what it says itself, or who made it.
pub fn about(path: &str, name: &str) -> String {
    let read = |path: &str, keys: [Property; 2]| {
        let item = item_at(path, &IS_ITEM_2);
        keys.map(|key| {
            let mut raw = 0usize;
            item.as_ref().map(|item| ask!(item, 17, &key, &mut raw));
            take_text(raw)
        })
    };
    let says = |text: &String| !text.is_empty() && !text.eq_ignore_ascii_case(name);
    let [comment, target] = read(path, [COMMENT, TARGET]);
    if says(&comment) {
        return comment;
    }
    let more = if target.is_empty() { Default::default() } else { read(&target, [ABOUT, COMPANY]) };
    more.into_iter().find(says).unwrap_or_else(|| "App".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit() {
        for (name, query, score) in [
            ("Visual Studio Code", "vsc", 2),
            ("Visual Studio Code", "sc", 0),
            ("Visual Studio Code", "code", 4),
            ("Visual Studio Code", "visual", 5),
            ("Discord", "discord", 6),
            ("Discord", "cord", 3),
            ("Discord", " ", 1),
            ("Discord", "xyz", 0),
        ] {
            assert_eq!(fits(name, query), score, "{name} for {query:?}");
        }
        for (id, name) in
            [("Spotify.exe", "Spotify"), ("SpotifyAB.SpotifyMusic_zpd!Spotify", "Spotify"), ("Microsoft.ZuneMusic_8wek!App", "ZuneMusic"), ("", "")]
        {
            assert_eq!(name_of(id), name, "{id}");
        }
    }
}
