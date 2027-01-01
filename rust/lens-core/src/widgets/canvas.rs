//! GDI+ and DirectWrite drawing commands consumed synchronously by widget_draw.h.
use std::ffi::c_void;
pub type Area = [f32; 4];
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Text {
    pub data: *const u16,
    pub len: usize,
}
impl Text {
    pub fn units(&self) -> &[u16] {
        if self.len == 0 || self.data.is_null() {
            return &[];
        }
        // SAFETY: text is borrowed from a host control or local UTF-16 buffer.
        unsafe { std::slice::from_raw_parts(self.data, self.len) }
    }
}
#[repr(u32)]
pub enum Primitive {
    Rect,
    Round,
    Border,
    Line,
    Disc,
    Ring,
    Centered,
    Label,
    Icon,
}
#[repr(C)]
pub struct Command {
    kind: Primitive,
    area: Area,
    argb: u32,
    width: f32,
    icon: i32,
    text: Text,
}
#[repr(C)]
pub struct Canvas {
    context: *mut c_void,
    send: extern "C" fn(*mut c_void, &Command),
}
impl Canvas {
    pub fn draw(&self, kind: Primitive, area: Area, argb: u32, width: f32) {
        (self.send)(
            self.context,
            &Command {
                kind,
                area,
                argb,
                width,
                icon: 0,
                text: Text {
                    data: std::ptr::null(),
                    len: 0,
                },
            },
        );
    }
    pub fn centered(&self, text: &str, area: Area, color: u32, size: f32) {
        let units: Vec<_> = text.encode_utf16().collect();
        (self.send)(
            self.context,
            &Command {
                kind: Primitive::Centered,
                area,
                argb: color,
                width: size,
                icon: 0,
                text: Text {
                    data: units.as_ptr(),
                    len: units.len(),
                },
            },
        );
    }
    pub fn label(&self, text: Text, area: Area, color: u32, size: f32) {
        (self.send)(
            self.context,
            &Command {
                kind: Primitive::Label,
                area,
                argb: color,
                width: size,
                icon: 0,
                text,
            },
        );
    }
    pub fn icon(&self, icon: i32, area: Area, color: u32) {
        (self.send)(
            self.context,
            &Command {
                kind: Primitive::Icon,
                area,
                argb: color,
                width: 0.,
                icon,
                text: Text {
                    data: std::ptr::null(),
                    len: 0,
                },
            },
        );
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Bounds {
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

#[repr(C)]
pub struct SizeBox {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl SizeBox {
    pub fn scaled(x: i32, y: i32, w: i32, h: i32, scale: f64) -> Self {
        let px = |dip: i32| (dip as f64 * scale).round() as i32;
        Self {
            x: px(x),
            y: px(y),
            w: px(w),
            h: px(h),
        }
    }
}
