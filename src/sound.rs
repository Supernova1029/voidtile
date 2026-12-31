//! The volume of the speakers and the microphone.

use crate::com::*;
use crate::desk::*;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    pub level: f64,
    pub muted: bool,
}

/// Tests have one of their own.
static PRETENDED: Mutex<Sound> = Mutex::new(Sound { level: 0.5, muted: false });
static PRETENDED_MUTED: Mutex<bool> = Mutex::new(false);

const ID_ENDS: Guid = Guid(0xBCDE0395, 0xE52F, 0x467C, [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E]);
const IS_ENDS: Guid = Guid(0xA95664D2, 0x9614, 0x4F35, [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6]);
const IS_VOLUME: Guid = Guid(0x5CDF2C82, 0x841E, 0x4546, [0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A]);

#[derive(Clone, Copy, PartialEq)]
pub enum Flow {
    Speakers,
    Microphone,
}

/// Knows all speakers and microphones.
pub fn ends() -> Option<Object> {
    create(&ID_ENDS, 23, &IS_ENDS)
}

/// The one in use.
pub fn end_in_use(ends: &Object, flow: Flow) -> Option<Object> {
    let mut found = 0usize;
    ask!(ends, 4, flow as u32, 1, &mut found);
    Object::from(found)
}

/// Another side of speakers or a microphone, which does something.
pub fn part_of(end: &Object, which: &Guid) -> Option<Object> {
    let mut found = 0usize;
    ask!(end, 3, which, 23, 0, &mut found);
    Object::from(found)
}

fn volume_of(flow: Flow) -> Option<Object> {
    begin();
    part_of(&end_in_use(&ends()?, flow)?, &IS_VOLUME)
}

pub fn pretended_level() -> f64 {
    lock(&PRETENDED).level
}

pub fn read() -> Option<Sound> {
    if pretending() {
        return Some(*lock(&PRETENDED));
    }
    let volume = volume_of(Flow::Speakers)?;
    let mut level = 0f32;
    ask!(volume, 9, &mut level);
    Some(Sound { level: level as f64, muted: volume.number(15) != 0 })
}

pub fn write(mut sound: Sound) {
    sound.level = sound.level.clamp(0.0, 1.0);
    if pretending() {
        *lock(&PRETENDED) = sound;
    } else if let Some(volume) = volume_of(Flow::Speakers) {
        // This number goes another way than all others.
        // SAFETY: the function with this number takes exactly these.
        let set: extern "system" fn(usize, f32, usize) -> i32 = unsafe { std::mem::transmute(volume.function(7)) };
        set(volume.raw(), sound.level as f32, 0);
        ask!(volume, 14, sound.muted, 0);
    }
}

/// Nothing if there is no microphone.
pub fn microphone_muted() -> Option<bool> {
    if pretending() {
        return Some(*lock(&PRETENDED_MUTED));
    }
    Some(volume_of(Flow::Microphone)?.number(15) != 0)
}

pub fn mute_microphone(muted: bool) {
    if pretending() {
        *lock(&PRETENDED_MUTED) = muted;
    } else if let Some(volume) = volume_of(Flow::Microphone) {
        ask!(volume, 14, muted, 0);
    }
}

/// Gives the names of the speakers and the microphone in use.
pub fn names() -> [String; 2] {
    let ends = ends();
    let name = |flow| ends.as_ref().and_then(|ends| end_in_use(ends, flow)).map(|end| end_name(&end)).unwrap_or_default();
    [name(Flow::Speakers), name(Flow::Microphone)]
}

/// A place where Windows keeps something about a file or a device.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Property {
    pub set: Guid,
    pub id: u32,
}

const END_NAME: Property = Property { set: Guid(0xA45C254E, 0xDF1C, 0x4EFD, [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0]), id: 14 };

pub fn end_name(end: &Object) -> String {
    #[repr(C)]
    #[derive(Default)]
    struct Value {
        kind: u16,
        filler: [u16; 3],
        text: usize,
        more: usize,
    }
    let mut store = 0usize;
    ask!(end, 4, 0, &mut store);
    let Some(store) = Object::from(store) else { return String::new() };
    let mut value = Value::default();
    ask!(store, 5, &END_NAME, &mut value);
    if value.kind != 31 {
        return String::new();
    }
    take_text(value.text)
}
