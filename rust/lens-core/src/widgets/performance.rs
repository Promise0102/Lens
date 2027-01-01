//! Performance counters and three widget faces. Missing samples cross the
//! native boundary as NaN and remain distinct from a measured zero.
use super::paint::*;
use std::collections::HashMap;
#[repr(C)]
struct Engine {
    name: Wide,
    usage: f64,
}
#[repr(C)]
struct Raw {
    time: u64,
    idle: u64,
    total: u64,
    processors: u32,
    network: *const [u64; 3],
    count: usize,
    online: bool,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Snapshot {
    pub cpu: f64,
    memory: f64,
    gpu: f64,
    down: f64,
    up: f64,
    used: u64,
    total: u64,
}
impl Raw {
    fn adapters(&self) -> &[[u64; 3]] {
        if self.count == 0 {
            return &[];
        }
        // SAFETY: host retains the counters until the synchronous call returns.
        unsafe { std::slice::from_raw_parts(self.network, self.count) }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_performance_gpu(engines: *const Engine, count: usize) -> f64 {
    if count == 0 {
        return 0.;
    }
    // SAFETY: engine spans and their names borrow the host sample.
    let list = unsafe { std::slice::from_raw_parts(engines, count) };
    gpu_usage(list.iter().map(|e| (e.name.units(), e.usage)))
}
pub fn gpu_usage<'a>(engines: impl Iterator<Item = (&'a [u16], f64)>) -> f64 {
    let mut totals = HashMap::new();
    let mut busiest = 0f64;
    // Processes share an engine; separate engines cannot be added together.
    for (name, usage) in engines {
        if !usage.is_finite() || usage < 0. {
            continue;
        }
        let Some(i) = name
            .windows(6)
            .position(|s| s == [95, 108, 117, 105, 100, 95])
        else {
            continue;
        }; // _luid_
        let v = totals.entry(&name[i..]).or_insert(0.);
        *v = (*v + usage).min(100.);
        busiest = busiest.max(*v);
    }
    busiest
}
#[unsafe(no_mangle)]
extern "C" fn lens_performance_sample(
    now: &Raw,
    old: Option<&Raw>,
    total: u64,
    free: u64,
    out: &mut Snapshot,
) {
    out.total = total;
    out.used = total.saturating_sub(free);
    if total > 0 {
        out.memory = out.used as f64 * 100. / total as f64;
    }
    let Some(old) = old.filter(|o| o.time < now.time) else {
        return;
    };
    if now.processors > 0
        && now.processors == old.processors
        && now.total > old.total
        && now.idle >= old.idle
    {
        let total = now.total - old.total;
        let idle = now.idle - old.idle;
        if idle <= total {
            out.cpu = (total - idle) as f64 * 100. / total as f64
        }
    }
    if !now.online || !old.online {
        return;
    }
    let seconds = (now.time - old.time) as f64 / 1000.;
    out.down = 0.;
    out.up = 0.;
    for &[id, rx, tx] in now.adapters() {
        if let Some(&[_, a, b]) = old.adapters().iter().find(|n| n[0] == id) {
            out.down += rx.saturating_sub(a) as f64 / seconds;
            out.up += tx.saturating_sub(b) as f64 / seconds;
        }
    }
}
// Only the clock, CPU and physical network deltas survive a sample. GPU
// engine names and raw PDH buffers never enter the shared snapshot cache.
#[derive(Default)]
pub struct Baseline {
    pub millis: u64,
    pub idle: u64,
    pub total: u64,
    pub processors: u32,
    pub network: Option<Vec<[u64; 3]>>,
}
impl Baseline {
    fn view(&self) -> Raw {
        let network = self.network.as_deref().unwrap_or(&[]);
        Raw {
            time: self.millis,
            idle: self.idle,
            total: self.total,
            processors: self.processors,
            network: network.as_ptr(),
            count: network.len(),
            online: self.network.is_some(),
        }
    }
    pub fn snapshot(
        &self,
        previous: Option<&Self>,
        total: u64,
        free: u64,
        gpu: Option<f64>,
    ) -> Snapshot {
        let mut result = Snapshot {
            cpu: f64::NAN,
            memory: f64::NAN,
            gpu: gpu.unwrap_or(f64::NAN),
            down: f64::NAN,
            up: f64::NAN,
            used: 0,
            total: 0,
        };
        lens_performance_sample(
            &self.view(),
            previous.map(Self::view).as_ref(),
            total,
            free,
            &mut result,
        );
        result
    }
}
fn percent(v: f64) -> String {
    if v.is_finite() {
        format!("{}%", v.clamp(0., 100.).round() as i32)
    } else {
        "--".into()
    }
}
fn speed(v: f64) -> String {
    if !v.is_finite() {
        return "--".into();
    }
    let mut n = v.max(0.);
    let mut unit = 0;
    while n >= 1024. && unit < 3 {
        n /= 1024.;
        unit += 1
    }
    let places = usize::from(n < 10. && unit > 0);
    format!("{n:.places$} {}", ["B/s", "KB/s", "MB/s", "GB/s"][unit])
}
fn memory(used: u64, total: u64) -> String {
    if total == 0 {
        return "--".into();
    }
    let gib = 1073741824.;
    format!("{:.1} / {:.1} GB", used as f64 / gib, total as f64 / gib)
}
#[unsafe(no_mangle)]
extern "C" fn lens_performance_label(id: i32, value: f64, used: u64, total: u64, out: Writer) {
    out.send(&match id {
        0 => percent(value),
        1 => speed(value),
        _ => memory(used, total),
    })
}
struct Gauge<'a> {
    c: &'a Panel,
    color: u32,
    ink: f32,
}
impl Gauge<'_> {
    fn ring(&self, area: Area, value: f64, open: bool) {
        let [x, y, inner, outer] = area;
        let (start, range, alpha) = if open {
            (225., 270., 0.18)
        } else {
            (0., 360., 0.16)
        };
        self.c
            .sector(area, start, range, self.color, alpha * self.ink);
        let part = value.clamp(0., 100.) as f32 / 100.;
        if !value.is_finite() || part <= 0.004 {
            return;
        }
        self.c
            .sector(area, start, range * part, self.color, self.ink);
        if !open && part >= 0.996 {
            return;
        }
        let mid = (outer + inner) / 2.;
        let pen = outer - inner;
        for angle in [start, start + range * part] {
            let (s, c) = angle.to_radians().sin_cos();
            self.c.ellipse(
                [x + s * mid - pen / 2., y - c * mid - pen / 2., pen, pen],
                self.color,
                self.ink,
            )
        }
    }
    fn speed(&self, center: f32, y: f32, side: f32, k: f32, down: bool, bytes: f64) {
        let c = self.c;
        let rgb = self.color;
        let a = self.ink;
        let wide = side >= 102. * k;
        let y = y + if wide { 5. * k } else { 0. };
        let max = side - 18. * k;
        let (name, d) = if down {
            ("下载", 1.)
        } else {
            ("上传", -1.)
        };
        let w = c.width(name, 10. * k, MEDIUM);
        let x = center - (w + 15. * k) / 2.;
        let (ax, ay, pen) = (x + 6. * k, y + 7. * k, 1.25 * k);
        c.line(
            [ax, ay - d * 5. * k, ax, ay + d * 2. * k],
            rgb,
            0.96 * a,
            pen,
        );
        for sign in [-1., 1.] {
            c.line(
                [ax + sign * 3. * k, ay - d * 0.8 * k, ax, ay + d * 2.5 * k],
                rgb,
                0.96 * a,
                pen,
            )
        }
        c.round(
            [ax - 4. * k, ay + d * 5. * k - pen / 2., 8. * k, pen],
            pen / 2.,
            rgb,
            0.92 * a,
        );
        c.label(
            name,
            [x + 15. * k, y, w + 2. * k, 14. * k],
            10. * k,
            rgb,
            0.86 * a,
            MEDIUM,
            LEFT,
        );
        let rate = speed(bytes);
        let (digits, unit) = rate.split_once(' ').unwrap_or((&rate, ""));
        let digits = if digits.len() > 5 { "9999+" } else { digits };
        let uw = c.width(unit, 10. * k, NORMAL);
        let suffix = if wide && !unit.is_empty() {
            uw + 4. * k
        } else {
            0.
        };
        let size = c.fitted(
            digits,
            if wide { 18. * k } else { 17. * k },
            max - suffix,
            BOLD,
        );
        if wide {
            let length = c.width(digits, size, BOLD);
            let start = center - (length + suffix) / 2.;
            c.label(
                digits,
                [start, y + 15. * k, length + 2. * k, 24. * k],
                size,
                rgb,
                a,
                BOLD,
                LEFT,
            );
            c.label(
                unit,
                [start + length + 4. * k, y + 21. * k, uw + 2. * k, 17. * k],
                10. * k,
                rgb,
                0.74 * a,
                NORMAL,
                LEFT,
            )
        } else {
            c.label(
                digits,
                [center - max / 2., y + 14. * k, max, 22. * k],
                size,
                rgb,
                a,
                BOLD,
                CENTER,
            );
            c.label(
                unit,
                [center - max / 2., y + 35. * k, max, 15. * k],
                10. * k,
                rgb,
                0.74 * a,
                NORMAL,
                CENTER,
            )
        }
    }
}
impl Snapshot {
    fn rings(&self, g: &Gauge, w: f32, h: f32, open: bool, a: f32) {
        let c = g.c;
        let entries = [("CPU", self.cpu), ("内存", self.memory), ("GPU", self.gpu)];
        if open {
            let f = Frame::new(w, h, false, 3.);
            let k = f.k;
            for (i, (label, v)) in entries.into_iter().enumerate() {
                let x = 58. + 102. * i as f32;
                g.ring([f.x(x), f.y(56.), 31. * k, 36. * k], v, true);
                c.text(
                    &percent(v),
                    f.at(x - 36., 43., 72., 22.),
                    17. * k,
                    a,
                    BOLD,
                    CENTER,
                );
                c.text(
                    label,
                    f.at(x - 36., 65., 72., 13.),
                    9.5 * k,
                    0.86 * a,
                    BOLD,
                    CENTER,
                );
                if i == 1 {
                    c.text(
                        &memory(self.used, self.total),
                        f.at(x - 50., 95., 100., 13.),
                        9. * k,
                        0.62 * a,
                        NORMAL,
                        CENTER,
                    )
                }
            }
            c.text(
                &format!("↓ {}    ↑ {}", speed(self.down), speed(self.up)),
                f.at(16., 125., 288., 15.),
                10.5 * k,
                0.82 * a,
                NORMAL,
                CENTER,
            );
            return;
        }
        let k = (w.min(h) / 152.).clamp(0.5, 4.);
        let mid = w / 2.;
        let side = mid.min(142. * k);
        let top = (h - 152. * k) / 2.;
        let x = mid - side / 2. + 2. * k;
        let radius = (36. * k).min(side / 2. - 9. * k);
        c.line(
            [mid, top + 18. * k, mid, top + 134. * k],
            g.color,
            0.18 * g.ink,
            (0.75 * k).max(1.),
        );
        for (i, (label, v)) in entries.into_iter().enumerate() {
            let outer = radius * (1. - 0.25 * i as f32);
            g.ring(
                [x, top + 46. * k, outer - radius * 6.5 / 38., outer],
                v,
                false,
            );
            let y = top + (88. + i as f32 * 16.) * k;
            c.label(
                &percent(v),
                [x - 32. * k, y, 33. * k, 16. * k],
                11.5 * k,
                g.color,
                g.ink,
                BOLD,
                RIGHT,
            );
            c.label(
                label,
                [x + 6. * k, y + 0.5 * k, 25. * k, 15. * k],
                9.5 * k,
                g.color,
                0.82 * g.ink,
                MEDIUM,
                LEFT,
            );
        }
        for (down, y, bytes) in [(true, 17., self.down), (false, 83., self.up)] {
            g.speed(w - x, top + y * k, side, k, down, bytes)
        }
    }
    fn list(&self, c: &Canvas, w: f32, h: f32, failed: bool, live: bool, a: f32) {
        let small = h < 196.;
        let choose = |s, l| if small { s } else { l };
        let pad = choose(18., 21.);
        let gap = choose(22., 30.);
        let top = choose(13., 19.);
        let title = choose(18., 20.);
        let col = (w - pad * 2. - gap) / 2.;
        let second = pad + col + gap;
        let first = choose(38., 55.);
        let rg = choose(8., 16.);
        let row = (h - first - choose(12., 19.) - rg) / 2.;
        let bottom = first + row + rg;
        let (status, len) = if failed {
            ("暂不可用", 40.)
        } else if live {
            ("实时", 20.)
        } else {
            ("采样中", 30.)
        };
        c.text(
            "性能",
            [pad, top, col, title],
            choose(12., 13.),
            a,
            BOLD,
            LEFT,
        );
        c.text(
            status,
            [w - pad - 84., top, 84., title],
            10.,
            0.64 * a,
            NORMAL,
            RIGHT,
        );
        c.round(
            [w - pad - len - 9., top + choose(7., 8.), 4., 4.],
            2.,
            if failed { 0xffb875 } else { 0x79e6b3 },
            a,
        );
        let memory = memory(self.used, self.total);
        for (x, y, label, value, caption, color) in [
            (pad, first, "CPU", self.cpu, "处理器使用率", 0x58b3ff),
            (second, first, "GPU", self.gpu, "显卡使用率", 0xffb488),
            (pad, bottom, "内存", self.memory, memory.as_str(), 0x79e6b3),
        ] {
            let y = y + ((row - choose(42., 53.1)) / 2.).max(0.);
            c.text(
                label,
                [x, y + choose(4., 6.1), col, choose(15., 16.)],
                choose(11., 12.),
                0.82 * a,
                NORMAL,
                LEFT,
            );
            c.text(
                &percent(value),
                [x, y, col, choose(20., 23.1)],
                choose(17., 21.),
                a,
                BOLD,
                RIGHT,
            );
            let bar = y + choose(24., 30.1);
            c.round(
                [x, bar, col, 4.],
                2.,
                WHITE,
                if value.is_finite() {
                    0.16 * a
                } else {
                    0.064 * a
                },
            );
            if value.is_finite() {
                c.round(
                    [x, bar, col * value.clamp(0., 100.) as f32 / 100., 4.],
                    2.,
                    color,
                    a,
                )
            }
            c.text(
                caption,
                [x, y + choose(31., 41.1), col, choose(11., 12.)],
                choose(9., 10.),
                0.65 * a,
                NORMAL,
                LEFT,
            );
        }
        let y = bottom + ((row - choose(42., 55.8)) / 2.).max(0.);
        c.text(
            "网络",
            [second, y, col, choose(14., 16.)],
            choose(11., 12.),
            0.82 * a,
            NORMAL,
            LEFT,
        );
        for (offset, label, color, value) in [
            (choose(15., 22.), "↓", 0x8bcaff, self.down),
            (choose(29., 41.4), "↑", 0x9be5cb, self.up),
        ] {
            c.label(
                label,
                [second, y + offset, col, choose(13., 14.4)],
                choose(10., 11.),
                color,
                a,
                NORMAL,
                LEFT,
            );
            c.text(
                &speed(value),
                [second + 12., y + offset, col - 12., choose(13., 14.4)],
                choose(11., 12.),
                a,
                550,
                RIGHT,
            );
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_performance_draw(
    c: &Panel,
    w: f32,
    h: f32,
    s: &Snapshot,
    live: bool,
    failed: bool,
    a: f32,
    look: &Look,
) {
    if a <= 0.01 {
        return;
    }
    if matches!(look.style, 2 | 3) {
        s.rings(
            &Gauge {
                c,
                color: look.color,
                ink: a * look.alpha as f32 / 255.,
            },
            w,
            h,
            look.style == 2,
            a,
        )
    } else {
        s.list(c, w, h, failed, live, a)
    }
}
use super::{
    session,
    settings::{Files, Window},
    wire::Str,
};
pub(super) fn unify(w: &mut Window) {
    if w.width == 340 && w.height == 216 {
        w.width = 320;
        w.height = 152
    }
}
pub(super) fn load(files: &Files, path: Str, p: &mut Look) {
    let j = super::session::read(files, path, 4096);
    p.style = session::number(&j, "style", 1, 3, p.style);
    p.color = session::number(&j, "color", 0, 0xffffff, p.color as i32) as u32;
    p.alpha = session::number(&j, "alpha", 0, 255, p.alpha)
}
pub(super) fn save(files: &Files, path: Str, p: &Look) -> bool {
    let text = serde_json::json!({"version":1,"style":p.style,"color":p.color,"alpha":p.alpha})
        .to_string();
    path.get().is_some_and(|s| files.replace(s, &text))
}
pub(super) fn extra(p: &Look, out: Writer) {
    session::extra(
        serde_json::json!({"style":p.style.to_string(),"color":session::color(p.color)}),
        out,
    )
}
pub(super) fn style(id: i32) -> i32 {
    match id {
        2963878 => 1,
        2963879 => 2,
        2963979 => 3,
        _ => 0,
    }
}
