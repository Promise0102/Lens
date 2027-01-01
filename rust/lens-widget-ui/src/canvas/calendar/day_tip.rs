//! One native tooltip tracks all 42 dates without polling. Its strings live
//! through TTM_UPDATETIPTEXT, even if the parent closes during the call.
use super::*;
use lens_core::productivity::{
    Date,
    desktop_calendar::{CalendarView, GridLayout},
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
type Append = extern "C" fn(*mut c_void, *const u8, usize, i32);
type Lookup = extern "C" fn(Date, *mut c_void, Append);
struct Tips {
    owner: HWND,
    window: Cell<HWND>,
    lookup: Lookup,
    first: Cell<Option<Date>>,
    dpi: Cell<u32>,
    text: RefCell<[Vec<u16>; 42]>,
    areas: [Cell<RECT>; 42],
}
fn describe(date: Date, lookup: Lookup) -> Vec<u16> {
    if !date.valid() {
        return vec![0];
    }
    extern "C" fn append(raw: *mut c_void, p: *const u8, n: usize, holiday: i32) {
        if n == 0 || n > 4096 || p.is_null() {
            return;
        }
        let Ok(s) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(p, n) }) else {
            return;
        };
        let out = unsafe { &mut *raw.cast::<String>() };
        out.push('，');
        out.push_str(s);
        match holiday {
            1 => out.push_str("补班"),
            2 => out.push_str("放假"),
            _ => {}
        }
    }
    let mut text = format!("{}年{}月{}日", date.year, date.month, date.day);
    lookup(date, (&raw mut text).cast(), append);
    modal::wide(&text)
}
impl Tips {
    fn close(&self) {
        let old = self.window.take();
        unsafe {
            if IsWindow(old) != 0 {
                DestroyWindow(old);
            }
        }
    }
    fn hide(&self) {
        let w = self.window.get();
        unsafe {
            if IsWindow(w) != 0 {
                SendMessageW(w, TTM_POP, 0, 0);
            }
        }
    }
    fn send(&self, msg: u32, index: usize, text: *mut u16, r: RECT) -> isize {
        let info = TTTOOLINFOW {
            cbSize: std::mem::offset_of!(TTTOOLINFOW, lpReserved) as u32,
            hwnd: self.owner,
            uId: index + 1,
            uFlags: TTF_SUBCLASS | TTF_TRANSPARENT,
            lpszText: text,
            rect: r,
            ..Default::default()
        };
        unsafe { SendMessageW(self.window.get(), msg, 0, (&raw const info) as isize) }
    }
    fn update(&self, model: &CalendarView, layout: &GridLayout, dpi: u32, picker: bool) {
        let w = self.window.get();
        if w.is_null() || dpi == 0 {
            return;
        }
        if self.dpi.replace(dpi) != dpi {
            unsafe {
                SendMessageW(w, TTM_SETMAXTIPWIDTH, 0, modal::px(480., dpi) as isize);
            }
        }
        let cells = model.tips(layout, picker);
        let first = cells[0].0;
        if self.first.replace(Some(first)) != Some(first) {
            for (index, (date, _)) in cells.iter().enumerate() {
                let mut s = describe(*date, self.lookup);
                let text = s.as_mut_ptr();
                let old = std::mem::replace(&mut self.text.borrow_mut()[index], s);
                self.send(TTM_UPDATETIPTEXTW, index, text, RECT::default());
                drop(old);
                if self.window.get() != w {
                    return;
                }
            }
            self.hide();
        }
        let px = |x: f32| (x as f64 * dpi as f64 / 96.).round() as i32;
        for (index, (_, cell)) in cells.iter().enumerate() {
            let rect = RECT {
                left: px(cell.x),
                right: px(cell.right()),
                top: px(cell.y),
                bottom: px(cell.bottom()),
            };
            let old = self.areas[index].replace(rect);
            if unsafe { EqualRect(&rect, &old) } == 0 {
                self.send(TTM_NEWTOOLRECTW, index, null_mut(), rect);
            }
        }
    }
}
impl Drop for Tips {
    fn drop(&mut self) {
        self.close();
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_day_tip_new(
    owner: HWND,
    register: extern "C" fn(HWND, HWND),
    lookup: Lookup,
) -> *const Tips {
    unsafe {
        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as _,
            dwICC: ICC_WIN95_CLASSES,
        };
        if owner.is_null() || InitCommonControlsEx(&controls) == 0 {
            return null();
        }
        let window = CreateWindowExW(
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
        if window.is_null() {
            return null();
        }
        let tips = Rc::new(Tips {
            owner,
            window: Cell::new(window),
            lookup,
            first: Cell::default(),
            dpi: Cell::default(),
            text: RefCell::new(std::array::from_fn(|_| vec![0])),
            areas: std::array::from_fn(|_| Cell::default()),
        });
        register(window, owner);
        if !crate::tooltip::lens_dwrite_tooltip(window) {
            return null();
        }
        for i in 0..42 {
            let ptr = tips.text.borrow_mut()[i].as_mut_ptr();
            if tips.send(TTM_ADDTOOLW, i, ptr, RECT::default()) == 0 {
                return null();
            }
        }
        Rc::into_raw(tips)
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_day_tip_owned(ptr: *const Tips, owner: HWND) -> bool {
    unsafe {
        ptr.as_ref()
            .is_some_and(|t| t.owner == owner && IsWindow(t.window.get()) != 0)
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_day_tip_update(
    ptr: *const Tips,
    model: &CalendarView,
    layout: &GridLayout,
    dpi: u32,
    picker: bool,
) {
    if !ptr.is_null() {
        unsafe { modal::keep(ptr) }.update(model, layout, dpi, picker);
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_day_tip_hide(ptr: *const Tips) {
    if !ptr.is_null() {
        unsafe { modal::keep(ptr) }.hide();
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_day_tip_free(ptr: *const Tips) {
    if !ptr.is_null() {
        unsafe { Rc::from_raw(ptr) }.close();
    }
}
