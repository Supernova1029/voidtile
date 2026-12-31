//! Wi-Fi and Bluetooth: what there is, and connecting to it. Passwords are left
//! to Windows. This program never sees them.

use crate::app::shell_open;
use crate::call;
use crate::com::*;
use crate::desk::*;
use crate::sound;
use crate::watch::Watch;
use crate::win32::*;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const IS_RADIOS: Guid = Guid(0x5FB6A12E, 0x67CB, 0x46AE, [0xAA, 0xE9, 0x65, 0x91, 0x9F, 0x86, 0xEF, 0xF4]);
const IS_TOPOLOGY: Guid = Guid(0x2A07407E, 0x6497, 0x4A18, [0x97, 0x87, 0x32, 0xF7, 0x9B, 0xD0, 0xD9, 0x8F]);
const IS_KERNEL: Guid = Guid(0x28F54685, 0x06FD, 0x11D2, [0xB2, 0x7A, 0x00, 0xA0, 0xC9, 0x22, 0x31, 0x96]);
const SET_BLUE: Guid = Guid(0x7FA06C40, 0xB8F6, 0x4C7E, [0x85, 0x56, 0xE8, 0xC3, 0x3A, 0x12, 0xE5, 0x4D]);
const ID_NETWORKS: Guid = Guid(0xDCB00C01, 0x570F, 0x4A9B, [0x8D, 0x69, 0x19, 0x9F, 0xDB, 0xA5, 0x72, 0x3B]);
const IS_NETWORKS: Guid = Guid(0xDCB00000, 0x570F, 0x4A9B, [0x8D, 0x69, 0x19, 0x9F, 0xDB, 0xA5, 0x72, 0x3B]);

/// Tells which of them are on. Missing ones are neither on nor off.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Radios {
    pub wifi: bool,
    pub wifi_on: bool,
    pub blue: bool,
    pub blue_on: bool,
}

static RADIOS: Watch<Radios> = Watch::new();
static PRETENDED: Mutex<Radios> = Mutex::new(Radios { wifi: true, wifi_on: true, blue: true, blue_on: true });

const WIFI: u32 = 1;
const BLUE: u32 = 3;
const RADIO: &str = "Windows.Devices.Radios.Radio";

pub fn radios_now() -> Radios {
    if pretending() {
        return *lock(&PRETENDED);
    }
    RADIOS.get(4000, read_radios)
}

fn each_radio(mut work: impl FnMut(&Object, u32)) {
    let list = factory_of(RADIO, &IS_RADIOS).and_then(|factory| wait_for(factory.get(6)));
    if let Some(list) = list {
        list.each().for_each(|one| work(&one, one.number(11)));
    }
}

fn read_radios() -> Radios {
    let mut all = Radios::default();
    each_radio(|radio, kind| {
        let on = radio.number(9) == 1;
        match kind {
            WIFI => (all.wifi, all.wifi_on) = (true, all.wifi_on || on),
            BLUE => (all.blue, all.blue_on) = (true, all.blue_on || on),
            _ => {}
        }
    });
    all
}

/// Lets a second click wait for the first.
pub static SWITCHING: Mutex<()> = Mutex::new(());

pub fn switch_wifi() {
    switch(WIFI);
}

pub fn switch_bluetooth() {
    switch(BLUE);
}

fn switch(kind: u32) {
    if pretending() {
        let mut radios = lock(&PRETENDED);
        let on = if kind == BLUE { &mut radios.blue_on } else { &mut radios.wifi_on };
        *on = !*on;
        return;
    }
    with_objects(move || {
        let _only = lock(&SWITCHING);
        let now = read_radios(); // what is known may be old
        let on = if kind == BLUE { !now.blue_on } else { !now.wifi_on };
        if let Some(factory) = factory_of(RADIO, &IS_RADIOS) {
            finished(factory.get(9));
        }
        each_radio(|radio, which| {
            if which == kind {
                let mut work = 0usize;
                ask!(radio, 6, if on { 1 } else { 2 }, &mut work);
                finished(Object::from(work));
            }
        });
        RADIOS.again();
        NETWORKS.again();
        DEVICES.again();
    });
}

/// A Wi-Fi network in reach.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Network {
    pub name: String,
    pub profile: String,
    /// Part of 100.
    pub strength: i32,
    pub locked: bool,
    pub on: bool,
    pub waiting: bool,
}

#[derive(Clone, Default, PartialEq)]
pub struct Networks {
    pub list: Vec<Network>,
    /// Windows wants the user to allow it first.
    pub denied: bool,
}

