use super::{paint::*, wire::*};
use crate::productivity::Date;
#[repr(C)]
struct View {
    width: f32,
    height: f32,
    offset: f32,
    hover: i32,
}
#[repr(C)]
struct Row {
    title: Str,
    color: u32,
    done: bool,
    projected: bool,
}
#[repr(C)]
struct List {
    ctx: Ptr,
    count: usize,
    get: extern "C" fn(Ptr, usize) -> Row,
}
impl List {
    fn row(&self, index: usize) -> Row {
        (self.get)(self.ctx, index)
    }
    fn completed(&self) -> usize {
        (0..self.count).filter(|&i| self.row(i).done).count()
    }
}
impl View {
    fn height(&self) -> f32 {
        (self.height - 68.).max(0.)
    }
    fn maximum(&self, n: usize) -> f32 {
        (n as f32 * 28. - self.height()).max(0.)
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_today_reset(
    v: &mut View,
    old: Date,
    new: Date,
    key: Str,
    next: Str,
    generation: u64,
    revision: u64,
) {
    if old != new || key.get() != next.get() || generation != revision {
        v.offset = 0.
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_today_total(list: List) -> usize {
    list.completed()
}
#[unsafe(no_mangle)]
extern "C" fn lens_today_scroll(v: &mut View, n: usize, d: f32, absolute: bool) -> bool {
    let max = v.maximum(n);
    scroll(&mut v.offset, max, d, absolute)
}
#[unsafe(no_mangle)]
extern "C" fn lens_today_height(v: &View, n: usize, max: bool) -> f32 {
    if max { v.maximum(n) } else { v.height() }
}
#[unsafe(no_mangle)]
extern "C" fn lens_today_hit(v: &View, n: usize, x: f32, y: f32, toggle: bool) -> i32 {
    if !contains([23., 44., v.width - 47., v.height()], x, y) {
        return -1;
    }
    let i = ((y - 44. + v.offset) / 28.) as usize;
    if i >= n || toggle && x >= 44. {
        -1
    } else {
        i as i32
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_today_draw(c: &Panel, v: &mut View, list: List, writable: bool, error: Wide) {
    let (w, h) = (v.width, v.height);
    let n = list.count;
    v.offset = v.offset.clamp(0., v.maximum(n));
    c.text("今日待办", [18., 10., w - 128., 28.], 17., 1., BOLD, LEFT);
    c.text(
        &format!("{}/{n}", list.completed()),
        [w - 96., 12., 72., 24.],
        12.,
        0.8,
        NORMAL,
        RIGHT,
    );
    if n == 0 {
        c.text(
            if writable {
                "今天没有待办"
            } else {
                "待办数据暂不可用"
            },
            [24., 53., w - 48., 25.],
            14.,
            0.85,
            NORMAL,
            LEFT,
        );
        c.text(
            "在日历中添加今天的待办",
            [24., 83., w - 48., 20.],
            11.,
            0.65,
            NORMAL,
            LEFT,
        );
    }
    let first = (v.offset / 28.) as usize;
    let end = (((v.offset + v.height()) / 28.).ceil() as usize).min(n);
    let clipped = c.clip(Some(&[20., 44., w - 40., v.height()]));
    for i in first..end {
        let row = list.row(i);
        let done = row.done;
        let y = 44. + i as f32 * 28. - v.offset;
        let rect = [18., y, w - 36., 25.];
        if row.color != 0 {
            c.round(rect, 7., row.color, if done { 0.2 } else { 0.34 });
            c.round(
                [18., y + 3., 3., 19.],
                1.5,
                row.color,
                if done { 0.55 } else { 1. },
            );
        }
        if v.hover == i as i32 {
            c.round(rect, 7., WHITE, 0.1)
        }
        if done {
            c.round([24., y + 5., 15., 15.], 7.5, 0x34c759, 1.);
            c.line([28., y + 12., 30., y + 15.], WHITE, 1., 1.6);
            c.line([30., y + 15., 35., y + 9.], WHITE, 1., 1.6);
        } else {
            c.sector(
                [31.5, y + 12.5, 6.3, 7.5],
                0.,
                360.,
                WHITE,
                if row.projected { 0.5 } else { 0.9 },
            )
        }
        let mut title = row.title.get().unwrap_or_default().to_owned();
        if row.projected {
            title.push_str(" ↻")
        }
        let available = w - 76.;
        let title = c.fit(&title, 14., NORMAL, available, 0.);
        c.text(
            &title,
            [48., y, available, 25.],
            14.,
            if done { 0.68 } else { 1. },
            NORMAL,
            LEFT,
        );
        if done {
            c.line(
                [
                    48.,
                    y + 13.,
                    48. + available.min(c.width(&title, 14., NORMAL)),
                    y + 13.,
                ],
                WHITE,
                0.5,
                1.,
            )
        }
    }
    if clipped {
        c.clip(None);
    }
    if !error.units().is_empty() {
        c.label(
            &String::from_utf16_lossy(error.units()),
            [24., h - 20., w - 48., 16.],
            10.,
            0xffd7bd,
            1.,
            NORMAL,
            LEFT,
        )
    }
}
mod session;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn row_hit_clipping_and_scroll() {
        let mut v = View {
            width: 320.,
            height: 152.,
            offset: 0.,
            hover: -1,
        };
        assert_eq!(v.maximum(5), 56.);
        assert_eq!(lens_today_hit(&v, 5, 44., 44., true), -1);
        assert!(lens_today_scroll(&mut v, 5, 90., false));
        assert_eq!(lens_today_hit(&v, 5, 30., 44., true), 2);
        assert_eq!(lens_today_hit(&v, 5, 30., 128., false), -1);
        assert!(!lens_today_scroll(&mut v, 5, f32::NAN, true));
    }
}
