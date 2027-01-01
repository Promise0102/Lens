//! Win32 owns text, undo, accessibility and IME. Rust owns all drawing,
//! caret/selection layout and logical-to-display conversions.
use super::*;
use windows_sys::Win32::{
    Globalization::*,
    System::{
        DataExchange::IsClipboardFormatAvailable,
        Ole::CF_UNICODETEXT,
        SystemServices::{SS_CENTER, SS_LEFT, SS_RIGHT, SS_TYPEMASK},
    },
    UI::Input::Ime::*,
};

mod input;
mod layout;
mod paint;
use layout::Frame;
const PROPERTY: PCWSTR = w!("Lume.DirectWriteEdit.State");
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Edit,
    Label,
    Button,
}
#[repr(C)]
struct Action {
    label: *const u16,
    command: u32,
    enabled: bool,
}
type Menu = unsafe extern "C" fn(HWND, POINT, *const Action, usize) -> u32;

struct State {
    hwnd: HWND,
    previous: WNDPROC,
    kind: Kind,
    menu: Menu,
    write: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    multiline: bool,
    redraw: Cell<bool>,
    dragging: Cell<bool>,
    syncing: Cell<bool>,
    alive: Cell<bool>,
    anchor: Cell<u32>,
    active: Cell<u32>,
    previous_range: Cell<(u32, u32)>,
    composing: Cell<bool>,
    composition: RefCell<Vec<u16>>,
    composition_start: Cell<u32>,
    composition_cursor: Cell<u32>,
    cue: RefCell<Vec<u16>>,
    cue_focused: Cell<bool>,
    scroll_x: Cell<f32>,
    scroll_y: Cell<f32>,
    line_height: Cell<f32>,
    caret_height: Cell<i32>,
}

impl State {
    fn native(&self, msg: u32, w: usize, l: isize) -> isize {
        if !self.alive.get() {
            return 0;
        }
        unsafe { CallWindowProcW(self.previous, self.hwnd, msg, w, l) }
    }
    fn style(&self) -> i32 {
        unsafe { GetWindowLongPtrW(self.hwnd, GWL_STYLE) as i32 }
    }
    fn checkbox(&self) -> bool {
        self.kind == Kind::Button
            && matches!(self.style() & BS_TYPEMASK, BS_AUTOCHECKBOX | BS_CHECKBOX)
    }
    fn invalidate(&self) {
        if self.alive.get() && self.redraw.get() {
            unsafe {
                InvalidateRect(self.hwnd, null(), 0);
            }
        }
    }
    fn range(&self) -> (u32, u32) {
        let (mut start, mut end) = (0u32, 0u32);
        self.native(EM_GETSEL, addr(&mut start) as usize, addr(&mut end));
        (start, end)
    }
    fn selection(&self) {
        let (start, end) = self.range();
        let (first, last) = self.previous_range.replace((start, end));
        if start == end || end != last {
            self.anchor.set(start);
            self.active.set(end);
        } else if start != first {
            self.anchor.set(end);
            self.active.set(start);
        }
    }
    fn set_selection(&self, anchor: u32, active: u32) {
        self.native(EM_SETSEL, anchor as usize, active as isize);
        self.anchor.set(anchor);
        self.active.set(active);
        self.previous_range
            .set((anchor.min(active), anchor.max(active)));
    }
    fn read_composition(&self) {
        unsafe {
            let context = ImmGetContext(self.hwnd);
            if context.is_null() {
                return;
            }
            let bytes = ImmGetCompositionStringW(context, GCS_COMPSTR, null_mut(), 0);
            if bytes >= 0 {
                let mut data = vec![0u16; bytes as usize / 2];
                if !data.is_empty() {
                    let read = ImmGetCompositionStringW(
                        context,
                        GCS_COMPSTR,
                        data.as_mut_ptr().cast(),
                        (data.len() * 2) as u32,
                    );
                    data.truncate(read.max(0) as usize / 2);
                }
                self.composition.replace(data);
            }
            let cursor = ImmGetCompositionStringW(context, GCS_CURSORPOS, null_mut(), 0);
            self.composition_cursor.set(
                u32::try_from(cursor).unwrap_or_else(|_| self.composition.borrow().len() as u32),
            );
            ImmReleaseContext(self.hwnd, context);
        }
    }
    fn dispatch(&self, msg: u32, w: usize, l: isize) -> isize {
        match msg {
            WM_SETREDRAW => {
                self.redraw.set(w != 0);
                self.invalidate();
                return 0;
            }
            WM_ERASEBKGND => return 1,
            WM_PAINT | WM_PRINTCLIENT => unsafe {
                let mut info = PAINTSTRUCT::default();
                let dc = if msg == WM_PAINT {
                    BeginPaint(self.hwnd, &mut info)
                } else {
                    w as HDC
                };
                let rendered = !dc.is_null() && self.render(dc).is_some();
                if msg == WM_PAINT {
                    EndPaint(self.hwnd, &info);
                }
                return rendered as isize;
            },
            _ => {}
        }
        if self.kind == Kind::Edit
            && let Some(result) = self.input(msg, w, l)
        {
            return result;
        }
        let result = self.native(msg, w, l);
        if !self.alive.get()
            || (self.kind == Kind::Edit && matches!(msg, WM_MOUSEMOVE | WM_MOUSELEAVE))
        {
            return result;
        }
        if matches!(
            msg,
            WM_SETTEXT
                | WM_SETFONT
                | WM_STYLECHANGED
                | WM_SIZE
                | WM_ENABLE
                | WM_CHAR
                | WM_KEYDOWN
                | WM_KEYUP
                | WM_CUT
                | WM_PASTE
                | WM_CLEAR
                | WM_UNDO
                | EM_UNDO
                | EM_REPLACESEL
                | EM_SETSEL
                | EM_SETPASSWORDCHAR
                | EM_SETRECT
                | EM_SETRECTNP
                | EM_SETMARGINS
                | WM_IME_CHAR
                | WM_IME_STARTCOMPOSITION
                | WM_IME_COMPOSITION
                | WM_IME_ENDCOMPOSITION
                | WM_SETFOCUS
                | WM_KILLFOCUS
                | WM_LBUTTONDOWN
                | WM_LBUTTONUP
                | WM_MOUSEMOVE
                | WM_MOUSELEAVE
                | BM_SETSTATE
                | BM_SETSTYLE
                | BM_SETCHECK
        ) {
            if self.kind == Kind::Edit {
                if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS) {
                    self.caret_height.set(0)
                }
                self.selection();
                if msg == WM_IME_COMPOSITION && l as u32 & GCS_RESULTSTR != 0 {
                    self.composition_start.set(self.active.get());
                    if l as u32 & GCS_COMPSTR != 0 {
                        self.read_composition()
                    }
                }
                if msg == EM_SETSEL && w as i32 >= 0 {
                    let length = self.native(WM_GETTEXTLENGTH, 0, 0) as u32;
                    self.anchor.set((w as u32).min(length));
                    self.active.set(if (l as i32) < 0 {
                        length
                    } else {
                        (l as u32).min(length)
                    });
                }
                self.sync(!matches!(msg, WM_MOUSEMOVE | WM_KILLFOCUS));
            }
            self.invalidate();
        }
        result
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        let ptr = GetPropW(hwnd, PROPERTY.0).cast::<State>();
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, w, l);
        }
        // A parent can destroy EDIT inside EN_CHANGE, WM_CTLCOLOR or a nested
        // menu. Each call holds its own strong borrow through reentrancy.
        Rc::increment_strong_count(ptr);
        let s = Rc::from_raw(ptr);
        if msg == WM_NCDESTROY {
            s.alive.set(false);
            RemovePropW(hwnd, PROPERTY.0);
            drop(Rc::from_raw(ptr));
            return CallWindowProcW(s.previous, hwnd, msg, w, l);
        }
        s.dispatch(msg, w, l)
    }
}

