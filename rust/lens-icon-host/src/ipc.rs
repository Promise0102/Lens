use super::{Apartment, AtomicI32, Menu, Wide, image, menu};
use std::{
    mem::{offset_of, size_of},
    ptr,
};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    System::{
        Memory::{FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, UnmapViewOfFile},
        Threading::{INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects},
    },
    UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
        PeekMessageW, QS_ALLINPUT, TranslateMessage, WM_QUIT,
    },
};

pub const MAX_PATHS: usize = 256;
pub const MAX_PATH: usize = 32768;
pub const MAX_SIDE: u32 = 256;
const READY: u32 = 2;
const MISSING: u32 = 1;

// organizer_icon_protocol.h v4, Windows x64 ABI. Use integers for all
// externally supplied discriminants: invalid enum tags must fail validation.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(super) struct Header {
    pub magic: u32,
    pub version: u32,
    pub operation: u32,
    pub length: u32,
    pub width: u32,
    pub height: u32,
    pub side: u32,
    pub result: u32,
    pub owner: u64,
    pub x: i32,
    pub y: i32,
    pub count: u32,
    pub menu_length: u32,
    pub actions: u32,
    pub material: u32,
    pub english: u32,
    pub selected: u32,
}
#[repr(C)]
struct Message {
    header: Header,
    phase: AtomicI32,
    path: [u16; MAX_PATH],
    paths: [u16; MAX_PATH],
    pixels: [u32; (MAX_SIDE * MAX_SIDE) as usize],
}
const _: () = {
    assert!(size_of::<Header>() == 72 && offset_of!(Message, phase) == 72);
    assert!(offset_of!(Message, path) == 76 && offset_of!(Message, paths) == 65_612);
    assert!(offset_of!(Message, pixels) == 131_148 && size_of::<Message>() == 393_296);
};

impl Header {
    fn valid(&self) -> bool {
        self.magic == 0x4c554943 && self.version == 4
    }

    pub(super) fn icon(&self, data: &[u16]) -> Option<Wide> {
        let n = self.length as usize;
        if !self.valid()
            || self.operation != 0
            || !(3..MAX_PATH).contains(&n)
            || !(1..=MAX_SIDE).contains(&self.side)
            || data.get(n) != Some(&0)
            || data[..n].contains(&0)
        {
            return None;
        }
        Some(Wide::new(&data[..n]))
    }

    pub(super) fn menu(&self, data: &[u16]) -> Option<Menu> {
        let count = self.count as usize;
        let n = self.menu_length as usize;
        if !self.valid()
            || self.owner == 0
            || !(1..=MAX_PATHS).contains(&count)
            || !(1..MAX_PATH).contains(&n)
        {
            return None;
        }
        let dock = match self.operation {
            1 => None,
            2 if count == 1 => Some(menu::Dock::new(
                self.actions,
                self.material,
                self.english != 0,
            )?),
            _ => return None,
        };
        let mut data = data.get(..n)?;
        let mut paths = Vec::with_capacity(count);
        for _ in 0..count {
            let item = Wide::buffer(data)?;
            data = &data[item.0.len()..];
            paths.push(item);
        }
        if !data.is_empty() {
            return None;
        }
        Some(Menu {
            owner: usize::try_from(self.owner).ok()?,
            x: self.x,
            y: self.y,
            paths,
            dock,
        })
    }
}

struct Handles([HANDLE; 4]);
impl Drop for Handles {
    fn drop(&mut self) {
        for h in self.0 {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}

struct Mapping(MEMORY_MAPPED_VIEW_ADDRESS);
impl Drop for Mapping {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(self.0);
        }
    }
}
impl Mapping {
    fn process(&self, menus: bool) -> Result<(), i32> {
        // Request/reply events serialize ownership of every field except the
        // cancellation phase. Never borrow the entire mapping exclusively.
        let msg = self.0.Value.cast::<Message>();
        unsafe {
            let h = ptr::read_volatile(&raw const (*msg).header);
            let ready = if menus {
                let selected = h.menu(&(*msg).paths).and_then(|req| {
                    let phase = req.dock.map(|_| &(*msg).phase);
                    menu::show(req, phase, false)
                });
                (*msg).header.selected = selected.unwrap_or(0);
                selected.is_some()
            } else {
                let path = h.icon(&(*msg).path).ok_or(6)?;
                #[cfg(feature = "fixture")]
                match fixture(&path) {
                    Some(Fault::Block) => windows::Win32::System::Threading::Sleep(INFINITE),
                    Some(Fault::Crash) => return Err(7),
                    Some(Fault::Malformed) => {
                        (*msg).header.width = MAX_SIDE + 1;
                        (*msg).header.height = 1;
                        (*msg).header.result = READY;
                        return Ok(());
                    }
                    None => {}
                }
                if let Some(icon) = image::extract(&path, h.side) {
                    ptr::copy_nonoverlapping(
                        icon.data.as_ptr(),
                        (&raw mut (*msg).pixels).cast::<u8>(),
                        icon.data.len(),
                    );
                    (*msg).header.width = icon.width;
                    (*msg).header.height = icon.height;
                    true
                } else {
                    false
                }
            };
            (*msg).header.result = if ready { READY } else { MISSING };
        }
        Ok(())
    }
}

#[cfg(feature = "fixture")]
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Fault {
    Block,
    Crash,
    Malformed,
}
#[cfg(feature = "fixture")]
pub(super) fn fixture(path: &Wide) -> Option<Fault> {
    [
        (r"C:\blocked", Fault::Block),
        (r"C:\crash", Fault::Crash),
        (r"C:\malformed", Fault::Malformed),
    ]
    .into_iter()
    .find(|(s, _)| path.units().iter().copied().eq(s.encode_utf16()))
    .map(|(_, f)| f)
}

pub(super) fn serve(raw: [usize; 4], menus: bool) -> i32 {
    let handles = Handles(raw.map(|h| HANDLE(h as _)));
    let [mapping, request, reply, quit] = handles.0;
    let view = unsafe { MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, size_of::<Message>()) };
    if view.Value.is_null() {
        return 3;
    }
    let view = Mapping(view);
    let Some(_apartment) = Apartment::init(menus) else {
        return 4;
    };
    let waits = [quit, request];
    loop {
        let status = unsafe {
            if menus {
                MsgWaitForMultipleObjectsEx(
                    Some(&waits),
                    INFINITE,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            } else {
                WaitForMultipleObjects(&waits, false, INFINITE)
            }
        };
        match status.0.wrapping_sub(WAIT_OBJECT_0.0) {
            0 => return 0,
            1 => {
                if menus {
                    unsafe {
                        let _ = ResetEvent(reply);
                    }
                }
                if let Err(code) = view.process(menus) {
                    return code;
                }
                if unsafe { SetEvent(reply) }.is_err() {
                    return if menus { 5 } else { 8 };
                }
            }
            2 if menus => unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        return 0;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            },
            _ => return if menus { 6 } else { 5 },
        }
    }
}
