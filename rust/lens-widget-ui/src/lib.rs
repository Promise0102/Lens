//! Native DirectWrite controls. The thread that owns an HWND also owns its
//! state. The host provides only C++ Graphics and menu adapters.
#![cfg(windows)]
use ::windows::{
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    },
    core::{PCWSTR, w},
};
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_numerics::{Matrix3x2, Vector2};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Controls::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
mod canvas;
mod drop_target;
mod edit;
mod frame_clock;
mod island_host;
pub mod messages;
mod performance;
mod preview;
mod text;
pub use text::label_pixels;
mod tooltip;
mod winrt;

fn dc_properties(alpha: D2D1_ALPHA_MODE) -> D2D1_RENDER_TARGET_PROPERTIES {
    D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: alpha,
        },
        dpiX: 96.,
        dpiY: 96.,
        ..Default::default()
    }
}

fn color(rgb: u32, alpha: u8) -> D2D1_COLOR_F {
    let channel = |v: u32| (v & 255) as f32 / 255.;
    D2D1_COLOR_F {
        r: channel(rgb),
        g: channel(rgb >> 8),
        b: channel(rgb >> 16),
        a: alpha as f32 / 255.,
    }
}

// LPARAM/WPARAM carry typed stack buffers in a synchronous SendMessage call.
fn addr<T>(v: &mut T) -> isize {
    std::ptr::from_mut(v) as isize
}
fn font(handle: isize) -> LOGFONTW {
    unsafe {
        let mut font = LOGFONTW::default();
        if handle != 0 {
            GetObjectW(
                handle as _,
                size_of::<LOGFONTW>() as _,
                (&raw mut font).cast(),
            );
        }
        font
    }
}