static NETWORKS: Watch<Networks> = Watch::new();
/// The one that we connect to, and since when.
static JOINING: Mutex<Option<(String, Instant)>> = Mutex::new(None);

pub fn networks_now() -> Networks {
    if !pretending() {
        return NETWORKS.get(4000, read_networks);
    }
    if BARE.load(Relaxed) || !radios_now().wifi_on {
        return Networks::default();
    }
    let one = |name: &str, profile: &str, strength, locked, on| Network { name: name.into(), profile: profile.into(), strength, locked, on, waiting: false };
    let list = vec![
        one("Home", "Home", 92, true, true),
        one("Phone of a friend", "Phone", 71, true, false),
        one("Neighbour", "", 48, true, false),
        one("Library", "", 22, false, false),
    ];
    Networks { list, denied: false }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Card {
    id: Guid,
    about: [u16; 256],
    state: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Found {
    profile: [u16; 256],
    name_size: u32,
    name: [u8; 32],
    kind: u32,
    count: u32,
    can: [u32; 2],
    kinds: [u32; 10],
    strength: u32,
    locked: u32,
    codes: [u32; 2],
    flags: u32,
    rest: u32,
}

/// Reads a list of Windows: how many there are, a number, and then all of them.
fn list_at<T: Copy>(raw: usize, most: usize) -> Vec<T> {
    if raw == 0 {
        return Vec::new();
    }
    // SAFETY: Windows gave the address of such a list, which begins with how many
    // things are in it.
    let all = unsafe { std::slice::from_raw_parts((raw + 8) as *const T, (*(raw as *const u32) as usize).min(most)).to_vec() };
    call!(WlanFreeMemory, raw);
    all
}

/// Does something with each Wi-Fi card.
fn with_cards(mut work: impl FnMut(usize, &Guid)) {
    let (mut version, mut handle, mut list) = (0u32, 0usize, 0usize);
    if WlanOpenHandle.find() == 0 || call!(WlanOpenHandle, 2, 0, &mut version, &mut handle) as u32 != 0 {
        return;
    }
    if call!(WlanEnumInterfaces, handle, 0, &mut list) as u32 == 0 {
        list_at::<Card>(list, 16).iter().for_each(|card| work(handle, &card.id));
    }
    call!(WlanCloseHandle, handle, 0);
}

fn read_networks() -> Networks {
    static SCANNED: Mutex<Option<Instant>> = Mutex::new(None);
    let scan = lock(&SCANNED).is_none_or(|at| at.elapsed() > Duration::from_secs(20));
    if scan {
        *lock(&SCANNED) = Some(Instant::now());
    }
    let (mut best, mut denied) = (BTreeMap::<String, Network>::new(), false);
    with_cards(|handle, card| {
        if scan {
            call!(WlanScan, handle, card, 0, 0, 0);
        }
        let mut list = 0usize;
        let answer = call!(WlanGetAvailableNetworkList, handle, card, 0, 0, &mut list) as u32;
        if answer != 0 {
            denied |= answer == 5;
            return;
        }
        for one in list_at::<Found>(list, 200) {
            let name = String::from_utf8_lossy(&one.name[..one.name_size.min(32) as usize]).into_owned();
            if name.is_empty() {
                continue; // it doesn't want to be seen
            }
            let next = best.entry(name.clone()).or_insert(Network { name, ..Network::default() });
            let profile = narrow(&one.profile);
            if !profile.is_empty() {
                next.profile = profile;
            }
            next.locked = one.locked != 0;
            next.on |= one.flags & 1 != 0;
            next.strength = next.strength.max(one.strength as i32) / 5 * 5; // or it would change all the time
        }
    });
    let mut list: Vec<Network> = best.into_values().collect();
    let mut joining = lock(&JOINING);
    if let Some((name, since)) = &*joining {
        let one = list.iter_mut().find(|one| one.name == *name);
        if one.as_ref().is_some_and(|one| one.on) || since.elapsed() > Duration::from_secs(20) {
            *joining = None;
        } else if let Some(one) = one {
            one.waiting = true;
        }
    }
    // By how many bars, and not with every little change, or they move under the
    // mouse.
    list.sort_by_key(|one| (!one.on, -one.bars()));
    Networks { list, denied }
}

/// Opens a page of the settings of Windows.
pub fn open_page(name: &str) {
    if pretending() {
        did(&format!("open {name}"));
    } else {
        shell_open(name, "");
    }
}

impl Network {
    /// Connects to a network that Windows knows. For a new one, Windows asks for
    /// the password itself.
    pub fn join(&self) {
        if pretending() {
            did(&format!("join {}", self.name));
            return;
        }
        if self.profile.is_empty() {
            open_page("ms-availablenetworks:");
            return;
        }
        *lock(&JOINING) = Some((self.name.clone(), Instant::now()));
        let profile = wide(&self.profile);
        beside(move || {
            #[repr(C)]
            struct How {
                mode: u32,
                profile: *const u16,
                name: usize,
                list: usize,
                kind: u32,
                flags: u32,
            }
            with_cards(|handle, card| {
                let how = How { mode: 0, profile: profile.as_ptr(), name: 0, list: 0, kind: 1, flags: 0 };
                call!(WlanConnect, handle, card, &how, 0);
            });
            NETWORKS.again();
        });
    }

    pub fn leave(&self) {
        if pretending() {
            did(&format!("leave {}", self.name));
            return;
        }
        beside(|| {
            with_cards(|handle, card| _ = call!(WlanDisconnect, handle, card, 0));
            NETWORKS.again();
        });
    }

    fn bars(&self) -> i32 {
        (self.strength / 25).min(3)
    }

    pub fn sign(&self) -> &'static str {
        ["wifi1", "wifi2", "wifi3", "wifi"][self.bars().max(0) as usize]
    }
}

/// Gives the network that is connected. Asking the Wi-Fi itself would need the
/// permission to know where the user is.
pub fn network_name() -> String {
    static NAME: Watch<String> = Watch::new();
    if pretending() {
        return "Home network".into();
    }
    NAME.get(5000, || {
        let Some(manager) = create(&ID_NETWORKS, 23, &IS_NETWORKS) else { return String::new() };
        let (mut list, mut one, mut count, mut name) = (0usize, 0usize, 0u32, 0usize);
        ask!(manager, 7, 1, &mut list);
        let Some(list) = Object::from(list) else { return String::new() };
        ask!(list, 8, 1, &mut one, &mut count);
        let Some(one) = Object::from(one) else { return String::new() };
        ask!(one, 7, &mut name);
        let text = text_at(name);
        call!(SysFreeString, name);
        text
    })
}

/// Something with Bluetooth that this PC knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub name: String,
    pub sign: &'static str,
    address: u64,
    pub on: bool,
    pub waiting: bool,
}

