//! The parts of Windows that this program uses. Each one is only looked up when
//! it is needed for the first time, so nothing is loaded for nothing.
#![allow(non_upper_case_globals)]

use crate::layout::{Point, Rect};
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExA(name: *const u8, file: usize, how: u32) -> usize;
    fn GetProcAddress(module: usize, name: *const u8) -> usize;
}

/// A function of Windows.
pub struct Proc {
    library: &'static str,
    name: &'static str,
    address: AtomicUsize,
}

impl Proc {
    /// Both names have to end with a zero, which `procs` sees to.
    const fn new(library: &'static str, name: &'static str) -> Proc {
        Proc { library, name, address: AtomicUsize::new(0) }
    }

    /// Gives its address, or 0 if this Windows doesn't have it.
    pub fn find(&self) -> usize {
        let known = self.address.load(Ordering::Relaxed);
        if known != 0 {
            return known;
        }
        // Only from the folder of Windows, and never one that lies beside us.
        // SAFETY: both texts are constant and end with a zero.
        let found = unsafe { GetProcAddress(LoadLibraryExA(self.library.as_ptr(), 0, 0x800), self.name.as_ptr()) };
        self.address.store(found, Ordering::Relaxed);
        found
    }
}

/// What can be given to a function of Windows.
pub trait Arg {
    fn arg(self) -> usize;
}

macro_rules! numbers {
    ($($kind:ty)*) => { $(impl Arg for $kind { fn arg(self) -> usize { self as usize } })* };
}
numbers!(i32 u32 usize isize u16 i64 bool);

impl Arg for WindowProc {
    fn arg(self) -> usize {
        self as usize
    }
}

impl<T> Arg for *const T {
    fn arg(self) -> usize {
        self as usize
    }
}
impl<T> Arg for *mut T {
    fn arg(self) -> usize {
        self as usize
    }
}
impl<T> Arg for &T {
    fn arg(self) -> usize {
        self as *const T as usize
    }
}
impl<T> Arg for &mut T {
    fn arg(self) -> usize {
        self as *mut T as usize
    }
}

/// Calls a function of Windows. It gives 0 if this Windows doesn't have it. The
/// caller has to give what that function expects: Rust can't check it.
#[macro_export]
macro_rules! call {
    (@kind $x:expr) => { usize };
    ($proc:ident $(, $x:expr)* $(,)?) => {{
        let address = $crate::win32::$proc.find();
        if address == 0 {
            0usize
        } else {
            // SAFETY: the address is that of this function, which takes its
            // arguments in the same way, whatever they mean.
            #[allow(unused_unsafe, clippy::macro_metavars_in_unsafe)]
            unsafe {
                let f: extern "system" fn($($crate::call!(@kind $x)),*) -> usize = std::mem::transmute(address);
                f($($crate::win32::Arg::arg($x)),*)
            }
        }
    }};
}

macro_rules! procs {
    ($($library:literal: $($name:ident)*;)*) => {
        $($(pub static $name: Proc = Proc::new(concat!($library, "\0"), concat!(stringify!($name), "\0"));)*)*
    };
}

