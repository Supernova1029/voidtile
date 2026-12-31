//! Pictures from files and album covers, also ones that move. GDI+ reads them;
//! it is part of Windows, and only loaded for this.

use crate::app::{app, MSG_FRESH};
use crate::call;
use crate::canvas::Image;
use crate::com::{begin, Guid, Object};
use crate::config::*;
use crate::desk::*;
use crate::palette::{main_shade, Shade};
use crate::programs;
use crate::win32::*;
use crate::words::filled;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const IN_TIME: Guid = Guid(0x6AEDBD6D, 0x3FB5, 0x418A, [0x83, 0xA6, 0x7F, 0x45, 0x22, 0x9D, 0xC8, 0x72]);

fn start() {
    #[repr(C)]
    struct Start {
        version: u32,
        debug: usize,
        rest: [i32; 2],
    }
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let mut token = 0usize;
        call!(GdiplusStartup, &mut token, &Start { version: 1, debug: 0, rest: [0; 2] }, 0);
    });
}

/// A picture, or several that follow each other.
#[derive(Default)]
pub struct Film {
    pub frames: Vec<Image>,
    /// When each is over.
    ends: Vec<Duration>,
}

impl Film {
    /// Gives the number of the picture to show at this moment.
    pub fn at(&self, at: Duration) -> usize {
        let all = self.ends.last().map_or(0, Duration::as_nanos);
        if self.frames.len() < 2 || all == 0 {
            return 0;
        }
        let at = at.as_nanos() % all;
        self.ends.iter().position(|end| at < end.as_nanos()).unwrap_or(0)
    }
}

/// Reads a picture from a file.
pub fn read_file(name: &str, most: i32) -> Option<Film> {
    start();
    let mut source = 0usize;
    call!(GdipCreateBitmapFromFile, wide(name).as_ptr(), &mut source);
    develop(source, most)
}

pub fn read_stream(stream: &Object, most: i32) -> Option<Film> {
    start();
    let mut source = 0usize;
    call!(GdipCreateBitmapFromStream, stream.raw(), &mut source);
    develop(source, most)
}

/// Turns a picture of GDI+ into ours, not larger than asked, and frees the
/// first.
fn develop(source: usize, most: i32) -> Option<Film> {
    if source == 0 {
        return None;
    }
    let film = frames_of(source, most);
    call!(GdipDisposeImage, source);
    film
}

fn frames_of(source: usize, most: i32) -> Option<Film> {
    let (mut wide, mut high, mut count) = (0u32, 0u32, 0u32);
    call!(GdipGetImageWidth, source, &mut wide);
    call!(GdipGetImageHeight, source, &mut high);
    if wide == 0 || high == 0 {
        return None;
    }
    call!(GdipImageGetFrameCount, source, &IN_TIME, &mut count);
    let count = count.clamp(1, 60);
    let scale = (most as f64 / wide.min(high) as f64).min(1.0);
    let size = |n: u32| ((n as f64 * scale + 0.5) as i32).max(1);
    let (w, h) = (size(wide), size(high));
    if w as i64 * h as i64 > 4 << 20 {
        return None;
    }
    let waits = if count > 1 { waits_of(source) } else { Vec::new() };
    let (mut film, mut end) = (Film::default(), Duration::ZERO);
    for i in 0..count {
        if count > 1 {
            call!(GdipImageSelectActiveFrame, source, &IN_TIME, i);
        }
        let mut one = Image { wide: w, high: h, bits: vec![0; w as usize * h as usize] };
        let (mut target, mut pen) = (0usize, 0usize);
        call!(GdipCreateBitmapFromScan0, w, h, w * 4, 0xE200B, one.bits.as_mut_ptr(), &mut target);
        if target == 0 {
            return None;
        }
        call!(GdipGetImageGraphicsContext, target, &mut pen);
        call!(GdipSetInterpolationMode, pen, 7);
        call!(GdipSetPixelOffsetMode, pen, 4);
        call!(GdipDrawImageRectI, pen, source, 0, 0, w, h);
        call!(GdipDeleteGraphics, pen);
        call!(GdipDisposeImage, target);
        end += Duration::from_millis(waits.get(i as usize).filter(|wait| **wait > 1).map_or(100, |wait| *wait as u64 * 10));
        film.frames.push(one);
        film.ends.push(end);
    }
    Some(film)
}

