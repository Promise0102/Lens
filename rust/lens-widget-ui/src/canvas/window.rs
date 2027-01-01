//! HWNDs share the controller owned by the UI thread. Every individual
//! message holds a strong reference across synchronous user callbacks.
use super::*;
pub(crate) trait Form: Sized {
    const CLASS_STYLE: u32 = 0;
    const BACKGROUND: HBRUSH = null_mut();
    fn window(&self) -> &Cell<HWND>;
    fn event(&self, w: HWND, msg: u32, wp: usize, lp: isize) -> Option<isize>;
    fn get(&self, id: i32) -> HWND {
        unsafe { GetDlgItem(self.window().get(), id) }
    }
    fn destroy(&self) {
        let old = self.window().replace(null_mut());
        if !old.is_null() {
            unsafe {
                SetWindowLongPtrW(old, GWLP_USERDATA, 0);
                DestroyWindow(old);
            }
        }
    }
}
pub(crate) unsafe fn keep<T>(ptr: *const T) -> Rc<T> {
    unsafe {
        Rc::increment_strong_count(ptr);
        Rc::from_raw(ptr)
    }
}
unsafe extern "system" fn window_proc<T: Form, const CHILD: bool>(
    w: HWND,
    msg: u32,
    wp: usize,
    lp: isize,
) -> isize {
    unsafe {
        let mut raw = GetWindowLongPtrW(w, GWLP_USERDATA) as *const T;
        if msg == WM_NCCREATE {
            raw = (*(lp as *const CREATESTRUCTW)).lpCreateParams.cast();
            if raw.is_null() {
                return 0;
            }
            SetWindowLongPtrW(w, GWLP_USERDATA, raw as isize);
            if !CHILD {
                (*raw).window().set(w);
            }
        }
        if !raw.is_null() {
            let owner = keep(raw);
            if msg == WM_NCDESTROY {
                if !CHILD && owner.window().get() == w {
                    owner.window().set(null_mut());
                }
                SetWindowLongPtrW(w, GWLP_USERDATA, 0);
            }
            if let Some(result) = owner.event(w, msg, wp, lp) {
                return result;
            }
        }
        DefWindowProcW(w, msg, wp, lp)
    }
}

pub(crate) fn create<T: Form, const CHILD: bool>(
    form: &Rc<T>,
    instance: HINSTANCE,
    class: PCWSTR,
    title: PCWSTR,
    owner: HWND,
    anchor: RECT,
    style: u32,
    ex_style: u32,
) -> HWND {
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            hInstance: instance,
            style: T::CLASS_STYLE,
            hbrBackground: T::BACKGROUND,
            lpfnWndProc: Some(window_proc::<T, CHILD>),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.0,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return null_mut();
        }
        CreateWindowExW(
            ex_style,
            class.0,
            title.0,
            style,
            anchor.left,
            anchor.top,
            (anchor.right - anchor.left).max(1),
            (anchor.bottom - anchor.top).max(1),
            owner,
            null_mut(),
            instance,
            Rc::as_ptr(form).cast(),
        )
    }
}