procs! {
    "user32.dll":
        AllowSetForegroundWindow AppendMenuW BeginPaint CallNextHookEx ChangeWindowMessageFilterEx CopyIcon CreatePopupMenu CreateWindowExW DefWindowProcW DestroyIcon DestroyMenu DestroyWindow DispatchMessageW DrawIconEx
        DrawTextW EndPaint EnumWindows FindWindowW FindWindowExW GetDC ReleaseDC GetAsyncKeyState GetAncestor GetClassLongPtrW GetClassNameW GetClientRect GetCursorPos GetDoubleClickTime EnumDisplayMonitors
        GetDpiForSystem GetForegroundWindow GetKeyState GetKeyboardLayout GetMessageW GetMonitorInfoW GetWindow GetWindowLongPtrW GetWindowPlacement GetWindowRect GetWindowTextW
        GetWindowThreadProcessId InvalidateRect IsHungAppWindow IsIconic IsWindow IsWindowVisible IsZoomed KillTimer LoadCursorW LoadIconW LockWorkStation
        MessageBoxW MonitorFromPoint MonitorFromWindow PeekMessageW PostMessageW PostQuitMessage PrintWindow RegisterClassExW RegisterHotKey RegisterWindowMessageW
        ReleaseCapture SendInput SendMessageTimeoutW SendNotifyMessageW SetCapture SetForegroundWindow SetLayeredWindowAttributes
        SetProcessDpiAwarenessContext SetTimer SetWindowPlacement SetWindowPos SetWindowsHookExW SetWinEventHook ShowWindow ShowWindowAsync
        SystemParametersInfoW TrackMouseEvent TrackPopupMenu TranslateMessage UnhookWindowsHookEx UnhookWinEvent UnregisterHotKey UpdateLayeredWindow
        UpdateLayeredWindowIndirect UpdateWindow WindowFromPoint;
    "gdi32.dll":
        AddFontResourceExW BitBlt CreateCompatibleDC CreateDIBSection CreateFontW DeleteDC DeleteObject GdiFlush GetDIBits GetObjectW GetPixel
        GetTextExtentPoint32W RemoveFontResourceExW SelectObject SetBkMode SetTextColor TextOutW;
    "kernel32.dll":
        AttachConsole CloseHandle ConnectNamedPipe CreateEventW CreateNamedPipeW GetProcessHeap HeapCompact CreateMutexW FindCloseChangeNotification FindFirstChangeNotificationW FindNextChangeNotification GetDiskFreeSpaceExW DeviceIoControl
        FileTimeToSystemTime GetLocaleInfoW GetLocalTime SystemTimeToTzSpecificLocalTime
        GetModuleHandleW GetSystemPowerStatus GetSystemTimes GetTickCount64 GlobalMemoryStatusEx LocalFree OpenProcess QueryFullProcessImageNameW SetEvent GetStdHandle SetStdHandle
        SetProcessWorkingSetSize SetUnhandledExceptionFilter WaitForMultipleObjects WaitForSingleObject;
    "dwmapi.dll":
        DwmFlush DwmGetWindowAttribute DwmQueryThumbnailSourceSize DwmRegisterThumbnail DwmSetWindowAttribute DwmUnregisterThumbnail
        DwmUpdateThumbnailProperties;
    "ole32.dll":
        CoCreateInstance CoInitializeEx CoTaskMemFree CoUninitialize;
    "oleaut32.dll":
        SysFreeString;
    "combase.dll":
        RoGetActivationFactory WindowsCreateString WindowsDeleteString WindowsGetStringRawBuffer;
    "powrprof.dll":
        PowerGetActiveScheme PowerGetEffectiveOverlayScheme PowerReadACValueIndex PowerSetActiveOverlayScheme PowerSetActiveScheme
        PowerWriteACValueIndex PowerWriteDCValueIndex SetSuspendState;
    "advapi32.dll":
        ConvertStringSecurityDescriptorToSecurityDescriptorW RegGetValueW RegSetKeyValueW;
    "ntdll.dll":
        RtlGetVersion;
    "shell32.dll":
        SHAppBarMessage SHCreateItemFromParsingName SHGetKnownFolderItem Shell_NotifyIconW ShellExecuteW;
    "shlwapi.dll":
        SHLockShared SHUnlockShared;
    "shcore.dll":
        CreateStreamOverRandomAccessStream;
    "gdiplus.dll":
        GdiplusStartup GdipCreateBitmapFromFile GdipCreateBitmapFromScan0 GdipCreateBitmapFromStream GdipDeleteGraphics GdipDisposeImage
        GdipDrawImageRectI GdipGetImageGraphicsContext GdipGetImageHeight GdipGetImageWidth GdipGetPropertyItem GdipGetPropertyItemSize
        GdipImageGetFrameCount GdipImageSelectActiveFrame GdipSetInterpolationMode GdipSetPixelOffsetMode;
    "wlanapi.dll":
        WlanCloseHandle WlanConnect WlanDisconnect WlanEnumInterfaces WlanFreeMemory WlanGetAvailableNetworkList WlanOpenHandle WlanScan;
    "bluetoothapis.dll":
        BluetoothFindDeviceClose BluetoothFindFirstDevice BluetoothFindFirstRadio BluetoothFindNextDevice BluetoothFindRadioClose;
    "dxva2.dll":
        DestroyPhysicalMonitors GetMonitorBrightness GetPhysicalMonitorsFromHMONITOR SetMonitorBrightness;
    "pdh.dll":
        PdhAddEnglishCounterW PdhCollectQueryData PdhGetFormattedCounterArrayW PdhOpenQueryW;
    "atiadlxx.dll":
        ADL2_Main_Control_Create ADL2_New_QueryPMLogData_Get;
    "nvml.dll":
        nvmlDeviceGetHandleByIndex_v2 nvmlDeviceGetTemperature nvmlInit_v2;
}

/// The number of the last error, right after a call.
pub fn last_error() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

pub const ACCESS_DENIED: i32 = 5;

/// A text as Windows wants it, with a zero at the end.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().filter(|c| *c != 0).chain([0]).collect()
}

/// A text from Windows, up to the zero.
pub fn narrow(raw: &[u16]) -> String {
    let end = raw.iter().position(|c| *c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..end])
}

#[repr(C)]
#[derive(Default)]
pub struct Message {
    pub window: usize,
    pub id: u32,
    pub w: usize,
    pub l: usize,
    pub time: u32,
    pub at: Point,
    pub private: u32,
}

