//! What the driver of the graphics card and Windows know about the PC. None of
//! it needs an administrator. The libraries are only loaded when an item asks.

use crate::app::MSG_FRESH;
use crate::call;
use crate::desk::*;
use crate::facts::{percent, Fact};
use crate::win32::*;
use std::collections::BTreeMap;
use std::os::windows::io::AsRawHandle;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Sensors {
    started: bool,
    amd: usize,
    nvidia: usize,
}

static SENSORS: Mutex<Sensors> = Mutex::new(Sensors { started: false, amd: 0, nvidia: 0 });

// The numbers of the sensors in the list of AMD.
const AMD_EDGE_HEAT: usize = 8;
const AMD_GRAPHICS_HEAT: usize = 28;
const AMD_HEAT: usize = 32;
const AMD_SPEED: usize = 34;

fn started(all: &mut Sensors) {
    /// Gives the driver the memory that it asks for, for as long as we are here.
    extern "system" fn give(size: i32) -> *mut u8 {
        Box::leak(vec![0u8; size.max(1) as usize + 8].into_boxed_slice()).as_mut_ptr()
    }
    if std::mem::replace(&mut all.started, true) {
        return;
    }
    if ADL2_New_QueryPMLogData_Get.find() != 0 && call!(ADL2_Main_Control_Create, give as *const (), 1, &mut all.amd) as i32 != 0 {
        all.amd = 0;
    }
    if nvmlInit_v2.find() != 0 && call!(nvmlInit_v2) as i32 == 0 {
        call!(nvmlDeviceGetHandleByIndex_v2, 0, &mut all.nvidia);
    }
}

fn amd_sensor(which: &[usize]) -> Option<i32> {
    #[repr(C)]
    struct All {
        size: i32,
        list: [[i32; 2]; 256],
    }
    let mut sensors = lock(&SENSORS);
    started(&mut sensors);
    let mut all = All { size: size_of::<All>() as i32, list: [[0; 2]; 256] };
    if sensors.amd == 0 || call!(ADL2_New_QueryPMLogData_Get, sensors.amd, 0, &mut all) as i32 != 0 {
        return None;
    }
    which.iter().map(|one| all.list[*one]).find(|[known, value]| *known != 0 && *value > 0).map(|[_, value]| value)
}

fn heat(degrees: i32) -> Fact {
    Fact { text: format!("{degrees}°C"), part: (degrees as f64 / 100.0).clamp(0.0, 1.0) }
}

fn pretended(degrees: i32) -> Fact {
    if BARE.load(Relaxed) {
        return Fact::default();
    }
    heat(degrees)
}

pub fn processor_heat() -> Fact {
    if pretending() {
        return pretended(41);
    }
    if let Some(n) = amd_sensor(&[AMD_HEAT]) {
        return heat(n);
    }
    // Some boards tell it to Windows, in degrees above absolute zero.
    let n = counter(r"\Thermal Zone Information(*)\Temperature", f64::max);
    if n > 280.0 {
        heat(n as i32 - 273)
    } else {
        Fact::default()
    }
}

pub fn processor_speed() -> Fact {
    match amd_sensor(&[AMD_SPEED]).filter(|_| !pretending()) {
        Some(n) => Fact { text: format!("{:.1} GHz", n as f64 / 1000.0), part: (n as f64 / 5000.0).min(1.0) },
        None => Fact::default(),
    }
}

pub fn graphics_heat() -> Fact {
    if pretending() {
        return pretended(54);
    }
    if let Some(n) = amd_sensor(&[AMD_GRAPHICS_HEAT, AMD_EDGE_HEAT]) {
        return heat(n);
    }
    let (sensors, mut n) = (lock(&SENSORS), 0u32);
    if sensors.nvidia != 0 && call!(nvmlDeviceGetTemperature, sensors.nvidia, 0, &mut n) as i32 == 0 {
        return heat(n as i32);
    }
    Fact::default()
}

pub fn graphics_use() -> Fact {
    if pretending() {
        return percent(0.03);
    }
    percent((counter(r"\GPU Engine(*engtype_3D)\Utilization Percentage", |a, b| a + b) / 100.0).min(1.0))
}

static COUNTERS: Mutex<BTreeMap<&str, (usize, usize)>> = Mutex::new(BTreeMap::new());

/// Asks Windows for one of its measurements, and puts the parts together.
fn counter(name: &'static str, join: fn(f64, f64) -> f64) -> f64 {
    #[repr(C)]
    #[derive(Clone, Default)]
    struct Value {
        name: usize,
        status: u32,
        filler: u32,
        number: f64,
    }
    let mut counters = lock(&COUNTERS);
    let Some((query, one)) = counters.get(name).copied() else {
        counters.insert(name, (0, 0));
        beside(move || {
            // this takes a moment
            let (mut query, mut one) = (0usize, 0usize);
            if call!(PdhOpenQueryW, 0, 0, &mut query) as u32 == 0 {
                call!(PdhAddEnglishCounterW, query, wide(name).as_ptr(), 0, &mut one);
                call!(PdhCollectQueryData, query);
            }
            lock(&COUNTERS).insert(name, (query, one));
        });
        return 0.0;
    };
    if one == 0 || call!(PdhCollectQueryData, query) as u32 != 0 {
        return 0.0;
    }
    let (mut size, mut count) = (0u32, 0u32);
    call!(PdhGetFormattedCounterArrayW, one, 0x200, &mut size, &mut count, 0);
    if size == 0 || size > 4 << 20 {
        return 0.0;
    }
    let mut room = vec![Value::default(); size as usize / size_of::<Value>() + 1];
    if call!(PdhGetFormattedCounterArrayW, one, 0x200, &mut size, &mut count, room.as_mut_ptr()) as u32 != 0 {
        return 0.0;
    }
    room.iter().take(count as usize).filter(|one| one.status <= 1).fold(0.0, |all, one| join(all, one.number))
}