/// How long each picture stays, in steps of 10 ms.
fn waits_of(source: usize) -> Vec<u32> {
    let mut size = 0u32;
    call!(GdipGetPropertyItemSize, source, 0x5100, &mut size);
    if size == 0 || size >= 1 << 16 {
        return Vec::new();
    }
    // A number, how many bytes, the kind, and where they are. The bytes stand
    // behind that, in the same memory.
    let mut room = vec![0u64; size as usize / 8 + 1];
    if call!(GdipGetPropertyItem, source, 0x5100, size, room.as_mut_ptr()) as u32 != 0 || room.len() < 3 {
        return Vec::new();
    }
    let (bytes, start) = ((room[0] >> 32) as usize, room.as_ptr() as usize);
    let Some(first) = (room[2] as usize).checked_sub(start) else { return Vec::new() };
    (first..first + bytes).step_by(4).filter_map(|at| room.get(at / 8).map(|both| (both >> (at % 8 * 8)) as u32)).collect()
}

/// The pictures of open panels. It is nothing when none is open.
static ALBUM: Mutex<BTreeMap<String, Option<Arc<Film>>>> = Mutex::new(BTreeMap::new());

/// Gives a picture from a file, or nothing yet while it is being read.
pub fn film_of(name: &str, most: i32) -> Option<Arc<Film>> {
    let name = filled(name);
    let mut album = lock(&ALBUM);
    if let Some(one) = album.get(&name) {
        return one.clone();
    }
    album.insert(name.clone(), None);
    beside(move || {
        let Some(one) = read_file(&name, most) else { return };
        if let Some(place) = lock(&ALBUM).get_mut(&name) {
            *place = Some(Arc::new(one));
        }
        post(MSG_FRESH, 0, 0);
    });
    None
}

/// Icons of programs and small versions of pictures, also for open panels.
struct Shelf {
    list: BTreeMap<String, Option<Arc<Image>>>,
    todo: Vec<(String, i32)>,
    /// A line about each program, and their names.
    told: BTreeMap<String, String>,
    names: BTreeMap<String, String>,
    busy: bool,
}

static SHELF: Mutex<Shelf> = Mutex::new(Shelf { list: BTreeMap::new(), todo: Vec::new(), told: BTreeMap::new(), names: BTreeMap::new(), busy: false });

/// Gives a line about a program, or nothing yet.
pub fn told(path: &str, name: &str) -> String {
    let mut shelf = lock(&SHELF);
    if !shelf.names.contains_key(path) {
        shelf.names.insert(path.to_string(), name.to_string());
    }
    shelf.told.get(path).cloned().unwrap_or_default()
}

/// Gives a picture, or nothing yet while it is still being read.
pub fn shelved(name: &str, size: i32) -> Option<Arc<Image>> {
    let mut shelf = lock(&SHELF);
    if let Some(one) = shelf.list.get(name) {
        return one.clone();
    }
    if shelf.list.len() > 120 {
        shelf.list.clear();
    }
    shelf.list.insert(name.to_string(), None);
    shelf.todo.push((name.to_string(), size));
    if !shelf.busy {
        shelf.busy = true;
        with_objects(fill_shelf);
    }
    None
}

fn fill_shelf() {
    loop {
        let mut shelf = lock(&SHELF);
        let Some((name, size)) = shelf.todo.pop() else {
            shelf.busy = false; // the newest came first
            return;
        };
        let (title, last) = (shelf.names.get(&name).cloned(), shelf.todo.len() % 4 == 0);
        drop(shelf);
        let one = programs::picture_of(&name, size);
        let about = title.map(|title| programs::about(&name, &title));
        let mut shelf = lock(&SHELF);
        if let Some(place) = shelf.list.get_mut(&name) {
            *place = one.map(Arc::new);
            if let Some(about) = about {
                shelf.told.insert(name, about);
            }
        }
        drop(shelf);
        if last {
            post(MSG_FRESH, 0, 0);
        }
    }
}

