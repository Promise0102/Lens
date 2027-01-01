use super::*;
use layout::Form;
#[repr(C)]
pub(super) struct Button {
    pub title: Span,
    pub w: f32,
    pub h: f32,
    pub state: u32,
    pub id: i32,
}
impl Button {
    pub fn down(&self) -> bool {
        self.state & 1 != 0
    }
    pub fn disabled(&self) -> bool {
        self.state & 4 != 0
    }
    pub fn focused(&self) -> bool {
        self.state & 16 != 0
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_button(
    c: &Canvas,
    b: &Button,
    style: i32,
    fg: u32,
    accent: u32,
    swatch: u32,
    selected: bool,
    today: bool,
    muted: bool,
    size: i32,
) {
    let area = r(0., 0., b.w, b.h);
    if style == 3 {
        let a = area.centered(22., 22.);
        let pen = rgb(0x848588);
        c.ellipse(
            a,
            rgb(if swatch == u32::MAX { 0x1f2126 } else { swatch }),
            0.,
        );
        c.ellipse(a, pen, 1.);
        if swatch == u32::MAX {
            c.line(a.x + 4., a.y + 18., a.x + 18., a.y + 4., pen, 1.);
        }
        if selected {
            c.ellipse(a.inset(-3.), rgb(fg), 2.);
        }
    } else {
        if selected || style == 1 {
            c.round(area, 2.5, rgb(accent));
        } else if b.down() {
            c.round(area, 2.5, WHITE.fade(0.15));
        }
        if today {
            c.border(area, 2.5, rgb(accent), 1.);
        }
        let ink = if b.disabled() {
            rgb(0x6e7179)
        } else if muted {
            let mut result = 0;
            for shift in [0, 8, 16] {
                result |= ((((fg >> shift) & 255) * 45 + ((0x1f2126u32 >> shift) & 255) * 55)
                    / 100)
                    << shift;
            }
            rgb(result)
        } else {
            rgb(fg)
        };
        let mut label = r(2., 0., b.w - 4., b.h);
        if style == 2 {
            c.text(
                "›",
                r(b.w - 16., 0., 14., b.h),
                size as f32,
                ink,
                NORMAL,
                CENTER,
            );
            label.w -= 22.;
        }
        c.text(
            b.title.text(),
            label,
            size as f32,
            ink,
            NORMAL,
            if style == 2 { RIGHT } else { CENTER },
        );
    }
    if b.focused() {
        c.border(area.inset(2.), 3., rgb(fg), 1.);
    }
}
fn lens_calendar_editor_key(key: u32, id: i32, ctrl: bool, sheet: bool, button: bool) -> i32 {
    match key {
        27 => 1,
        9 => 2,
        13 if id == 105 && !ctrl => 0,
        13 if sheet && id == 121 && !ctrl => 3,
        13 if id == 101 || id == 105 || (sheet && ctrl) => 4,
        13 if !sheet || button => 5,
        _ => 0,
    }
}
fn relative(b: Rect, f: &Form) -> Rect {
    r(b.x - f.panel.x, b.y - f.panel.y, b.w, b.h)
}
fn editor_layout(f: &Form, scroll: f32, mut place: impl FnMut(i32, Rect)) {
    place(-1, relative(f.viewport, f));
    place(-2, r(0., -scroll, f.viewport.w, f.content_h));
    for (id, b) in [(101, f.title), (105, f.notes)] {
        place(id, r(b.x + 9., b.y + 7., b.w - 18., b.h - 14.));
    }
    for (id, b) in [
        (102, f.start),
        (103, f.end),
        (104, f.reminder),
        (109, f.repeat),
    ] {
        place(id, b)
    }
    for i in 0..6 {
        place(120 + i, r(i as f32 * 37., f.colors.y + 19., 30., 30.));
    }
    let footer = relative(f.footer, f);
    let heading = relative(f.heading, f);
    place(107, r(footer.right() - 138., footer.y + 2., 65., 30.));
    place(106, r(footer.right() - 65., footer.y + 2., 65., 30.));
    place(108, r(heading.right() - 32., heading.y + 6., 32., 32.));
}
fn editor_draw(
    c: &Canvas,
    f: &Form,
    fields: bool,
    editing: bool,
    glass: bool,
    date: Date,
    fg: u32,
    feedback: Span,
) {
    let ink = rgb(fg);
    let w = f.viewport.w;
    if fields {
        c.text("日程内容", r(0., 0., w, 14.), 11., ink, NORMAL, LEFT);
        for (i, name) in ["开始时间", "结束时间", "提醒", "重复"].iter().enumerate() {
            let y = 58. + i as f32 * 46.;
            c.text(name, r(0., y, 72., 40.), 12., ink, NORMAL, LEFT);
            c.shape(
                8,
                r(0., y + 39., w, 1.),
                if glass {
                    WHITE.fade(0.14)
                } else {
                    rgb(0x3f4044)
                },
                0.,
                0.,
            );
        }
        c.text(
            "颜色标注",
            r(0., f.colors.y, 100., 14.),
            11.,
            ink,
            NORMAL,
            LEFT,
        );
        for (i, name) in ["无颜色", "红色", "橙色", "黄色", "绿色", "蓝色"]
            .iter()
            .enumerate()
        {
            c.text(
                name,
                r(i as f32 * 37., f.colors.y + 51., 30., 14.),
                10.,
                ink,
                NORMAL,
                CENTER,
            );
        }
        c.text(
            "备注",
            r(0., f.notes.y - 19., w, 14.),
            11.,
            ink,
            NORMAL,
            LEFT,
        );
        for b in [f.title, f.notes] {
            c.round(
                b,
                7.,
                if glass {
                    rgb(0).fade(0.1)
                } else {
                    rgb(0x1c1e22)
                },
            );
            c.border(
                b,
                7.,
                if glass {
                    WHITE.fade(0.22)
                } else {
                    rgb(0x505256)
                },
                1.,
            );
        }
    } else {
        let b = relative(f.heading, f);
        c.text(
            &format!("{}年{}月{}日", date.year, date.month, date.day),
            r(b.x, b.y, b.w - 40., 16.),
            12.,
            ink,
            NORMAL,
            LEFT,
        );
        c.text(
            if editing {
                "编辑日程"
            } else {
                "新建日程"
            },
            r(b.x, b.y + 20., b.w - 40., 24.),
            18.,
            ink,
            SEMI,
            LEFT,
        );
        let foot = relative(f.footer, f);
        c.text(
            "本机保存",
            r(foot.x, foot.y, foot.w - 148., 32.),
            11.,
            ink,
            NORMAL,
            LEFT,
        );
        c.text(
            if feedback.text().is_empty() {
                "Lens 运行时按设置提醒，日程仅存本机"
            } else {
                feedback.text()
            },
            relative(f.feedback, f),
            11.,
            ink,
            NORMAL,
            LEFT,
        );
    }
}
pub(super) fn lens_calendar_quick_day(today: Date, id: i32, out: &mut Date) -> bool {
    let wd = today.weekday();
    let delta = match id {
        127 => 1,
        128 if wd != 0 => 6 - wd,
        129 => {
            if wd == 1 {
                7
            } else {
                (8 - wd) % 7
            }
        }
        _ => 0,
    };
    let Some(day) = today.add(delta) else {
        return false;
    };
    *out = day;
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn next_monday_and_end_of_range() {
        let mut d = Date::default();
        assert!(lens_calendar_quick_day(Date::new(2024, 1, 1), 129, &mut d));
        assert_eq!(d, Date::new(2024, 1, 8));
        assert!(!lens_calendar_quick_day(
            Date::new(9999, 12, 31),
            127,
            &mut d
        ));
    }
    #[test]
    fn notes_keep_plain_return() {
        assert_eq!(lens_calendar_editor_key(13, 105, false, true, false), 0);
        assert_eq!(lens_calendar_editor_key(13, 105, true, true, false), 4);
        assert_eq!(lens_calendar_editor_key(13, 121, false, true, false), 3);
    }
}

pub struct EditorLayout(Form);
impl EditorLayout {
    pub fn new(width: f32, height: f32) -> Self {
        let mut form = Form::default();
        layout::lens_calendar_form(width, height, &mut form);
        Self(form)
    }
    pub fn panel(&self) -> Rect {
        self.0.panel
    }
    pub fn place(&self, scroll: f32, place: impl FnMut(i32, Rect)) {
        editor_layout(&self.0, scroll, place)
    }
    pub fn reveal(&self, scroll: f32, control: Rect) -> f32 {
        layout::lens_calendar_reveal(&self.0, scroll, control)
    }
    pub fn viewport(&self, scroll: f32) -> (f32, Rect) {
        let form = &self.0;
        let y = scroll.clamp(0., (form.content_h - form.viewport.h).max(0.));
        (y, r(0., -y, form.viewport.w, form.content_h))
    }
    pub fn key(key: u32, id: i32, ctrl: bool, sheet: bool, button: bool) -> i32 {
        lens_calendar_editor_key(key, id, ctrl, sheet, button)
    }
    pub fn draw(
        &self,
        fields: bool,
        editing: bool,
        glass: bool,
        date: Date,
        foreground: u32,
        error: &str,
        mut emit: impl FnMut(&Command) -> f32,
    ) {
        draw::with_canvas(&mut emit, |canvas| {
            editor_draw(
                canvas,
                &self.0,
                fields,
                editing,
                glass,
                date,
                foreground,
                Span::new(error),
            )
        });
    }
}
