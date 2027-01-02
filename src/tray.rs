//! The icons of programs in the background. Programs send them to the window of
//! the taskbar, which they find by its name. This makes a window with the same
//! name in front of it. It takes note of the icons and passes everything on, so
//! that the taskbar of Windows knows all of it too, and is complete when it comes
//! back.

use crate::app::{app, without_ending, TIMER_TRAY};
use crate::canvas::*;
use crate::choices::holds;
use crate::desk::*;
use crate::item::Item;
use crate::items::*;
use crate::layout::Rect;
use crate::taskbar::*;
use crate::tile::{mark, since, Moment};
use crate::win32::*;
use crate::{call, is};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

/// Tells ours apart from the one of Windows.
const NAME: &str = "voidtile tray";

static WINDOW: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static ICONS: RefCell<Vec<Rc<Icon>>> = const { RefCell::new(Vec::new()) };
    /// The first icon to show, if there is no room for all.
    static FROM: Cell<usize> = const { Cell::new(0) };
    /// How often the next message about a new taskbar is from us.
    static OURS: Cell<u32> = const { Cell::new(0) };
}

/// A name instead of a number, if the icon has one.
type Name = [u8; 16];

#[derive(Default)]
struct Icon {
    window: Cell<usize>,
    id: Cell<u32>,
    callback: Cell<u32>,
    own: Name,
    icon: Cell<usize>,
    exe: String,
    hidden: Cell<bool>,
    version: Cell<u32>,
    pressed: Moment,
    /// On the screen, when it was last drawn.
    place: Cell<Rect>,
}

impl Drop for Icon {
    fn drop(&mut self) {
        call!(DestroyIcon, self.icon.get());
    }
}

pub fn window() -> usize {
    WINDOW.load(Relaxed)
}

/// Starts or stops it, as the settings want.
pub fn set_use(on: bool) {
    if on == (window() != 0) {
        return;
    }
    if !on {
        end();
        return;
    }
    let ours = new_window("Shell_TrayWnd", NAME, tray_proc, WS_POPUP, EX_TOOL | EX_TOP | EX_NO_ACTIVATE, Rect::default());
    WINDOW.store(ours, Relaxed);
    call!(ChangeWindowMessageFilterEx, ours, WM_COPY_DATA, 1, 0);
    ask_again();
    // At the start, a lot goes on with the taskbar, and some of the answers may go
    // past us. So ask again when it is quiet.
    set_timer(TIMER_TRAY, 3000);
}

pub fn end() {
    let ours = WINDOW.swap(0, Relaxed);
    if ours != 0 {
        call!(DestroyWindow, ours);
    }
    ICONS.take();
}

/// Lets every program send its icon again, as after a crash of Explorer.
pub fn ask_again() {
    if window() != 0 {
        raise();
        OURS.set(OURS.get() + 1);
        call!(SendNotifyMessageW, 0xFFFF, app().new_bar.get(), 0, 0);
    }
}

/// Reports whether that message came from ourselves.
pub fn is_ours() -> bool {
    let ours = OURS.get();
    OURS.set(ours.saturating_sub(1));
    ours > 0
}

/// Puts ours in front, so that programs find it first.
pub fn raise() {
    if window() != 0 && find_window("Shell_TrayWnd") != window() {
        put_after(window(), OVER_ALL, 0);
    }
}

/// Lets work talk to the taskbar of Windows itself.
pub fn aside<T>(work: impl FnOnce() -> T) -> T {
    let ours = window();
    if ours == 0 {
        return work();
    }
    let real = real_taskbar();
    put_after(ours, if real == 0 { LAST } else { real }, 0); // see layer
    if find_window("Shell_TrayWnd") == ours {
        // That one isn't over all windows now, and ours doesn't follow it there. What
        // is asked would come to us.
        put_after(ours, LAST, 0);
    }
    let answer = work();
    put_after(ours, OVER_ALL, 0);
    answer
}

/// Finds the taskbar of Windows.
pub fn real_taskbar() -> usize {
    let mut one = 0;
    loop {
        one = find_next(0, one, "Shell_TrayWnd");
        if one == 0 || text_of(one) != NAME {
            return one;
        }
    }
}

const WM_COPY_DATA: u32 = 0x004A;

