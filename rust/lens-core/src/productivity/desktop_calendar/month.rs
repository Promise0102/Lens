use super::*;
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Month {
    year: i32,
    month: i32,
    focus: i32,
    len: i32,
    caret: i32,
    selected: Date,
    today: Date,
    digits: [u8; 4],
    editing: bool,
    all: bool,
    opaque: bool,
}
const _: () = assert!(size_of::<Month>() == 52);
fn boxes(w: f32, h: f32) -> [Rect; 16] {
    let (p, gap, g, mh) = if h <= 203. {
        (11., 8., 4., 30.)
    } else {
        (15., 12., 6., 32.)
    };
    let top = p + 30. + gap;
    let cw = (w - 2. * p - 3. * g) / 4.;
    std::array::from_fn(|i| match i {
        0 => r(p, p, 30., 30.),
        1 => r(p + 40., p, w - 2. * p - 80., 30.),
        2 => r(w - p - 30., p, 30., 30.),
        15 => r(
            (w - 96.) / 2.,
            top + 3. * mh + 2. * g + gap + if h <= 203. { 8. } else { 10. },
            96.,
            28.,
        ),
        _ => r(
            p + ((i - 3) % 4) as f32 * (cw + g),
            top + ((i - 3) / 4) as f32 * (mh + g),
            cw,
            mh,
        ),
    })
}
fn lens_calendar_picker_hit(w: f32, h: f32, x: f32, y: f32) -> i32 {
    boxes(w, h)
        .iter()
        .position(|b| b.contains(x, y))
        .map_or(-1, |i| i as i32)
}
impl Month {
    pub fn new(selected: Date, today: Date, opaque: bool) -> Self {
        Self {
            year: selected.year,
            month: selected.month,
            focus: selected.month + 2,
            selected,
            today,
            opaque,
            ..Self::default()
        }
    }
    pub fn current(&self) -> (i32, i32) {
        (self.year, self.month)
    }
    pub fn hit(w: f32, h: f32, x: f32, y: f32) -> Option<u32> {
        lens_calendar_picker_hit(w, h, x, y).try_into().ok()
    }
    pub fn input(&mut self, kind: i32, key: u32, shift: bool, ctrl: bool) -> i32 {
        lens_calendar_picker_input(self, kind, key, shift, ctrl)
    }
    pub fn paint(&self, p: &Palette, mut emit: impl FnMut(&Command) -> f32) {
        draw::with_canvas(&mut emit, |c| lens_calendar_picker_draw(c, p, self))
    }
    pub fn finish(pixels: &mut [u32], width: u32, height: u32, dpi: u32) {
        if width as u64 * height as u64 == pixels.len() as u64 {
            pixels::lens_calendar_composite(
                pixels.as_mut_ptr(),
                std::ptr::null(),
                width,
                height,
                dpi as f32 / 96.,
                -1.,
                true,
            )
        }
    }

