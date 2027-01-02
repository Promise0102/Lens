//! Dock tray overflow and temporary auto-hide guard. No shell handles are
//! retained here. The Windows port owns HWND identity checks, UI Automation,
//! style mutations and the rollback of the captured Visibility.
use super::Visibility;
use std::ffi::c_void;

const LAYERED: u32 = 0x0008_0000;
const MASK: u32 = LAYERED | 0x20; // WS_EX_LAYERED | WS_EX_TRANSPARENT
const COLORKEY: u32 = 1;
const ALPHA: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Bounds {
    pub fn contains(self, p: Point) -> bool {
        p.x >= self.left && p.x < self.right && p.y >= self.top && p.y < self.bottom
    }
    pub fn width(self) -> i32 {
        self.right - self.left
    }
    pub fn height(self) -> i32 {
        self.bottom - self.top
    }
    fn intersects(self, other: Self, limit: i32) -> bool {
        self.right.min(other.right) - self.left.max(other.left) > limit
            && self.bottom.min(other.bottom) - self.top.max(other.top) > limit
    }
    pub fn fit(self, desired: Point, w: i32, h: i32) -> Point {
        Point {
            x: desired.x.clamp(self.left, self.left.max(self.right - w)),
            y: desired.y.clamp(self.top, self.top.max(self.bottom - h)),
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_mask(style: usize) -> usize {
    style | MASK as usize
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_hidden(style: usize, flags: u32, alpha: u8) -> bool {
    style == lens_taskbar_mask(style) && flags & ALPHA != 0 && alpha == 0
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_needs_alpha(known: bool, flags: u32, alpha: u8) -> bool {
    !known || flags != ALPHA || alpha != 0
}

#[test]
fn hidden_mask_preserves_other_bits_and_clears_color_key() {
    let style = lens_taskbar_mask(0x1080);
    assert_eq!(style, 0x810a0);
    assert!(lens_taskbar_hidden(style, 3, 0));
    assert!(lens_taskbar_needs_alpha(true, 3, 0));
    assert!(!lens_taskbar_needs_alpha(true, 2, 0));
    assert!(!lens_taskbar_hidden(style, 1, 0));
    assert!(!lens_taskbar_hidden(style, 2, 1));
    assert!(!lens_taskbar_hidden(0x80000, 2, 0));
}

// A lost journal may be recaptured while our mask is still present. Preserve
// the identity, clear just the owned style bits and restore a visible original.
#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_recover_original(original: &mut Visibility) {
    original.extended_style &= !MASK;
    original.visible = true;
    original.color_key = 0;
    original.alpha = 255;
    original.layered_flags = 0;
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_restore_style(current: usize, original: &Visibility) -> usize {
    (current & !(MASK as usize)) | ((original.extended_style & MASK) as usize)
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_taskbar_restored(
    original: &Visibility,
    style: u32,
    key: u32,
    alpha: u8,
    flags: u32,
) -> bool {
    (style & MASK) == (original.extended_style & MASK)
        && (original.extended_style & LAYERED == 0
            || (flags == original.layered_flags
                && (flags & COLORKEY == 0 || key == original.color_key)
                && (flags & ALPHA == 0 || alpha == original.alpha)))
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_tray_hold(
    bar: Bounds,
    monitor: Bounds,
    cursor: Point,
    has_cursor: bool,
    opening: bool,
) -> bool {
    // Never intercept an intentional taskbar reveal by a user at that edge.
    let edge = has_cursor
        && monitor.contains(cursor)
        && if bar.width() > bar.height() {
            if bar.top < (monitor.top + monitor.bottom) / 2 {
                cursor.y < monitor.top + 2
            } else {
                cursor.y >= monitor.bottom - 2
            }
        } else if bar.left < (monitor.left + monitor.right) / 2 {
            cursor.x < monitor.left + 2
        } else {
            cursor.x >= monitor.right - 2
        };
    !edge && (opening || bar.intersects(monitor, 4))
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_tray_visible(bounds: Bounds, monitor: Bounds) -> bool {
    bounds.intersects(monitor, 8)
}

#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Anchor {
    pub point: Point,
    pub placement: i32,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_tray_anchor(icon: Bounds, dock: Bounds, edge: i32, gap: i32) -> Anchor {
    let mut point = Point {
        x: (icon.left + icon.right) / 2,
        y: (icon.top + icon.bottom) / 2,
    };
    let placement = match edge {
        1 => {
            point.y = dock.bottom + gap;
            1
        }
        2 => {
            point.x = dock.right + gap;
            3
        }
        3 => {
            point.x = dock.left - gap;
            2
        }
        _ => {
            point.y = dock.top - gap;
            0
        }
    };
    Anchor { point, placement }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_tray_position(
    anchor: Point,
    placement: i32,
    monitor: Bounds,
    w: i32,
    h: i32,
) -> Point {
    let x = match placement {
        2 => anchor.x - w,
        3 => anchor.x,
        _ => anchor.x - w / 2,
    };
    let y = match placement {
        0 => anchor.y - h,
        1 => anchor.y,
        _ => anchor.y - h / 2,
    };
    monitor.fit(Point { x, y }, w, h)
}

// Only the port can find, invoke or reposition Explorer's real popup. The
// worker first checks for an already-open overflow to avoid toggling it closed.
#[repr(C)]
pub struct Port {
    context: *mut c_void,
    visible: extern "C" fn(*mut c_void) -> bool,
    invoke: extern "C" fn(*mut c_void) -> bool,
    clock: extern "C" fn() -> u64,
    sleep: extern "C" fn(u32),
}
#[repr(i32)]
#[derive(Debug, PartialEq)]
pub enum Result {
    Ready,
    Unavailable,
    Unconfirmed,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_tray_request(port: &Port) -> Result {
    if (port.visible)(port.context) {
        return Result::Ready;
    }
    if !(port.invoke)(port.context) {
        return Result::Unavailable;
    }
    let deadline = (port.clock)().saturating_add(1200);
    while !(port.visible)(port.context) {
        if (port.clock)() >= deadline {
            return Result::Unconfirmed;
        }
        (port.sleep)(12);
    }
    Result::Ready
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCREEN: Bounds = Bounds {
        left: -1920,
        top: 0,
        right: 0,
        bottom: 1080,
    };
    #[test]
    fn autohide_never_unmasks_while_opening_except_intentional_reveal() {
        let tucked = Bounds {
            top: 1078,
            bottom: 1120,
            ..SCREEN
        };
        let exposed = Bounds {
            top: 1038,
            ..SCREEN
        };
        let away = Point { x: -600, y: 1000 };
        assert!(lens_tray_hold(tucked, SCREEN, away, true, true));
        assert!(!lens_tray_hold(tucked, SCREEN, away, true, false));
        assert!(lens_tray_hold(exposed, SCREEN, away, true, false));
        assert!(!lens_tray_hold(
            exposed,
            SCREEN,
            Point { x: -10, y: 1079 },
            true,
            true
        ));
        assert!(lens_tray_hold(
            exposed,
            SCREEN,
            Point { x: 10, y: 1079 },
            true,
            true
        ));
        let side = Bounds {
            right: -1880,
            ..SCREEN
        };
        assert!(!lens_tray_hold(
            side,
            SCREEN,
            Point { x: -1920, y: 100 },
            true,
            true
        ));
        assert!(lens_tray_hold(side, SCREEN, away, false, true));
        assert!(!lens_tray_visible(tucked, SCREEN));
        assert!(lens_tray_visible(exposed, SCREEN));
    }
    #[test]
    fn restore_preserves_unrelated_styles_and_rejects_wrong_layer_attributes() {
        let mut original = Visibility {
            extended_style: LAYERED | 0x80,
            color_key: 0x30201,
            alpha: 177,
            layered_flags: 3,
            visible: true,
            ..Default::default()
        };
        let style = lens_taskbar_restore_style((MASK | 0x1080) as usize, &original) as u32;
        assert_eq!(style, LAYERED | 0x1080);
        assert!(!lens_taskbar_restored(&original, style, 0x30201, 0, 3));
        assert!(!lens_taskbar_restored(&original, style, 0, 177, 3));
        assert!(!lens_taskbar_restored(&original, style, 0x30201, 177, 2));
        assert!(lens_taskbar_restored(&original, style, 0x30201, 177, 3));
        original.extended_style |= MASK;
        original.visible = false;
        lens_taskbar_recover_original(&mut original);
        assert_eq!(
            (original.extended_style, original.alpha, original.visible),
            (0x80, 255, true)
        );
    }
    #[test]
    fn overflow_request_reuses_existing_window_and_times_out() {
        use std::cell::Cell;
        thread_local! {static TIME:Cell<u64>=const{Cell::new(0)};}
        struct Fake {
            invoked: usize,
            ok: bool,
            ready: u64,
        }
        extern "C" fn clock() -> u64 {
            TIME.get()
        }
        extern "C" fn sleep(ms: u32) {
            TIME.set(clock() + u64::from(ms));
        }
        extern "C" fn visible(p: *mut c_void) -> bool {
            // SAFETY: p points to the live fixture below for the entire call.
            clock() >= unsafe { &*p.cast::<Fake>() }.ready
        }
        extern "C" fn invoke(p: *mut c_void) -> bool {
            // SAFETY: the fixture is accessed synchronously, one call at a time.
            let fake = unsafe { &mut *p.cast::<Fake>() };
            fake.invoked += 1;
            fake.ok
        }
        let mut fake = Fake {
            invoked: 0,
            ok: true,
            ready: 0,
        };
        let request = |fake: &mut Fake| {
            lens_tray_request(&Port {
                context: std::ptr::from_mut(fake).cast(),
                visible,
                invoke,
                clock,
                sleep,
            })
        };
        assert_eq!(request(&mut fake), Result::Ready);
        assert_eq!(fake.invoked, 0);
        fake.ready = 70;
        assert_eq!(request(&mut fake), Result::Ready);
        assert_eq!((fake.invoked, clock()), (1, 72));
        fake.ready = u64::MAX;
        assert_eq!(request(&mut fake), Result::Unconfirmed);
        assert_eq!(clock(), 1272);
        fake.ok = false;
        assert_eq!(request(&mut fake), Result::Unavailable);
        assert_eq!(clock(), 1272);
    }
}

mod icons;
