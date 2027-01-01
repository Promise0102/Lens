//! Keep the last presented bitmap across occlusion. Split widgets publish
//! content into a click-through companion and update a stable hit mask only
//! when the layout changes.
use super::super::shapes::{lens_canvas_line as line, lens_canvas_rounded as fill};
use super::*;

#[repr(C)]
pub(super) struct Glass {
    scope: u32,
    frosted: u32,
    optical: u32,
    pressed: u32,
    reduced: u32,
    x: f32,
    y: f32,
    radius: f32,
    bottom_inset: u32,
    opacity: f32,
    override_lens: u32,
    lens: Rect,
}
const _: () = assert!(size_of::<Glass>() == 60);

fn transfer(canvas: &mut Canvas, slot: &RefCell<Option<Rc<Dib>>>) -> bool {
    let (mut width, mut height) = (0, 0);
    if !lens_canvas_end(canvas, &mut width, &mut height) {
        return false;
    }
    let mut image = slot.borrow_mut();
    if !image.as_ref().is_some_and(|d| {
        Rc::strong_count(d) == 1 && d.size.cx == width as i32 && d.size.cy == height as i32
    }) {
        *image = Dib::new(width as i32, height as i32).map(Rc::new);
    }
    let Some(dib) = image.as_ref() else {
        return false;
    };
    if unsafe {
        lens_canvas_read(
            canvas,
            dib.pixels.cast(),
            width as usize * height as usize * 4,
        )
    } {
        true
    } else {
        *image = None;
        false
    }
}

use super::motion::animations;

fn get_contact(pt: POINT, width: f32, height: f32, dpi: u32, pressed: bool) -> (f32, f32) {
    let x = pt.x as f32 * 96. / dpi as f32;
    let y = pt.y as f32 * 96. / dpi as f32;
    if !pressed && (x < 0. || y < 0. || x >= width || y >= height) {
        return (-0.62, -0.85);
    }
    (
        (x / width.max(1.) * 2. - 1.).clamp(-1., 1.),
        (y / height.max(1.) * 2. - 1.).clamp(-1., 1.),
    )
}
extern "C" fn append_hit(ctx: Context, rect: Rect) {
    let canvas = unsafe { &mut *ctx.cast::<Canvas>() };
    fill(canvas, rect, 0., 0xffffff, 1. / 255.);
}

