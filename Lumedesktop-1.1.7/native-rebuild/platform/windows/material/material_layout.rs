//! Layout is in virtual desktop pixels except for API keyframes (DIP) and
//! local scissor / window regions. Preserve sub-pixel origins for composition.
use super::{down, material_motion::Timeline, nearest, scale, up, Bounds, Pixels, Point, Rect};

impl Pixels {
    fn rect(self) -> Rect {
        Rect {
            left: self.x,
            top: self.y,
            right: self.x + self.width,
            bottom: self.y + self.height,
        }
    }
}

impl Rect {
    fn width(self) -> i32 {
        self.right - self.left
    }
    fn height(self) -> i32 {
        self.bottom - self.top
    }
    pub(super) fn empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }
    fn covers(self, r: Self) -> bool {
        self.left <= r.left && self.top <= r.top && self.right >= r.right && self.bottom >= r.bottom
    }
    fn include(&mut self, r: Self) {
        if r.empty() {
            return;
        }
        if self.empty() {
            *self = r;
            return;
        }
        self.left = self.left.min(r.left);
        self.top = self.top.min(r.top);
        self.right = self.right.max(r.right);
        self.bottom = self.bottom.max(r.bottom);
    }
    pub(super) fn grow(self, x: i32, y: i32) -> Self {
        Self {
            left: self.left - x,
            top: self.top - y,
            right: self.right + x,
            bottom: self.bottom + y,
        }
    }
    pub(super) fn clip(self, r: Self) -> Self {
        Self {
            left: self.left.max(r.left),
            top: self.top.max(r.top),
            right: self.right.min(r.right),
            bottom: self.bottom.min(r.bottom),
        }
    }
    fn relative(self, x: i32, y: i32) -> Self {
        Self {
            left: self.left - x,
            top: self.top - y,
            right: self.right - x,
            bottom: self.bottom - y,
        }
    }
}

#[repr(C)]
pub struct Placement {
    lens: Pixels,
    stage: Pixels,
    precise: Bounds,
}

#[no_mangle]
pub extern "C" fn glass_place(
    client: Rect,
    origin: Point,
    dpi: u32,
    inset: i32,
    lens: Option<&Bounds>,
    anchored: u32,
    anchor: Point,
    stage: Rect,
) -> Placement {
    let Some(b) = lens else {
        // Equivalent to MulDiv for the validated nonnegative inset in DIP.
        let inset = ((inset as i64 * dpi as i64 + 48) / 96) as i32;
        let lens = Pixels {
            x: origin.x,
            y: origin.y,
            width: client.width().max(1),
            height: (client.height() - inset).max(1),
        };
        return Placement {
            lens,
            stage: Pixels::default(),
            precise: Bounds::default(),
        };
    };
    // A timeline handed over with lensOverride 2 keeps its original owner origin.
    let (origin, stage) = if anchored != 0 {
        (
            anchor,
            Pixels {
                x: stage.left,
                y: stage.top,
                width: stage.width(),
                height: stage.height(),
            },
        )
    } else {
        (
            origin,
            Pixels {
                x: origin.x,
                y: origin.y,
                width: client.width(),
                height: client.height(),
            },
        )
    };
    let s = scale(dpi);
    let lens = Pixels {
        x: origin.x + nearest(b.x * s),
        y: origin.y + nearest(b.y * s),
        width: nearest(b.width * s).max(1),
        height: nearest(b.height * s).max(1),
    };
    let precise = Bounds {
        x: origin.x as f32 + b.x * s,
        y: origin.y as f32 + b.y * s,
        width: (b.width * s).max(1.0),
        height: (b.height * s).max(1.0),
    };
    Placement {
        lens,
        stage,
        precise,
    }
}

#[no_mangle]
pub extern "C" fn glass_anchor(timeline: Timeline, origin: Point, dpi: u32) -> Rect {
    let (mut l, mut t, mut r, mut b) = (1e9_f32, 1e9_f32, -1e9_f32, -1e9_f32);
    for frame in timeline.frames() {
        let p = frame.lens;
        l = l.min(p.x);
        t = t.min(p.y);
        r = r.max(p.x + p.width);
        b = b.max(p.y + p.height);
    }
    let s = scale(dpi);
    Rect {
        left: origin.x + down(l * s),
        top: origin.y + down(t * s),
        right: origin.x + up(r * s),
        bottom: origin.y + up(b * s),
    }
}

