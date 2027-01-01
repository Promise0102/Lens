//! Spectrum file compatibility, style commands, hit regions and foreground.
mod analysis;
use super::{paint::*, settings::*, wire::*};
use analysis::Samples;
use serde::{Deserialize, Serialize};
use serde_json::Value;
const LIMITS: Limits = Limits {
    width: 880,
    height: 300,
    min_w: 200,
    min_h: 60,
    max_w: 2640,
    max_h: 600,
    fit: false,
};
const STYLES: [&str; 3] = ["pulse", "blocks", "waves"];
#[repr(C)]
#[derive(Clone, Copy)]
struct Style {
    width: i32,
    gap: i32,
    color: i32,
    alpha: i32,
}
impl Style {
    fn default_for(style: usize) -> Self {
        Self {
            width: [9, 4, 5][style],
            gap: 1,
            color: 0xffffff,
            alpha: 255,
        }
    }
    fn valid(&self) -> bool {
        (2..=24).contains(&self.width)
            && (0..=12).contains(&self.gap)
            && (0..=0xffffff).contains(&self.color)
            && (0..=255).contains(&self.alpha)
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Preferences {
    window: Window,
    style: i32,
    bars: [Style; 3],
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct BarFile {
    bar_width: i32,
    bar_gap: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    alpha: Option<i32>,
}
impl BarFile {
    fn from(s: Style, colored: bool) -> Self {
        Self {
            bar_width: s.width,
            bar_gap: s.gap,
            color: colored.then_some(s.color),
            alpha: colored.then_some(s.alpha),
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    style: String,
    pulse: Option<BarFile>,
    blocks: BarFile,
    waves: Option<BarFile>,
    window: WindowFile,
}
impl Preferences {
    fn valid(&self) -> bool {
        (0..=2).contains(&self.style)
            && self.window.valid(LIMITS)
            && self.bars.iter().all(Style::valid)
    }
    fn decode(text: &str) -> Option<Self> {
        if text.len() > 8192 {
            return None;
        }
        let value: Value = serde_json::from_str(text).ok()?;
        if !value["window"].is_object() {
            return None;
        }
        // Reject positional arrays, explicit nulls and incomplete color pairs.
        for name in STYLES {
            if let Some(bar) = value.get(name) {
                if !bar.is_object() || bar.as_object()?.values().any(Value::is_null) {
                    return None;
                }
            }
        }
        let file: File = serde_json::from_str(text).ok()?;
        let mut style = STYLES.iter().position(|&s| s == file.style)? as i32;
        if style == 2 && file.waves.is_none() {
            return None;
        }
        // Before Pulse, Blocks was the only option, not a user selection.
        if file.pulse.is_none() {
            if file.waves.is_some() {
                return None;
            }
            style = 0;
        }
        let mut bars = std::array::from_fn(Style::default_for);
        for (i, entry) in [file.pulse, Some(file.blocks), file.waves]
            .into_iter()
            .enumerate()
        {
            let Some(b) = entry else { continue };
            let s = &mut bars[i];
            s.width = b.bar_width;
            s.gap = b.bar_gap;
            match (b.color, b.alpha) {
                (Some(c), Some(a)) if i == 1 => {
                    s.color = c;
                    s.alpha = a
                }
                (None, None) => {
                    if i == 1 && s.width == 9 && s.gap == 1 {
                        s.width = 4
                    }
                }
                _ => return None,
            }
        }
        let mut window = file.window.unpack()?;
        if !window.valid(LIMITS) {
            return None;
        }
        if (window.height * 880 - window.width * 120).abs() <= 880 {
            window.height = ((window.width * 300 + 440) / 880).clamp(60, 600)
        }
        let p = Self {
            window,
            style,
            bars,
        };
        p.valid().then_some(p)
    }
    fn encode(&self) -> Option<String> {
        if !self.valid() {
            return None;
        }
        serde_json::to_string(&File {
            style: STYLES[self.style as usize].into(),
            pulse: Some(BarFile::from(self.bars[0], false)),
            blocks: BarFile::from(self.bars[1], true),
            waves: Some(BarFile::from(self.bars[2], false)),
            window: WindowFile::from(&self.window),
        })
        .ok()
    }
    fn reset(&mut self) {
        let i = self.style as usize;
        self.bars[i] = Style::default_for(i);
        self.window.width = LIMITS.width;
        self.window.height = LIMITS.height;
    }
    fn page(&mut self, id: i32) -> bool {
        match id {
            28382 | 28383 => self.window.enabled = id == 28382,
            28384 => self.reset(),
            28385..=28387 => self.style = id - 28385,
            28388..=28638 => self.window.scale(50 + id - 28388, 880, LIMITS),
            28639..=28746 => {
                let index = (id - 28639) as usize;
                let field = (index % 36) as i32;
                let bar = &mut self.bars[index / 36];
                if field < 23 {
                    bar.width = 2 + field
                } else {
                    bar.gap = field - 23
                }
            }
            _ => return false,
        }
        true
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_page(p: &mut Preferences, id: i32) -> bool {
    p.valid() && p.page(id)
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_decode(s: Str, p: &mut Preferences) -> bool {
    s.get().and_then(Preferences::decode).is_some_and(|v| {
        *p = v;
        true
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_encode(p: &Preferences, out: Sink) -> bool {
    p.encode().is_some_and(|s| out.send(&s))
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_load(files: &Files, path: Str, p: &mut Preferences) -> i32 {
    files.load(path, Preferences::decode, |v| {
        *p = v;
        true
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_save(files: &Files, path: Str, p: &Preferences) -> bool {
    p.encode().is_some_and(|s| {
        path.get()
            .is_some_and(|path| files.save(path, &s, Preferences::decode))
    })
}

#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_count(w: f32, width: i32, gap: i32) -> usize {
    (((w - 16. + gap as f32) / (width.saturating_add(gap).max(1) as f32)) as usize).min(512)
}
fn hue(deg: f32, s: f32) -> u32 {
    let x = s * (1. - ((deg / 60.) % 2. - 1.).abs());
    let [r, g, b] = match (deg / 60.) as i32 {
        0 => [s, x, 0.],
        1 => [x, s, 0.],
        2 => [0., s, x],
        3 => [0., x, s],
        4 => [x, 0., s],
        _ => [s, 0., x],
    };
    let byte = |c: f32| ((c + (1. - s)) * 255.).round() as u32;
    byte(r) << 16 | byte(g) << 8 | byte(b)
}
struct Grid {
    bar: f32,
    gap: f32,
    left: f32,
    total: f32,
    line: f32,
}
impl Grid {
    fn new(style: i32, w: f32, h: f32, b: &Style, count: usize) -> Self {
        let (bar, gap) = (b.width as f32, b.gap as f32);
        let total = count as f32 * (bar + gap) - gap;
        Self {
            bar,
            gap,
            total,
            left: ((w - total) / 2.).floor(),
            line: if style == 2 {
                (h / 2.).floor()
            } else {
                (h * 0.7).floor()
            },
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_grip(style: i32, w: f32, h: f32, b: &Style, out: &mut Area) {
    let n = lens_spectrum_count(w, b.width, b.gap);
    if n == 0 || h <= 0. {
        *out = [0.; 4];
        return;
    }
    let Grid {
        left, total, line, ..
    } = Grid::new(style, w, h, b, n);
    let top = (line - 14.).max(0.);
    *out = [left, top, total, ((line + 8.).min(h) - top).max(0.)]
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_draw(
    c: &Canvas,
    w: f32,
    h: f32,
    levels: Samples,
    style: i32,
    b: &Style,
) {
    paint_levels(c, w, h, levels.slice(), style, b)
}
fn paint_levels(c: &Canvas, w: f32, h: f32, levels: &[f32], style: i32, b: &Style) {
    if !b.valid() || !h.is_finite() || h <= 0. || h > 65536. {
        return;
    }
    let Grid {
        bar,
        gap,
        left,
        line,
        ..
    } = Grid::new(style, w, h, b, levels.len());
    for (i, &v) in levels.iter().enumerate() {
        let x = left + i as f32 * (bar + gap);
        let t = i as f32 / (levels.len() - 1).max(1) as f32;
        let level = if v.is_finite() { v.clamp(0., 1.) } else { 0. };
        match style {
            1 => {
                let lit = (level * (line - 4.)).max(2.);
                let (rgb, a) = (b.color as u32, b.alpha as f32 / 255.);
                c.round([x, line - lit, bar, lit], 0., rgb, a * 0.95);
                let mirror = (lit * 0.4).min(h - line - 1.);
                for s in 0..6 {
                    let y = mirror * s as f32 / 6.;
                    let height = mirror * (s + 1) as f32 / 6. - y;
                    if height >= 0.25 {
                        c.round(
                            [x, line + 1. + y, bar, height],
                            0.,
                            rgb,
                            a * 0.38 * (1. - s as f32 / 6.),
                        )
                    }
                }
            }
            2 => {
                let span = (bar * 1.4).max(level * (line - 2.) * 2.);
                c.ellipse(
                    [x, line - span / 2., bar, span],
                    hue(130. + t * 190., 0.82),
                    0.95,
                )
            }
            _ => {
                let rgb = hue(330. - t * 300., 0.88);
                let gap = gap.max(1.);
                c.round([x, line - 1., bar, 1.], 0., rgb, 0.95);
                let lit = level * (line - 5.).max(0.);
                for reflected in [false, true] {
                    let extent = if reflected {
                        (lit * 0.4).min(h - line - gap)
                    } else {
                        lit
                    };
                    for row in 0.. {
                        let d = row as f32 * (bar + gap);
                        let size = bar.min(extent - d);
                        if size < 0.5 {
                            break;
                        }
                        let (y, a) = if reflected {
                            (line + gap + d, 0.3 * 0.7f32.powi(row))
                        } else {
                            (line - 1. - gap - d - size, 0.95)
                        };
                        c.round([x, y, bar, size], 0., rgb, a)
                    }
                }
            }
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_extra(p: &Preferences, out: Writer) {
    #[derive(Serialize)]
    struct State {
        style: &'static str,
        scale: i32,
        pulse: BarFile,
        blocks: BarFile,
        waves: BarFile,
        color: String,
    }
    let [pulse, blocks, waves] = p.bars.map(|b| BarFile::from(b, false));
    super::session::extra(
        State {
            style: STYLES[p.style as usize],
            scale: p.window.percent(880),
            pulse,
            blocks,
            waves,
            color: super::session::color(p.bars[1].color as u32),
        },
        out,
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_menu(p: &mut Preferences, id: u32, b: &Window) -> bool {
    match id {
        30..=32 => p.style = id as i32 - 30,
        4082..=4107 => {
            p.window.x = b.x;
            p.window.y = b.y;
            p.window.placed = b.placed;
            p.window.scale(50 + (id as i32 - 4082) * 10, 880, LIMITS);
        }
        _ => return false,
    }
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_center(
    w: &mut Window,
    current: &[i32; 4],
    work: &[i32; 4],
    both: bool,
) {
    let center = |i: usize| work[i] + (work[i + 2] - work[i] - (current[i + 2] - current[i])) / 2;
    w.x = center(0);
    w.y = if both { center(1) } else { current[1] };
    w.placed = true;
}

#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_native(p: &mut Preferences, id: i32, b: &Window) -> bool {
    match id {
        2 => p.page(28384),
        4 | 5 | 8 => false,
        _ => super::session::lens_widget_action(id, &mut p.window, b, LIMITS, false),
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_spectrum_hit(p: &Preferences, w: f32, h: f32, out: &mut Area) {
    if p.window.locked {
        lens_spectrum_grip(p.style, w, h, &p.bars[p.style as usize], out)
    } else {
        *out = [0., 0., w, h]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_preferences_and_pages() {
        let old = r#"{"style":"blocks","blocks":{"barWidth":9,"barGap":1},"window":{"version":1,"enabled":true,"locked":false,"material":"none","placed":false,"x":0,"y":0,"width":880,"height":120}}"#;
        let mut p = Preferences::decode(old).unwrap();
        assert_eq!((p.style, p.window.height, p.bars[1].width), (0, 300, 4));
        assert!(
            Preferences::decode(&old.replace("\"style\"", "\"style\":\"pulse\",\"style\""))
                .is_none()
        );
        assert!(
            Preferences::decode(&old.replace("\"barGap\"", "\"alpha\":1,\"barGap\"")).is_none()
        );
        for id in 28382..=28746 {
            assert!(p.page(id));
            assert!(p.valid())
        }
        assert_eq!(p.bars[2].gap, 12);
        assert!(p.page(28384));
        assert_eq!((p.bars[2].width, p.bars[1].width), (5, 24));
        assert_eq!(Preferences::decode(&p.encode().unwrap()).unwrap().style, 2)
    }
}
