//! What the user chose with a click instead of in the settings. It is in a small
//! file next to voidtile.conf.

use crate::config::Config;
use crate::json::{save, Json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

struct Choices {
    /// Light or dark, instead of the one in the settings, or empty.
    mode: String,
    /// That the user added, and took off.
    favorites: Vec<String>,
    others: Vec<String>,
    path: PathBuf,
}

static CHOICES: Mutex<Choices> = Mutex::new(Choices { mode: String::new(), favorites: Vec::new(), others: Vec::new(), path: PathBuf::new() });

/// Is on until the user turns it off, or voidtile ends.
pub static GAME_MODE: AtomicBool = AtomicBool::new(false);

pub fn game_mode() -> bool {
    GAME_MODE.load(Relaxed)
}

fn with<T: Default>(work: impl FnOnce(&mut Choices) -> T) -> T {
    CHOICES.lock().map(|mut all| work(&mut all)).unwrap_or_default()
}

pub fn mode() -> String {
    with(|all| all.mode.clone())
}

pub fn set_mode(mode: &str) {
    with(|all| all.mode = mode.to_string());
    remember();
}

pub fn recall(config: &Path) {
    let path = config.with_file_name("choices.json");
    let read = std::fs::read_to_string(&path).ok().and_then(|text| Json::read(&text)).unwrap_or(Json::Null);
    let mode = match read.get("Mode").text() {
        one @ ("" | "light") => one,
        _ => "dark",
    };
    with(|all| {
        *all = Choices { mode: mode.into(), favorites: read.get("Favorites").texts(), others: read.get("Others").texts(), path };
    });
}

fn remember() {
    with(|all| {
        let mut some = Vec::new();
        if !all.mode.is_empty() {
            some.push(("Mode".to_string(), Json::Text(all.mode.clone())));
        }
        for (name, list) in [("Favorites", &all.favorites), ("Others", &all.others)] {
            if !list.is_empty() {
                some.push((name.to_string(), Json::of_texts(list)));
            }
        }
        save(&all.path, &Json::Object(some).write());
    });
}

pub fn holds(list: &[String], name: &str) -> bool {
    list.iter().any(|one| one.to_lowercase() == name.to_lowercase())
}

impl Config {
    /// Tells whether a program comes first in the search.
    pub fn favorite(&self, name: &str) -> bool {
        with(|all| holds(&all.favorites, name) || holds(&self.favorites, name) && !holds(&all.others, name))
    }

    pub fn turn_favorite(&self, name: &str) {
        let (now, usual) = (self.favorite(name), holds(&self.favorites, name));
        with(|all| {
            let (off, on) = if now { (&mut all.favorites, &mut all.others) } else { (&mut all.others, &mut all.favorites) };
            off.retain(|one| one.to_lowercase() != name.to_lowercase());
            if now == usual {
                on.push(name.to_string());
            }
        });
        remember();
    }
}
