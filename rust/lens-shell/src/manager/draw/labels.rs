//! Cache only rasters used by the displayed frame. Rendering is in device
//! pixels; GDI+ composites the premultiplied glyphs without a second resize.
use super::{HashMap, PARGB_32};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::GdiPlus::*;

const MAX_BYTES: usize = 1536 * 1024;
const MAX_ITEMS: usize = 160;

pub(super) fn family<'a>(text: &str, explicit: &'a str) -> &'a str {
    if !explicit.is_empty() {
        return explicit;
    }
    // Mixed text relies on DirectWrite fallback for the emoji run instead
    // of switching the entire label (including Chinese) to an emoji font.
    if text
        .chars()
        .any(|c| ('\u{1f000}'..='\u{1faff}').contains(&c))
        && !text.chars().any(char::is_alphanumeric)
    {
        "Segoe UI Emoji"
    } else {
        ""
    }
}

fn weight(size: f32, bold: bool) -> i32 {
    if !bold {
        400
    } else if size < 22. {
        600
    } else {
        700
    }
}

#[derive(Hash, PartialEq, Eq)]
struct Key {
    text: String,
    family: String,
    size: u32,
    weight: i32,
    extent: [i32; 2],
    argb: u32,
    align: u8,
}

struct Label {
    bitmap: *mut GpBitmap,
    // GDI+ borrows this allocation until the matching GdipDisposeImage.
    pixels: Vec<u8>,
    used: bool,
    area: [i32; 4],
}

impl Drop for Label {
    fn drop(&mut self) {
        if !self.bitmap.is_null() {
            unsafe {
                GdipDisposeImage(self.bitmap.cast());
            }
        }
    }
}

impl Label {
    fn new(key: &Key) -> Option<Self> {
        let [w, h] = key.extent;
        let mut pixels = lens_widget_ui::label_pixels(
            &key.text,
            &key.family,
            f32::from_bits(key.size),
            key.weight,
            key.extent,
            key.argb,
            key.align,
        )?;
        // A short title can be laid out in a full-width header. Keep its
        // nonempty pixels only, preserving the original alignment offset.
        let stride = w as usize * 4;
        let mut edges = [w, h, 0, 0];
        for (row, scan) in pixels.chunks_exact(stride).enumerate() {
            let mut alpha = scan.chunks_exact(4);
            if let Some(first) = alpha.position(|px| px[3] != 0) {
                let last = alpha
                    .rposition(|px| px[3] != 0)
                    .map_or(first, |n| first + n + 1);
                edges[0] = edges[0].min(first as i32);
                edges[1] = edges[1].min(row as i32);
                edges[2] = edges[2].max(last as i32 + 1);
                edges[3] = row as i32 + 1;
            }
        }
        let [left, top, right, bottom] = edges;
        let (w, h) = (right - left, bottom - top);
        if w <= 0 || h <= 0 {
            // Whitespace-only labels and zero-ink layouts.
            pixels.clear();
            pixels.shrink_to_fit();
            return Some(Self {
                bitmap: null_mut(),
                pixels,
                used: true,
                area: [0; 4],
            });
        }
        let cropped = w as usize * 4;
        if cropped != stride || top > 0 || bottom < key.extent[1] {
            for row in 0..h as usize {
                let start = (row + top as usize) * stride + left as usize * 4;
                pixels.copy_within(start..start + cropped, row * cropped);
            }
            pixels.truncate(cropped * h as usize);
            pixels.shrink_to_fit();
        }
        let mut bitmap = null_mut();
        // The rasterizer rejects dimensions above 16384, and always
        // returns exactly w * h * 4 premultiplied BGRA bytes.
        let result = unsafe {
            GdipCreateBitmapFromScan0(w, h, w * 4, PARGB_32, pixels.as_mut_ptr(), &mut bitmap)
        };
        if result != Ok || bitmap.is_null() {
            return None;
        }
        Some(Self {
            bitmap,
            pixels,
            used: true,
            area: [left, top, w, h],
        })
    }

    fn paint(&self, g: *mut GpGraphics, x: i32, y: i32) -> bool {
        if self.bitmap.is_null() {
            return true;
        }
        let [left, top, w, h] = self.area;
        let (x, y) = (x.saturating_add(left), y.saturating_add(top));
        unsafe {
            let mut saved = 0;
            if GdipSaveGraphics(g, &mut saved) != Ok {
                return false;
            }
            // Saved clipping is already device-relative. The old fractional
            // world transform would blur the antialiased pixels at 125/150%.
            let drawn = GdipResetWorldTransform(g) == Ok
                && GdipSetPixelOffsetMode(g, PixelOffsetModeHalf) == Ok
                && GdipSetInterpolationMode(g, InterpolationModeNearestNeighbor) == Ok
                && GdipDrawImageRectRectI(
                    g,
                    self.bitmap.cast(),
                    x,
                    y,
                    w,
                    h,
                    0,
                    0,
                    w,
                    h,
                    UnitPixel,
                    null(),
                    0,
                    null_mut(),
                ) == Ok;
            GdipRestoreGraphics(g, saved);
            drawn
        }
    }
}

#[derive(Default)]
pub(super) struct Cache {
    labels: HashMap<Key, Label>,
    bytes: usize,
}

impl Cache {
    pub(super) fn begin(&mut self) {
        for label in self.labels.values_mut() {
            label.used = false;
        }
    }

    pub(super) fn finish(&mut self) {
        self.labels.retain(|_, label| {
            if !label.used {
                self.bytes -= label.pixels.capacity();
            }
            label.used
        });
    }

