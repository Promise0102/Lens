//! Month popover. Text editing, hit testing, drawing and compositing share the
//! same state. The appearance callback supplies an optional acrylic underlay.
use super::{
    modal::{self, Form},
    *,
};
use lens_core::productivity::{
    Date,
    desktop_calendar::{Month, Palette},
};
const ACRYLIC_CHANGED: u32 = crate::messages::ACRYLIC;
#[repr(C)]
#[derive(Clone, Copy)]
struct Config {
    host: *mut c_void,
    free: extern "C" fn(*mut c_void),
    closed: extern "C" fn(*mut c_void, bool),
    select: extern "C" fn(*mut c_void, i32, i32),
    popup: extern "C" fn(HWND, HWND),
    forget: extern "C" fn(HWND),
    background: extern "C" fn(*mut c_void, HWND, u32, u32, u32) -> *const u32,
    instance: HINSTANCE,
    owner: HWND,
    palette: Palette,
    selected: Date,
    today: Date,
    x: f32,
    y: f32,
    dpi: u32,
    opaque: bool,
}
const _: () = assert!(size_of::<Config>() == 152);
struct Lease(Config);
impl Drop for Lease {
    fn drop(&mut self) {
        (self.0.free)(self.0.host);
    }
}
struct Popup {
    lease: RefCell<Option<Rc<Lease>>>,
    window: Cell<HWND>,
    palette: Cell<Palette>,
    month: Cell<Month>,
    renderer: RefCell<Option<Box<Renderer>>>,
}
impl Popup {
    fn lease(&self) -> Option<Rc<Lease>> {
        self.lease.borrow().clone()
    }
    fn open(self: &Rc<Self>) -> Option<()> {
        let host = self.lease()?;
        let p = &host.0;
        let left = p.x as i32;
        let top = p.y as i32;
        let bounds = RECT {
            left,
            top,
            right: left.checked_add(modal::px(p.palette.w, p.dpi))?,
            bottom: top.checked_add(modal::px(p.palette.h, p.dpi))?,
        };
        let w = modal::create::<_, false>(
            self,
            p.instance,
            w!("LumeNativeCalendarMonthPicker"),
            w!("选择月份"),
            p.owner,
            bounds,
            WS_POPUP,
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
        );
        if w.is_null() || w != self.window.get() {
            return None;
        }
        (p.popup)(w, p.owner);
        self.paint();
        if self.window.get() != w {
            return None;
        }
        unsafe {
            ShowWindow(w, SW_SHOW);
            if self.window.get() == w {
                SetFocus(w);
            }
        }
        (self.window.get() == w).then_some(())
    }
    fn close(&self, restore: bool, notify: bool) {
        let Some(host) = self.lease.take() else {
            return;
        };
        let p = &host.0;
        let w = self.window.get();
        if !w.is_null() {
            (p.forget)(w);
            self.destroy();
        }
        self.renderer.take();
        if restore {
            modal::restore(p.owner);
        }
        if notify {
            (p.closed)(p.host, restore);
        }
    }
    fn paint(&self) {
        let w = self.window.get();
        if w.is_null() {
            return;
        }
        let Some(host) = self.lease() else { return };
        let p = &host.0;
        let Some(mut renderer) = self.renderer.take() else {
            return;
        };
        let palette = self.palette.get();
        let image = render(&mut renderer, &self.month.get(), &palette, p.dpi);
        if self.window.get() != w {
            return;
        }
        self.renderer.replace(Some(renderer));
        let Some((width, height, mut pixels)) = image else {
            return;
        };
        if palette.material == 4 {
            let under = (p.background)(p.host, w, width, height, p.dpi);
            if !under.is_null() {
                let under = unsafe { std::slice::from_raw_parts(under, pixels.len()) };
                blend(&mut pixels, under);
            }
        }
        if self.window.get() == w {
            present::frame(w, width, height, &pixels);
        }
    }
    fn input(&self, kind: i32, key: u32) {
        let Some(host) = self.lease() else { return };
        let mut state = self.month.get();
        let action = unsafe {
            state.input(
                kind,
                key,
                GetKeyState(VK_SHIFT as _) < 0,
                GetKeyState(VK_CONTROL as _) < 0,
            )
        };
        self.month.set(state);
        match action {
            0 => {}
            1 => self.paint(),
            _ => {
                let p = &host.0;
                self.close(action != 2, true);
                let (year, month) = state.current();
                if action == 4 && unsafe { IsWindow(p.owner) } != 0 {
                    (p.select)(p.host, year, month);
                }
            }
        }
    }
}
fn render(
    renderer: &mut Renderer,
    month: &Month,
    palette: &Palette,
    dpi: u32,
) -> Option<(u32, u32, Vec<u32>)> {
    if !lens_calendar_paint_begin(renderer, palette.w, palette.h, dpi) {
        return None;
    }
    month.paint(palette, |cmd| {
        modal::command(cmd, |c| unsafe { lens_calendar_paint_command(renderer, c) })
    });
    let (mut width, mut height) = (0, 0);
    if !lens_calendar_paint_end(renderer, &mut width, &mut height) {
        return None;
    }
    let mut pixels = vec![0u32; width as usize * height as usize];
    if !unsafe { lens_calendar_paint_read(renderer, pixels.as_mut_ptr().cast(), pixels.len() * 4) }
    {
        return None;
    }
    Month::finish(&mut pixels, width, height, dpi);
    Some((width, height, pixels))
}
pub(super) use crate::canvas::dib::blend;
impl Form for Popup {
    fn window(&self) -> &Cell<HWND> {
        &self.window
    }
    fn event(&self, w: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        let host = self.lease()?;
        let p = &host.0;
        match msg {
            ACRYLIC_CHANGED => {
                if p.palette.material == 4 {
                    self.paint()
                }
            }
            WM_ERASEBKGND => return Some(1),
            WM_KEYDOWN => self.input(0, wp as _),
            WM_CHAR => self.input(1, wp as _),
            WM_LBUTTONDOWN => {
                let dip = |x: i16| x as f32 * 96. / p.dpi as f32;
                if let Some(hit) = Month::hit(
                    p.palette.w,
                    p.palette.h,
                    dip(lp as i16),
                    dip((lp >> 16) as i16),
                ) {
                    self.input(2, hit)
                }
            }
            WM_ACTIVATE => {
                if wp as u16 == WA_INACTIVE as u16 {
                    self.close(false, true)
                }
            }
            WM_KILLFOCUS => {
                if wp as HWND != p.owner {
                    self.close(false, true)
                }
            }
            WM_CLOSE => self.close(false, true),
            WM_NCDESTROY => {
                (p.forget)(w);
                self.close(false, true);
                return None;
            }
            _ => return None,
        }
        Some(0)
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_month_new(p: &Config) -> *const Popup {
    let host = Rc::new(Lease(*p));
    if !(48..=768).contains(&p.dpi) {
        return null();
    }
    let renderer = lens_calendar_paint_new();
    if renderer.is_null() {
        return null();
    }
    Rc::into_raw(Rc::new(Popup {
        window: Cell::default(),
        lease: RefCell::new(Some(host)),
        palette: Cell::new(p.palette),
        month: Cell::new(Month::new(p.selected, p.today, p.opaque)),
        renderer: RefCell::new(Some(unsafe { Box::from_raw(renderer) })),
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_month_open(ptr: *const Popup) -> bool {
    if ptr.is_null() {
        return false;
    }
    let popup = unsafe { modal::keep(ptr) };
    if popup.open().is_some() {
        true
    } else {
        popup.close(false, false);
        false
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_month_free(ptr: *const Popup) {
    if !ptr.is_null() {
        unsafe { Rc::from_raw(ptr) }.close(false, false)
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_month_close(ptr: *const Popup, restore: bool) {
    if !ptr.is_null() {
        unsafe { modal::keep(ptr) }.close(restore, true)
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_month_material(ptr: *const Popup, ready: bool) {
    if ptr.is_null() {
        return;
    }
    let popup = unsafe { modal::keep(ptr) };
    let mut p = popup.palette.get();
    if p.ready != ready {
        p.ready = ready;
        popup.palette.set(p);
        popup.paint();
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_month_window(
    ptr: *const Popup,
    year: Option<&mut i32>,
    month: Option<&mut i32>,
    ready: Option<&mut bool>,
) -> HWND {
    let Some(p) = (unsafe { ptr.as_ref() }) else {
        return null_mut();
    };
    let (y, m) = p.month.get().current();
    if let Some(v) = year {
        *v = y
    }
    if let Some(v) = month {
        *v = m
    }
    if let Some(v) = ready {
        *v = p.palette.get().ready
    }
    p.window.get()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn premultiplied_alpha_preserves_opaque_and_transparent_pixels() {
        let mut v = [0, 0xff346287, 0x80000000, 0x80402010];
        blend(&mut v, &[0x80402010, 0xffffffff, 0xffffffff, 0x80402010]);
        assert_eq!(v, [0x80402010, 0xff346287, 0xff7f7f7f, 0xc0603018]);
    }
}
