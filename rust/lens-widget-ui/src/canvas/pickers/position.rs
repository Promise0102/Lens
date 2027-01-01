use super::*;

const FIRST: i32 = 5201;
struct Editor {
    window: Cell<HWND>,
    state: Cell<Position>,
    font: Font,
    numeric: Font,
    attach: Attach,
}
impl Editor {
    fn create(&self, w: HWND) -> Option<()> {
        let state = self.state.get();
        for (index, (class, label, id, style, ex)) in [
            (w!("STATIC"), w!("X"), 0, 0, 0),
            (w!("STATIC"), w!("Y"), 0, 0, 0),
            (
                w!("EDIT"),
                w!(""),
                FIRST,
                WS_TABSTOP | ES_AUTOHSCROLL as u32,
                WS_EX_CLIENTEDGE,
            ),
            (
                w!("EDIT"),
                w!(""),
                FIRST + 1,
                WS_TABSTOP | ES_AUTOHSCROLL as u32,
                WS_EX_CLIENTEDGE,
            ),
            (w!("BUTTON"), w!("取消"), IDCANCEL, WS_TABSTOP, 0),
            (
                w!("BUTTON"),
                w!("确定"),
                IDOK,
                WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
                0,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let font = if index >= 4 || self.numeric.0.is_null() {
                &self.font
            } else {
                &self.numeric
            };
            Control {
                class,
                label,
                id,
                style,
                ex,
            }
            .create(
                w,
                position_field(index, state.scale),
                font,
                true,
                self.attach,
            )?;
        }
        let mut text = [[0; 16]; 2];
        position_text(&state, &mut text);
        write(w, FIRST, &text);
        self.select(0);
        Some(())
    }
    fn select(&self, id: i32) {
        let edit = self.get(FIRST + id);
        unsafe {
            SetFocus(edit);
            SendMessageW(edit, EM_SETSEL, 0, -1);
        }
    }
    fn finish(&self, w: HWND, submit: bool) {
        let mut values = [[0; 32]; 2];
        let fields = read(w, FIRST, submit, &mut values);
        let mut state = self.state.get();
        let invalid = position_event(&mut state, submit, &fields);
        self.state.set(state);
        if invalid >= 0 {
            unsafe {
                MessageBeep(MB_ICONWARNING);
            }
            self.select(invalid);
        }
    }
}
impl Form for Editor {
    fn window(&self) -> &Cell<HWND> {
        &self.window
    }
    fn event(&self, w: HWND, msg: u32, wp: usize, _: isize) -> Option<isize> {
        match msg {
            WM_CREATE => return Some(if self.create(w).is_some() { 0 } else { -1 }),
            WM_COMMAND => match wp as u16 as i32 {
                IDOK => self.finish(w, true),
                IDCANCEL => self.finish(w, false),
                _ => return None,
            },
            WM_CLOSE | WM_DESTROY => self.finish(w, false),
            WM_ERASEBKGND => unsafe {
                let mut r = RECT::default();
                GetClientRect(w, &mut r);
                let dc = wp as HDC;
                let prev = SetDCBrushColor(dc, 0xf6f6f6);
                FillRect(dc, &r, GetStockObject(DC_BRUSH));
                SetDCBrushColor(dc, prev);
                return Some(1);
            },
            _ => return None,
        }
        Some(0)
    }
}
impl Dialog for Editor {
    const CLASS: PCWSTR = w!("LumeWidgetPositionEditorWindow");
    const TITLE: PCWSTR = w!("位置");
    const DIALOG_KEYS: bool = true;
    fn configure(&self, w: HWND) {
        rounded::corners(w, DWMWCP_ROUND);
    }
    fn done(&self) -> bool {
        self.state.get().done
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_widget_position_show(
    owner: HWND,
    x: *mut i32,
    y: *mut i32,
    register: Register,
    attach: Attach,
) -> bool {
    if x.is_null() || y.is_null() {
        return false;
    }
    let mut anchor = RECT::default();
    let (initial, work) = unsafe {
        GetWindowRect(owner, &mut anchor);
        (
            position_init(*x, *y, GetDpiForWindow(owner)),
            monitor(MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST)),
        )
    };
    let b = position_bounds(
        bounds(anchor),
        work.unwrap_or_default(),
        work.is_some(),
        initial.scale,
    );
    let size = 16. * initial.scale;
    let form = Rc::new(Editor {
        window: Cell::default(),
        state: Cell::new(initial),
        font: Font::new(size, true),
        numeric: Font::new(size, false),
        attach,
    });
    if show(&form, owner, b, register)
        && let Some((px, py)) = form.state.get().result()
    {
        // C++ owns both coordinates and waits until this modal call returns.
        unsafe {
            *x = px;
            *y = py;
        }
        return true;
    }
    false
}
