//! The bars that move with the music. This listens to what the PC plays, not to
//! the microphone, and only while somebody looks at it.

use crate::call;
use crate::com::*;
use crate::desk::*;
use crate::sound::{end_in_use, ends, part_of, Flow};
use std::f64::consts::{PI, TAU};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

const SIZE: usize = 2048;
pub const BARS: usize = 60;
type Bars = [f64; BARS];

struct Ears {
    bars: Bars,
    wanted: Option<Instant>,
    busy: bool,
}

static EARS: Mutex<Ears> = Mutex::new(Ears { bars: [0.0; BARS], wanted: None, busy: false });

const IS_AUDIO: Guid = Guid(0x1CB9AD4C, 0xDBFA, 0x4C32, [0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2]);
const IS_CAPTURE: Guid = Guid(0xC8ADBD64, 0xE71E, 0x48A0, [0xA4, 0xDE, 0x18, 0x5C, 0x39, 0x5C, 0xD3, 0x17]);

/// Gives how strong the tones are now, from low to high.
pub fn heard() -> Bars {
    if pretending() {
        return std::array::from_fn(|i| 0.2 + 0.5 * ((i as f64 * 0.7).sin() * (i as f64 * 0.13).sin()).powi(2));
    }
    let mut ears = lock(&EARS);
    ears.wanted = Some(Instant::now());
    if !ears.busy {
        ears.busy = true;
        with_objects(|| {
            hear();
            let mut ears = lock(&EARS);
            (ears.busy, ears.bars) = (false, [0.0; BARS]);
        });
    }
    ears.bars
}

/// How the sound is written, as Windows gives it.
#[repr(C, packed)]
#[derive(Clone, Copy)]
struct Format {
    tag: u16,
    channels: u16,
    rate: u32,
    bytes: u32,
    align: u16,
    bits: u16,
}

fn hear() -> Option<()> {
    let audio = part_of(&end_in_use(&ends()?, Flow::Speakers)?, &IS_AUDIO)?;
    let mut raw = 0usize;
    ask!(audio, 8, &mut raw);
    if raw == 0 {
        return None;
    }
    // SAFETY: Windows gave the address of such a description.
    let format = unsafe { *(raw as *const Format) };
    let (channels, rate) = (format.channels as usize, format.rate as f64);
    // Windows mixes in 32 bits.
    let fits = format.bits == 32 && channels > 0;
    let ready = fits && ask!(audio, 3, 0, 0x20000, 2_000_000, 0, raw, 0) == 0;
    call!(CoTaskMemFree, raw);
    let mut capture = 0usize;
    if ready {
        ask!(audio, 14, &IS_CAPTURE, &mut capture);
    }
    let capture = Object::from(capture)?;
    ask!(audio, 10);
    listen(&capture, channels, rate);
    ask!(audio, 11);
    None
}

/// Goes on until nobody wants to know it any more, or these speakers are gone.
/// The next call then finds the others.
fn listen(capture: &Object, channels: usize, rate: f64) {
    let (mut ring, mut at, mut last) = (vec![0.0f64; SIZE], 0, Instant::now());
    while lock(&EARS).wanted.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
        let mut got = false;
        loop {
            let (mut data, mut frames, mut flags) = (0usize, 0u32, 0u32);
            let answer = ask!(capture, 3, &mut data, &mut frames, &mut flags, 0, 0);
            if answer < 0 {
                return;
            }
            if answer != 0 || frames == 0 {
                break;
            }
            if data != 0 {
                // SAFETY: Windows says how many there are, and they stay until
                // they are given back below.
                let all = unsafe { std::slice::from_raw_parts(data as *const f32, frames as usize * channels) };
                for one in all.chunks_exact(channels) {
                    let sum: f64 = one.iter().map(|one| *one as f64).sum();
                    ring[at] = if flags & 2 == 0 { sum / channels as f64 } else { 0.0 };
                    at = (at + 1) % SIZE;
                }
                got = true;
            }
            ask!(capture, 4, frames);
        }
        if got {
            last = Instant::now();
        } else if last.elapsed() > Duration::from_secs(5) {
            return; // the user may have chosen other speakers
        } else {
            ring.iter_mut().for_each(|one| *one *= 0.5); // nothing plays
        }
        let now = tones(&ring, at, rate);
        for (bar, one) in lock(&EARS).bars.iter_mut().zip(now) {
            *bar += (one - *bar) * if one > *bar { 0.6 } else { 0.18 };
        }
        sleep(Duration::from_millis(30));
    }
}

/// Splits a sound into how much there is of each height.
fn tones(ring: &[f64], at: usize, rate: f64) -> Bars {
    type Number = (f64, f64); // a complex one
    let times = |a: Number, b: Number| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
    let window = |i: usize| 0.5 - 0.5 * (TAU * i as f64 / SIZE as f64).cos();
    let mut list: Vec<Number> = (0..SIZE).map(|i| (ring[(at + i) % SIZE] * window(i), 0.0)).collect();
    for i in 0..SIZE {
        let j = i.reverse_bits() >> (usize::BITS - SIZE.trailing_zeros());
        if i < j {
            list.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= SIZE {
        let (sin, cos) = (-2.0 * PI / size as f64).sin_cos();
        for part in list.chunks_exact_mut(size) {
            let (first, second) = part.split_at_mut(size / 2);
            let mut w = (1.0, 0.0);
            for (a, b) in first.iter_mut().zip(second) {
                let turned = times(*b, w);
                (*a, *b) = ((a.0 + turned.0, a.1 + turned.1), (a.0 - turned.0, a.1 - turned.1));
                w = times(w, (cos, sin));
            }
        }
        size *= 2;
    }
    const LOW: f64 = 50.0;
    const HIGH: f64 = 10000.0;
    std::array::from_fn(|i| {
        let place = |i: usize| (LOW * (HIGH / LOW).powf(i as f64 / BARS as f64) / rate * SIZE as f64) as usize;
        let (from, to) = (place(i), place(i + 1));
        let end = from.max(to.saturating_sub(1)).min(SIZE / 2 - 1);
        let most = (from..=end).map(|n| list[n].0.hypot(list[n].1)).fold(0.0, f64::max);
        // In steps of what people hear, from quiet to loud. High tones are
        // always weaker.
        let loud = 20.0 * (most / (SIZE / 4) as f64 + 1e-9).log10() + i as f64 * 0.35;
        ((loud + 62.0) / 55.0).clamp(0.0, 1.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_is_found() {
        let place = |tone: f64| ((tone / 50.0).ln() / 200f64.ln() * BARS as f64) as usize;
        for tone in [220.0, 1000.0, 5000.0] {
            let ring: Vec<f64> = (0..SIZE).map(|i| 0.5 * (TAU * tone * i as f64 / 48000.0).sin()).collect();
            let bars = tones(&ring, 700, 48000.0);
            let best = (0..BARS).fold(0, |best, i| if bars[i] > bars[best] { i } else { best });
            assert!(best.abs_diff(place(tone)) <= 3, "{tone} Hz is at {best} and not at {}", place(tone));
        }
        assert_eq!(tones(&vec![0.0; SIZE], 0, 48000.0), [0.0; BARS]);
    }
}