/// How one program sends something to another.
#[repr(C)]
#[derive(Clone, Copy)]
struct Parcel {
    kind: usize,
    size: u32,
    data: usize,
}

/// What Shell_NotifyIcon sends. The numbers of windows and icons have 32 bits in
/// it, also from programs with 64.
#[repr(C)]
struct IconParcel {
    mark: u32,
    what: u32,
    size: u32,
    window: u32,
    id: u32,
    flags: u32,
    callback: u32,
    icon: u32,
    tip: [u16; 128],
    state: u32,
    mask: u32,
    info: [u16; 256],
    version: u32,
    title: [u16; 64],
    look: u32,
    own: Name,
}

/// Older programs send less than all of that.
const LEAST: usize = std::mem::offset_of!(IconParcel, state);

impl IconParcel {
    fn name(&self) -> Name {
        if self.flags & 0x20 != 0 {
            self.own
        } else {
            Name::default()
        }
    }
}

extern "system" fn tray_proc(window: usize, id: u32, w: usize, l: usize) -> usize {
    if id == WM_COPY_DATA && l != 0 {
        // SAFETY: with this message, Windows gives the address of a parcel, which
        // it copied here and which stays until this is over.
        let parcel = unsafe { *(l as *const Parcel) };
        return receive(parcel, w, l);
    }
    if id == 0x0111 || (0x0400..0xC000).contains(&id) {
        // something for the taskbar itself
        let real = real_taskbar();
        if real != 0 {
            call!(PostMessageW, real, id, w, l);
            return 0;
        }
    }
    otherwise(window, id, w, l)
}

/// Copies the start of a parcel. What it doesn't have stays zero.
fn copied<T>(from: &Parcel) -> T {
    let mut one = std::mem::MaybeUninit::<T>::zeroed();
    // SAFETY: the types that this is used for are only numbers, so zeros are fine
    // and so is anything else. It copies no more than there is, on both sides.
    unsafe {
        let size = (from.size as usize).min(size_of::<T>());
        std::ptr::copy_nonoverlapping(from.data as *const u8, one.as_mut_ptr() as *mut u8, size);
        one.assume_init()
    }
}

fn receive(from: Parcel, w: usize, l: usize) -> usize {
    let pass = || {
        let (real, mut answer) = (real_taskbar(), 0usize);
        if real != 0 {
            call!(SendMessageTimeoutW, real, WM_COPY_DATA, w, l, 2, 3000, &mut answer);
        }
        answer
    };
    let both = |a: i32, b: i32| (a as u16 as usize) | (b as u16 as usize) << 16;
    match from.kind {
        _ if from.data == 0 => {}
        1 if from.size as usize >= LEAST => {
            let mut one: IconParcel = copied(&from);
            if one.mark != 0x34753423 {
                return pass();
            }
            let answer = pass();
            if one.what == 1 && answer != 0 && one.flags & 3 == 3 && find(one.window as usize, one.id, one.name()).is_none() {
                one.what = 0; // it didn't send its icon again, but Windows has it
            }
            // Windows says no to an icon that it already has, but we didn't.
            return if note(&one) { 1 } else { answer };
        }
        3 if from.size >= 40 => {
            // where is my icon?
            let ask: [u32; 10] = copied(&from);
            let mut own = Name::default();
            own.as_chunks_mut::<4>().0.iter_mut().zip(&ask[6..]).for_each(|(to, from)| *to = from.to_le_bytes());
            let place = find(ask[4] as usize, ask[5], own).map(|icon| icon.place.get()).filter(|place| !place.is_empty());
            if let Some(place) = place {
                return if ask[1] == 1 { both(place.left, place.top) } else { both(place.width(), place.height()) };
            }
        }
        0 if from.size >= 60 => return app_bar(&from),
        _ => {}
    }
    pass()
}

