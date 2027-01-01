//! One set of notice controls is shared by the home title, snackbar and
//! interrupted-result dialog. Only roles and badge counts leave the host.
use super::{Op, Panel, Rect, color};

struct Notice {
    inline: usize,
    columns: usize,
    rows: usize,
}

impl Notice {
    fn plan(w: f32, n: usize, title: bool, preview: bool, review: bool, scale: f32) -> Self {
        let columns = (((w - 16.) / 48.).floor() as usize).max(1);
        let inline = if preview {
            0
        } else if title && w >= n as f32 * 48. + 136. * scale.max(1.) {
            n
        } else {
            (1 + usize::from(review && w >= 230.)).min(n)
        };
        Self {
            inline,
            columns,
            rows: (n - inline).div_ceil(columns),
        }
    }
    fn height(&self, body: f32) -> f32 {
        16. + body.max(48.) + self.rows as f32 * 52.
    }
}

// Reserve the largest possible snackbar before its first frame. If it might
// cover the last card, the same controls are placed in the title instead.
pub(super) fn reserve(w: i32, line: i32, buttons: i32, review: bool, density: i32) -> i32 {
    let dp = (density.max(1) as f32 / 1000.).clamp(0.25, 10.);
    let width = ((w as f32 / dp).min(600.) - 32.).max(48.);
    let count = buttons.clamp(0, 4) as usize + 1 + usize::from(review);
    let notice = Notice::plan(width, count, false, false, review, 1.);
    let body = 3. * (line as f32 / dp).max(20.) + 8.;
    ((notice.height(body) + 21.) * dp).ceil() as i32
}

impl Panel<'_> {
    pub(super) fn feedback(&mut self) {
        let Some(items) = self.data["actions"].as_array() else {
            return;
        };
        let kind = self.label("kind");
        let title = kind == "title_notice";
        let preview = kind == "result_copy" || kind == "result_failure";
        let review = self.action("warning").is_some() || self.action("history").is_some();
        let n = items.len();
        let w = self.w;
        let plan = Notice::plan(w, n, title, preview, review, self.scale);
        let dark = self.flag("dark");
        let (fill, ink, accent) = if preview {
            (self.card, self.ink, self.accent)
        } else if self.flag("error") {
            if dark {
                (0xff62333c, 0xffffebef, 0xffffc1cc)
            } else {
                (0xffffe2e7, 0xff4c101e, 0xff981539)
            }
        } else if dark {
            (0xffe5e9fa, 0xff171e33, 0xff3548ae)
        } else {
            (0xff243049, 0xfffbfbff, 0xffb8c6ff)
        };
        let first = self.height(0, 20.);
        let detail = if preview {
            self.height(1, 20.) + 4.
        } else {
            0.
        };
        let body = (first + detail).max(48.);
        self.frame.height = plan.height(body);
        self.rect(Rect(0., 0., w, self.frame.height), 16., fill);
        let middle = 8. + body * 0.5;
        let side = if !preview && !title && self.flag("leading") && w >= 248. {
            self.frame
                .ops
                .push(Op::Text("", [12., middle, 20., 20.], accent, 0x20000));
            42.
        } else {
            12.
        };
        let right = plan.inline as f32 * 48. + 8.;
        self.local(
            0,
            self.label("title"),
            Rect(side, middle - detail * 0.5, w - side - right, 0.),
            if title { 12. } else { 14. },
            ink,
            if preview {
                1
            } else if title {
                2 << 4
            } else {
                3 << 4
            },
        );
        if preview {
            let lines = if kind == "result_copy" { 2 << 4 } else { 0 };
            self.local(
                1,
                self.label("detail"),
                Rect(side, middle + first * 0.5 + 2., w - 24., 0.),
                14.,
                self.muted,
                lines,
            );
        }
        let bottom = n - plan.inline;
        for (i, item) in items.iter().enumerate() {
            let Some(role) = item[0].as_str() else {
                continue;
            };
            let inline = i >= bottom;
            let Rect(x, y, width, h) = if inline {
                Rect(w - 8. - 48. * (n - i) as f32, middle - 24., 48., 48.)
            } else {
                let col = i % plan.columns;
                let count = (bottom - (i - col)).min(plan.columns);
                let cell = ((w - 16.) / count as f32).clamp(48., 180.);
                Rect(
                    w - 8. - (count - col) as f32 * cell,
                    12. + body + (i / plan.columns) as f32 * 52.,
                    cell,
                    48.,
                )
            };
            let Some((_, enabled)) = self.action_box(role, Rect(x, y, width, h)) else {
                continue;
            };
            let tint = if enabled { accent } else { color(accent, 0.48) };
            let cy = y + h / 2.;
            let badge = matches!(role, "warning" | "history") && !preview;
            let show_label = !inline && !badge && width >= 105. * self.scale.max(1.);
            let cx = if show_label { x + 18. } else { x + width / 2. };
            self.frame.ops.push(Op::Text(
                "",
                [cx - 10., cy, 20., 20.],
                tint,
                0x20000 | (i as i32 + 1),
            ));
            if show_label {
                self.local_action(role, Rect(x + 34., cy, width - 38., 0.), 13., tint, 9);
            }
            if badge {
                let count = self.data["fields"][0].as_str().unwrap_or("");
                if !count.is_empty() && count.bytes().all(|b| b.is_ascii_digit()) {
                    let display = if count.len() > 2 { "99+" } else { count };
                    self.rect(Rect(cx + 1., cy - 23., 23., 16.), 8., 0xffb32048);
                    self.text(display, cx + 2., cy - 15., 21., 9., 0xffffffff, 3);
                }
            }
        }
    }
}
