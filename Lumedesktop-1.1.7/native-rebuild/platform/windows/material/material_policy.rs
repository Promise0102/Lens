//! CPU side of the private LumeGlass renderer. The host owns all Windows resources.
//! See material_policy.h for the matching layouts and LumeGlass.NOTICE for credits.
#![no_std]

mod material_config;
mod material_layout;
mod material_motion;
mod material_present;
mod material_scene;
mod material_studio;
#[path = "../../../../../rust/lens-core/src/taskbar/studio_settings.rs"]
mod studio_settings;
use material_motion::Interaction;

// Use the same statically linked MSVC math functions as the original renderer.
extern "C" {
    fn ceilf(x: f32) -> f32;
    fn floorf(x: f32) -> f32;
    fn roundf(x: f32) -> f32;
    fn ceil(x: f64) -> f64;
}

fn up(x: f32) -> i32 {
    unsafe { ceilf(x) as i32 }
}
fn down(x: f32) -> i32 {
    unsafe { floorf(x) as i32 }
}
fn nearest(x: f32) -> i32 {
    unsafe { roundf(x) as i32 }
}
fn scale(dpi: u32) -> f32 {
    dpi as f32 / 96.0
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Pixels {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Bounds {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Panel {
    bounds: Bounds,
    radius: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Style {
    studio: u32,
    frost: u32,
    panel: u32,
    wide: u32,
}

#[no_mangle]
pub extern "C" fn glass_style(material: u32, inner: f32) -> Style {
    // Value 4 retains the old liquid shader. Annular windows have no shadow margin.
    let studio = matches!(material, 0 | 3);
    Style {
        studio: studio as u32,
        frost: matches!(material, 1 | 2) as u32,
        panel: (material == 2) as u32,
        wide: (studio && inner <= 0.0) as u32,
    }
}

#[no_mangle]
pub extern "C" fn glass_extent(reach: f32, dpi: u32) -> i32 {
    24.max(up(reach * dpi as f32 / 96.0) + 2)
}

#[repr(C)]
pub struct Draw {
    lens: Bounds,
    surface: Pixels,
    output: Rect,
    samples: Rect,
    extent: i32,
    dpi: u32,
    profile: u32,
    readability: u32,
    light: u32,
    corner: f32,
    inner: f32,
    island: f32,
    style: Style,
    tint: f32,
    blur: f32,
    brightness: f32,
}

#[repr(C)]
#[derive(Default)]
pub struct Uniforms {
    surface: [f32; 4],
    output: [f32; 4],
    lens: [f32; 4],
    effect: [f32; 4],
    samples: [f32; 4],
    interaction: [f32; 4],
    motion: [f32; 4],
    readability: [f32; 4],
    optical: [f32; 4],
}

#[repr(C)]
#[derive(Default)]
pub struct DrawPlan {
    uniforms: Uniforms,
    scissor: Rect,
    visible: u32,
    studio: u32,
    contour: u32,
}

const _: () = assert!(size_of::<Draw>() == 124 && size_of::<DrawPlan>() == 172);

#[no_mangle]
pub extern "C" fn glass_draw(d: &Draw, state: &Interaction, disc: Option<&Panel>) -> DrawPlan {
    let dpi = scale(d.dpi);
    let (mut x, mut y, mut w, mut h) = (d.lens.x, d.lens.y, d.lens.width, d.lens.height);
    let mut effect = [0.69, 0.18, 1.10, dpi];
    let frost = d.style.frost != 0;
    let overlay = disc.is_some();
    if let Some(p) = disc {
        x += p.bounds.x * dpi;
        y += p.bounds.y * dpi;
        w = p.bounds.width * dpi;
        h = p.bounds.height * dpi;
        if p.radius >= 0.0 {
            effect[2] = -(p.radius * dpi).max(0.001);
        }
    } else if frost {
        // Detached pickers keep the overlay tint. Whole widgets use a negative marker.
        effect[0] = if d.style.panel != 0 { 0.69 } else { -1.0 };
        effect[2] = -if d.corner > 0.0 { d.corner } else { 22.0 } * dpi;
    }

    let padding = if !overlay && d.style.wide != 0 {
        d.extent.max(34)
    } else {
        34
    };
    let s = d.surface;
    let o = d.output;
    let scissor = Rect {
        left: o.left.max(down(x) - padding) - s.x,
        top: o.top.max(down(y) - padding) - s.y,
        right: o.right.min(up(x + w) + padding) - s.x,
        bottom: o.bottom.min(up(y + h) + padding) - s.y,
    };
    if scissor.left >= scissor.right || scissor.top >= scissor.bottom {
        return DrawPlan::default();
    }

    let inner = if overlay { 0.0 } else { d.inner * dpi };
    let profile = if d.profile == 6 && (overlay || frost) {
        1
    } else {
        d.profile
    };
    // A negative shader marker keeps island geometry independent of Dock optics.
    let marker = if profile == 5 {
        -(1.0 + d.island)
    } else {
        profile as f32
    };
    let thickness = match profile {
        0 => 0.0,
        1 | 5 | 6 => 1.0,
        2 => 0.92,
        _ => 0.55,
    };
    let mut uniforms = Uniforms {
        surface: [s.x as f32, s.y as f32, s.width as f32, s.height as f32],
        output: [
            o.left as f32,
            o.top as f32,
            (o.right - o.left) as f32,
            (o.bottom - o.top) as f32,
        ],
        lens: [x, y, w, h],
        effect,
        samples: [
            d.samples.left as f32,
            d.samples.top as f32,
            (d.samples.right - 1) as f32,
            (d.samples.bottom - 1) as f32,
        ],
        optical: [inner, marker, thickness, d.corner * dpi],
        ..Uniforms::default()
    };
    if !overlay && !frost {
        uniforms.interaction = state.contact();
        uniforms.motion = state.motion();
        uniforms.readability = [d.readability as f32, d.light as f32, 0.0, 0.0];
    } else if frost && d.style.panel == 0 {
        uniforms.motion = [d.tint / 100.0, d.blur / 100.0, d.brightness / 100.0, 1.0];
    }
    let studio = !overlay && d.style.studio != 0;
    DrawPlan {
        uniforms,
        scissor,
        visible: 1,
        studio: studio as u32,
        contour: (studio && profile != 5 && inner <= 0.0) as u32,
    }
}

#[repr(C)]
pub struct Content {
    viewport: Bounds,
    alpha: f32,
    visible: u32,
}

#[no_mangle]
pub extern "C" fn glass_content(
    lens: Bounds,
    content: Bounds,
    dpi: u32,
    render: Point,
    opacity: f32,
    net: f32,
) -> Content {
    let scale = scale(dpi);
    let viewport = Bounds {
        x: lens.x + content.x * scale - render.x as f32,
        y: lens.y + content.y * scale - render.y as f32,
        width: content.width * scale,
        height: content.height * scale,
    };
    // The composition visual already multiplies the entire frame by its opacity.
    let alpha = if opacity > 0.001 {
        (net / opacity).min(1.0)
    } else {
        0.0
    };
    let visible = alpha > 0.0 && viewport.width >= 1.0 && viewport.height >= 1.0;
    Content {
        viewport,
        alpha,
        visible: visible as u32,
    }
}

#[test]
fn opacity_is_net_and_zero_size_content_is_hidden() {
    let lens = Bounds {
        x: -30.5,
        y: 1.25,
        ..Bounds::default()
    };
    let b = Bounds {
        x: 2.0,
        y: 4.0,
        width: 100.0,
        height: 80.0,
    };
    let place =
        |content, opacity| glass_content(lens, content, 144, Point { x: -40, y: 0 }, opacity, 0.25);
    let plan = place(b, 0.5);
    assert_eq!(
        (plan.viewport.x, plan.viewport.y, plan.alpha),
        (12.5, 7.25, 0.5)
    );
    assert_eq!(place(b, 0.2).alpha, 1.0);
    assert_eq!(place(b, 0.001).visible, 0);
    assert_eq!(place(Bounds::default(), 1.0).visible, 0);
}

#[test]
fn overlay_preserves_frost_profile_and_disables_motion() {
    let state = Interaction::default();
    let bounds = Rect {
        left: -500,
        top: 0,
        right: 500,
        bottom: 1000,
    };
    let mut d = Draw {
        lens: Bounds {
            x: -60.5,
            y: 23.5,
            width: 120.0,
            height: 60.0,
        },
        surface: Pixels {
            x: -180,
            y: 0,
            width: 400,
            height: 320,
        },
        output: bounds,
        samples: bounds,
        extent: 90,
        dpi: 144,
        profile: 6,
        readability: 1,
        light: 1,
        corner: 0.0,
        inner: 0.0,
        island: 0.5,
        style: glass_style(0, 0.0),
        tint: 70.0,
        blur: 60.0,
        brightness: 50.0,
    };
    let main = glass_draw(&d, &state, None);
    assert_eq!(
        (
            main.scissor.left,
            main.scissor.top,
            main.scissor.right,
            main.scissor.bottom
        ),
        (29, 0, 330, 174)
    );
    assert_eq!((main.studio, main.contour), (1, 1));
    assert_eq!(main.uniforms.optical, [0.0, 6.0, 1.0, 0.0]);
    let overlay = glass_draw(&d, &state, Some(&Panel::default()));
    assert_eq!(overlay.uniforms.effect[2], -0.001);
    assert_eq!(overlay.uniforms.motion, [0.0; 4]);
    assert_eq!(overlay.uniforms.optical[1], 1.0);
    d.profile = 5;
    assert_eq!(glass_draw(&d, &state, None).contour, 0);
    d.style = glass_style(1, 0.0);
    let frost = glass_draw(&d, &state, None);
    assert_eq!(frost.uniforms.motion, [0.7, 0.6, 0.5, 1.0]);
    assert_eq!(frost.uniforms.effect, [-1.0, 0.18, -33.0, 1.5]);
    assert_eq!(frost.uniforms.optical[1], -1.5);
}
