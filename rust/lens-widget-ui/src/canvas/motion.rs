//! Native timer and reduced-motion support shared by popup and widget windows.
use super::*;
use lens_core::widgets::{self, Motion};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
pub(super) const MOTION_TIMER: usize = 0x6a43;
pub(super) fn animations(fallback: bool) -> bool {
    let mut enabled = i32::from(fallback);
    unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0);
    }
    enabled != 0
}

pub(super) fn animating(state: &Cell<Motion>) -> bool {
    let m = state.get();
    m.opened != 0 || m.changed != 0
}
pub(super) fn finish_animation(w: HWND, state: &Cell<Motion>) {
    let mut m = state.get();

    if !w.is_null() {
        unsafe {
            KillTimer(w, MOTION_TIMER);
        }
    }
    widgets::lens_surface_finish(&mut m);
    state.set(m)
}
pub(super) fn animate(w: HWND, state: &Cell<Motion>, item: i32, enter: bool) {
    if enter {
        finish_animation(w, state)
    }
    let mut m = state.get();
    if !enter && m.target == item {
        return;
    }
    let armed = animations(false)
        && (animating(state) || unsafe { SetTimer(w, MOTION_TIMER, 15, None) } != 0);
    if !armed {
        unsafe {
            KillTimer(w, MOTION_TIMER);
        }
    }
    widgets::lens_surface_start(
        &mut m,
        item,
        enter,
        armed,
        if armed {
            unsafe { GetTickCount64() }
        } else {
            0
        },
    );
    state.set(m)
}
pub(super) fn tick(w: HWND, state: &Cell<Motion>) -> bool {
    let mut m = state.get();
    let repaint = widgets::lens_surface_tick(&mut m, unsafe { GetTickCount64() });
    state.set(m);
    if !animating(state) {
        unsafe {
            KillTimer(w, MOTION_TIMER);
        }
    }
    repaint
}