static DEVICES: Watch<Vec<Device>> = Watch::new();

/// The one that is being connected or let go: its address, what it should
/// become, and since when.
static PAIRING: Mutex<Option<(u64, bool, Instant)>> = Mutex::new(None);

pub fn devices_now() -> Vec<Device> {
    if !pretending() {
        return DEVICES.get(4000, read_devices);
    }
    if BARE.load(Relaxed) || !radios_now().blue_on {
        return Vec::new();
    }
    let one = |name: &str, sign, on| Device { name: name.into(), sign, on, ..Device::default() };
    vec![one("Headphones", "headphones", true), one("Mouse", "mouse", false), one("Phone", "phone", false)]
}

#[repr(C)]
struct BlueDevice {
    size: u32,
    address: u64,
    class: u32,
    linked: i32,
    remembered: i32,
    paired: i32,
    times: [[u16; 8]; 2],
    name: [u16; 248],
}

/// Gives what is paired, or nothing without Bluetooth. It doesn't search for
/// others.
fn each_device(mut work: impl FnMut(&BlueDevice)) -> bool {
    #[repr(C)]
    struct Search {
        size: u32,
        paired: i32,
        remembered: i32,
        unknown: i32,
        linked: i32,
        look: i32,
        times: u8,
        radio: usize,
    }
    #[repr(C)]
    struct Size(u32);
    let mut radio = 0usize;
    let look = call!(BluetoothFindFirstRadio, &Size(4), &mut radio);
    if look == 0 {
        return false;
    }
    call!(BluetoothFindRadioClose, look);
    call!(CloseHandle, radio);
    let search = Search { size: size_of::<Search>() as u32, paired: 1, remembered: 1, unknown: 0, linked: 1, look: 0, times: 0, radio: 0 };
    let mut one =
        BlueDevice { size: size_of::<BlueDevice>() as u32, address: 0, class: 0, linked: 0, remembered: 0, paired: 0, times: [[0; 8]; 2], name: [0; 248] };
    let at = call!(BluetoothFindFirstDevice, &search, &mut one);
    if at != 0 {
        for _ in 0..50 {
            work(&one);
            if call!(BluetoothFindNextDevice, at, &mut one) as u32 == 0 {
                break;
            }
        }
        call!(BluetoothFindDeviceClose, at);
    }
    true
}