    fn edit(&mut self) {
        if self.editing {
            return;
        }
        let s = self.year.clamp(1, 9999).to_string();
        self.len = s.len() as i32;
        self.caret = self.len;
        self.digits[..s.len()].copy_from_slice(s.as_bytes());
        self.editing = true;
    }
    fn clear(&mut self) {
        self.len = 0;
        self.caret = 0;
        self.all = false;
    }
    fn read(&mut self) {
        if self.editing {
            let d = &self.digits[..self.len as usize];
            if d.iter().all(u8::is_ascii_digit) {
                let y = d.iter().fold(0, |n, &v| n * 10 + i32::from(v - b'0'));
                if y > 0 {
                    self.year = y;
                }
            }
            self.editing = false;
            self.clear();
        }
    }
    fn shift(&mut self, delta: i32) {
        self.read();
        self.year = (self.year + delta).clamp(1, 9999)
    }
    fn delete(&mut self) {
        if self.all {
            self.clear()
        } else if self.caret < self.len {
            let p = self.caret as usize;
            self.digits.copy_within(p + 1..self.len as usize, p);
            self.len -= 1;
        }
    }
}
// Input 0 = key, 1 = UTF-16 character, 2 = pointer hit. Return 0 = idle,
// 1 = repaint, 2 = close, 3 = return focus, 4 = commit and return focus.
fn lens_calendar_picker_input(m: &mut Month, input: i32, key: u32, shift: bool, ctrl: bool) -> i32 {
    m.len = m.len.clamp(0, 4);
    m.caret = m.caret.clamp(0, m.len);
    let mut key = key;
    if input == 2 {
        if key >= 16 {
            return 0;
        }
        m.read();
        m.focus = key as i32;
        if key == 1 {
            m.all = true;
            return 1;
        }
        if (3..=14).contains(&key) {
            m.month = m.focus - 2
        }
        key = 13;
    } else if input == 1 {
        if m.focus != 1 || !matches!(key, 1 | 8 | 48..=57) {
            return 0;
        }
        m.edit();
        if key == 1 {
            m.all = true;
            return 1;
        }
        if m.all {
            m.clear()
        }
        if key == 8 {
            if m.caret > 0 {
                m.caret -= 1;
                m.delete()
            }
        } else if m.len < 4 {
            let p = m.caret as usize;
            m.digits.copy_within(p..m.len as usize, p + 1);
            m.digits[p] = key as u8;
            m.len += 1;
            m.caret += 1;
        }
        return 1;
    }
    if m.focus == 1 && (matches!(key, 35..=37 | 39 | 46) || (ctrl && key == 65)) {
        m.edit();
        match key {
            35 => m.caret = m.len,
            36 => m.caret = 0,
            37 => m.caret = (m.caret - 1).max(0),
            39 => m.caret = (m.caret + 1).min(m.len),
            46 => m.delete(),
            _ => {}
        }
        m.all = key == 65;
        return 1;
    }
    match key {
        27 => return 3,
        9 => {
            m.read();
            m.focus = match (m.focus, shift) {
                (3..=14, true) => 2,
                (3..=14, false) => 15,
                (2, false) | (15, true) => m.month + 2,
                (_, true) => m.focus - 1,
                _ => m.focus + 1,
            };
            if !(0..=15).contains(&m.focus) {
                return 2;
            }
        }
        38 | 40 if m.focus == 1 => m.shift(if key == 38 { 1 } else { -1 }),
        33 | 34 => m.shift(if key == 33 { -1 } else { 1 }),
        13 | 32 => {
            m.read();
            match m.focus {
                0 => m.shift(-1),
                2 => m.shift(1),
                1 => {
                    m.month = m.selected.month;
                    m.focus = m.month + 2
                }
                15 => {
                    m.year = m.today.year;
                    m.month = m.today.month;
                    return 4;
                }
                _ => return 4,
            }
        }
        _ if (3..=14).contains(&m.focus) => {
            let delta = match key {
                37 => -1,
                39 => 1,
                38 => -4,
                40 => 4,
                36 => 1 - m.month,
                35 => 12 - m.month,
                _ => return 0,
            };
            m.month = (m.month - 1 + delta).rem_euclid(12) + 1;
            m.focus = m.month + 2;
        }
        _ => return 0,
    }
    1
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_picker_draw(c: &Canvas, p: &Palette, m: &Month) {
    let panel = r(0., 0., p.w, p.h).inset(0.5);
    let fill = match p.material {
        2 => p.panel,
        4 => HIT,
        _ if m.opaque => rgb(0x1c1c1f).fade(0.94),
        _ if p.ready => HIT,
        _ => FAINT,
    };
    c.round(panel, 8., fill);
    c.border(panel, 8., WHITE.fade(0.24), 1.);
    let b = boxes(p.w, p.h);
    let top = b[0].y;
    for i in [0, 2] {
        let disabled = if i == 0 { m.year == 1 } else { m.year == 9999 };
        c.chevron(
            b[i],
            i == 2,
            p.text.fade(if disabled { 0.3 } else { 1. }),
            1.,
        );
        if m.focus == i as i32 {
            c.border(b[i], 5., p.text, 1.);
        }
    }
    let label = c.measure("年", 14., NORMAL);
    let year = r((p.w - 67. - label) / 2., top, 64., 30.);
    let value = if m.editing {
        String::from_utf8_lossy(&m.digits[..m.len.clamp(0, 4) as usize]).into_owned()
    } else {
        m.year.to_string()
    };
    c.text(&value, year, 17., p.text, SEMI, CENTER);
    c.text(
        "年",
        r(year.right() + 3., top, label, 30.),
        14.,
        p.text,
        NORMAL,
        CENTER,
    );
    if m.focus == 1 {
        let w = c.measure(&value, 17., SEMI);
        let x = year.cx() - w / 2.;
        if m.all {
            c.round(r(x, top + 4., w, 22.), 2., p.accent.fade(0.35));
        } else if m.editing {
            let caret = x + c.measure(value.get(..m.caret as usize).unwrap_or(&value), 17., SEMI);
            c.line(caret, top + 5., caret, top + 25., p.text, 1.);
        }
        c.line(
            year.x,
            year.bottom() - 1.,
            year.right(),
            year.bottom() - 1.,
            p.text,
            1.,
        );
    }
    for (i, &a) in b.iter().enumerate().skip(3) {
        if i == 15 {
            let y = a.y - if p.h <= 203. { 8. } else { 10. };
            c.line(top, y, p.w - top, y, WHITE.fade(0.16), 1.);
            c.text("回到本月", a, 12., p.text, MEDIUM, CENTER);
        } else {
            let d = Date::new(m.year, i as i32 - 2, 1);
            if d.same_month(m.selected) {
                c.round(a, 6., p.accent)
            }
            if d.same_month(m.today) {
                c.border(a, 6., WHITE.fade(0.3), 1.)
            }
            c.text(&format!("{}月", d.month), a, 13., p.text, MEDIUM, CENTER);
        }
        if m.focus == i as i32 {
            c.border(a, 6., p.text, 1.5);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_and_commit_year() {
        let mut m = Month {
            year: 2025,
            month: 7,
            focus: 1,
            ..Default::default()
        };
        lens_calendar_picker_input(&mut m, 0, 65, false, true);
        for d in b"202801" {
            lens_calendar_picker_input(&mut m, 1, (*d).into(), false, false);
        }
        assert_eq!(lens_calendar_picker_input(&mut m, 2, 14, false, false), 4);
        assert_eq!((m.year, m.month), (2028, 12));
        lens_calendar_picker_input(&mut m, 0, 39, false, false);
        assert_eq!(m.month, 1);
    }
    #[test]
    fn popup_targets_follow_drawn_rectangles() {
        for h in [203., 231.] {
            for (i, b) in boxes(304., h).iter().enumerate() {
                assert_eq!(lens_calendar_picker_hit(304., h, b.cx(), b.cy()), i as i32);
            }
        }
    }
}

// Read-only borrowed projections of the calendar and layout ABI. Only the
// fields a desktop window actually needs cross this boundary.
#[repr(transparent)]
pub struct CalendarView(pub(super) Calendar);
#[repr(transparent)]
pub struct GridLayout(pub(super) Layout);
impl CalendarView {
    pub fn tips(&self, layout: &GridLayout, picker: bool) -> [(Date, Rect); 42] {
        std::array::from_fn(|i| {
            let cell = self.0.grid[i];
            let r = layout.0.cells[i];
            let covered = picker && r.clipped(layout.0.picker).visible();
            let show = cell.selectable && (self.0.theme == SPACIOUS || cell.current) && !covered;
            (cell.date, if show { r } else { Rect::default() })
        })
    }
}