unsafe fn create(hwnd: HWND, menu: Menu) -> Option<Rc<State>> {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let mut name = [0u16; 32];
        let n = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32);
        let name = String::from_utf16_lossy(&name[..n.max(0) as usize]);
        let kind = match name.to_ascii_uppercase().as_str() {
            "EDIT" => Kind::Edit,
            "STATIC" if matches!(style as u32 & SS_TYPEMASK, SS_LEFT | SS_CENTER | SS_RIGHT) => {
                Kind::Label
            }
            "BUTTON"
                if matches!(
                    style as i32 & BS_TYPEMASK,
                    BS_PUSHBUTTON | BS_DEFPUSHBUTTON | BS_CHECKBOX | BS_AUTOCHECKBOX
                ) =>
            {
                Kind::Button
            }
            _ => return None,
        };
        let write = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let draw: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        // Client rects and fonts are already device pixels.
        let target = draw
            .CreateDCRenderTarget(&dc_properties(D2D1_ALPHA_MODE_IGNORE))
            .ok()?;
        let previous = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if previous == 0 {
            return None;
        }
        let state = Rc::new(State {
            hwnd,
            kind,
            menu,
            write,
            target,
            previous: std::mem::transmute::<isize, WNDPROC>(previous),
            multiline: kind == Kind::Edit && style as i32 & ES_MULTILINE != 0,
            alive: Cell::new(true),
            redraw: Cell::new(true),
            line_height: Cell::new(16.),
            dragging: Cell::default(),
            syncing: Cell::default(),
            anchor: Cell::default(),
            active: Cell::default(),
            previous_range: Cell::default(),
            composing: Cell::default(),
            composition: RefCell::default(),
            composition_start: Cell::default(),
            composition_cursor: Cell::default(),
            cue: RefCell::default(),
            cue_focused: Cell::default(),
            scroll_x: Cell::default(),
            scroll_y: Cell::default(),
            caret_height: Cell::default(),
        });
        Frame::build(&state)?;
        let raw = Rc::into_raw(state.clone());
        if SetPropW(hwnd, PROPERTY.0, raw.cast_mut().cast()) == 0 {
            drop(Rc::from_raw(raw));
            return None;
        }
        SetLastError(0);
        if SetWindowLongPtrW(hwnd, GWLP_WNDPROC, procedure as *const () as isize) == 0
            && GetLastError() != 0
        {
            RemovePropW(hwnd, PROPERTY.0);
            drop(Rc::from_raw(raw));
            return None;
        }
        // Original EDIT must not draw directly during text/IME events.
        state.native(WM_SETREDRAW, 0, 0);
        if state.alive.get() && style as u32 & WS_VISIBLE != 0 {
            SetWindowLongPtrW(
                hwnd,
                GWL_STYLE,
                GetWindowLongPtrW(hwnd, GWL_STYLE) | WS_VISIBLE as isize,
            );
        }
        if kind == Kind::Edit {
            state.selection();
            state.sync(true);
        }
        state.invalidate();
        Some(state)
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_dwrite_edit(hwnd: HWND, menu: Menu) -> bool {
    unsafe {
        IsWindow(hwnd) != 0
            && (!GetPropW(hwnd, PROPERTY.0).is_null()
                || create(hwnd, menu).is_some_and(|s| s.alive.get()))
    }
}
