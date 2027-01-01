//! Slideshow model, input and frame composition. The native worker owns WIC,
//! Media Foundation and the lifetime of decoded sample buffers.
mod pixels;
use super::{paint::*, settings::Files, wire::*};
use serde_json::{Value, json};
const LIMIT: usize = 60;
fn kind(path: &str) -> i32 {
    match path
        .rsplit_once('.')
        .map(|(_, s)| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp4" | "m4v" | "mov" | "wmv" | "avi" | "mkv" | "webm") => 2,
        Some(
            "jpg" | "jpeg" | "png" | "bmp" | "gif" | "webp" | "tif" | "tiff" | "heic" | "heif",
        ) => 1,
        _ => 0,
    }
}
fn supported(s: &str) -> bool {
    !s.contains('\0') && kind(s) != 0 && s.encode_utf16().count() < 32768
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_kind(path: Wide) -> i32 {
    kind(&String::from_utf16_lossy(path.units()))
}
#[derive(Clone)]
struct Stored {
    items: Vec<String>,
    style: i32,
    interval: u32,
    shuffle: bool,
}
impl Stored {
    fn decode(s: &str) -> Self {
        let j: Value = serde_json::from_str(s).unwrap_or_default();
        let style = if j["style"].as_i64() == Some(2) { 2 } else { 1 };
        let interval = j["interval"]
            .as_u64()
            .filter(|n| (3..=600).contains(n))
            .unwrap_or(8) as u32;
        let shuffle = j["shuffle"].as_bool().unwrap_or_default();
        let items = j["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|s| supported(s))
            .take(LIMIT)
            .map(str::to_owned)
            .collect();
        Self {
            items,
            style,
            interval,
            shuffle,
        }
    }
    fn encode(&self) -> String {
        json!({"version":1,"style":self.style,"interval":self.interval,"shuffle":self.shuffle,"items":self.items}).to_string()
    }
    fn extra(&self) -> String {
        let items: Vec<_> = self
            .items
            .iter()
            .map(|p| {
                let name = p.rsplit(['/', '\\']).next().unwrap_or("");
                json!({"name":name,"video":kind(p)==2})
            })
            .collect();
        format!(
            r#","style":"{}","interval":{},"shuffle":{},"items":{}"#,
            self.style,
            self.interval,
            self.shuffle,
            json!(items)
        )
    }
}
struct Model {
    stored: Stored,
    index: usize,
    elapsed: u32,
    w: f32,
    h: f32,
    hover: bool,
    pressed: bool,
    inside: bool,
    covered: bool,
}
impl Model {
    fn new(stored: Stored) -> Self {
        Self {
            stored,
            index: 0,
            elapsed: 0,
            w: 400.,
            h: 190.,
            hover: false,
            pressed: false,
            inside: false,
            covered: false,
        }
    }
    fn button(&self) -> Area {
        [(self.w - 136.) / 2., (self.h - 30.) / 2., 136., 30.]
    }
    fn visible(&self) -> bool {
        self.stored.items.is_empty() && (!self.covered || self.inside || self.pressed)
    }
}
#[repr(C)]
struct List {
    ctx: Ptr,
    push: extern "C" fn(Ptr, Wide) -> bool,
    same: extern "C" fn(Wide, Wide) -> bool,
}
impl List {
    fn copy(&self, items: &[String]) -> bool {
        items.iter().all(|s| wide(s, |v| (self.push)(self.ctx, v)))
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_new(files: &Files, path: Str, out: List) -> *mut Model {
    let data = path
        .get()
        .and_then(|path| files.text(path, 256 * 1024))
        .unwrap_or_default();
    let mut stored = Stored::decode(&data);
    if !out.copy(&stored.items) {
        stored.items.clear()
    }
    Box::into_raw(Box::new(Model::new(stored)))
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_free(model: *mut Model) {
    // SAFETY: the host releases this unique model once after the shell stops.
    unsafe { drop(Box::from_raw(model)) }
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_extra(m: &Model, out: Writer) {
    out.send(&m.stored.extra())
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_index(m: &Model) -> usize {
    m.index
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_style(m: &Model) -> i32 {
    m.stored.style
}
// -2 save error, -1 unsuccessful edit, 0 defer to common shell, 1 saved,
// 2 refreshed item list, 3 refit window, 4 unchanged, 5 return snapshot.
#[unsafe(no_mangle)]
extern "C" fn lens_moments_edit(
    m: &mut Model,
    files: &Files,
    path: Str,
    id: i32,
    items: *const Wide,
    n: usize,
    out: List,
) -> i32 {
    let Some(path) = path.get() else { return -2 };
    let mut next = m.stored.clone();
    let mut index = m.index;
    let effect = match id {
        5897272 => {
            next.interval = 8;
            next.shuffle = false;
            1
        }
        5897273..=5897274 => {
            next.style = id - 5897272;
            if next.style == m.stored.style {
                return 4;
            }
            3
        }
        5897275..=5897872 => {
            next.interval = (id - 5897272) as u32;
            1
        }
        5897873 | 5897874 => {
            next.shuffle = id == 5897873;
            1
        }
        5897875 => {
            if n == 0 {
                return -1;
            }
            index = next.items.len();
            // SAFETY: headers and paths borrow the native file-selection vector.
            for value in unsafe { std::slice::from_raw_parts(items, n) } {
                if next.items.len() >= LIMIT {
                    break;
                }
                let Ok(file) = String::from_utf16(value.units()) else {
                    continue;
                };
                if supported(&file)
                    && !next
                        .items
                        .iter()
                        .any(|old| wide(old, |v| (out.same)(v, *value)))
                {
                    next.items.push(file)
                }
            }
            if index == next.items.len() {
                return -1;
            }
            2
        }
        5897876 => {
            if next.items.is_empty() {
                return 5;
            }
            next.items.clear();
            2
        }
        5897877..=5897936 => {
            let i = (id - 5897877) as usize;
            if i >= next.items.len() {
                return -1;
            }
            next.items.remove(i);
            if i < index {
                index -= 1
            }
            2
        }
        _ => return 0,
    };
    if effect == 2 && !out.copy(&next.items) {
        return -2;
    }
    let text = next.encode();
    if text.len() > 256 * 1024 || !files.replace(path, &text) {
        return -2;
    }
    m.stored = next;
    if effect == 2 {
        m.index = if index < m.stored.items.len() {
            index
        } else {
            0
        };
        m.elapsed = 0;
        m.hover = false;
        m.pressed = false;
    }
    effect
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_tick(
    m: &mut Model,
    seconds: u32,
    failed: bool,
    plays: u32,
    random: u32,
) -> bool {
    let n = m.stored.items.len();
    if n < 2 {
        return false;
    }
    m.elapsed = m.elapsed.saturating_add(seconds);
    let advance = if failed {
        m.elapsed >= 2
    } else if kind(&m.stored.items[m.index]) == 2 {
        plays > 0
    } else {
        m.elapsed >= m.stored.interval
    };
    if !advance {
        return false;
    }
    let step = if m.stored.shuffle {
        1 + ((random as u64 * (n - 1) as u64) >> 32) as usize
    } else {
        1
    };
    m.index = (m.index + step) % n;
    m.elapsed = 0;
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_size(m: &mut Model, w: f32, h: f32) {
    m.w = w;
    m.h = h;
}
#[repr(C)]
struct Size {
    w: u32,
    h: u32,
    radius: f32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_present(m: &Model, dpi: u32, radius: f32, out: &mut Size) {
    let k = dpi.max(48) as f32 / 96.;
    *out = Size {
        w: (m.w * k).round().max(1.) as u32,
        h: (m.h * k).round().max(1.) as u32,
        radius: radius.min(m.w.min(m.h) / 2.) * k,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_draw(
    m: &mut Model,
    c: &Canvas,
    frame: bool,
    failed: bool,
    ctx: Ptr,
    blit: extern "C" fn(Ptr, &Area),
) {
    if frame {
        blit(ctx, &[0., 0., m.w, m.h])
    }
    if m.stored.items.is_empty() {
        m.covered = frame;
        if !m.visible() {
            return;
        }
        let area = m.button();
        let [x, y, w, h] = area;
        let idx = if m.pressed {
            2
        } else if m.hover {
            1
        } else {
            0
        };
        let (rgb, opacity) = if frame {
            (0, [0.48, 0.6, 0.7][idx])
        } else {
            (WHITE, [0.14, 0.22, 0.3][idx])
        };
        c.round(area, h / 2., rgb, opacity);
        c.text(
            "添加照片或视频",
            [x, y + 6., w, h - 12.],
            12.,
            0.95,
            BOLD,
            CENTER,
        )
    } else if !frame && failed {
        c.text(
            "无法显示这个文件",
            [8., (m.h - 18.) / 2., m.w - 16., 18.],
            12.,
            0.8,
            NORMAL,
            CENTER,
        )
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_moments_hit(m: &Model, x: f32, y: f32) -> bool {
    m.visible() && contains(m.button(), x, y)
}
// Effects are repaint, capture, release, choose files and consume.
#[unsafe(no_mangle)]
extern "C" fn lens_moments_event(m: &mut Model, id: u32, x: f32, y: f32) -> u32 {
    if id == 0 {
        m.elapsed = 0;
        return 0;
    }
    if !m.stored.items.is_empty() {
        return 0;
    }
    let over = contains(m.button(), x, y);
    match id {
        0x200 | 0x2a3 => {
            let inside = id == 0x200;
            let hover = inside && over;
            let dirty = inside != m.inside || hover != m.hover;
            m.inside = inside;
            m.hover = hover;
            u32::from(dirty)
        }
        0x215 if m.pressed => {
            m.pressed = false;
            1
        }
        0x201 | 0x203 if over && m.visible() => {
            m.pressed = true;
            1 | 2 | 16
        }
        0x202 if m.pressed => {
            m.pressed = false;
            1 | 4 | 16 | if over { 8 } else { 0 }
        }
        _ => 0,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shuffled_slides_and_video_end() {
        let mut m = Model::new(Stored::decode(
            r#"{"items":["folder/a.JPG","folder/b.mp4","bad.any"],"shuffle":true}"#,
        ));
        assert_eq!(m.stored.items.len(), 2);
        assert!(!m.stored.extra().contains("folder"));
        assert!(!lens_moments_tick(&mut m, 7, false, 0, 2));
        assert!(lens_moments_tick(&mut m, 1, false, 0, 20));
        assert!(!lens_moments_tick(&mut m, 10, false, 0, 300));
        assert!(lens_moments_tick(&mut m, 1, false, 1, 700));
        assert_eq!(m.index, 0);
    }
}