#[repr(C)]
struct Class {
    size: u32,
    style: u32,
    proc: WindowProc,
    extra: [i32; 2],
    module: usize,
    icon: usize,
    cursor: usize,
    back: usize,
    menu: usize,
    name: *const u16,
    small: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placement {
    pub size: u32,
    pub flags: u32,
    pub show: u32,
    pub min: Point,
    pub max: Point,
    pub normal: Rect,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MonitorInfo {
    size: u32,
    pub full: Rect,
    pub work: Rect,
    flags: u32,
}

pub const WM_DESTROY: u32 = 0x0002;
pub const WM_ACTIVATE: u32 = 0x0006;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_ERASE: u32 = 0x0014;
pub const WM_END_SESSION: u32 = 0x0016;
pub const WM_SETTING: u32 = 0x001A;
pub const WM_DISPLAY: u32 = 0x007E;
pub const WM_GET_ICON: u32 = 0x007F;
pub const WM_KEY_DOWN: u32 = 0x0100;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_MOUSE_MOVE: u32 = 0x0200;
pub const WM_LEFT_DOWN: u32 = 0x0201;
pub const WM_LEFT_UP: u32 = 0x0202;
pub const WM_RIGHT_UP: u32 = 0x0205;
pub const WM_MIDDLE_UP: u32 = 0x0208;
pub const WM_WHEEL: u32 = 0x020A;
pub const WM_CAPTURE: u32 = 0x0215;
pub const WM_POWER: u32 = 0x0218;
pub const WM_MOUSE_LEAVE: u32 = 0x02A3;
pub const WM_HOTKEY: u32 = 0x0312;
pub const WM_APP: u32 = 0x8000;
pub const WS_POPUP: u32 = 0x80000000;
pub const WS_CHILD: u32 = 0x40000000;
pub const WS_CAPTION: u32 = 0x00C00000;
pub const WS_SYS_MENU: u32 = 0x00080000;
pub const WS_THICK: u32 = 0x00040000;
pub const EX_TOP: u32 = 0x8;
pub const EX_THROUGH: u32 = 0x20;
pub const EX_TOOL: u32 = 0x80;
pub const EX_APP_WINDOW: u32 = 0x40000;
pub const EX_LAYERED: u32 = 0x80000;
pub const EX_NO_ACTIVATE: u32 = 0x08000000;
pub const SW_HIDE: u32 = 0;
pub const SW_SHOW_NO_FOCUS: u32 = 4;
/// Without giving the focus to another window.
pub const SW_MINIMIZE: u32 = 7;
/// As it was.
pub const SW_SHOW_AS_IS: u32 = 8;
pub const SW_RESTORE: u32 = 9;
pub const POS_NO_SIZE: u32 = 0x1;
pub const POS_NO_MOVE: u32 = 0x2;
pub const POS_NO_ORDER: u32 = 0x4;
pub const POS_NO_ACTIVATE: u32 = 0x10;
pub const POS_ASYNC: u32 = 0x4000;
pub const POS_SHOW: u32 = 0x40;

/// The numbers of what the desktop of Windows knows about a window.
pub const NO_FADING: u32 = 3;
pub const CORNERS: u32 = 33;
pub const BORDER: u32 = 34;

pub fn style_of(window: usize) -> u32 {
    call!(GetWindowLongPtrW, window, -16) as u32
}

pub fn extra_style_of(window: usize) -> u32 {
    call!(GetWindowLongPtrW, window, -20) as u32
}

pub fn text_of(window: usize) -> String {
    let mut raw = [0u16; 256];
    call!(GetWindowTextW, window, &mut raw, raw.len());
    narrow(&raw)
}

pub fn class_of(window: usize) -> String {
    let mut raw = [0u16; 128];
    call!(GetClassNameW, window, &mut raw, raw.len());
    narrow(&raw)
}

pub fn process_of(window: usize) -> u32 {
    let mut id = 0u32;
    call!(GetWindowThreadProcessId, window, &mut id);
    id
}

/// Gives the file name of a process, such as notepad.exe.
pub fn program_of(process: u32) -> String {
    let handle = call!(OpenProcess, 0x1000, 0, process);
    if handle == 0 {
        return String::new();
    }
    let mut raw = [0u16; 512];
    let mut size = raw.len() as u32;
    let done = call!(QueryFullProcessImageNameW, handle, 0, &mut raw, &mut size) as u32;
    call!(CloseHandle, handle);
    if done == 0 {
        return String::new();
    }
    narrow(&raw).rsplit('\\').next().unwrap_or("").to_string()
}

/// The program that all windows of apps from the Store belong to.
pub const STORE_FRAME: &str = "ApplicationFrameHost.exe";

/// Gives the program of a window, also for such an app.
pub fn program_in(window: usize, process: u32) -> String {
    let name = program_of(process);
    if name.eq_ignore_ascii_case(STORE_FRAME) {
        let inside = call!(FindWindowExW, window, 0, wide("Windows.UI.Core.CoreWindow").as_ptr(), 0);
        if inside != 0 {
            let real = program_of(process_of(inside));
            if !real.is_empty() {
                return real;
            }
        }
    }
    name
}

pub fn outer_rect(window: usize) -> Rect {
    let mut r = Rect::default();
    call!(GetWindowRect, window, &mut r);
    r
}

/// Leaves out the invisible edge that Windows puts around windows.
pub fn seen_rect(window: usize) -> Rect {
    let mut r = Rect::default();
    if call!(DwmGetWindowAttribute, window, 9, &mut r, size_of::<Rect>()) as u32 != 0 || r.is_empty() {
        return outer_rect(window);
    }
    r
}

/// Tells who hides a window: nobody (0), its program (1) or the desktop (2).
pub fn cloak_of(window: usize) -> u32 {
    let mut who = 0u32;
    call!(DwmGetWindowAttribute, window, 14, &mut who, 4);
    who
}

pub fn set_attribute(window: usize, which: u32, value: u32) {
    call!(DwmSetWindowAttribute, window, which, &value, 4);
}

pub fn monitor_of(window: usize) -> usize {
    call!(MonitorFromWindow, window, 2)
}

pub fn primary_monitor() -> usize {
    call!(MonitorFromPoint, 0, 1)
}

/// All screens, the main one first.
pub fn all_monitors() -> Vec<usize> {
    extern "system" fn each(monitor: usize, _dc: usize, _at: usize, to: &mut Vec<usize>) -> i32 {
        to.push(monitor);
        1
    }
    let (mut all, main) = (Vec::new(), primary_monitor());
    call!(EnumDisplayMonitors, 0, 0, each as *const (), &mut all);
    all.sort_by_key(|one| *one != main);
    all
}

pub fn about_monitor(monitor: usize) -> MonitorInfo {
    let mut info = MonitorInfo { size: size_of::<MonitorInfo>() as u32, ..MonitorInfo::default() };
    call!(GetMonitorInfoW, monitor, &mut info);
    info
}

/// Asks Windows something about a window that is true or not.
#[macro_export]
macro_rules! is {
    ($proc:ident, $window:expr) => {
        $crate::call!($proc, $window) as u32 != 0
    };
}

/// Two numbers in one, as messages and points have them.
pub fn pack(at: Point) -> usize {
    (at.x as u32 as usize) | (at.y as u32 as usize) << 32
}

pub fn unpack(both: usize) -> Point {
    Point { x: both as u32 as i32, y: (both >> 32) as u32 as i32 }
}

/// The place of the mouse in a message.
pub fn mouse_at(l: usize) -> Point {
    Point { x: l as u16 as i16 as i32, y: (l >> 16) as u16 as i16 as i32 }
}

pub type WindowProc = extern "system" fn(usize, u32, usize, usize) -> usize;

/// Makes a window. The proc of a name is only used the first time.
pub fn new_window(name: &str, title: &str, proc: WindowProc, style: u32, extra: u32, at: Rect) -> usize {
    let module = call!(GetModuleHandleW, 0);
    let name = wide(name);
    let class = Class {
        size: size_of::<Class>() as u32,
        style: 0,
        proc,
        extra: [0; 2],
        module,
        icon: 0,
        cursor: call!(LoadCursorW, 0, 32512),
        back: 0,
        menu: 0,
        name: name.as_ptr(),
        small: 0,
    };
    call!(RegisterClassExW, &class); // which says no if it is there already
    let title = wide(title);
    call!(CreateWindowExW, extra, name.as_ptr(), title.as_ptr(), style, at.left, at.top, at.width(), at.height(), 0, 0, module, 0)
}

pub fn otherwise(window: usize, id: u32, w: usize, l: usize) -> usize {
    call!(DefWindowProcW, window, id, w, l)
}

/// Asks for a message when the mouse leaves a window.
pub fn track_leaving(window: usize) {
    #[repr(C)]
    struct Track {
        size: u32,
        what: u32,
        window: usize,
        wait: u32,
    }
    call!(TrackMouseEvent, &Track { size: 24, what: 2, window, wait: 0 });
}

/// A proc for windows that do nothing by themselves.
pub extern "system" fn idle_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    otherwise(window, id, w, l)
}

/// Lists all windows, from front to back.
pub fn all_windows() -> Vec<usize> {
    extern "system" fn one(window: usize, list: *mut c_void) -> i32 {
        // SAFETY: Windows gives back the list from below, which is still there,
        // and nobody else uses it meanwhile.
        unsafe { (*(list as *mut Vec<usize>)).push(window) };
        1
    }
    let mut list: Vec<usize> = Vec::with_capacity(256);
    call!(EnumWindows, one as *const c_void, &mut list);
    list
}
