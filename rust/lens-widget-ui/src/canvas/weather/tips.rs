//! Nine regions share a single tooltip owned by the weather widget. Retain the
//! previous UTF-16 buffer across synchronous notifications from common controls.
use super::*;
use windows_sys::Win32::{System::LibraryLoader::GetModuleHandleW, UI::HiDpi::GetDpiForWindow};

struct Tips {
    owner: Cell<HWND>,
    window: Cell<HWND>,
    areas: Cell<Option<(f32, f32, u32, i32)>>,
    style: Cell<i32>,
    text: RefCell<[Vec<u16>; 9]>,
}
fn empty() -> [Vec<u16>; 9] {
    std::array::from_fn(|_| vec![0])
}
impl Tips {
    fn close(&self) {
        let old = self.window.take();
        self.owner.set(null_mut());
        self.areas.set(None);
        unsafe {
            if IsWindow(old) != 0 {
                DestroyWindow(old);
            }
        }
        if self.window.get().is_null() {
            *self.text.borrow_mut() = empty();
        }
    }
    fn dpi(&self) -> u32 {
        let dpi = unsafe { GetDpiForWindow(self.owner.get()) };
        if dpi == 0 { 96 } else { dpi }
    }
    fn send(&self, msg: u32, index: usize, text: *mut u16, r: RECT) -> isize {
        let info = TTTOOLINFOW {
            cbSize: std::mem::offset_of!(TTTOOLINFOW, lpReserved) as u32,
            hwnd: self.owner.get(),
            uId: index + 1,
            uFlags: TTF_SUBCLASS | TTF_TRANSPARENT,
            lpszText: text,
            rect: r,
            ..Default::default()
        };
        unsafe { SendMessageW(self.window.get(), msg, 0, (&raw const info) as isize) }
    }
    fn attach(&self, owner: HWND, register: extern "C" fn(HWND, HWND)) -> bool {
        unsafe {
            if self.owner.get() == owner && IsWindow(self.window.get()) != 0 {
                return true;
            }
            self.close();
            let controls = INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as _,
                dwICC: ICC_WIN95_CLASSES,
            };
            if IsWindow(owner) == 0 || InitCommonControlsEx(&controls) == 0 {
                return false;
            }
            let w = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                TOOLTIPS_CLASSW,
                null(),
                WS_POPUP | TTS_NOPREFIX | TTS_ALWAYSTIP,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                owner,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if w.is_null() {
                return false;
            }
            self.owner.set(owner);
            self.window.set(w);
            register(w, owner);
            if self.window.get() != w {
                return false;
            }
            if !crate::tooltip::lens_dwrite_tooltip(w) {
                self.close();
                return false;
            }
            SendMessageW(w, TTM_SETMAXTIPWIDTH, 0, 480);
            for i in 0..9 {
                if self.window.get() != w {
                    return false;
                }
                let text = self.text.borrow_mut()[i].as_mut_ptr();
                if self.send(TTM_ADDTOOLW, i, text, RECT::default()) == 0 {
                    if self.window.get() == w {
                        self.close();
                    }
                    return false;
                }
            }
            let mut client = RECT::default();
            GetClientRect(owner, &mut client);
            let scale = 96. / self.dpi() as f32;
            self.resize(
                client.right as f32 * scale,
                client.bottom as f32 * scale,
                self.style.get(),
            );
            self.window.get() == w
        }
    }
    fn resize(&self, width: f32, height: f32, style: i32) {
        self.style.set(style);
        let w = self.window.get();
        if w.is_null() {
            return;
        }
        let dpi = self.dpi();
        let layout = Some((width, height, dpi, style));
        if self.areas.replace(layout) == layout {
            return;
        }
        let px = |v: f32| (v * dpi as f32 / 96.).round() as i32;
        for (i, [x, y, dx, dy]) in forecast::tip_rects(width, height, style)
            .into_iter()
            .enumerate()
        {
            if self.window.get() != w || self.areas.get() != layout {
                return;
            }
            let r = RECT {
                left: px(x),
                top: px(y),
                right: px(x + dx),
                bottom: px(y + dy),
            };
            self.send(TTM_NEWTOOLRECTW, i, null_mut(), r);
        }
    }
    fn update(&self, flags: forecast::Status, data: Option<&forecast::Data>) {
        let w = self.window.get();
        if w.is_null() {
            return;
        }
        let mut zone = data.map(|_| zone::Zone::new());
        let labels =
            forecast::tip_labels(flags, data, |time, name| zone.as_mut()?.local(time, name));
        for (i, label) in labels.into_iter().enumerate() {
            if self.window.get() != w {
                return;
            }
            let mut s: Vec<_> = label.encode_utf16().chain([0]).collect();
            if self.text.borrow()[i] == s {
                continue;
            }
            let text = s.as_mut_ptr();
            let old = std::mem::replace(&mut self.text.borrow_mut()[i], s);
            self.send(TTM_UPDATETIPTEXTW, i, text, RECT::default());
            drop(old);
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_tooltip_new() -> *const Tips {
    Rc::into_raw(Rc::new(Tips {
        owner: Cell::default(),
        window: Cell::default(),
        areas: Cell::default(),
        style: Cell::new(1),
        text: RefCell::new(empty()),
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_weather_tooltip_free(ptr: *const Tips) {
    unsafe { Rc::from_raw(ptr) }.close();
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_weather_tooltip_stop(ptr: *const Tips) {
    unsafe { window::keep(ptr) }.close();
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_weather_tooltip_attach(
    ptr: *const Tips,
    owner: HWND,
    register: extern "C" fn(HWND, HWND),
) -> bool {
    unsafe { window::keep(ptr) }.attach(owner, register)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_weather_tooltip_resize(
    ptr: *const Tips,
    width: f32,
    height: f32,
    style: i32,
) {
    unsafe { window::keep(ptr) }.resize(width, height, style);
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_weather_tooltip_update(
    ptr: *const Tips,
    flags: forecast::Status,
    data: Option<&forecast::Data>,
) {
    unsafe { window::keep(ptr) }.update(flags, data);
}
