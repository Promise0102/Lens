//! Desktop-note foreground. Measurements and glyphs stay on the host canvas.
use crate::widgets::{
    paint::{Area, LEFT, NORMAL, RIGHT, WHITE, Wide},
    wire::Ptr,
};

const SEMIBOLD: i32 = 600;
fn wide(units: &[u16]) -> Wide {
    Wide {
        data: units.as_ptr(),
        len: units.len(),
    }
}
fn high(c: u16) -> bool {
    (0xd800..=0xdbff).contains(&c)
}

fn wrap(
    text: &[u16],
    width: f32,
    max_lines: usize,
    measure: impl Fn(&[u16]) -> f32,
) -> Vec<Vec<u16>> {
    let mut lines: Vec<Vec<u16>> = Vec::new();
    if width <= 1. || max_lines == 0 {
        return lines;
    }
    let mut truncated = false;
    let mut paragraphs = text.split(|&c| c == 10).peekable();
    'paragraph: while let Some(mut part) = paragraphs.next() {
        if part.is_empty() && lines.last().is_some_and(|s| !s.is_empty()) {
            lines.push(Vec::new());
        }
        while !part.is_empty() {
            if lines.len() == max_lines {
                truncated = true;
                break 'paragraph;
            }
            let (mut lo, mut hi, mut best) = (1, part.len(), 1);
            while lo <= hi {
                let mid = (lo + hi) / 2;
                if measure(&part[..mid]) <= width {
                    best = mid;
                    lo = mid + 1;
                } else {
                    hi = mid - 1;
                }
            }
            if best < part.len() && high(part[best - 1]) {
                best = if best > 1 { best - 1 } else { best + 1 };
            }
            lines.push(part[..best].to_vec());
            part = &part[best..];
        }
        if lines.len() == max_lines && paragraphs.peek().is_some() {
            truncated = true;
            break;
        }
    }
    while lines.last().is_some_and(Vec::is_empty) {
        lines.pop();
    }
    if truncated && let Some(last) = lines.last_mut() {
        loop {
            last.push(0x2026);
            if last.len() == 1 || measure(last) <= width {
                break;
            }
            last.pop();
            last.pop();
            if last.last().is_some_and(|&c| high(c)) {
                last.pop();
            }
        }
    }
    lines
}
#[repr(C)]
struct Canvas {
    ctx: Ptr,
    measure: extern "C" fn(Ptr, Wide, f32, i32) -> f32,
    label: extern "C" fn(Ptr, Wide, &Area, f32, u32, f32, i32, i32),
}
impl Canvas {
    fn lines(&self, text: &[u16], width: f32, size: f32, count: usize) -> Vec<Vec<u16>> {
        wrap(text, width, count, |s| {
            (self.measure)(self.ctx, wide(s), size, NORMAL)
        })
    }
    fn text(&self, s: &[u16], area: Area, size: f32, opacity: f32, weight: i32, align: i32) {
        (self.label)(
            self.ctx,
            wide(s),
            &area,
            size,
            WHITE,
            opacity,
            weight,
            align,
        )
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_wrap(
    c: &Canvas,
    text: Wide,
    width: f32,
    size: f32,
    count: usize,
    ctx: Ptr,
    line: extern "C" fn(Ptr, Wide),
) {
    for units in c.lines(text.units(), width, size, count) {
        line(ctx, wide(&units));
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_draw(
    c: &Canvas,
    width: f32,
    height: f32,
    title: Wide,
    body: Wide,
    date: Wide,
    any: bool,
) {
    let units = |s: &str| s.encode_utf16().collect::<Vec<_>>();
    c.text(
        &units("便签"),
        [18., 16., 80., 22.],
        13.,
        0.85,
        NORMAL,
        LEFT,
    );
    if date.len > 0 {
        c.text(
            date.units(),
            [width - 18. - 120., 16., 120., 22.],
            12.,
            0.6,
            NORMAL,
            RIGHT,
        );
    }
    let inner = (width - 36.).max(1.);
    if !any {
        c.text(
            &units("还没有便签"),
            [18., 54., inner, 24.],
            17.,
            0.9,
            SEMIBOLD,
            LEFT,
        );
        c.text(
            &units("双击编辑，写下第一条"),
            [18., 84., inner, 20.],
            13.,
            0.65,
            NORMAL,
            LEFT,
        );
        return;
    }
    let untitled = units("无标题笔记");
    let blank = units("空白笔记");
    let titles = c.lines(
        if title.len == 0 {
            &untitled
        } else {
            title.units()
        },
        inner,
        17.,
        1,
    );
    c.text(
        titles.first().map_or(&[], Vec::as_slice),
        [18., 50., inner, 26.],
        17.,
        1.,
        SEMIBOLD,
        LEFT,
    );
    let count = ((height - 84. - 14.) / 21.) as usize;
    let lines = c.lines(
        if body.len == 0 { &blank } else { body.units() },
        inner,
        13.,
        count,
    );
    for (index, text) in lines.iter().enumerate() {
        c.text(
            text,
            [18., 84. + index as f32 * 21., inner, 21.],
            13.,
            if body.len == 0 { 0.5 } else { 0.82 },
            NORMAL,
            LEFT,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paragraphs_surrogates_and_ellipsis() {
        let layout = |s: &str, n| {
            wrap(&s.encode_utf16().collect::<Vec<_>>(), 3., n, |s| {
                s.len() as f32
            })
            .iter()
            .map(|line| String::from_utf16(line).unwrap())
            .collect::<Vec<_>>()
        };
        assert_eq!(layout("\n😀中\n\n\nabc\n", 5), ["😀中", "", "abc"]);
        assert_eq!(layout("a😀bc", 1), ["a…"]);
        assert_eq!(layout("ab😀cd", 3), ["ab", "😀c", "d"]);
        assert_eq!(layout("abc\n", 1), ["ab…"]);
        assert!(layout("abc", 0).is_empty());
    }
}