/// Does what a program asks about the places at the edges. The answer goes into
/// memory that only we can open, so it can't just be passed on.
fn app_bar(from: &Parcel) -> usize {
    let raw: [u32; 16] = copied(from);
    let long = |i: usize| raw[i] as usize | (raw[i + 1] as usize) << 32;
    let area = Rect::new(raw[4] as i32, raw[5] as i32, raw[6] as i32, raw[7] as i32);
    let mut data = AppBar { window: raw[1] as usize, callback: raw[2], edge: raw[3], area, l: long(8), ..AppBar::default() };
    if real_taskbar() == 0 {
        return 0;
    }
    let answer = app_bar_message(raw[10], &mut data); // which goes past ours
    let room = if long(12) == 0 { 0 } else { call!(SHLockShared, long(12), raw[14]) };
    if room != 0 {
        let back = [data.edge, data.area.left as u32, data.area.top as u32, data.area.right as u32, data.area.bottom as u32];
        // SAFETY: this memory has the same fields as what came, and only these
        // five may have changed. It stays until it is given back below.
        unsafe { std::ptr::copy_nonoverlapping(back.as_ptr(), (room as *mut u32).add(3), back.len()) };
        call!(SHUnlockShared, room);
    }
    answer
}

fn icons() -> Vec<Rc<Icon>> {
    ICONS.with_borrow(Vec::clone)
}

fn find(window: usize, id: u32, own: Name) -> Option<Rc<Icon>> {
    let none = Name::default();
    icons().into_iter().find(|one| own != none && one.own == own || one.own == none && one.window.get() == window && one.id.get() == id)
}

/// Keeps what a program sent about its icon, and reports whether that makes sense.
fn note(from: &IconParcel) -> bool {
    let (window, own) = (from.window as usize, from.name());
    let known = find(window, from.id, own);
    match from.what {
        0 | 1 => {}
        2 => {
            let Some(one) = known else { return false };
            forget(&one);
            show_change("tray");
            return true;
        }
        4 => {
            if let Some(one) = &known {
                one.version.set(from.version);
            }
            return known.is_some();
        }
        _ => return known.is_some(),
    }
    let one = match known {
        Some(one) => one,
        None if from.what == 1 || window == 0 || process_of(window) == std::process::id() => return false,
        None => {
            let mut one = Icon::default();
            (one.exe, one.own) = (program_of(process_of(window)), own);
            let one = Rc::new(one);
            ICONS.with_borrow_mut(|icons| icons.push(one.clone()));
            one
        }
    };
    if window != 0 {
        // with a name, that may be left out
        one.window.set(window);
        one.id.set(from.id);
    }
    if from.flags & 1 != 0 {
        one.callback.set(from.callback);
    }
    if from.flags & 2 != 0 {
        // The program may throw its own away right after this.
        let old = one.icon.replace(call!(CopyIcon, from.icon));
        call!(DestroyIcon, old);
    }
    if from.flags & 8 != 0 && from.mask & 1 != 0 {
        one.hidden.set(from.state & 1 != 0);
    }
    show_change("tray");
    true
}

fn forget(which: &Rc<Icon>) {
    ICONS.with_borrow_mut(|icons| icons.retain(|one| !Rc::ptr_eq(one, which)));
}

/// Lists the icons for an item. The ones of programs that crashed go.
pub fn shown(it: &Item) -> Vec<Rc<impl Sized>> {
    list_for(it)
}

fn list_for(it: &Item) -> Vec<Rc<Icon>> {
    ICONS.with_borrow_mut(|icons| icons.retain(|one| is!(IsWindow, one.window.get())));
    let mut list = icons();
    list.retain(|one| !one.hidden.get() && one.icon.get() != 0 && !holds(&it.hide, without_ending(&one.exe)) && !holds(&it.hide, &one.exe));
    let bare = |name: &str| {
        let name = name.to_lowercase();
        name.strip_suffix(".exe").map(str::to_string).unwrap_or(name)
    };
    list.sort_by_cached_key(|one| it.first.iter().position(|first| bare(first) == bare(&one.exe)).unwrap_or(it.first.len()));
    list
}

/// The room of one icon.
pub fn step_of(it: &Item) -> i32 {
    scaled(10) + if it.icon_size > 0 { it.icon_size * dots() / 72 } else { scaled(16) }
}

/// Gives the icons for so many places. If that isn't all of them, the last place
/// is for the number of the others, and a click on it goes on to those.
fn part(all: Vec<Rc<Icon>>, places: usize) -> (Vec<Rc<Icon>>, usize) {
    if all.len() <= places {
        FROM.set(0);
        return (all, 0);
    }
    all.iter().for_each(|one| one.place.set(Rect::default())); // it isn't to be seen
    if FROM.get() >= all.len() {
        FROM.set(0);
    }
    let count = all.len();
    let list: Vec<_> = all.into_iter().skip(FROM.get()).take(places.saturating_sub(1)).collect();
    let others = count - list.len();
    (list, others)
}

