//! Render-worker policy for a single scene. The caller samples HWND and GPU
//! state and executes the returned operations without lending COM objects to Rust.
use super::{Pixels, Point, Rect, Style};

#[repr(C)]
#[derive(Default)]
pub struct Presentation {
    monitor: u64,
    generation: u64,
    next_check: u64,
    dock_retry: u64,
    output: u32, // 0 unprobed, 1 available, 2 unavailable
    timeouts: u32,
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
pub enum Probe {
    None,
    Check,
    Bind,
}

#[no_mangle]
pub extern "C" fn glass_probe(s: &Presentation, monitor: u64, generation: u64, now: u64) -> Probe {
    if s.output == 0 || monitor != s.monitor || generation != s.generation {
        Probe::Bind
    } else if now < s.next_check {
        Probe::None
    } else if s.output != 1 {
        Probe::Bind
    } else {
        Probe::Check
    }
}

// Record output checks and vblank failures on the same clock. A change in
// mode/monitor generation always bypasses the retry deadline.
#[no_mangle]
pub extern "C" fn glass_timing(
    s: &mut Presentation,
    monitor: u64,
    generation: u64,
    now: u64,
    available: u32,
    hertz: u32,
    previous: f64,
) -> f64 {
    s.monitor = monitor;
    s.generation = generation;
    s.output = if available != 0 { 1 } else { 2 };
    s.next_check = now.wrapping_add(if available != 0 { 1000 } else { 250 });
    let period = 1000.0 / if hertz > 1 { hertz as f64 } else { 60.0 };
    if available != 0 && (period - previous).abs() > 0.0001 {
        period
    } else {
        previous
    }
}

// Only a transient invalid call by an established Dock can be retried.
// Repeated errors go to the ordinary scene teardown path.
#[no_mangle]
pub extern "C" fn glass_retry_submit(
    s: &mut Presentation,
    now: u64,
    error: i32,
    dock: u32,
    ready: u32,
    stopped: u32,
) -> u32 {
    const INVALID_CALL: u32 = 0x887a0001;
    if error as u32 != INVALID_CALL || dock == 0 || ready == 0 || stopped != 0 || now < s.dock_retry
    {
        return 0;
    }
    s.dock_retry = now.wrapping_add(5000);
    1
}

#[repr(C)]
pub struct Demand {
    frames: u32,
    replacing: u32,
    presentable: u32,
    moving: u32,
    changed: u32,
    dirty: u32,
    revision: u32,
    rendered: u32,
    events: u32,
}
#[repr(C)]
pub struct Sleep {
    pub delay: u32,
    pub release_standby: u32,
    pub wait_for_scene: u32,
}
#[no_mangle]
pub extern "C" fn glass_demand(d: Demand) -> Sleep {
    let wait = d.replacing != 0 && d.presentable == 0;
    let idle = d.frames >= 2
        && d.moving == 0
        && d.changed == 0
        && d.dirty == 0
        && d.revision == d.rendered;
    Sleep {
        delay: if wait {
            16
        } else if !idle {
            0
        } else if d.events != 0 {
            250
        } else {
            64
        },
        release_standby: u32::from(d.replacing == 0 && d.moving == 0),
        wait_for_scene: wait as u32,
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
pub enum Slot {
    Render,
    End,
    Again,
    ReplacementTimeout,
    Recover,
    Failed,
}

#[no_mangle]
pub extern "C" fn glass_slot(
    s: &mut Presentation,
    wait: u32,
    owner: u32,
    active: u32,
    was_visible: u32,
    replacing: u32,
) -> Slot {
    if owner == 0 || (was_visible != 0 && active == 0) {
        return Slot::End;
    }
    match wait {
        0 => {
            s.timeouts = 0;
            Slot::Render
        }
        258 if replacing != 0 => Slot::ReplacementTimeout, // WAIT_TIMEOUT
        258 => {
            s.timeouts = if active != 0 {
                (s.timeouts + 1).min(3)
            } else {
                0
            };
            if s.timeouts >= 3 {
                Slot::Recover
            } else {
                Slot::Again
            }
        }
        _ => Slot::Failed,
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Layer {
    enabled: u32,
    width: u32,
    height: u32,
    revision: u32,
    view: u32,
    texture_width: u32,
    texture_height: u32,
    uploaded: u32,
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
pub enum Texture {
    Empty,
    Drop,
    Reuse,
    Upload,
    Allocate,
}

#[no_mangle]
pub extern "C" fn glass_layer(l: Layer) -> Texture {
    if l.enabled == 0 || l.width == 0 || l.height == 0 {
        return if l.view != 0 {
            Texture::Drop
        } else {
            Texture::Empty
        };
    }
    if l.view != 0 && l.uploaded == l.revision {
        return Texture::Reuse;
    }
    if l.view == 0 || l.texture_width != l.width || l.texture_height != l.height {
        Texture::Allocate
    } else {
        Texture::Upload
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
pub enum Shader {
    Liquid,
    Frost,
    Studio,
}
#[repr(C)]
pub struct Composite {
    shader: Shader,
    publish: u32,
    bounds: Rect,
    scissor: Rect,
    sample: Point,
}
#[no_mangle]
pub extern "C" fn glass_composite(
    style: Style,
    surface: Pixels,
    lens: Pixels,
    replacing: u32,
) -> Composite {
    let sample =
        |p: i32, w: i32, origin: i32, length: i32| (p - origin + w / 2).min(length - 1).max(0);
    Composite {
        shader: if style.studio != 0 {
            Shader::Studio
        } else if style.frost != 0 {
            Shader::Frost
        } else {
            Shader::Liquid
        },
        publish: (replacing == 0) as u32,
        bounds: Rect {
            left: surface.x,
            top: surface.y,
            right: surface.x + surface.width,
            bottom: surface.y + surface.height,
        },
        scissor: Rect {
            left: 0,
            top: 0,
            right: surface.width,
            bottom: surface.height,
        },
        sample: Point {
            x: sample(lens.x, lens.width, surface.x, surface.width),
            y: sample(lens.y, lens.height, surface.y, surface.height),
        },
    }
}

#[repr(C)]
pub struct Commit {
    submit: u32,
    opacity_effect: u32,
}
#[no_mangle]
pub extern "C" fn glass_commit(
    origin: Point,
    old: Point,
    opacity: f32,
    prior: f32,
    frames: u32,
    replacing: u32,
) -> Commit {
    Commit {
        submit: (replacing != 0
            || frames == 0
            || origin.x != old.x
            || origin.y != old.y
            || opacity != prior) as u32,
        opacity_effect: (opacity < 1.0) as u32,
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
pub enum Surface {
    Keep,
    Show,
    Hide,
}
#[no_mangle]
pub extern "C" fn glass_surface(
    stop: u32,
    ready: u32,
    visible: u32,
    iconic: u32,
    suppressed: u32,
    shown: u32,
) -> Surface {
    if stop == 0 && ready != 0 && visible != 0 && iconic == 0 && suppressed == 0 {
        Surface::Show
    } else if shown != 0 {
        Surface::Hide
    } else {
        Surface::Keep
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
pub enum Restart {
    Reopen,
    Retire,
    Permission,
    Retry,
}
#[repr(C)]
pub struct Recovery {
    mode: Restart,
    delay: u32,
    interval: u32,
}

#[no_mangle]
pub extern "C" fn glass_recovery(
    error: i32,
    persistent: u32,
    compatibility: u32,
    failed: u32,
) -> Recovery {
    // Missing services cannot recover by polling. Leave capability and consent
    // checks with Windows, including whether a prompt is permitted.
    let (mode, delay, interval) = if persistent != 0 {
        (Restart::Retire, 0, 0)
    } else if compatibility != 0 {
        (Restart::Permission, 0, 200)
    } else if failed != 0 || error < 0 {
        (Restart::Retry, 2000, 100)
    } else {
        (Restart::Reopen, 0, 0)
    };
    Recovery {
        mode,
        delay,
        interval,
    }
}

#[repr(u32)]
#[derive(Debug, PartialEq)]
pub enum Lease {
    Keep,
    Retire,
    Idle,
}
#[no_mangle]
pub extern "C" fn glass_lease(
    now: u64,
    last: u64,
    retry: u64,
    failed: u32,
    alone: u32,
    valid: u32,
) -> Lease {
    if alone == 0 {
        return Lease::Keep;
    }
    if valid == 0 {
        return Lease::Retire;
    }
    let age = now.wrapping_sub(last);
    if (failed != 0 && retry > now) || age <= 500 {
        Lease::Keep
    } else if failed != 0 || age > 60_000 {
        Lease::Retire
    } else {
        Lease::Idle
    }
}
#[no_mangle]
pub extern "C" fn glass_lease_excess(count: usize) -> usize {
    count.saturating_sub(4)
}

const _: () = assert!(
    size_of::<Presentation>() == 40
        && size_of::<Composite>() == 48
        && size_of::<Layer>() == 32
        && size_of::<Demand>() == 36
);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_and_frame_deadlines() {
        let mut s = Presentation::default();
        assert_eq!(glass_probe(&s, 1, 2, 5), Probe::Bind);
        assert_eq!(glass_timing(&mut s, 1, 2, 5, 1, 120, 0.), 1000. / 120.);
        assert_eq!(glass_probe(&s, 1, 2, 1004), Probe::None);
        assert_eq!(glass_probe(&s, 1, 2, 1005), Probe::Check);
        assert_eq!(glass_probe(&s, 1, 3, 6), Probe::Bind);
        assert_eq!(glass_timing(&mut s, 1, 2, 50, 0, 0, 10.), 10.);
        assert_eq!(glass_probe(&s, 1, 2, 299), Probe::None);
        assert_eq!(glass_probe(&s, 1, 2, 300), Probe::Bind);
        for expected in [Slot::Again, Slot::Again, Slot::Recover] {
            assert_eq!(glass_slot(&mut s, 258, 1, 1, 1, 0), expected);
        }
        assert_eq!(glass_slot(&mut s, 0, 1, 1, 1, 0), Slot::Render);
        assert_eq!(glass_slot(&mut s, 258, 1, 0, 0, 0), Slot::Again);
        assert_eq!(s.timeouts, 0);
        assert_eq!(
            glass_slot(&mut s, 258, 1, 1, 1, 1),
            Slot::ReplacementTimeout
        );
        assert_eq!(glass_slot(&mut s, 258, 1, 0, 1, 0), Slot::End);
    }
    #[test]
    fn retries_and_pruning_respect_failure_class_and_ownership() {
        let mut s = Presentation::default();
        let invalid = 0x887a0001u32 as i32;
        assert_eq!(glass_retry_submit(&mut s, 99, invalid, 0, 1, 0), 0);
        assert_eq!(glass_retry_submit(&mut s, 99, invalid, 1, 1, 0), 1);
        assert_eq!(glass_retry_submit(&mut s, 5098, invalid, 1, 1, 0), 0);
        assert_eq!(glass_retry_submit(&mut s, 5099, invalid, 1, 1, 0), 1);
        assert_eq!(glass_recovery(-1, 1, 1, 1).mode, Restart::Retire);
        assert_eq!(glass_recovery(-1, 0, 1, 1).mode, Restart::Permission);
        assert_eq!(glass_recovery(-1, 0, 0, 0).delay, 2000);
        assert_eq!(glass_recovery(0, 0, 0, 0).mode, Restart::Reopen);
        assert_eq!(glass_lease(1000, 0, 1001, 1, 1, 1), Lease::Keep);
        assert_eq!(glass_lease(1000, 0, 1000, 1, 1, 1), Lease::Retire);
        assert_eq!(glass_lease(60_000, 0, 0, 0, 1, 1), Lease::Idle);
        assert_eq!(glass_lease(60_001, 0, 0, 0, 1, 1), Lease::Retire);
        assert_eq!(glass_lease(60_001, 0, 0, 1, 0, 0), Lease::Keep);
        assert_eq!(glass_lease_excess(6), 2);
    }
    #[test]
    fn content_plan_and_screen_commit() {
        let mut l = Layer {
            enabled: 1,
            width: 200,
            height: 100,
            ..Default::default()
        };
        assert_eq!(glass_layer(Layer { ..l }), Texture::Allocate);
        l.view = 1;
        l.texture_width = 200;
        l.texture_height = 100;
        assert_eq!(glass_layer(Layer { ..l }), Texture::Reuse);
        l.revision = 1;
        assert_eq!(glass_layer(Layer { ..l }), Texture::Upload);
        l.enabled = 0;
        assert_eq!(glass_layer(l), Texture::Drop);
        let p = glass_composite(
            super::super::glass_style(0, 0.),
            Pixels {
                x: 80,
                y: -100,
                width: 300,
                height: 140,
            },
            Pixels {
                x: 20,
                y: -20,
                width: 30,
                height: 180,
            },
            1,
        );
        assert_eq!(p.shader, Shader::Studio);
        assert_eq!((p.sample.x, p.sample.y, p.publish), (0, 139, 0));
        assert_eq!(
            glass_commit(Point::default(), Point::default(), 1., 1., 1, 0).submit,
            0
        );
        assert_eq!(glass_surface(0, 1, 1, 0, 0, 1), Surface::Show);
        assert_eq!(glass_surface(0, 1, 1, 1, 0, 1), Surface::Hide);
    }
}