/// Forgets all pictures, because no panel is open any more.
pub fn drop_all() {
    lock(&ALBUM).clear();
    let mut shelf = lock(&SHELF);
    shelf.list = BTreeMap::new();
    shelf.todo = Vec::new();
    shelf.told = BTreeMap::new();
    shelf.names = BTreeMap::new();
}

static PRETENDED: Mutex<Option<String>> = Mutex::new(None);

pub fn wallpaper() -> String {
    if pretending() {
        return lock(&PRETENDED).get_or_insert_with(|| std::env::var("VOIDTILE_WALLPAPER").unwrap_or_default()).clone();
    }
    let mut raw = [0u16; 520];
    call!(SystemParametersInfoW, 0x73, raw.len(), &mut raw, 0);
    narrow(&raw)
}

pub fn set_wallpaper(path: &str) {
    let path = std::path::absolute(path).map_or_else(|_| path.to_string(), |path| path.to_string_lossy().into_owned());
    if pretending() {
        *lock(&PRETENDED) = Some(path);
        app().handle(WM_SETTING, 0x14, 0); // as Windows does
        return;
    }
    // Beside the rest, because Windows tells every program about it.
    beside(move || _ = call!(SystemParametersInfoW, 0x14, 0, wide(&path).as_ptr(), 3));
}

/// Lists the pictures in the folder of the user.
pub fn wallpapers(c: &Config) -> Vec<PathBuf> {
    let Ok(files) = std::fs::read_dir(filled(&c.pictures)) else { return Vec::new() };
    let fits = |path: &PathBuf| {
        let end = path.extension().map(|end| end.to_string_lossy().to_lowercase()).unwrap_or_default();
        matches!(end.as_str(), "jpg" | "jpeg" | "png" | "bmp" | "webp")
    };
    let mut list: Vec<PathBuf> = files.flatten().map(|file| file.path()).filter(fits).collect();
    list.sort();
    list
}

/// Takes the one after the present one, or any.
pub fn next_wallpaper(c: &Config, how: &str) {
    if how != "next" && how != "random" {
        set_wallpaper(&filled(how));
        return;
    }
    let (list, now) = (wallpapers(c), wallpaper().to_lowercase());
    if list.is_empty() {
        return;
    }
    let next = list.iter().position(|one| one.to_string_lossy().to_lowercase() == now).map_or(0, |at| at + 1);
    let more = if how == "random" && list.len() > 1 {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        now.subsec_nanos() as usize / 100 % (list.len() - 1)
    } else {
        0
    };
    set_wallpaper(&list[(next + more) % list.len()].to_string_lossy());
}

/// The colour that stands out in the wallpaper, and whether it is light. The
/// shell has a small one ready, but that can be so blurred that a small spot of
/// colour is gone.
pub fn wallpaper_shade() -> Option<(Shade, bool)> {
    let name = wallpaper();
    let small = read_file(&name, 256).and_then(|mut film| film.frames.pop()).or_else(|| {
        begin();
        programs::picture_of(&name, 96)
    });
    small.map(|small| main_shade(&small.bits))
}

/// Fills in the files that other programs read their colours from. {accent}
/// becomes d3a4f4 there, and {mode} light or dark.
pub fn write_colours(c: &Config) {
    for [from, to] in &c.writes {
        let Ok(text) = read_text(from) else {
            c.problem(format!("colors: write can't read {}", from.display()));
            continue;
        };
        let mut text = text.replace("{mode}", if c.light { "light" } else { "dark" });
        for (name, value) in &c.shades {
            text = text.replace(&format!("{{{}}}", &name[1..]), &value[4..10]);
        }
        let mut to = to.clone();
        if pretending() {
            // nothing of the user is changed by a test
            to = beside_state(&format!(".{}", to.file_name().unwrap_or_default().to_string_lossy()));
        }
        if read_text(&to).is_ok_and(|old| old == text) {
            continue;
        }
        let _ = std::fs::create_dir_all(to.parent().unwrap_or(Path::new("")));
        if std::fs::write(&to, text).is_err() {
            c.problem(format!("colors: write can't change {}", to.display()));
        }
    }
}
