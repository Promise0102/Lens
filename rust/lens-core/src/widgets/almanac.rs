//! Read the generated, immutable lunar-javascript tables in place. See
//! core/almanac/almanac_data.sources.json and the accompanying MIT notice.
use super::{paint::*, wire::*};
use crate::productivity::Date;
#[repr(C)]
struct Slice<T> {
    data: *const T,
    len: usize,
}
impl<T> Slice<T> {
    fn get(&self) -> &[T] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: generated tables are static. Temporary string-view arrays
        // supplied by the host remain live through each synchronous call.
        unsafe { std::slice::from_raw_parts(self.data, self.len) }
    }
}
#[repr(C)]
struct Direction {
    stem: Str,
    positions: [Str; 4],
}
#[repr(C)]
struct Tables {
    strings: Slice<u8>,
    offsets: Slice<u32>,
    years: Slice<u16>,
    cycles: Slice<u16>,
    items: Slice<u16>,
    lists: Slice<[u32; 2]>,
    day_cycles: Slice<u8>,
    day_lists: Slice<u16>,
    directions: Slice<Direction>,
}
#[repr(C)]
struct Output {
    year: Str,
    cycle: Sink,
    positions: [Str; 4],
    ctx: Ptr,
    push: extern "C" fn(Ptr, usize, Str) -> bool,
}
impl Tables {
    fn text(&self, i: u16) -> Option<&str> {
        let index = *self.offsets.get().get(i as usize)? as usize;
        let data = self.strings.get().get(index..)?;
        std::str::from_utf8(&data[..data.iter().position(|&n| n == 0)?]).ok()
    }
    fn lookup(&self, i: usize, d: Date, out: &mut Output) -> Option<()> {
        let days = self.day_cycles.get().get(i * 3..i * 3 + 3)?;
        let cycles = self.cycles.get();
        let year = self.text(*self.years.get().get(days[0] as usize)?)?;
        let month = self.text(*cycles.get(days[1] as usize)?)?;
        let day = self.text(*cycles.get(days[2] as usize)?)?;
        let week = ["日", "一", "二", "三", "四", "五", "六"].get(d.weekday() as usize)?;
        out.year = Str::new(year);
        if !out.cycle.send(&format!("{month}月 {day}日 周{week}")) {
            return None;
        }
        for row in self.directions.get() {
            if day.starts_with(row.stem.get()?) {
                out.positions = row.positions;
                break;
            }
        }
        for slot in 0..2 {
            let list = *self.day_lists.get().get(i * 2 + slot)?;
            let &[start, count] = self.lists.get().get(list as usize)?;
            for &item in self
                .items
                .get()
                .get(start as usize..start as usize + count as usize)?
            {
                if !(out.push)(out.ctx, slot, Str::new(self.text(item)?)) {
                    return None;
                }
            }
        }
        Some(())
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_almanac_lookup(t: &Tables, index: i32, d: Date, out: &mut Output) -> bool {
    index >= 0 && t.lookup(index as usize, d, out).is_some()
}
#[unsafe(no_mangle)]
extern "C" fn lens_almanac_join(values: Slice<Str>, out: Writer) {
    out.send(
        &values
            .get()
            .iter()
            .filter_map(Str::get)
            .collect::<Vec<_>>()
            .join("、"),
    )
}
struct Layout {
    small: bool,
    col: f32,
    panels: [[f32; 5]; 2],
}
impl Layout {
    fn new(w: f32, h: f32) -> Self {
        let small = w <= 374.;
        let (gap, y, rg) = if small {
            (14., 44., 8.)
        } else {
            (22., 40., 12.)
        };
        let col = (w - 34. - gap) / 2.08;
        let height = ((h - 14. - y - rg) / 2.).max(1.);
        let panels = std::array::from_fn(|i| {
            [
                17. + col + gap,
                y + i as f32 * (height + rg),
                col * 1.08,
                height,
                8.,
            ]
        });
        Self { small, col, panels }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_almanac_panels(w: f32, h: f32, out: &mut [[f32; 5]; 2]) {
    *out = Layout::new(w, h).panels
}
#[repr(C)]
struct View {
    rows: [Area; 2],
    offsets: [f32; 2],
    maximum: [f32; 2],
    focused: i32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_almanac_hit(v: &View, x: f32, y: f32) -> i32 {
    v.rows
        .iter()
        .position(|&r| contains(r, x, y))
        .map_or(-1, |i| i as i32)
}
#[unsafe(no_mangle)]
extern "C" fn lens_almanac_scroll(v: &mut View, row: i32, d: f32, absolute: bool) -> bool {
    let i = row as usize;
    i < 2 && scroll(&mut v.offsets[i], v.maximum[i], d, absolute)
}
#[unsafe(no_mangle)]
extern "C" fn lens_almanac_draw(
    c: &Panel,
    w: f32,
    h: f32,
    v: &mut View,
    lines: &[Wide; 5],
    available: bool,
) {
    let Layout { small, col, panels } = Layout::new(w, h);
    let choose = |a, b| if small { a } else { b };
    let seal = choose(22., 26.);
    let heading = choose(12., 14.);
    let cycle = choose(11., 14.);
    let [lunar, year, pattern, yi, ji] = if available {
        lines.map(|s| String::from_utf16_lossy(s.units()))
    } else {
        ["日期超出范围", "支持 1900—2100 年", "", "--", "--"].map(String::from)
    };
    let badge = [17., 18., seal, seal];
    c.round(badge, 6., 0xd5ac25, 0.85);
    c.text("历", badge, choose(14., 16.), 0.85, NORMAL, CENTER);
    let x = 17. + seal + choose(8., 10.);
    c.text(
        "黄历",
        [x, 18., col - x + 17., seal],
        heading,
        0.85,
        NORMAL,
        LEFT,
    );
    let lunar_size = c.fitted(&lunar, 32., col, 650);
    let height = lunar_size * 1.4;
    let gap = ((h - 34. - seal - height - cycle * 2.8) / 2.).max(choose(6., 12.));
    let y = 18. + seal + gap;
    c.text(&lunar, [17., y, col, height], lunar_size, 1., 650, LEFT);
    let y = y + height + gap;
    c.text(&year, [17., y, col, cycle * 1.4], cycle, 0.72, NORMAL, LEFT);
    c.text(
        &pattern,
        [17., y + cycle * 1.4 + 2., col, cycle * 1.4],
        cycle,
        0.72,
        NORMAL,
        LEFT,
    );
    for (i, text) in [yi, ji].iter().enumerate() {
        let [x, y, width, height, _] = panels[i];
        v.rows[i] = [x, y, width, height];
        let pad = choose(10., 16.);
        let gap = choose(8., 12.);
        let font = choose(12., 15.);
        let badge = [x + pad, y + (height - seal) / 2., seal, seal];
        c.round(badge, seal / 2., [0x687842, 0x9f5147][i], 1.);
        c.text(["宜", "忌"][i], badge, choose(14., 16.), 1., NORMAL, CENTER);
        let [x, y, width, height] = [
            x + pad + seal + gap,
            y + 2.,
            (width - 2. * pad - seal - gap).max(0.),
            height - 4.,
        ];
        let max = (c.width(text, font, NORMAL) - width).max(0.);
        v.maximum[i] = max;
        v.offsets[i] = v.offsets[i].clamp(0., max);
        let offset = v.offsets[i];
        let focus = v.focused == i as i32;
        c.scroll(text, [x, y, width, height], font, offset);
        if max > 0. && (focus || offset > 0.) {
            let thumb = (width * width / (width + max)).max(6.);
            c.round(
                [
                    x + (width - thumb) * offset / max,
                    y + height - 3.,
                    thumb,
                    2.,
                ],
                1.,
                WHITE,
                0.3,
            )
        }
        if focus {
            for xx in [x, x + width] {
                c.line([xx, y, xx, y + height], 0x0a84ff, 1., 2.)
            }
            for yy in [y, y + height] {
                c.line([x, yy, x + width, yy], 0x0a84ff, 1., 2.)
            }
        }
    }
}
