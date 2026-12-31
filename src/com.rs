//! The newer parts of Windows are objects with a table of functions. These are
//! loaded when something needs them, and not before.

use crate::call;
use crate::win32::*;
use std::cell::Cell;
use std::thread::sleep;
use std::time::Duration;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guid(pub u32, pub u16, pub u16, pub [u8; 8]);

/// Something of Windows with functions, which go by number. It is let go when
/// nobody needs it any more.
#[derive(Debug)]
pub struct Object(usize);

impl Drop for Object {
    fn drop(&mut self) {
        ask!(self, 2);
    }
}

impl Object {
    /// Takes over what Windows gave.
    pub fn from(raw: usize) -> Option<Object> {
        // Not then_some: that would make one from 0 first, and let it go.
        (raw != 0).then(|| Object(raw))
    }

    pub fn raw(&self) -> usize {
        self.0
    }

    /// Where the function with a number is.
    pub fn function(&self, which: usize) -> usize {
        // SAFETY: Windows gave this object, and it is still there. It begins with
        // the address of its table, and the caller knows how long that is.
        unsafe { *(*(self.0 as *const *const usize)).add(which) }
    }

    /// Asks for another side of the same object.
    pub fn side(&self, id: &Guid) -> Option<Object> {
        let mut found = 0usize;
        ask!(self, 0, id, &mut found);
        Object::from(found)
    }
}

/// Calls a function of an object by its number, and gives the answer.
macro_rules! ask {
    ($object:expr, $which:expr $(, $x:expr)* $(,)?) => {{
        let object: &$crate::com::Object = &$object;
        // SAFETY: the address comes from the table of the object. As with
        // `call`, the caller has to give what that function expects.
        #[allow(unused_unsafe)]
        unsafe {
            let f: extern "system" fn(usize $(, $crate::call!(@kind $x))*) -> i32 = std::mem::transmute(object.function($which));
            f(object.raw() $(, $crate::win32::Arg::arg($x))*)
        }
    }};
}
pub(crate) use ask;

/// Makes a new object. `how` says where it runs: 4 is another program.
pub fn create(class: &Guid, how: u32, side: &Guid) -> Option<Object> {
    let mut found = 0usize;
    call!(CoCreateInstance, class, 0, how, side, &mut found);
    Object::from(found)
}

/// Prepares the thread of the windows for these objects.
pub fn begin() {
    thread_local! {
        static READY: Cell<bool> = const { Cell::new(false) };
    }
    if !READY.replace(true) {
        call!(CoInitializeEx, 0, 2);
    }
}

/// Reads a text that Windows gave, up to its end.
pub fn text_at(from: usize) -> String {
    let (from, mut list) = (from as *const u16, Vec::new());
    if from.is_null() {
        return String::new();
    }
    while list.len() < 1000 {
        // SAFETY: Windows ends its texts with a zero, and this stops there.
        match unsafe { *from.add(list.len()) } {
            0 => break,
            letter => list.push(letter),
        }
    }
    String::from_utf16_lossy(&list)
}

/// The same, and gives the memory back.
pub fn take_text(from: usize) -> String {
    let text = text_at(from);
    call!(CoTaskMemFree, from);
    text
}

/// A text for the newer objects.
pub struct Name(pub usize);

impl Name {
    pub fn new(text: &str) -> Name {
        let (list, mut name) = (wide(text), 0usize);
        call!(WindowsCreateString, list.as_ptr(), list.len() - 1, &mut name);
        Name(name)
    }

    fn text(&self) -> String {
        if self.0 == 0 {
            return String::new();
        }
        text_at(call!(WindowsGetStringRawBuffer, self.0, 0))
    }
}

impl Drop for Name {
    fn drop(&mut self) {
        call!(WindowsDeleteString, self.0);
    }
}

/// Gives the part of a newer class that has its general functions.
pub fn factory_of(name: &str, which: &Guid) -> Option<Object> {
    let (name, mut found) = (Name::new(name), 0usize);
    call!(RoGetActivationFactory, name.0, which, &mut found);
    Object::from(found)
}

const IS_ASYNC: Guid = Guid(0x00000036, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

/// Waits for something that Windows does in the background, and tells whether
/// that worked.
fn is_done(work: &Object, tries: u32) -> bool {
    let Some(info) = work.side(&IS_ASYNC) else { return false };
    for _ in 0..tries {
        let mut state = 0i32;
        ask!(info, 7, &mut state);
        if state != 0 {
            return state == 1;
        }
        sleep(Duration::from_millis(10));
    }
    false
}

/// Waits for an object.
pub fn wait_for(work: Option<Object>) -> Option<Object> {
    let work = work.filter(|work| is_done(work, 200))?;
    work.get(8)
}

/// Waits for work whose answer is a number.
pub fn finished(work: Option<Object>) -> u32 {
    let mut answer = 0u32;
    if let Some(work) = work.filter(|work| is_done(work, 500)) {
        ask!(work, 8, &mut answer);
    }
    answer
}

impl Object {
    /// Asks for another object that belongs to this one.
    pub fn get(&self, which: usize) -> Option<Object> {
        let mut found = 0usize;
        ask!(self, which, &mut found);
        Object::from(found)
    }

    pub fn number(&self, which: usize) -> u32 {
        let mut found = 0u32;
        ask!(self, which, &mut found);
        found
    }

    pub fn long(&self, which: usize) -> i64 {
        let mut found = 0i64;
        ask!(self, which, &mut found);
        found
    }

    pub fn text(&self, which: usize) -> String {
        let mut name = Name(0);
        ask!(self, which, &mut name.0);
        name.text()
    }

    /// Everything in a list.
    pub fn each(&self) -> impl Iterator<Item = Object> + '_ {
        (0..self.number(7).min(500)).filter_map(move |i| {
            let mut one = 0usize;
            ask!(self, 6, i, &mut one);
            Object::from(one)
        })
    }
}