/// Gives the names of what is connected, or On.
pub fn connected_devices() -> String {
    static NAMES: Watch<String> = Watch::new();
    if pretending() {
        return if BARE.load(Relaxed) { "" } else { "Headphones" }.into();
    }
    NAMES.get(10_000, || {
        let mut names = Vec::new();
        let there = each_device(|one| {
            if one.linked != 0 && names.len() < 8 {
                names.push(narrow(&one.name));
            }
        });
        if there && names.is_empty() {
            return "On".into();
        }
        names.join(", ")
    })
}

/// Says what a device is, from the number that it gives itself.
fn sign_of(class: u32) -> &'static str {
    match class >> 8 & 0x1f {
        1 => "desktop",
        2 => "phone",
        4 if class >> 2 & 0x3f == 5 => "speaker",
        4 => "headphones",
        5 if class & 0x80 != 0 => "mouse",
        5 if class & 0x40 != 0 => "keyboard",
        5 => "game",
        _ => "bluetooth",
    }
}

fn read_devices() -> Vec<Device> {
    let (mut pairing, mut all) = (lock(&PAIRING), Vec::new());
    each_device(|one| {
        let name = narrow(&one.name).trim().to_string();
        let mut next = Device { name, sign: sign_of(one.class), address: one.address, on: one.linked != 0, waiting: false };
        if next.name.is_empty() {
            return;
        }
        if let Some((_, on, since)) = pairing.filter(|(address, ..)| *address == next.address) {
            next.waiting = next.on != on && since.elapsed() < Duration::from_secs(15);
            if !next.waiting {
                *pairing = None;
            }
        }
        all.push(next);
    });
    all.sort_by_cached_key(|one| (!one.on, one.name.to_lowercase()));
    all
}

impl Device {
    /// Connects a device that plays sound, or lets go of it. Others, such as a
    /// mouse, do that by themselves, so for those the settings open.
    pub fn connect(&self, on: bool) {
        if pretending() {
            did(&format!("connect {} {on}", self.name));
            return;
        }
        if self.sign != "headphones" && self.sign != "speaker" {
            open_page("ms-settings:bluetooth");
            return;
        }
        *lock(&PAIRING) = Some((self.address, on, Instant::now()));
        let device = self.clone();
        with_objects(move || {
            if device.reach(on).is_none() {
                *lock(&PAIRING) = None;
                open_page("ms-settings:bluetooth");
            }
            DEVICES.again();
        });
    }

    /// Asks the driver behind the sound of a device. It gives nothing if there is
    /// none that can do it.
    fn reach(&self, on: bool) -> Option<()> {
        #[repr(C)]
        struct What {
            set: Guid,
            id: u32,
            flags: u32,
        }
        let (ends, mut all) = (sound::ends()?, 0usize);
        // speakers and microphones, also those that aren't there
        ask!(ends, 3, 2, 0xf, &mut all);
        let all = Object::from(all)?;
        let (mark, mut found) = (format!("{:012x}", self.address), None);
        for i in 0..all.number(3).min(200) {
            let mut end = 0usize;
            ask!(all, 4, i, &mut end);
            let Some(end) = Object::from(end) else { continue };
            let name = sound::end_name(&end);
            let mut plug = 0usize;
            if let Some(topology) = sound::part_of(&end, &IS_TOPOLOGY) {
                ask!(topology, 4, 0, &mut plug);
            }
            let Some(plug) = Object::from(plug) else { continue };
            let mut raw = 0usize;
            ask!(plug, 10, &mut raw);
            let path = take_text(raw);
            let id = path.to_lowercase();
            if !id.contains("bth") || !id.contains(&mark) && !name.contains(&self.name) {
                continue;
            }
            let mut driver = 0usize;
            ask!(ends, 5, wide(&path).as_ptr(), &mut driver);
            let Some(kernel) = Object::from(driver).and_then(|driver| sound::part_of(&driver, &IS_KERNEL)) else { continue };
            let (what, mut got) = (What { set: SET_BLUE, id: if on { 0 } else { 1 }, flags: 1 }, 0u32);
            if ask!(kernel, 3, &what, size_of::<What>(), 0, 0, &mut got) >= 0 {
                found = Some(());
            }
        }
        found
    }
}