#[no_mangle]
pub extern "C" fn glass_dock(icons: Rect, lens: Pixels, vertical: u32) -> Rect {
    if vertical != 0 {
        Rect {
            left: lens.x,
            right: lens.x + lens.width,
            ..icons
        }
    } else {
        Rect {
            top: lens.y,
            bottom: lens.y + lens.height,
            ..icons
        }
    }
}

#[repr(C)]
pub struct Canvas {
    lens: Pixels,
    stage: Pixels,
    dock: Rect,
    desktop: Rect,
    monitor: Rect,
    extent: i32,
    origin: Point,
    dpi: u32,
    precise: Bounds,
}

#[no_mangle]
pub extern "C" fn glass_canvas(
    c: &Canvas,
    timeline: Timeline,
    content: Option<&Bounds>,
    existing: Option<&Rect>,
) -> Rect {
    let mut body = c.lens.rect();
    body.include(c.stage.rect());
    body.include(c.dock);
    let s = scale(c.dpi);
    let rectangle = |b: Bounds| Rect {
        left: c.origin.x + down(b.x * s),
        top: c.origin.y + down(b.y * s),
        right: c.origin.x + up((b.x + b.width) * s),
        bottom: c.origin.y + up((b.y + b.height) * s),
    };
    // Reserve the entire trajectory before the first frame. The content layer
    // can extend past its owner, including onto a neighbouring monitor.
    for frame in timeline.frames() {
        body.include(rectangle(frame.lens));
        if content.is_some() {
            body.include(rectangle(Bounds {
                x: frame.lens.x + frame.content.x,
                y: frame.lens.y + frame.content.y,
                ..frame.content
            }));
        }
    }
    if let Some(b) = content {
        body.include(Rect {
            left: down(c.precise.x + b.x * s),
            top: down(c.precise.y + b.y * s),
            right: up(c.precise.x + (b.x + b.width) * s),
            bottom: up(c.precise.y + (b.y + b.height) * s),
        });
    }
    let desktop = c.desktop;
    let exact = body.grow(c.extent, c.extent);
    let envelope = exact.grow(40, 40);
    let mut clipped = envelope.clip(desktop);
    if clipped.empty() {
        return Rect {
            right: desktop.left + 1,
            bottom: desktop.top + 1,
            ..desktop
        };
    }
    let visible = exact.clip(desktop);
    // Padding alone must not promote a widget to a fullscreen surface.
    if clipped.covers(c.monitor) && !exact.covers(c.monitor) && !visible.empty() {
        clipped = visible;
    }
    // Reusing a clipped canvas at the desktop edge keeps the previous frame
    // in place while the lens moves within its padded bounds.
    if let Some(&old) = existing {
        let fits =
            |have: i32, now: i32, full: i32, edge: bool| have == now || (edge && have <= full);
        if !old.covers(c.monitor)
            && fits(
                old.width(),
                clipped.width(),
                envelope.width(),
                old.left == desktop.left || old.right == desktop.right,
            )
            && fits(
                old.height(),
                clipped.height(),
                envelope.height(),
                old.top == desktop.top || old.bottom == desktop.bottom,
            )
            && !visible.empty()
            && old.covers(visible)
        {
            return old;
        }
    }
    clipped
}

#[repr(C)]
pub struct Tracking {
    region: Rect,
    moved: u32,
    fixed: u32,
}

