//! Diagnostic log layout. The platform owns raw events, private details,
//! soft-keyboard input and recycling; the native plan uses ordinals only.
use super::{Panel, Rect, pages, sheets};

pub(super) fn screen(input: &[i32]) -> Vec<i32> {
    let [_, _, _, _, _, scale, _, levels, stages, _, _] = *input else {
        return vec![];
    };
    let page = pages::build(10, &input[..6]);
    let filters = sheets::build(35, &input[6..]);
    if filters.is_empty() || page.len() < 5 {
        return vec![];
    }
    let scale = scale.clamp(850, 2200);
    // Header geometry, search field, two horizontal chip lanes, page and
    // command groups. Each filter row is computed once per new selection.
    let mut out = vec![
        16,
        8,
        48,
        15,
        8 + levels * (94 * scale / 1000),
        8 + (stages + 1) * (135 * scale / 1000),
        page.len() as i32,
        filters[0],
    ];
    out.extend(page);
    for group in [0, 1] {
        let mut rows = vec![];
        let mut current = -1;
        for chunk in filters[1..].chunks_exact(4).filter(|x| x[0] == group) {
            if chunk[2] != 0 {
                current = (rows.len() / 2) as i32;
            }
            rows.extend([chunk[1], chunk[3]]);
        }
        out.extend([current, rows.len() as i32 / 2]);
        out.extend(rows);
    }
    out
}

impl Panel<'_> {
    pub(super) fn diagnostic(&mut self) {
        let kind = self.label("kind");
        let event = kind == "log_event";
        let stats = kind == "log_stats";
        let Some(actions) = self.data["actions"].as_array() else {
            return;
        };
        let count = actions.len().saturating_sub(usize::from(event));
        let slots = ["title", "detail", "status", "hint"];
        let heights: [f32; 4] = std::array::from_fn(|i| {
            if self.label(slots[i]).is_empty() {
                0.
            } else {
                self.height(i, 18.) + 5.
            }
        });
        let top = (heights.iter().sum::<f32>() + 19.).max(48.);
        let cols = ((self.w / (135. * self.scale.max(1.))) as usize).clamp(1, count.max(1));
        let step = ((self.w - 16.) + 6.) / cols as f32;
        let mut heights_by_row = vec![48_f32; count.div_ceil(cols)];
        for (index, h) in heights_by_row.iter_mut().enumerate() {
            for j in index * cols..((index + 1) * cols).min(count) {
                *h = h.max(self.height(4 + usize::from(event) + j, 0.) + 16.);
            }
        }
        let body = if count > 0 {
            heights_by_row.iter().map(|h| h + 6.).sum::<f32>() + 2.
        } else {
            0.
        };
        self.plate(top + body);
        if event {
            self.action_box("open", Rect(0., 0., self.w, top));
        }
        let problem = if self.flag("dark") {
            0xffffa0af
        } else {
            0xffac193d
        };
        let level = self.data["fields"][0].as_str();
        let mut y = 12.;
        for (i, h) in heights.into_iter().enumerate() {
            if h == 0. {
                continue;
            }
            let ink = match i {
                0 | 3 if kind == "summary" && self.flag("error") => problem,
                0 if event && level == Some("ERROR") => problem,
                0 if event && level == Some("WARN") => {
                    if self.flag("dark") {
                        0xffffd788
                    } else {
                        0xff895500
                    }
                }
                0 if event && matches!(level, Some("DEBUG" | "TRACE")) => self.muted,
                0 => self.accent,
                1 if !stats => self.ink,
                3 if stats && self.flag("error") => problem,
                _ => self.muted,
            };
            let style = if i == 0 {
                1
            } else if event {
                128
            } else {
                0
            };
            let size = if i == 0 || (event && i == 1) {
                14.
            } else {
                12.
            };
            self.local(
                i,
                self.label(slots[i]),
                Rect(12., y + (h - 5.) / 2., self.w - 24., 0.),
                size,
                ink,
                style,
            );
            y += h;
        }
        y = top;
        for (index, h) in heights_by_row.into_iter().enumerate() {
            for j in index * cols..((index + 1) * cols).min(count) {
                if let Some(role) = actions[j + usize::from(event)][0].as_str() {
                    let primary = role == "copy" || role == "live" && self.flag("open");
                    self.chip(
                        role,
                        Rect(8. + (j % cols) as f32 * step, y, step - 6., h),
                        primary,
                    );
                }
            }
            y += h + 6.;
        }
    }
}
