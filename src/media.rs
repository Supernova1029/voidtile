//! What a music or video program says that it plays.

use crate::app::MSG_FRESH;
use crate::call;
use crate::com::*;
use crate::desk::*;
use crate::pictures::{film_of, read_stream, Film};
use crate::programs::name_of;
use crate::when::moment_of;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Default)]
pub struct Playing {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub player: String,
    pub on: bool,
    pub at: Duration,
    pub length: Duration,
    pub cover: Option<Arc<Film>>,
    /// When `at` was right.
    from: Option<SystemTime>,
}

struct Media {
    now: Option<Playing>,
    wanted: Option<Instant>,
    busy: bool,
    /// Where the user wants to be, as a part of it.
    seek: Option<f64>,
}

static MEDIA: Mutex<Media> = Mutex::new(Media { now: None, wanted: None, busy: false, seek: None });

const IS_SESSIONS: Guid = Guid(0x2050C4EE, 0x11A0, 0x57DE, [0xAE, 0xD7, 0xC9, 0x7C, 0x70, 0x33, 0x82, 0x45]);
const IS_STREAM: Guid = Guid(0x0000000C, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

/// Gives what was playing a moment ago, and keeps looking for as long as
/// somebody asks.
pub fn now_playing() -> Playing {
    if pretending() {
        if BARE.load(Relaxed) {
            return Playing::default();
        }
        return Playing {
            title: "A Song for Testing".into(),
            artist: "Somebody".into(),
            album: "The Album".into(),
            player: "Player".into(),
            on: true,
            at: Duration::from_secs(83),
            length: Duration::from_secs(215),
            cover: film_of(&std::env::var("VOIDTILE_COVER").unwrap_or_default(), 320),
            from: None,
        };
    }
    let mut media = lock(&MEDIA);
    media.wanted = Some(Instant::now());
    if !media.busy {
        media.busy = true;
        with_objects(go_on);
    }
    let mut now = media.now.clone().unwrap_or_default();
    if let Some(from) = now.from.filter(|_| now.on) {
        // Windows doesn't tell every second.
        now.at = (now.at + from.elapsed().unwrap_or_default()).min(now.length.max(now.at));
    }
    now
}

/// Goes to another place in the song.
pub fn seek(part: f64) {
    let mut media = lock(&MEDIA);
    media.seek = Some(part);
    if let Some(now) = &mut media.now {
        (now.at, now.from) = (now.length.mul_f64(part.clamp(0.0, 1.0)), Some(SystemTime::now()));
    }
}

fn go_on() {
    let factory = factory_of("Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager", &IS_SESSIONS);
    let manager = factory.and_then(|factory| wait_for(factory.get(6)));
    loop {
        let mut now = Playing::default();
        if let Some(session) = manager.as_ref().and_then(|manager| manager.get(6)) {
            let mut media = lock(&MEDIA);
            let (old, seek) = (media.now.clone().unwrap_or_default(), media.seek.take());
            drop(media);
            if let Some(part) = seek.filter(|_| !old.length.is_zero()) {
                let mut work = 0usize;
                ask!(session, 24, (part * steps(old.length)) as i64, &mut work);
                Object::from(work);
            }
            now = read(&session, &old);
        }
        let mut media = lock(&MEDIA);
        let old = media.now.take().unwrap_or_default();
        let same_cover = match (&old.cover, &now.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        let changed = old.title != now.title || old.on != now.on || !same_cover;
        media.now = Some(now);
        if manager.is_none() || media.wanted.is_none_or(|at| at.elapsed() > Duration::from_secs(15)) {
            media.busy = false;
            return;
        }
        drop(media);
        if changed {
            post(MSG_FRESH, 0, 0);
        }
        for _ in 0..10 {
            // a second, or until the user moves it
            sleep(Duration::from_millis(100));
            if lock(&MEDIA).seek.is_some() {
                break;
            }
        }
    }
}

/// Windows counts in steps of 100 ns.
fn steps(time: Duration) -> f64 {
    time.as_nanos() as f64 / 100.0
}

fn read(session: &Object, old: &Playing) -> Playing {
    let mut now = Playing { player: name_of(&session.text(6)), ..Playing::default() };
    if let Some(about) = wait_for(session.get(7)) {
        (now.title, now.artist, now.album) = (about.text(6), about.text(9), about.text(10));
        now.cover = if now.title == old.title && now.album == old.album && old.cover.is_some() {
            old.cover.clone()
        } else {
            about.get(15).and_then(|from| read_cover(&from)).map(Arc::new)
        };
    }
    if let Some(info) = session.get(9) {
        now.on = info.number(7) == 4;
    }
    if let Some(line) = session.get(8) {
        let time = |which| Duration::from_nanos((line.long(which).max(0) as u64).saturating_mul(100));
        (now.length, now.at, now.from) = (time(7), time(10), moment_of(line.long(11)));
    }
    now
}

/// Gets the picture of a song.
fn read_cover(from: &Object) -> Option<Film> {
    let (open, mut plain) = (wait_for(from.get(6))?, 0usize);
    call!(CreateStreamOverRandomAccessStream, open.raw(), &IS_STREAM, &mut plain);
    read_stream(&Object::from(plain)?, 320)
}