#[no_mangle]
pub extern "C" fn glass_track(
    lens: Pixels,
    desktop: Rect,
    extent: i32,
    previous: Rect,
    stage_width: i32,
    inner: f32,
    moved: u32,
    dock: u32,
) -> Tracking {
    let region = lens
        .rect()
        .grow(extent, extent)
        .relative(desktop.left, desktop.top);
    let translated =
        !previous.empty() && (region.left != previous.left || region.top != previous.top);
    let keep = stage_width == 0 && inner <= 0.0 && (moved != 0 || translated);
    Tracking {
        region,
        moved: keep as u32,
        fixed: (dock != 0 || keep) as u32,
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Region {
    target: Rect,
    outer: Rect,
    hole: Rect,
    publish: u32,
    annular: u32,
}

#[no_mangle]
pub extern "C" fn glass_region(
    local: Rect,
    published: Rect,
    replacing: u32,
    changed: u32,
    presented: u32,
    settled: u32,
    dock: u32,
    vertical: u32,
    inner: f32,
    dpi: u32,
    lens: Pixels,
) -> Region {
    let mut plan = Region {
        target: local,
        ..Region::default()
    };
    if inner > 0.0 {
        let edge = nearest(8.0 * scale(dpi));
        let hole = nearest(inner * scale(dpi));
        let x = lens.x + lens.width / 2;
        let y = lens.y + lens.height / 2;
        plan.outer = lens.rect().grow(-edge, -edge);
        plan.hole = Rect {
            left: x - hole,
            top: y - hole,
            right: x + hole,
            bottom: y + hole,
        };
        plan.annular = 1;
        plan.publish = (replacing != 0 || changed != 0) as u32;
    } else if replacing != 0 {
        plan.publish = 1;
    } else if changed != 0 && presented != 0 && !published.empty() {
        // Grow while moving. Only the Dock's long axis needs headroom.
        let mut grown = published;
        grown.include(local);
        if grown != published {
            grown = grown.grow(local.width() / 8, local.height() / 8);
            plan.target = if dock == 0 {
                grown
            } else {
                glass_dock(
                    grown,
                    Pixels {
                        x: local.left,
                        y: local.top,
                        width: local.width(),
                        height: local.height(),
                    },
                    vertical,
                )
            };
            plan.publish = 1;
        }
    } else {
        plan.publish = (changed != 0 || settled != 0) as u32;
    }
    plan
}

#[repr(C)]
pub struct Size {
    width: i32,
    height: i32,
}

#[repr(C)]
pub struct Layout {
    lens: Pixels,
    stage: Pixels,
    desktop: Rect,
    canvas: Rect,
    region: Rect,
    buffer: Size,
    extent: i32,
    dock: u32,
    fixed: u32,
    moving: u32,
}

#[repr(C)]
pub struct Render {
    size: Size,
    origin: Point,
    visual: Point,
}

const _: () = assert!(size_of::<Canvas>() == 112 && size_of::<Layout>() == 104);

fn aligned(x: i32) -> i32 {
    ((x + 63) / 64) * 64
}

#[no_mangle]
pub extern "C" fn glass_buffers(
    lens: Pixels,
    canvas: Rect,
    extent: i32,
    dock: u32,
    fixed: u32,
) -> Size {
    let size = |length: i32, span: i32| {
        let body = if dock != 0 { 0 } else { length };
        aligned((body + 2 * extent).max(if fixed != 0 { span } else { 0 }))
    };
    Size {
        width: size(lens.width, canvas.width()),
        height: size(lens.height, canvas.height()),
    }
}

#[no_mangle]
pub extern "C" fn glass_render(l: &Layout) -> Render {
    let exact = glass_buffers(l.lens, l.canvas, l.extent, l.dock, l.fixed);
    let size = |exact: i32, lens: i32, stage: i32, current: i32, limit: i32| {
        let buffered = |length: i32| aligned((length + 2 * l.extent).max(0));
        if l.dock != 0 {
            return exact;
        }
        if l.stage.width != 0 {
            return current.max(buffered(stage + stage / 5));
        }
        if l.moving == 0 {
            return exact;
        }
        if exact > current {
            exact.max(buffered(lens + lens / 4)).min(buffered(limit))
        } else {
            current
        }
    };
    let width = size(
        exact.width,
        l.lens.width,
        l.stage.width,
        l.buffer.width,
        l.desktop.width(),
    );
    let height = size(
        exact.height,
        l.lens.height,
        l.stage.height,
        l.buffer.height,
        l.desktop.height(),
    );
    // Keep presentation and composition offsets stable across the whole stage.
    let mut origin = Point {
        x: l.region.left + l.desktop.left,
        y: l.region.top + l.desktop.top,
    };
    if l.fixed != 0 {
        origin = Point {
            x: l.canvas.left,
            y: l.canvas.top,
        };
    } else if l.stage.width != 0 {
        let stage = Pixels {
            x: l.stage.x - (width - l.stage.width) / 2,
            y: l.stage.y - (height - l.stage.height) / 2,
            width,
            height,
        };
        if stage
            .rect()
            .relative(l.desktop.left, l.desktop.top)
            .covers(l.region)
        {
            origin = Point {
                x: stage.x,
                y: stage.y,
            };
        }
    }
    let visual = Point {
        x: origin.x - l.canvas.left,
        y: origin.y - l.canvas.top,
    };
    Render {
        size: Size { width, height },
        origin,
        visual,
    }
}

#[repr(C)]
pub struct Scene {
    region: Rect,
    scale: i32,
}

#[no_mangle]
pub extern "C" fn glass_scene(
    lens: Pixels,
    dpi: u32,
    extent: i32,
    wide: u32,
    profile: u32,
    anchor: Option<&Rect>,
    client: Option<&Pixels>,
) -> Scene {
    let s = scale(dpi);
    let reflection = |p: Pixels| {
        let zoom = (p.width as f32 / (340.0 * s))
            .min(p.height as f32 / (360.0 * s))
            .max(1.0);
        up(32.0 * s * zoom) + 1
    };
    let margin = reflection(lens).max(if wide != 0 { extent + 2 } else { 0 });
    let mut region = lens.rect().grow(margin, margin);
    if let Some(stage) = anchor {
        region.include(stage.grow(margin, margin));
    } else if let Some(c) = client {
        let pad = reflection(*c);
        region.include(c.rect().grow(c.width / 10 + pad, c.height / 10 + pad));
    }
    Scene {
        region,
        scale: if profile == 4 { 4 } else { 1 },
    }
}

#[repr(C)]
pub struct Texture {
    size: Size,
    scissor: Rect,
}

#[no_mangle]
pub extern "C" fn glass_texture(lens: Rect) -> Texture {
    let size = Size {
        width: aligned(lens.width()),
        height: aligned(lens.height()),
    };
    let scissor = Rect {
        left: 0,
        top: 0,
        right: lens.width().min(size.width),
        bottom: lens.height().min(size.height),
    };
    Texture { size, scissor }
}

#[no_mangle]
pub extern "C" fn glass_presentation(
    texture: Pixels,
    lens: Rect,
    previous: Rect,
    pending: u32,
) -> Rect {
    if pending == 0 || previous.empty() {
        return texture.rect();
    }
    // Retain and scale the old scene during fast resizes until capture catches up.
    let stretch = |length: i32, now: i32, old: i32| {
        let factor = now as f64 / old as f64;
        unsafe { super::ceil(length as f64 * factor) as i32 }
    };
    Rect {
        right: lens.left + stretch(texture.width, lens.width(), previous.width()),
        bottom: lens.top + stretch(texture.height, lens.height(), previous.height()),
        ..lens
    }
}

#[no_mangle]
pub extern "C" fn glass_viewport(bounds: Rect, origin: Point) -> Bounds {
    Bounds {
        x: (bounds.left - origin.x) as f32,
        y: (bounds.top - origin.y) as f32,
        width: bounds.width() as f32,
        height: bounds.height() as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchored_lens_rounds_relative_offsets_before_adding_origin() {
        let stage = Rect {
            left: -300,
            top: 4,
            right: 0,
            bottom: 204,
        };
        let lens = Bounds {
            x: 0.5,
            y: -0.5,
            width: 34.5,
            height: 65.25,
        };
        let p = glass_place(
            Rect::default(),
            Point::default(),
            96,
            0,
            Some(&lens),
            1,
            Point { x: -270, y: 20 },
            stage,
        );
        assert_eq!(
            (p.lens.x, p.lens.y, p.lens.width, p.lens.height),
            (-269, 19, 35, 65)
        );
        assert_eq!((p.precise.x, p.precise.y), (-269.5, 19.5));
        assert!(p.stage.rect() == stage);
    }

    #[test]
    fn desktop_edge_reuses_canvas_and_padding_does_not_force_fullscreen() {
        let desktop = Rect {
            left: -1000,
            top: 0,
            right: 0,
            bottom: 800,
        };
        let mut c = Canvas {
            lens: Pixels {
                x: -960,
                y: 40,
                width: 920,
                height: 720,
            },
            stage: Pixels::default(),
            dock: Rect::default(),
            desktop,
            monitor: desktop,
            extent: 24,
            origin: Point::default(),
            dpi: 96,
            precise: Bounds::default(),
        };
        let empty = || Timeline::empty();
        let exact = glass_canvas(&c, empty(), None, None);
        assert!(exact == c.lens.rect().grow(24, 24));
        c.lens = Pixels {
            x: -990,
            y: 120,
            width: 160,
            height: 80,
        };
        let first = glass_canvas(&c, empty(), None, None);
        c.lens.x += 8;
        assert!(glass_canvas(&c, empty(), None, Some(&first)) == first);
        c.lens.x = 600;
        let outside = glass_canvas(&c, empty(), None, None);
        assert_eq!(
            (outside.left, outside.top, outside.width(), outside.height()),
            (-1000, 0, 1, 1)
        );
    }

    #[test]
    fn dock_region_only_grows_along_its_axis() {
        let r = Rect {
            left: 10,
            top: 10,
            right: 210,
            bottom: 130,
        };
        let old = Rect {
            left: 25,
            top: 15,
            right: 175,
            bottom: 95,
        };
        let mask = glass_region(r, old, 0, 1, 1, 0, 1, 1, 0.0, 96, Pixels::default());
        assert_eq!(
            (
                mask.publish,
                mask.target.left,
                mask.target.right,
                mask.target.top,
                mask.target.bottom
            ),
            (1, 10, 210, -5, 145)
        );
        assert_eq!(
            glass_region(r, mask.target, 0, 1, 1, 0, 1, 1, 0.0, 96, Pixels::default()).publish,
            0
        );
        assert_eq!(
            glass_region(r, mask.target, 0, 0, 1, 1, 1, 1, 0.0, 96, Pixels::default()).publish,
            1
        );
    }

    #[test]
    fn moving_buffers_keep_headroom_and_fixed_stage_is_centered() {
        let mut l = Layout {
            lens: Pixels {
                x: -220,
                y: 250,
                width: 200,
                height: 100,
            },
            stage: Pixels::default(),
            desktop: Rect {
                left: -1280,
                top: 0,
                right: 1280,
                bottom: 1200,
            },
            canvas: Rect {
                left: -300,
                top: 180,
                right: 80,
                bottom: 480,
            },
            region: Rect {
                left: 1036,
                top: 226,
                right: 1284,
                bottom: 374,
            },
            buffer: Size {
                width: 128,
                height: 192,
            },
            extent: 24,
            dock: 0,
            fixed: 0,
            moving: 1,
        };
        assert_eq!(glass_render(&l).size.width, 320);
        l.moving = 0;
        assert_eq!(glass_render(&l).size.width, 256);
        l.stage = Pixels {
            x: -240,
            y: 230,
            width: 240,
            height: 140,
        };
        let p = glass_render(&l);
        assert_eq!(
            (p.origin.x, p.origin.y, p.size.width, p.size.height),
            (-312, 172, 384, 256)
        );
        l.fixed = 1;
        assert_eq!(glass_render(&l).visual.x, 0);
    }

    #[test]
    fn scene_reserves_shadow_and_tracks_retained_texture() {
        let lens = Pixels {
            x: -300,
            y: 100,
            width: 220,
            height: 110,
        };
        let scene = glass_scene(lens, 96, 90, 1, 4, None, None);
        assert_eq!(
            (scene.region.left, scene.region.bottom, scene.scale),
            (-392, 302, 4)
        );
        let texture = glass_texture(scene.region);
        assert_eq!((texture.size.width, texture.size.height), (448, 320));
        let doubled = Rect {
            left: -80,
            top: 0,
            right: 360,
            bottom: 220,
        };
        let scaled = glass_presentation(lens, doubled, lens.rect(), 1);
        assert!(scaled == doubled);
    }
}
