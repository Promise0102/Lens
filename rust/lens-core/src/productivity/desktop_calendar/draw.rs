//! Commands are consumed inline. Text and snapshot slices are never retained.
pub(super) use super::super::text::Text as Span;
use super::*;
impl Span {
    pub(super) fn text(&self) -> &str {
        self.read().unwrap_or_default()
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Ink {
    pub rgb: u32,
    pub opacity: f32,
}
impl Ink {
    pub fn fade(self, f: f32) -> Self {
        Self {
            opacity: self.opacity * f,
            ..self
        }
    }
}
pub(super) const fn rgb(value: u32) -> Ink {
    Ink {
        rgb: value,
        opacity: 1.,
    }
}
pub(super) const WHITE: Ink = rgb(0xffffff);
pub(super) const HIT: Ink = Ink {
    rgb: 0,
    opacity: 1. / 255.,
};
pub(super) const FAINT: Ink = Ink {
    rgb: 0xb4c5c9,
    opacity: 0.14,
};
pub(super) const NORMAL: i32 = 400;
pub(super) const MEDIUM: i32 = 500;
pub(super) const SEMI: i32 = 600;
pub(super) const BOLD: i32 = 700;
pub(super) const LEFT: i32 = 0;
pub(super) const CENTER: i32 = 1;
pub(super) const TRIM: i32 = 2;
pub(super) const RIGHT: i32 = 4;
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Palette {
    pub w: f32,
    pub h: f32,
    pub material: i32,
    pub text: Ink,
    pub accent: Ink,
    pub panel: Ink,
    pub ready: bool,
}
// The raster adapters read these commands synchronously. 0/1/2 are
// rounded rectangles, ellipses and lines. 3/4 are clip/pop. 5/6/7 draw,
// measure and wrap text. 8..=12 are the form's fill, dash, hatch, arc
// and rectangle. For lines the last two coordinates hold the endpoint.
#[repr(C)]
#[derive(Default)]
pub struct Command {
    pub kind: i32,
    pub bounds: Rect,
    pub ink: Ink,
    pub size: f32,
    pub stroke: f32,
    pub weight: i32,
    pub flags: i32,
    pub(super) text: Span,
}
impl Command {
    pub fn label(&self) -> &str {
        self.text.text()
    }
}
#[repr(C)]
pub(super) struct Canvas {
    pub ctx: *mut c_void,
    pub send: extern "C" fn(*mut c_void, &Command) -> f32,
}
impl Canvas {
    pub fn command(&self, cmd: Command) -> f32 {
        (self.send)(self.ctx, &cmd)
    }
    pub fn shape(&self, kind: i32, bounds: Rect, ink: Ink, size: f32, stroke: f32) {
        self.command(Command {
            kind,
            bounds,
            ink,
            size,
            stroke,
            ..Default::default()
        });
    }
    pub fn round(&self, b: Rect, rad: f32, c: Ink) {
        self.border(b, rad, c, 0.);
    }
    pub fn border(&self, b: Rect, rad: f32, c: Ink, width: f32) {
        if b.visible() {
            self.shape(0, b, c, rad.max(0.), width)
        }
    }
    pub fn ellipse(&self, b: Rect, c: Ink, width: f32) {
        if b.visible() {
            self.shape(1, b, c, 0., width)
        }
    }
    pub fn line(&self, x: f32, y: f32, x2: f32, y2: f32, c: Ink, width: f32) {
        self.shape(2, r(x, y, x2, y2), c, 0., width)
    }
    pub fn clip(&self, b: Rect) {
        self.shape(3, b, WHITE, 0., 0.)
    }
    pub fn pop(&self) {
        self.shape(4, Rect::default(), WHITE, 0., 0.)
    }
    fn write(&self, mut cmd: Command, s: &str) -> f32 {
        cmd.text = Span::new(s);
        self.command(cmd)
    }
    pub fn text(&self, s: &str, bounds: Rect, size: f32, ink: Ink, weight: i32, flags: i32) {
        if bounds.visible() && !s.is_empty() {
            self.write(
                Command {
                    kind: 5,
                    bounds,
                    size,
                    ink,
                    weight,
                    flags,
                    ..Default::default()
                },
                s,
            );
        }
    }
    pub fn measure(&self, s: &str, size: f32, weight: i32) -> f32 {
        self.write(
            Command {
                kind: 6,
                size,
                weight,
                ..Default::default()
            },
            s,
        )
    }
    pub fn paragraph(&self, s: &str, bounds: Rect, size: f32, ink: Ink, flags: i32) -> f32 {
        self.write(
            Command {
                kind: 7,
                bounds,
                size,
                ink,
                flags,
                ..Default::default()
            },
            s,
        )
    }
    pub fn chevron(&self, b: Rect, next: bool, c: Ink, scale: f32) {
        let (x, y) = (b.cx(), b.cy());
        let d = if next { 3. } else { -3. } * scale;
        let stroke = 2.6 * scale.clamp(0.7, 1.25);
        self.line(x - d, y - 5. * scale, x + d, y, c, stroke);
        self.line(x + d, y, x - d, y + 5. * scale, c, stroke);
    }
}
const _: () = assert!(size_of::<Command>() == 64 && size_of::<Palette>() == 40);

// The callback and every borrowed text span live only for this draw pass.
pub(super) fn with_canvas<R, F: FnMut(&Command) -> f32>(
    emit: &mut F,
    render: impl FnOnce(&Canvas) -> R,
) -> R {
    extern "C" fn send<F: FnMut(&Command) -> f32>(ctx: *mut c_void, cmd: &Command) -> f32 {
        unsafe { (&mut *ctx.cast::<F>())(cmd) }
    }
    render(&Canvas {
        ctx: (emit as *mut F).cast(),
        send: send::<F>,
    })
}