/// The brightness of the screen. Asking takes long, so that happens beside the
/// rest.
struct Light {
    level: f64,
    known: bool,
    asked: Option<Instant>,
    wanted: f64,
    busy: bool,
    /// It is being read right now.
    look: bool,
    /// What is wanted still has to be done.
    later: bool,
}

static LIGHT: Mutex<Light> = Mutex::new(Light { level: 0.6, known: false, asked: None, wanted: 0.0, busy: false, look: false, later: false });

const LONG: Duration = Duration::from_secs(10);

pub fn brightness() -> Fact {
    let mut light = lock(&LIGHT);
    if pretending() {
        return percent(light.level);
    }
    if !light.busy && light.asked.is_none_or(|at| at.elapsed() > LONG) {
        (light.busy, light.look, light.asked) = (true, true, Some(Instant::now()));
        let screen = primary_monitor();
        beside(move || {
            let level = screen_light(screen, None).or_else(|| laptop_light(None));
            let mut light = lock(&LIGHT);
            let changed = level.is_some() != light.known || level.is_some_and(|level| (level - light.level).abs() > 0.005);
            let later = light.later; // the user moved it in the meantime
            light.known = level.is_some();
            if !later {
                light.level = level.unwrap_or(0.0);
            }
            (light.busy, light.look) = (later, false);
            drop(light);
            if later {
                keep_brightness(screen);
            }
            if changed {
                post(MSG_FRESH, 0, 0);
            }
        });
    }
    if light.known {
        percent(light.level)
    } else {
        Fact::default()
    }
}

pub fn set_brightness(level: f64) {
    let mut light = lock(&LIGHT);
    (light.level, light.wanted, light.asked, light.later) = (level, level, Some(Instant::now()), !pretending());
    if !pretending() && !light.busy {
        light.busy = true;
        let screen = primary_monitor();
        beside(move || keep_brightness(screen));
    }
}

/// Tells whether what brightness says was seen just now.
pub fn brightness_fresh() -> bool {
    let light = lock(&LIGHT);
    pretending() || !light.look && light.asked.is_some_and(|at| at.elapsed() < LONG)
}

/// Gives the screen what the user wants, until that stays the same.
fn keep_brightness(screen: usize) {
    loop {
        let mut light = lock(&LIGHT);
        let level = light.wanted;
        if !std::mem::take(&mut light.later) {
            light.busy = false;
            return;
        }
        drop(light);
        if screen_light(screen, Some(level)).is_none() {
            laptop_light(Some(level));
        }
    }
}

/// Reads or changes the light of a screen of its own.
fn screen_light(monitor: usize, level: Option<f64>) -> Option<f64> {
    #[repr(C)]
    struct Screen {
        handle: usize,
        about: [u16; 128],
    }
    let mut one = Screen { handle: 0, about: [0; 128] };
    if call!(GetPhysicalMonitorsFromHMONITOR, monitor, 1, &mut one) as u32 == 0 {
        return None;
    }
    let (mut low, mut now, mut high) = (0u32, 0u32, 0u32);
    let known = call!(GetMonitorBrightness, one.handle, &mut low, &mut now, &mut high) as u32 != 0 && high > low;
    let found = known
        .then(|| {
            let room = (high - low) as f64;
            let Some(level) = level else { return Some(now.saturating_sub(low) as f64 / room) };
            let done = call!(SetMonitorBrightness, one.handle, low + (level * room + 0.5) as u32) as u32 != 0;
            done.then_some(level)
        })
        .flatten();
    call!(DestroyPhysicalMonitors, 1, &mut one);
    found
}

/// The same for a built-in one.
fn laptop_light(level: Option<f64>) -> Option<f64> {
    let file = std::fs::OpenOptions::new().read(true).write(true).open(r"\\.\LCD").ok()?;
    let (handle, mut got, mut all) = (file.as_raw_handle() as usize, 0u32, [0u8; 3]);
    if let Some(level) = level {
        let n = (level * 100.0 + 0.5) as u8;
        all = [3, n, n];
        let done = call!(DeviceIoControl, handle, 0x23049C, &all, 3, 0, 0, &mut got, 0) as u32 != 0;
        return done.then_some(level);
    }
    let done = call!(DeviceIoControl, handle, 0x230498, 0, 0, &mut all, 3, &mut got, 0) as u32 != 0;
    let n = all[if power_now().plugged == 1 { 1 } else { 2 }];
    (done && got >= 3).then_some(n as f64 / 100.0)
}

/// How Windows tells about the battery.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Power {
    pub plugged: u8,
    pub flags: u8,
    pub percent: u8,
    saver: u8,
    left: [u32; 2],
}

impl Power {
    pub fn has_battery(&self) -> bool {
        self.percent <= 100 && self.flags & 128 == 0
    }
}

pub fn power_now() -> Power {
    let mut power = Power::default();
    call!(GetSystemPowerStatus, &mut power);
    power
}
