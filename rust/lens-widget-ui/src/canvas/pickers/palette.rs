use super::*;
use crate::tooltip::{def_subclass, remove_subclass, set_subclass};

const FIRST: i32 = 5101;
struct Palette {
    window: Cell<HWND>,
    state: Cell<Picker>,
    writing: Cell<bool>,
    scale: f64,
    font: Font,
    attach: Attach,
    wheel: wheel::Wheel,
}
unsafe extern "system" fn key(
    w: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
    id: usize,
    parent: usize,
) -> isize {
    unsafe {
        if msg == WM_KEYDOWN && matches!(wp as u16, VK_RETURN | VK_ESCAPE) {
            return SendMessageW(parent as HWND, msg, wp, lp);
        }
        if msg == WM_NCDESTROY {
            remove_subclass(w, Some(key), id);
        }
        def_subclass(w, msg, wp, lp)
    }
}
impl Palette {
    fn create(&self, w: HWND) -> Option<()> {
        for index in 0..5 {
            let child = Control {
                class: w!("EDIT"),
                label: w!(""),
                id: FIRST + index as i32,
                style: WS_BORDER | WS_TABSTOP | (ES_CENTER | ES_AUTOHSCROLL) as u32,
                ex: 0,
            }
            .create(
                w,
                color_field(index, self.scale),
                &self.font,
                false,
                self.attach,
            )?;
            unsafe {
                SendMessageW(child, EM_SETLIMITTEXT, if index == 0 { 7 } else { 3 }, 0);
                if set_subclass(child, Some(key), 1, w as usize) == 0 {
                    return None;
                }
            }
        }
        self.refresh(w);
        Some(())
    }
    fn refresh(&self, w: HWND) {
        let mut text = [[0; 16]; 5];
        color_text(&self.state.get(), &mut text);
        let old = self.writing.replace(true);
        write(w, FIRST, &text);
        self.writing.set(old);
    }
    fn dispatch(&self, w: HWND, event: Input, lp: isize) {
        let mut values = [[0; 16]; 5];
        let fields = read(
            w,
            FIRST,
            matches!(event, Input::Down | Input::Accept),
            &mut values,
        );
        let dip = |v: isize| v as i16 as f64 / self.scale;
        let mut state = self.state.get();
        let fx = color_event(
            &mut state,
            event,
            dip(lp),
            dip(lp >> 16),
            unsafe { GetCapture() == w },
            &fields,
        );
        // Capture and text updates send synchronous notifications. Publish the
        // new selection first and never hold a model borrow during reentry.
        self.state.set(state);
        unsafe {
            if fx.capture {
                SetCapture(w);
            }
            if fx.release {
                ReleaseCapture();
            }
            if fx.refresh {
                self.refresh(w);
            }
            if fx.repaint {
                InvalidateRect(w, null(), 0);
            }
            if fx.destroy && self.window.get() == w {
                DestroyWindow(w);
            }
        }
    }
}
impl Form for Palette {
    const CLASS_STYLE: u32 = CS_HREDRAW | CS_VREDRAW;
    fn window(&self) -> &Cell<HWND> {
        &self.window
    }
    fn event(&self, w: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize> {
        match msg {
            WM_CREATE => return Some(if self.create(w).is_some() { 0 } else { -1 }),
            WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE => {
                let mut state = self.state.get();
                color_change(&mut state, wp as u16 as i32 - FIRST, self.writing.get());
                self.state.set(state);
            }
            WM_ERASEBKGND => return Some(1),
            WM_PAINT => unsafe {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(w, &mut paint);
                self.wheel.paint(dc, self.state.get());
                EndPaint(w, &paint);
            },
            WM_PRINTCLIENT => self.wheel.paint(wp as HDC, self.state.get()),
            WM_LBUTTONDOWN => {
                unsafe {
                    SetFocus(w);
                }
                self.dispatch(w, Input::Down, lp);
            }
            WM_MOUSEMOVE => self.dispatch(w, Input::Move, lp),
            WM_CAPTURECHANGED => self.dispatch(w, Input::Lost, 0),
            WM_LBUTTONUP => self.dispatch(w, Input::Up, 0),
            WM_KEYDOWN => match wp as u16 {
                VK_RETURN => self.dispatch(w, Input::Accept, 0),
                VK_ESCAPE => self.dispatch(w, Input::Cancel, 0),
                _ => return None,
            },
            WM_CLOSE => self.dispatch(w, Input::Cancel, 0),
            WM_DESTROY => self.dispatch(w, Input::Destroyed, 0),
            _ => return None,
        }
        Some(0)
    }
}
impl Dialog for Palette {
    const CLASS: PCWSTR = w!("LumeWidgetColorPickerWindow");
    const TITLE: PCWSTR = w!("");
    const DIALOG_KEYS: bool = false;
    fn configure(&self, w: HWND) {
        rounded::lens_rounded_window(w, 7. * self.scale as f32, false);
    }
    fn done(&self) -> bool {
        self.state.get().done
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_widget_color_show(
    owner: HWND,
    color: *mut Color,
    first: u32,
    register: Register,
    attach: Attach,
) -> bool {
    if color.is_null() {
        return false;
    }
    let mut pt = POINT::default();
    let (work, dpi) = unsafe {
        GetCursorPos(&mut pt);
        (
            monitor(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)),
            GetDpiForWindow(owner),
        )
    };
    let Some(work) = work else {
        return false;
    };
    let mut scale = 1.;
    let b = color_bounds(work, pt.x, pt.y, dpi, &mut scale);
    let Some(wheel) = wheel::Wheel::new(b.w, b.h, scale as f32) else {
        return false;
    };
    let form = Rc::new(Palette {
        window: Cell::default(),
        state: Cell::new(color_init(unsafe { *color }, first)),
        writing: Cell::new(false),
        scale,
        font: Font::new(14. * scale, false),
        attach,
        wheel,
    });
    if show(&form, owner, b, register)
        && let Some(result) = form.state.get().result()
    {
        unsafe {
            *color = result;
        }
        return true;
    }
    false
}