impl Icon {
    /// Tells a program that its icon was clicked, the way the taskbar does.
    fn press(self: &Rc<Icon>, which: Button) {
        let window = self.window.get();
        if !is!(IsWindow, window) {
            forget(self);
            return;
        }
        let (at, id, version) = (cursor(), self.id.get(), self.version.get());
        let tell = |what: u32| {
            let (w, l) = if version >= 4 {
                ((at.x as u16 as usize) | (at.y as u16 as usize) << 16, (what & 0xffff | id << 16) as usize)
            } else {
                (id as usize, what as usize)
            };
            call!(SendNotifyMessageW, window, self.callback.get(), w, l);
        };
        call!(AllowSetForegroundWindow, process_of(window)); // for its menu
        tell(WM_MOUSE_MOVE);
        match which {
            Button::Left if since(&self.pressed) < Duration::from_millis(call!(GetDoubleClickTime) as u32 as u64) => {
                self.pressed.set(None);
                tell(0x0203);
                tell(WM_LEFT_UP);
            }
            Button::Left => {
                mark(&self.pressed);
                tell(WM_LEFT_DOWN);
                tell(WM_LEFT_UP);
                if version >= 3 {
                    tell(0x0400); // chosen
                }
            }
            Button::Right => {
                tell(0x0204);
                tell(WM_RIGHT_UP);
                if version >= 3 {
                    tell(0x007B); // its menu
                }
            }
            Button::Middle => {
                tell(0x0207);
                tell(WM_MIDDLE_UP);
            }
        }
    }
}

impl Pen<'_> {
    pub fn tray(&mut self, it: &Rc<Item>, r: Rect) {
        let (step, upright, (x, y)) = (step_of(it), self.upright, r.middle());
        let size = step - scaled(10);
        let along = if upright { r.flip() } else { r };
        let mut from = along.left + it.room();
        let mut places = (along.right - from) / step;
        if it.shown > 0 {
            places = places.min(it.shown);
        }
        let mut next = || {
            from += step;
            if upright {
                Rect::new(x - step / 2, from - step, x - step / 2 + step, from)
            } else {
                Rect::new(from - step, y - step / 2, from, y - step / 2 + step)
            }
        };
        let (list, others) = part(list_for(it), places.max(0) as usize);
        let count = list.len();
        for one in list {
            let (at, on) = (next(), self.place);
            let (x, y) = at.middle();
            self.c.icon(one.icon.get(), x - size / 2, y - size / 2, size);
            one.place.set(Rect::new(at.left + on.x, at.top + on.y, at.right + on.x, at.bottom + on.y));
            let act: Act = Rc::new(move |which| one.press(which));
            self.spot(it, at, Spot { act: Some(act), ..Spot::default() });
        }
        if others == 0 {
            return;
        }
        let (at, on, sign) = (next(), self.colours(it), self.sign(it));
        if sign.is_empty() {
            let font = self.font(it, 0.8);
            self.c.text(at, &format!("+{others}"), font, on.text, TEXT_CENTRE);
        } else {
            let (font, _) = self.signs(it, 1.4);
            self.c.text(at, &sign, font, blend(self.under(it), on.text, 150), TEXT_CENTRE);
        }
        let act: Act = Rc::new(move |_| {
            FROM.set(FROM.get() + count.max(1));
            show_change("tray");
        });
        self.spot(it, at, Spot { act: Some(act), ..Spot::default() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_icons_have_their_turn() {
        let all: Vec<Rc<Icon>> = (0..10).map(|_| Rc::new(Icon::default())).collect();

        for _ in 0..4 {
            let (list, others) = part(all.clone(), 4);
            assert!(list.len() + others == 10 && list.len() < 4);
            for one in &list {
                one.pressed.set(Some(std::time::Instant::now()));
            }
            FROM.set(FROM.get() + list.len());
        }
        let seen = all.iter().filter(|one| one.pressed.get().is_some()).count();
        assert_eq!(seen, 10, "some never show");
        assert_eq!((part(all.clone(), 10).0.len(), part(all, 0).1), (10, 10));
    }
}