impl Widget {
    pub(super) fn size(&self) -> (f32, f32) {
        let mut r = RECT::default();
        unsafe {
            GetClientRect(self.window.get(), &mut r);
        }
        let dpi = self.dpi.get() as f32;
        (r.right as f32 * 96. / dpi, r.bottom as f32 * 96. / dpi)
    }
    fn radius(&self, w: f32, h: f32) -> f32 {
        (self.h.radius)(self.h.data, self.scope.get(), w, h).clamp(0., 0.5 * w.min(h).max(0.))
    }
    fn reveal(&self, w: f32, h: f32) -> Option<Rect> {
        let mut rect = Rect {
            x: 0.,
            y: 0.,
            width: w,
            height: h,
        };
        let read = self.h.reveal?;
        (self.live() && read(self.h.data, w, h, &mut rect)).then_some(rect)
    }
    fn inset(&self, w: f32, h: f32) -> u32 {
        self.h
            .bottom_inset
            .filter(|_| self.live())
            .map_or(0, |read| read(self.h.data, w, h))
    }
    pub(super) fn animating(&self) -> bool {
        motion::animating(&self.motion)
    }
    pub(super) fn finish_animation(&self) {
        motion::finish_animation(self.window.get(), &self.motion)
    }
    pub(super) fn animate(&self, item: i32, enter: bool) {
        motion::animate(self.window.get(), &self.motion, item, enter)
    }
    pub(super) fn tick(&self) {
        if !self.live() {
            return;
        }
        if !self.content_visible() {
            self.finish_animation();
            self.pending.set(true);
            return;
        }
        let repaint = motion::tick(self.window.get(), &self.motion);
        if repaint {
            self.paint();
        } else {
            self.present();
        }
    }
    pub(super) fn update_material(&self) {
        if !self.live() || self.render_paused() {
            return;
        }
        let owner = self.window.get();
        let p = self.prefs.get();
        if p.acrylic || p.solid || p.transparent || !self.h.glass {
            if (self.h.material_state)(self.h.data) != 0 {
                (self.h.material)(self.h.data, owner, null(), 0., 0.)
            }
            return;
        }
        let (w, h) = self.size();
        let radius = self.radius(w, h);
        let reveal = self.reveal(w, h);
        let bottom_inset = self.inset(w, h).min((h - 1.).max(0.) as u32);
        if !self.current(owner) {
            return;
        }
        let mut pt = POINT::default();
        unsafe {
            GetCursorPos(&mut pt);
            ScreenToClient(owner, &mut pt);
        }
        let pressed = self.pressed.get();
        let (x, y) = get_contact(pt, w, h, self.dpi.get(), pressed);
        let args = Glass {
            scope: self.scope.get(),
            frosted: p.frosted as _,
            optical: if p.frosted { 1 } else { 6 },
            pressed: pressed as _,
            reduced: (!animations(true)) as _,
            x,
            y,
            radius,
            bottom_inset,
            opacity: widgets::lens_surface_opacity(&self.motion.get()) as f32 / 255.,
            override_lens: reveal.is_some() as _,
            lens: reveal.unwrap_or(Rect {
                x: 0.,
                y: 0.,
                width: 0.,
                height: 0.,
            }),
        };
        (self.h.material)(self.h.data, owner, &args, w, h)
    }
    pub(super) fn paint(&self) -> bool {
        if !self.live() {
            return false;
        }
        // Even a DPI, style or placement change cannot replace the paused
        // frame. Keep accepting the new model and paint it once on resume.
        if self.render_paused()
            || (!self.configuring.get() && self.visible.get().is_some() && !self.content_visible())
        {
            self.pending.set(true);
            return true;
        }
        // A feature draw can call Stop, Configure or publish a visibility
        // change synchronously. Never share &mut Canvas with that callback.
        let owner = self.window.get();
        let Some(mut canvas) = self.canvas.take() else {
            return false;
        };
        self.pending.set(false);
        let result = self.render(owner, &mut canvas);
        if self.current(owner) {
            self.canvas.set(Some(canvas));
        }
        result
    }
    fn render(&self, owner: HWND, c: &mut Canvas) -> bool {
        let (w, h) = self.size();
        if !lens_canvas_begin(c, w, h, self.dpi.get()) {
            return false;
        }
        let radius = self.radius(w, h);
        let body = (h - self.inset(w, h) as f32).max(1.);
        let reveal = self.reveal(w, h);
        if !self.current(owner) {
            return false;
        }
        let pane = reveal.unwrap_or(Rect {
            x: 0.,
            y: 0.,
            width: w,
            height: body,
        });
        let p = self.prefs.get();
        let down = self.pressed.get();
        let m = self.motion.get();
        let hot = if down {
            1.
        } else {
            widgets::lens_surface_highlight(&m, 1)
        };
        let active = if down {
            1.
        } else {
            widgets::lens_surface_highlight(&m, 0) + hot
        };
        if !p.acrylic {
            (self.h.acrylic_clear)(owner)
        }
        if p.acrylic {
            (self.h.acrylic)(c, owner, self.scope.get(), pane, radius);
        } else if p.solid {
            fill(
                c,
                reveal.unwrap_or(Rect {
                    x: 0.,
                    y: 0.,
                    width: w,
                    height: h,
                }),
                radius,
                p.color as _,
                1.,
            );
        } else if !self.h.bottom && !self.h.split {
            let alpha = if !p.transparent && !self.h.glass && self.h.hover {
                (0.08 * active).max(1. / 255.)
            } else {
                1. / 255.
            };
            fill(c, pane, radius, 0xffffff, alpha);
        }
        let clipped = reveal.is_some() && lens_canvas_clip(c, pane);
        if clipped {
            lens_canvas_offset(c, pane.x, pane.y);
        }
        if self.current(owner)
            && let Some(draw) = self.h.draw
        {
            draw(self.h.data, c, w, h);
        }
        if clipped {
            lens_canvas_offset(c, 0., 0.);
            lens_canvas_pop(c);
        }
        if !self.current(owner) {
            return false;
        }
        if self.h.close && active > 0. {
            if hot > 0. {
                let close = Rect {
                    x: w - 26.,
                    y: 4.,
                    width: 20.,
                    height: 20.,
                };
                fill(c, close, 4., 0xffffff, if down { 0.15 } else { 0.12 * hot });
            }
            line(c, w - 20., 10., w - 12., 18., 0xffffff, 0.9 * active, 1.2);
            line(c, w - 12., 10., w - 20., 18., 0xffffff, 0.9 * active, 1.2);
        }
        let mask = self.drag.edges();
        unsafe {
            if mask == 0 {
                RemovePropW(owner, EDGES.0);
            } else {
                SetPropW(owner, EDGES.0, mask as usize as _);
            }
        }
        for (bit, x, y, end_x, end_y) in [
            (LEFT, 1., radius, 1., h - radius),
            (RIGHT, w - 1., radius, w - 1., h - radius),
            (TOP, radius, 1., w - radius, 1.),
            (BOTTOM, radius, h - 1., w - radius, h - 1.),
        ] {
            if mask & bit != 0 {
                line(c, x, y, end_x, end_y, 0x0a84ff, 0.9, 2.)
            }
        }
        if self.h.split {
            transfer(c, &self.display_surface) && self.paint_split(owner, c, w, h)
        } else {
            transfer(c, &self.surface) && self.present()
        }
    }
    fn present(&self) -> bool {
        let w = self.window.get();
        let image = self.surface.borrow().clone();
        let Some(frame) = image else { return false };
        let ok = frame.compose(w, None, widgets::lens_surface_opacity(&self.motion.get()));
        if ok && self.current(w) {
            self.update_material();
        }
        ok
    }
    fn paint_split(&self, owner: HWND, c: &mut Canvas, w: f32, h: f32) -> bool {
        let Some(r) = bounds(owner) else { return false };
        let image = self.display_surface.borrow().clone();
        let Some(image) = image else { return false };
        if !image.display(
            self.display.get(),
            Some(&POINT {
                x: r.left,
                y: r.top,
            }),
        ) || !self.current(owner)
        {
            return false;
        }
        if self.hit_dirty.get() {
            if !lens_canvas_begin(c, w, h, self.dpi.get()) {
                return false;
            }
            if let Some(call) = self.h.hit_mask {
                call(self.h.data, w, h, (c as *mut Canvas).cast(), append_hit)
            }
            if !self.current(owner) || !transfer(c, &self.surface) {
                return false;
            }
            let mask = self.surface.borrow().clone();
            if !mask.is_some_and(|m| m.display(owner, None)) {
                return false;
            }
            self.hit_dirty.set(false);
        }
        self.sync_display();
        true
    }
    pub(super) fn print(&self, dc: HDC) {
        if dc.is_null() {
            return;
        }
        let image = if self.h.split {
            self.display_surface.borrow().clone()
        } else {
            self.surface.borrow().clone()
        };
        if let Some(frame) = image {
            let SIZE { cx, cy } = frame.size;
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as _,
                    biWidth: cx,
                    biHeight: -cy,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            unsafe {
                SetDIBitsToDevice(
                    dc,
                    0,
                    0,
                    cx as _,
                    cy as _,
                    0,
                    0,
                    0,
                    cy as _,
                    frame.pixels.cast(),
                    &info,
                    DIB_RGB_COLORS,
                );
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn glass_contact_maps_physical_cursor_and_uses_idle_key_when_outside() {
        for dpi in [96, 120, 144, 192] {
            let pt = POINT {
                x: dpi as i32 * 2,
                y: dpi as i32,
            };
            assert_eq!(get_contact(pt, 384., 192., dpi, false), (0., 0.));
            let outside = POINT { x: -1, y: 0 };
            assert_eq!(get_contact(outside, 384., 192., dpi, false), (-0.62, -0.85));
            assert_eq!(get_contact(outside, 384., 192., dpi, true), (-1., -1.));
        }
    }

    #[test]
    fn split_window_uses_a_fixed_mask_not_the_visual_content() {
        use windows_sys::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
        };
        unsafe {
            assert!(CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0);
        }
        {
            let mut c = Canvas::default();
            let hit = RefCell::new(None);
            let display = RefCell::new(None);
            for dpi in [96, 120, 144, 192] {
                let px = |n| geometry::lens_logical_to_physical(n, dpi) as usize;
                let draw = |c: &mut Canvas| {
                    assert!(lens_canvas_begin(c, 400., 200., dpi));
                    fill(
                        c,
                        Rect {
                            x: 0.,
                            y: 0.,
                            width: 400.,
                            height: 200.,
                        },
                        0.,
                        0xff3366,
                        1.,
                    );
                    assert!(transfer(c, &display));
                };
                draw(&mut c);
                assert!(lens_canvas_begin(&mut c, 400., 200., dpi));
                append_hit(
                    (&raw mut c).cast(),
                    Rect {
                        x: 20.,
                        y: 170.,
                        width: 360.,
                        height: 20.,
                    },
                );
                assert!(transfer(&mut c, &hit));
                let alpha = |image: &RefCell<Option<Rc<Dib>>>, x, y| {
                    let d = image.borrow();
                    let d = d.as_ref().unwrap();
                    assert_eq!((d.size.cx as usize, d.size.cy as usize), (px(400), px(200)));
                    unsafe { *d.pixels.add(px(y) * px(400) + px(x)) >> 24 }
                };
                assert_eq!(alpha(&display, 200, 40), 255);
                assert_eq!(alpha(&hit, 200, 40), 0);
                assert_eq!(alpha(&hit, 200, 180), 1);
                assert_eq!(alpha(&hit, 10, 180), 0);
                let previous = display.borrow().as_ref().unwrap().pixels;
                draw(&mut c);
                assert_eq!(display.borrow().as_ref().unwrap().pixels, previous);
                assert_eq!(alpha(&hit, 200, 180), 1);
            }
        }
        unsafe {
            CoUninitialize();
        }
    }
}