    pub(super) fn clear(&mut self) {
        self.labels.clear();
        self.bytes = 0;
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(
        &mut self,
        g: *mut GpGraphics,
        [x, y, w, h]: [f32; 4],
        scale: f32,
        text: &str,
        size: f32,
        argb: u32,
        bold: bool,
        align: u8,
        font: &str,
    ) -> bool {
        if ![x, y, w, h, size, scale].into_iter().all(f32::is_finite) || size <= 0. || scale <= 0. {
            return true;
        }
        let mut visible = 0;
        if unsafe { GdipIsVisibleRect(g, x, y, w, h, &mut visible) } == Ok && visible == 0 {
            return true;
        }
        let pixel = |v: f32| (v * scale).round() as i32;
        let (left, top) = (pixel(x), pixel(y));
        let extent = [
            pixel(x + w).saturating_sub(left),
            pixel(y + h).saturating_sub(top),
        ];
        if extent[0] <= 0 || extent[1] <= 0 {
            return true;
        }
        let key = Key {
            text: text.to_owned(),
            family: font.to_owned(),
            extent,
            size: (size * scale).to_bits(),
            weight: weight(size, bold),
            argb,
            align,
        };
        if let Some(label) = self.labels.get_mut(&key) {
            label.used = true;
            return label.paint(g, left, top);
        }
        let Some(label) = Label::new(&key) else {
            return false;
        };
        let ok = label.paint(g, left, top);
        if ok
            && text.len() <= 256
            && font.len() <= 128
            && self.labels.len() < MAX_ITEMS
            && self.bytes + label.pixels.capacity() <= MAX_BYTES
        {
            self.bytes += label.pixels.capacity();
            self.labels.insert(key, label);
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Draw, Renderer};
    use super::*;
    use std::path::PathBuf;

    fn caption(text: &str, align: u8) -> Draw {
        Draw::Text {
            x: 4.,
            y: 4.,
            w: 124.,
            h: 24.,
            text: text.into(),
            size: 14.,
            color: 0xffffffff,
            bold: false,
            align,
            font: String::new(),
        }
    }

    #[test]
    fn device_aligned_grayscale_text_survives_noninteger_dpi() {
        let mut renderer = Renderer::new(PathBuf::new()).unwrap();
        let text = "中文 A&B";
        for scale in [1., 1.25, 1.5, 2.] {
            let w = (124. * scale) as i32;
            let h = (24. * scale) as i32;
            let inset = (4. * scale) as i32;
            let ref_pixels =
                lens_widget_ui::label_pixels(text, "", 14. * scale, 400, [w, h], 0xffffffff, 0)
                    .unwrap();
            assert!(renderer.paint(w + 2 * inset, h + 2 * inset, scale, &[caption(text, 0)]));
            assert_eq!(renderer.labels.labels.len(), 1);
            let mut antialias = 0;
            for y in 0..h {
                for x in 0..w {
                    let a = ref_pixels[((y * w + x) * 4 + 3) as usize] as u32;
                    let pixel = renderer.pixel(x + inset, y + inset);
                    assert_eq!(a, pixel >> 24, "double filtering at {scale}: {x},{y}");
                    if (1..255).contains(&a) {
                        antialias += 1;
                        assert_eq!(pixel & 255, (pixel >> 8) & 255);
                        assert_eq!(pixel & 255, (pixel >> 16) & 255);
                    }
                }
            }
            assert!(antialias > 12);
            assert_eq!(renderer.pixel(1, 1), 0);
        }
    }

    #[test]
    fn align_clip_weight_and_symbol_fonts() {
        assert_eq!(family("⚡", "Segoe MDL2 Assets"), "Segoe MDL2 Assets");
        assert_eq!(family("🚀", ""), "Segoe UI Emoji");
        assert_eq!(family("桌面 🚀", ""), "");
        assert_eq!(
            [weight(14., false), weight(15., true), weight(28., true)],
            [400, 600, 700]
        );
        let mut renderer = Renderer::new(PathBuf::new()).unwrap();
        let offsets = [0u8, 1, 2].map(|align| {
            assert!(renderer.paint(136, 32, 1., &[caption("窗口", align)]));
            let label = renderer.labels.labels.values().next().unwrap();
            assert!(label.area[2] > 5);
            label.area[0]
        });
        assert!(offsets[1] > offsets[0] + 30 && offsets[2] > offsets[1] + 30);
        let clip = Draw::Clip {
            x: 0.,
            y: 0.,
            w: 32.,
            h: 32.,
        };
        assert!(renderer.paint(
            170,
            40,
            1.25,
            &[
                clip,
                caption("快速粘贴 · 文字截断和省略检查", 0),
                Draw::PopClip
            ]
        ));
        assert!((0..40).any(|y| (0..40).any(|x| renderer.pixel(x, y) != 0)));
        assert!((0..40).all(|y| (40..170).all(|x| renderer.pixel(x, y) == 0)));
    }

    #[test]
    fn reuse_only_visible_text_and_release_on_hide() {
        let mut renderer = Renderer::new(PathBuf::new()).unwrap();
        for i in 0..2 {
            assert!(renderer.paint(136, 32, 1., &[caption("Lens", 0)]));
            assert_eq!(renderer.labels.labels.len(), 1);
            assert!(renderer.labels.bytes > 0 && renderer.labels.bytes < (124 * 24 * 4) / 2);
            if i == 0 {
                assert!(renderer.fonts.is_empty());
            }
        }
        assert!(renderer.paint(136, 32, 1., &[caption("状态", 0)]));
        assert!(renderer.labels.labels.keys().all(|key| key.text == "状态"));
        renderer.discard_surface();
        assert_eq!(renderer.labels.bytes, 0);
        assert!(renderer.labels.labels.is_empty());
    }
}
