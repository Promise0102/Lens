//! Validate caller-owned V1..V9 headers without borrowing a V9 object from an
//! older client. The host still verifies HWNDs and owns all pointed-to memory.
use super::{material_motion::Frame, Bounds, Panel};
use core::mem::offset_of;

#[repr(C)]
#[derive(Default)]
pub struct Parameters {
    size: u32,
    owner: *mut (),
    frosted: u32,
    profile: u32,
    light: u32,
    pressed: u32,
    reduced: u32,
    contact: [f32; 2],
    panel_count: u32,
    panels: [Panel; 8],
    corner: f32,
    anchor: *mut (),
    bottom: u32,
    inner: f64,
    opacity_enabled: u32,
    opacity: f32,
    lens_override: u32,
    lens: Bounds,
    content_enabled: u32,
    content: Bounds,
    pixels: *const u32,
    width: u32,
    height: u32,
    generation: u32,
    timeline: *const Frame,
    count: u32,
    step: f32,
    start: i64,
    island: f32,
    shapes: *const f32,
    scope: u32,
}

const V1: usize = offset_of!(Parameters, corner);
const V2: usize = offset_of!(Parameters, anchor);
const V3: usize = offset_of!(Parameters, bottom);
const V4: usize = offset_of!(Parameters, inner);
const V5: usize = offset_of!(Parameters, opacity_enabled);
const V6: usize = offset_of!(Parameters, lens_override);
const V7: usize = offset_of!(Parameters, island);
const V8: usize = offset_of!(Parameters, scope);
const V9: usize = size_of::<Parameters>();
const _: () = assert!(
    V1 == 208
        && V2 == 216
        && V3 == 224
        && V4 == 232
        && V5 == 240
        && V6 == 248
        && V7 == 336
        && V8 == 352
        && V9 == 360
        && offset_of!(Parameters, pixels) == 288
        && offset_of!(Parameters, timeline) == 312
);

fn finite_rect(r: Bounds, minimum: f32) -> bool {
    r.x.is_finite()
        && r.y.is_finite()
        && r.width.is_finite()
        && r.height.is_finite()
        && r.width >= minimum
        && r.height >= minimum
}

/// # Safety
/// Non-null input must expose its size word and, for a recognized version,
/// that many readable bytes. Output must be a distinct writable V9 header.
/// No pointed-to pixels, keyframes or Windows handles are dereferenced here.
#[no_mangle]
pub unsafe extern "C" fn glass_parameters(
    input: *const Parameters,
    output: *mut Parameters,
) -> u32 {
    if input.is_null() || output.is_null() {
        return 0;
    }
    let size = unsafe { input.cast::<u32>().read_unaligned() } as usize;
    if !matches!(size, V1 | V2 | V3 | V4 | V5 | V6 | V7 | V8 | V9) {
        return 0;
    }

    // Zero-fill every missing extension before considering optional fields.
    // Read individual enabled fields, never form a reference to caller padding.
    unsafe {
        output.write_bytes(0, 1);
        core::ptr::copy_nonoverlapping(input.cast::<u8>(), output.cast::<u8>(), size);
        if size < V8 {
            (*output).island = 1.0;
        }
        if (*output).opacity_enabled == 0 {
            (*output).opacity = 1.0;
        }
        if (*output).owner.is_null()
            || (*output).profile > 6
            || (*output).panel_count > 8
            || !(*output).corner.is_finite()
            || (*output).corner < 0.0
            || (*output).bottom > 4096
            || !(0.0..=4096.0).contains(&(*output).inner)
            || !(0.0..=1.0).contains(&(*output).opacity)
            || !(0.0..=1.0).contains(&(*output).island)
        {
            return 0;
        }
        if (*output).lens_override != 0 {
            let rect = (*output).lens;
            if !finite_rect(rect, 1.0) || rect.width > 32768.0 || rect.height > 32768.0 {
                return 0;
            }
        }
        if (*output).content_enabled != 0
            && ((*output).pixels.is_null()
                || !(1..=8192).contains(&(*output).width)
                || !(1..=8192).contains(&(*output).height)
                || !finite_rect((*output).content, 0.0))
        {
            return 0;
        }
        if (*output).count != 0
            && ((*output).timeline.is_null()
                || (*output).count > 8192
                || !(0.5..=100.0).contains(&(*output).step))
        {
            return 0;
        }
    }
    1
}

#[repr(C)]
#[derive(Default)]
pub struct Previous {
    start: i64,
    count: usize,
    generation: u32,
    width: u32,
    height: u32,
}
#[repr(C)]
pub struct Changes {
    copy_pixels: u32,
    replace_frames: u32,
    anchored: u32,
}

/// # Safety
/// The input is the normalized output of glass_parameters. Optional fields
/// are read only while enabled. No pointers escape this call.
#[no_mangle]
pub unsafe extern "C" fn glass_changes(p: *const Parameters, old: Previous) -> Changes {
    unsafe {
        let timed = (*p).count != 0;
        Changes {
            copy_pixels: ((*p).content_enabled != 0
                && ((*p).generation != old.generation
                    || (*p).width != old.width
                    || (*p).height != old.height)) as u32,
            replace_frames: (timed && ((*p).start != old.start || (*p).count as usize != old.count))
                as u32,
            anchored: (timed && (*p).lens_override == 2) as u32,
        }
    }
}

const _: () = assert!(size_of::<Previous>() == 32 && size_of::<Changes>() == 12);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_headers_ignore_later_extensions() {
        let mut src = Parameters {
            owner: core::ptr::dangling_mut(),
            size: V1 as u32,
            corner: f32::NAN,
            bottom: u32::MAX,
            opacity_enabled: 1,
            opacity: -1.,
            island: 0.,
            scope: 37,
            ..Parameters::default()
        };
        let mut dst = Parameters::default();
        assert_eq!(unsafe { glass_parameters(&src, &mut dst) }, 1);
        assert_eq!(
            (dst.corner, dst.bottom, dst.opacity, dst.island, dst.scope),
            (0., 0, 1., 1., 0)
        );
        src.size = V2 as u32;
        assert_eq!(unsafe { glass_parameters(&src, &mut dst) }, 0);
        src.size = V7 as u32 - 1;
        assert_eq!(unsafe { glass_parameters(&src, &mut dst) }, 0);
    }
    #[test]
    fn updates_keep_live_animation_until_a_new_timeline_arrives() {
        let mut p = Parameters {
            owner: core::ptr::dangling_mut(),
            size: V9 as u32,
            lens_override: 2,
            lens: Bounds {
                width: 1.,
                height: 1.,
                ..Bounds::default()
            },
            count: 4,
            step: 0.5,
            start: 99,
            timeline: core::ptr::dangling(),
            ..Parameters::default()
        };
        let mut q = Parameters::default();
        assert_eq!(unsafe { glass_parameters(&p, &mut q) }, 1);
        let changes = unsafe {
            glass_changes(
                &q,
                Previous {
                    start: 99,
                    count: 4,
                    ..Previous::default()
                },
            )
        };
        assert_eq!(
            (
                changes.copy_pixels,
                changes.replace_frames,
                changes.anchored
            ),
            (0, 0, 1)
        );
        p.step = f32::NAN;
        assert_eq!(unsafe { glass_parameters(&p, &mut q) }, 0);
    }
}
