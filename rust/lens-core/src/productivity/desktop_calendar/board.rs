//! Task rows and their hit rectangles are emitted together. Date lookup and
//! overlap lanes are cached for the lifetime of the native task snapshot.
use super::{render::*, *};
impl Task {
    pub fn mark(&self, a: f32) -> Ink {
        rgb(self.color).fade(if self.color == 0 { 0. } else { a })
    }
    fn tint(&self, a: f32) -> Ink {
        if self.color == 0 {
            WHITE.fade(a * 0.35)
        } else {
            self.mark(a)
        }
    }
    pub fn alpha(&self, dim: f32) -> f32 {
        if self.completed { dim } else { 1. }
    }
    fn start(&self, h: &Host) -> Option<Local> {
        self.timed.then(|| h.local(self.start)).flatten()
    }
    fn when(&self, h: &Host, date: Date, today: Date) -> String {
        let name = |d: Date| {
            if d == today {
                "今天".to_owned()
            } else if today.add(1) == Some(d) {
                "明天".to_owned()
            } else {
                format!("周{}", weekday(d))
            }
        };
        if let Some(t) = self.start(h) {
            format!("{} {}", name(t.date), clock(t))
        } else {
            name(date)
        }
    }
    pub fn title(&self, c: &Canvas, s: &str, b: Rect, size: f32, color: Ink, weight: i32) {
        c.text(s, b, size, color, weight, TRIM);
        if self.completed && b.visible() {
            let w = c.measure(s, size, weight).min(b.w);
            c.line(b.x, b.cy() + 0.5, b.x + w, b.cy() + 0.5, color, 1.);
        }
    }
}
fn clock(t: Local) -> String {
    format!("{:02}:{:02}", t.hour, t.minute)
}
fn thumb(c: &Canvas, b: Rect, x: f32, scroll: f32, max: f32, min: f32) {
    if max <= 0. || !b.visible() {
        return;
    }
    let h = (b.h * b.h / (b.h + max)).max(min).min(b.h);
    c.round(
        r(x, b.y + (b.h - h) * scroll / max, 3., h),
        1.5,
        WHITE.fade(0.3),
    );
}
fn heading(n: usize) -> String {
    if n == 0 {
        "日程".into()
    } else {
        format!("日程  {n}")
    }
}
fn add(h: &Host, id: usize, b: Rect, check: Rect) {
    if b.visible() {
        (h.row)(
            h.data,
            &Row {
                task: id,
                area: b,
                edit: b,
                check,
                ..Row::default()
            },
        );
    }
}
fn notes(h: &Host, t: &Task) -> String {
    let s = t.notes.text();
    if !t.timed
        && t.reminded
        && let Some(time) = h.local(t.reminder)
    {
        let d = time.date;
        return format!(
            "{:04}-{:02}-{:02} {}{}{s}",
            d.year,
            d.month,
            d.day,
            clock(time),
            if s.is_empty() { "" } else { " · " }
        );
    }
    s.to_owned()
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_agenda_boxes(
    area: Rect,
    width: f32,
    heading: &mut Rect,
    list: &mut Rect,
    status: &mut Rect,
) {
    if !area.visible() {
        return;
    }
    let (left, dy) = if width <= 600. { (9., 6.) } else { (19., 8.) };
    *heading = r(area.x + left, area.y + dy, area.w - left, 0.);
    let y = heading.y + 30.;
    *list = r(heading.x, y, heading.w, (area.bottom() - y).max(0.));
    *status = r(heading.x, area.bottom() - 28., heading.w, 28.);
}
pub(super) fn agenda(h: &Host, m: &Calendar, v: &View, l: &Layout, a: &mut Agenda) {
    let c = &h.canvas;
    let p = v.p;
    let compact = p.w <= 600.;
    a.area = l.agenda;
    lens_calendar_agenda_boxes(a.area, p.w, &mut a.heading, &mut a.list, &mut a.status);
    if !v.status.text().is_empty() {
        a.list.h = (a.list.h - a.status.h).max(0.);
    }
    let b = a.list;
    c.line(
        a.area.x,
        a.area.y,
        a.area.x,
        a.area.bottom(),
        WHITE.fade(0.2),
        1.,
    );
    let tasks = h.ids(m.selection, true);
    c.text(
        &heading(tasks.len()),
        r(b.x, b.y - 26., b.w, 18.),
        13.,
        p.text,
        SEMI,
        LEFT,
    );
    c.line(b.x, b.y - 1., b.right(), b.y - 1., WHITE.fade(0.15), 1.);
    let mut rows = Vec::with_capacity(tasks.len());
    let mut offset = 0.;
    let x = b.x + if compact { 26. } else { 28. };
    let w = (b.w - if compact { 29. } else { 90. }).max(1.) - 6.;
    let measure = |s: &str, size: f32| c.paragraph(s, r(0., 0., w, 0.), size, p.text, 1);
    for &id in tasks {
        let t = h.get(id);
        let label = h.schedule(id);
        let note = notes(h, &t);
        let th = measure(t.title.text(), 13.).max(17.);
        let sh = if label.is_empty() {
            0.
        } else {
            5. + measure(&label, 11.)
        };
        let nh = if note.is_empty() {
            0.
        } else {
            5. + measure(&note, 10.)
        };
        let content = 6. + th + sh + nh;
        let area = r(
            b.x,
            b.y + offset,
            b.w,
            16. + content.max(24.) + if compact { 31. } else { 0. },
        );
        let title = r(x, area.y + 11., w, th);
        let edit = r(
            area.right() - 60.,
            area.y + 8. + if compact { content + 3. } else { 0. },
            26.,
            28.,
        );
        rows.push(Row {
            task: id,
            area,
            check: r(b.x + 6., area.y + 13., 14., 14.),
            title,
            time: r(x, title.bottom() + 5., w, (sh - 5.).max(0.)),
            notes: r(x, title.bottom() + sh + 5., w, (nh - 5.).max(0.)),
            edit,
            remove: r(edit.right() + 2., edit.y, 26., 28.),
        });
        offset += area.h + 6.;
    }
    a.total = (offset - 6.).max(0.);
    a.max = (a.total - b.h).max(0.);
    a.scroll = v.scroll.clamp(0., a.max);
    c.clip(b);
    if tasks.is_empty() {
        c.text(
            "当天暂无日程",
            r(b.x, b.y + 12., b.w, 20.),
            13.,
            p.text.fade(0.65),
            NORMAL,
            LEFT,
        );
    }
    for (i, mut row) in rows.into_iter().enumerate() {
        for rect in [
            &mut row.area,
            &mut row.check,
            &mut row.title,
            &mut row.time,
            &mut row.notes,
            &mut row.edit,
            &mut row.remove,
        ] {
            rect.y -= a.scroll;
        }
        (h.row)(h.data, &row);
        if !row.area.clipped(b).visible() {
            continue;
        }
        let t = h.get(row.task);
        c.round(row.area, 6., t.mark(0.34));
        if !t.projected {
            if t.completed {
                c.round(row.check, 2., p.accent)
            } else {
                c.border(row.check, 2., WHITE.fade(0.6), 1.)
            }
        }
        if t.completed {
            let (x, y) = (row.check.x, row.check.y);
            c.line(x + 3., y + 7., x + 6., y + 10., p.text, 1.5);
            c.line(x + 6., y + 10., x + 12., y + 3., p.text, 1.5);
        }
        c.paragraph(
            t.title.text(),
            row.title,
            13.,
            p.text.fade(t.alpha(0.55)),
            2 * i32::from(t.completed),
        );
        c.paragraph(&h.schedule(row.task), row.time, 11., p.text.fade(0.85), 0);
        c.paragraph(&notes(h, &t), row.notes, 10., p.text.fade(0.65), 0);
        let (x, y) = (row.edit.x + 6., row.edit.y + 8.);
        c.line(x, y + 10., x + 10., y, p.text, 1.5);
        c.line(x + 2., y + 12., x + 12., y + 2., p.text, 1.5);
        c.line(x, y + 10., x + 2., y + 12., p.text, 1.5);
        let bin = row.remove.inset(8.);
        c.border(bin, 1., p.text.fade(0.8), 1.);
        c.line(
            bin.x - 2.,
            bin.y - 2.,
            bin.right() + 2.,
            bin.y - 2.,
            p.text,
            1.,
        );
        if v.agenda_focus >= 0 && v.agenda_focus as usize / 3 == i {
            c.border(
                [row.check, row.edit, row.remove][v.agenda_focus as usize % 3],
                3.,
                p.accent,
                2.,
            );
        }
    }
    c.pop();
    thumb(c, b, b.right() - 3., a.scroll, a.max, 16.);
    c.paragraph(v.status.text(), a.status, 11., rgb(0xffb4aa), 0);
}
pub(super) fn draw(h: &Host, m: &Calendar, v: &View, l: &Layout, a: &mut Agenda) {
    let c = &h.canvas;
    let p = v.p;
    let dim = p.text.fade(0.6);
    let d = m.selection;
    a.area = if v.mode == ALL { l.content } else { l.body };
    a.list = a.area;
    let b = l.heading;
    c.text(
        &format!("星期{}", weekday(d)),
        r(b.x, b.y, b.w - 60., 30.),
        24.,
        p.text,
        BOLD,
        LEFT,
    );
    c.text(
        &format!("{}年{}月{}日", d.year, d.month, d.day),
        r(b.x, b.y + 32., b.w, 20.),
        14.,
        dim,
        NORMAL,
        LEFT,
    );
    c.text("今天", l.board_today, 13., p.accent, SEMI, CENTER);
    let first = l.views[0];
    c.round(
        r(first.x, first.y, l.views[3].right() - first.x, first.h),
        8.,
        WHITE.fade(0.08),
    );
    for (i, &b) in l.views.iter().enumerate() {
        let on = i as i32 == v.mode;
        if on {
            c.round(b.inset(2.), 6., p.accent);
        }
        c.text(
            ["全", "日", "周", "月"][i],
            b,
            12.,
            if on { WHITE } else { dim },
            SEMI,
            CENTER,
        );
    }
    let x = l.create.cx();
    let y = l.create.cy();
    let plus = p.accent.fade(if v.usable { 1. } else { 0.3 });
    c.line(x - 8., y, x + 8., y, plus, 2.);
    c.line(x, y - 8., x, y + 8., plus, 2.);
    match v.mode {
        ALL => {
            overview(h, m, v, l, a);
            month(h, m, v, l, a);
        }
        MONTH => month(h, m, v, l, a),
        _ => hours(h, m, v, l, a),
    }
    if !v.usable && !v.status.text().is_empty() {
        let b = if v.mode == ALL { l.day } else { l.body };
        c.paragraph(
            v.status.text(),
            r(b.x, b.bottom() - 16., b.w, 16.),
            11.,
            rgb(0xffb4aa),
            0,
        );
    }
}
fn month(h: &Host, m: &Calendar, v: &View, l: &Layout, a: &mut Agenda) {
    let c = &h.canvas;
    let p = v.p;
    let full = v.mode == MONTH;
    let grid = WHITE.fade(0.08);
    let cw = l.weekdays.w / 7.;
    for (i, s) in DAYS.iter().enumerate() {
        let b = r(l.weekdays.x + i as f32 * cw, l.weekdays.y, cw, l.weekdays.h);
        if full {
            c.text(&format!("星期{s}"), b, l.weekday_font, p.text, SEMI, CENTER)
        } else {
            c.text(s, b, l.weekday_font, p.text.fade(0.6), NORMAL, CENTER)
        }
    }
    for (i, cell) in m.grid.iter().enumerate() {
        let b = l.cells[i];
        if !b.visible() {
            continue;
        }
        if full {
            c.line(b.x, b.y, b.right(), b.y, grid, 1.);
            if i % 7 != 0 {
                c.line(b.x, b.y, b.x, b.bottom(), grid, 1.);
            }
        }
        if !cell.current {
            continue;
        }
        let selected = cell.date == m.selection;
        let focus = v.focus == i as i32 + 3;
        let number = cell.date.day.to_string();
        let list = h.ids(cell.date, full);
        if !full {
            let d = b.w.min(b.h - 6.).min(l.diameter).max(0.);
            let mut circle = b.centered(d, d);
            circle.y -= 2.;
            if cell.today {
                c.round(circle, d / 2., p.accent)
            } else if selected {
                c.border(circle, d / 2., p.accent, 1.6);
            }
            let color = if cell.today {
                WHITE
            } else if matches!(cell.date.weekday(), 0 | 6) {
                p.text.fade(0.72)
            } else {
                p.text
            };
            c.text(&number, circle, l.day_font, color, SEMI, CENTER);
            if !list.is_empty() {
                c.round(
                    r(
                        b.cx() - 2.,
                        (circle.bottom() + 2.).min(b.bottom() - 4.),
                        4.,
                        4.,
                    ),
                    2.,
                    p.accent,
                );
            }
            if focus {
                c.border(circle, d / 2., p.text, 1.5);
            }
            continue;
        }
        if selected || focus {
            c.border(b.inset(1.), 4., if focus { p.text } else { p.accent }, 1.5);
        }
        let badge = r(
            b.x + 3.,
            b.y + 3.,
            (c.measure(&number, 13., SEMI) + 6.).max(18.),
            18.,
        );
        if cell.today {
            c.round(badge, 9., p.accent);
        }
        c.text(
            &number,
            badge,
            13.,
            if cell.today { WHITE } else { p.text },
            SEMI,
            CENTER,
        );
        if b.w > 70. {
            let info = h.details(cell.date);
            c.text(
                info.label.text(),
                r(
                    badge.right() + 4.,
                    b.y + 3.,
                    b.right() - badge.right() - 8.,
                    18.,
                ),
                10.,
                if info.mark.text().is_empty() {
                    p.text.fade(0.55)
                } else {
                    rgb(0x409cff)
                },
                NORMAL,
                TRIM,
            );
        }
        if !v.usable {
            continue;
        }
        let area = r(b.x, b.y + 24., b.w, (b.h - 26.).max(0.));
        let max = (list.len() as f32 * 19. - 2. - area.h).max(0.);
        a.cells[i] = max;
        if !area.visible() {
            continue;
        }
        let scroll = v.cells[i].clamp(0., max);
        c.clip(area);
        for (j, &id) in list.iter().enumerate() {
            let bar = r(
                b.x + 2.,
                area.y + j as f32 * 19. - scroll,
                b.w - if max > 0. { 9. } else { 4. },
                17.,
            );
            let shown = bar.clipped(area);
            if !shown.visible() {
                continue;
            }
            let t = h.get(id);
            c.round(bar, 3., t.tint(if t.completed { 0.28 } else { 0.62 }));
            c.clip(bar);
            t.title(
                c,
                t.title.text(),
                r(bar.x + 5., bar.y, bar.w - 7., bar.h),
                11.,
                p.text.fade(t.alpha(0.6)),
                NORMAL,
            );
            c.pop();
            add(h, id, shown, Rect::default());
        }
        c.pop();
        thumb(c, area, b.right() - 5., scroll, max, 10.);
    }
}

fn hours(h: &Host, m: &Calendar, v: &View, l: &Layout, a: &mut Agenda) {
    let c = &h.canvas;
    let p = v.p;
    let dim = p.text.fade(0.6);
    let b = l.body;
    if b.w <= 60. || b.h <= 60. {
        return;
    }
    let week = v.mode == WEEK;
    let first = if week {
        sunday(m.selection)
    } else {
        m.selection
    };
    let dates: Vec<_> = (0..if week { 7 } else { 1 })
        .filter_map(|i| first.add(i))
        .collect();
    let cw = (b.w - 46.) / dates.len().max(1) as f32;
    let col = |i: usize| b.x + 46. + i as f32 * cw;
    let mut untimed = vec![Vec::new(); dates.len()];
    let mut start = 8;
    for (i, &d) in dates.iter().enumerate() {
        let x = col(i);
        c.text(
            &format!("周{}", weekday(d)),
            r(x + 8., b.y, cw - 8., 16.),
            11.,
            dim,
            NORMAL,
            LEFT,
        );
        c.text(
            &d.day.to_string(),
            r(x + 8., b.y + 16., cw - 8., 26.),
            20.,
            if d == m.today { p.accent } else { p.text },
            SEMI,
            LEFT,
        );
        if week && d == m.selection {
            c.round(r(x + 6., b.y + 41., cw - 12., 2.), 1., p.accent);
        }
        if v.usable {
            for &id in h.ids(d, true) {
                let t = h.get(id);
                if !v.clock || !t.timed {
                    untimed[i].push(id);
                } else if v.board_scroll < 0.
                    && let Some(local) = t.start(h)
                {
                    start = start.min(local.hour);
                }
            }
        }
    }
    let strip = untimed.iter().any(|v| !v.is_empty());
    if strip {
        c.text(
            "全天",
            r(b.x, b.y + 44., 40., 24.),
            10.,
            dim,
            NORMAL,
            CENTER,
        );
        for (i, items) in untimed.iter().enumerate() {
            let Some(&id) = items.first() else { continue };
            let t = h.get(id);
            let more = items.len() > 1;
            let chip = r(
                col(i) + 2.,
                b.y + 47.,
                cw - 4. - if more { 22. } else { 0. },
                18.,
            );
            c.round(chip, 4., t.tint(if t.completed { 0.2 } else { 0.34 }));
            c.clip(chip);
            t.title(
                c,
                t.title.text(),
                r(chip.x + 6., chip.y, chip.w - 8., chip.h),
                11.,
                p.text.fade(t.alpha(0.55)),
                NORMAL,
            );
            c.pop();
            if more {
                c.text(
                    &format!("+{}", items.len() - 1),
                    r(chip.right() + 2., chip.y, 20., chip.h),
                    10.,
                    dim,
                    NORMAL,
                    LEFT,
                );
            }
            add(h, id, chip.clipped(b), Rect::default());
        }
    }
    let top = b.y + if strip { 72. } else { 44. };
    let grid = r(b.x, top, b.w, (b.bottom() - top).max(0.));
    a.heading = grid;
    let base = if week { 44. } else { 52. };
    a.min_zoom = (grid.h / 24. / base).min(1.);
    let step = base * v.zoom.clamp(a.min_zoom, 3.);
    a.total = 24. * step;
    a.max = (a.total - grid.h).max(0.);
    let now = if v.now != 0 { h.local(v.now) } else { None };
    if dates.contains(&m.today)
        && let Some(t) = now
    {
        start = start.min(t.hour);
    }
    let scroll = if v.board_scroll < 0. {
        (start as f32 - 0.5) * step
    } else {
        v.board_scroll
    }
    .clamp(0., a.max);
    a.scroll = scroll;
    c.line(b.x, top, b.right(), top, WHITE.fade(0.12), 1.);
    c.clip(grid);
    let every = if step >= 24. {
        1
    } else if step >= 13. {
        2
    } else {
        3
    };
    for hour in 0..=24 {
        let y = top + hour as f32 * step - scroll;
        if y < top - step || y > grid.bottom() + step {
            continue;
        }
        if hour > 0 && hour < 24 && hour % every == 0 {
            c.text(
                &format!("{hour:02}:00"),
                r(b.x, y - 8., 38., 16.),
                10.,
                dim,
                NORMAL,
                LEFT,
            );
        }
        c.line(b.x + 46., y, b.right(), y, WHITE.fade(0.07), 1.);
    }
    for i in 0..dates.len() {
        c.line(col(i), top, col(i), grid.bottom(), WHITE.fade(0.06), 1.);
    }
    for (i, &d) in dates.iter().enumerate() {
        if v.usable && v.clock {
            for block in h.blocks(d) {
                let lane = (cw - 4.) / block.lanes.max(1) as f32;
                let rect = r(
                    col(i) + 2. + block.lane as f32 * lane,
                    top + block.start / 60. * step - scroll + 1.,
                    lane - 2.,
                    ((block.end - block.start) / 60. * step - 2.).max(10.),
                );
                let clip = rect.clipped(grid);
                if !clip.visible() {
                    continue;
                }
                let t = h.get(block.id);
                c.round(rect, 6., t.tint(if t.completed { 0.2 } else { 0.34 }));
                c.round(
                    r(rect.x, rect.y + 2., 3., rect.h - 4.),
                    1.5,
                    t.tint(t.alpha(0.55)),
                );
                let time = clock(block.from);
                c.clip(clip);
                if rect.h >= 14. {
                    let title = if rect.w >= 90. {
                        format!("{time} {}", t.title.text())
                    } else {
                        t.title.text().to_owned()
                    };
                    t.title(
                        c,
                        &title,
                        r(rect.x + 8., rect.y + 2., rect.w - 10., 16.),
                        12.,
                        p.text.fade(t.alpha(0.55)),
                        SEMI,
                    );
                }
                if rect.h >= 38. && block.has_end {
                    c.text(
                        &format!("{time} - {}", clock(block.to)),
                        r(rect.x + 8., rect.y + 19., rect.w - 10., 15.),
                        11.,
                        p.text.fade(0.65),
                        NORMAL,
                        TRIM,
                    );
                }
                c.pop();
                add(h, block.id, clip, Rect::default());
            }
        }
        if d == m.today
            && let Some(t) = now
        {
            let y = top + (t.hour * 60 + t.minute) as f32 / 60. * step - scroll;
            c.line(col(i), y, col(i) + cw, y, rgb(0xff453a), 1.5);
            c.round(r(col(i) - 3., y - 3., 6., 6.), 3., rgb(0xff453a));
        }
    }
    c.pop();
    if !v.usable {
        c.text(
            "日程暂不可用",
            r(grid.x, top + 12., grid.w, 20.),
            13.,
            dim,
            NORMAL,
            CENTER,
        );
    }
}
fn overview(h: &Host, m: &Calendar, v: &View, l: &Layout, a: &mut Agenda) {
    let c = &h.canvas;
    let p = v.p;
    let dim = p.text.fade(0.6);
    let mut upcoming = Vec::new();
    let mut next = None;
    if v.usable {
        for n in 0..14 {
            let Some(d) = m.today.add(n) else { break };
            for &id in h.ids(d, true) {
                let t = h.get(id);
                if t.completed || (t.timed && v.now != 0 && t.end <= v.now) {
                    continue;
                }
                if next.is_none() && t.timed && v.clock && v.now != 0 {
                    next = Some(id);
                }
                upcoming.push((id, d));
            }
        }
    }
    let card = l.next_item;
    c.round(
        card,
        12.,
        if next.is_some() {
            p.accent.fade(0.2)
        } else {
            WHITE.fade(0.06)
        },
    );
    c.text(
        "下一项",
        r(card.x + 14., card.y + 10., card.w - 28., 18.),
        12.,
        if next.is_some() { p.accent } else { dim },
        SEMI,
        LEFT,
    );
    let line = r(card.x + 14., card.bottom() - 36., card.w - 28., 26.);
    if let Some(id) = next {
        let t = h.get(id);
        let minutes = t.start.saturating_sub(v.now).saturating_add(59999) / 60000;
        let status = match minutes {
            ..=0 => "进行中".to_owned(),
            1..=59 => format!("{minutes} 分钟后开始"),
            60..=1439 => {
                let extra = if minutes % 60 == 0 {
                    String::new()
                } else {
                    format!(" {} 分钟", minutes % 60)
                };
                format!("{} 小时{extra}后开始", minutes / 60)
            }
            _ => t.when(h, m.today, m.today),
        };
        let sw = c.measure(&status, 13., NORMAL) + 2.;
        c.text(
            t.title.text(),
            r(line.x, line.y, line.w - sw - 10., line.h),
            16.,
            p.text,
            SEMI,
            TRIM,
        );
        c.text(
            &status,
            r(line.right() - sw, line.y, sw, line.h),
            13.,
            dim,
            NORMAL,
            LEFT,
        );
        add(h, id, card, Rect::default());
    } else {
        c.text(
            if v.usable {
                "近期没有安排"
            } else {
                "日程暂不可用"
            },
            line,
            14.,
            dim,
            NORMAL,
            LEFT,
        );
    }
    let day = l.day;
    if day.h > 24. {
        let list = h.ids(m.selection, true);
        c.text(
            &heading(list.len()),
            r(day.x, day.y, day.w - 36., 18.),
            12.,
            dim,
            SEMI,
            LEFT,
        );
        if list.is_empty() {
            c.text(
                if v.usable {
                    "这一天没有安排。"
                } else {
                    "日程暂不可用"
                },
                r(day.x, day.y + 26., day.w, 20.),
                13.,
                dim,
                NORMAL,
                LEFT,
            );
        }
        let area = r(day.x, day.y + 24., day.w, day.h - 24.);
        a.day = (list.len() as f32 * 34. - 4. - area.h).max(0.);
        let scroll = v.day_scroll.clamp(0., a.day);
        c.clip(area);
        for (n, &id) in list.iter().enumerate() {
            let b = r(area.x, area.y + 2. + n as f32 * 34. - scroll, area.w, 30.);
            let shown = b.clipped(area);
            if !shown.visible() {
                continue;
            }
            let t = h.get(id);
            if t.color != 0 {
                c.round(b, 8., t.mark(if t.completed { 0.2 } else { 0.34 }));
                c.round(r(b.x, b.y + 5., 3., b.h - 10.), 1.5, t.mark(t.alpha(0.55)));
            } else {
                c.round(b, 8., WHITE.fade(0.06));
            }
            let check = r(b.x + 10., b.y + 7., 16., 16.);
            if t.completed {
                let (x, y) = (check.x, check.y);
                c.round(check, 8., rgb(0x34c759));
                c.line(x + 4., y + 8.5, x + 7., y + 11.5, WHITE, 1.6);
                c.line(x + 7., y + 11.5, x + 12.5, y + 5., WHITE, 1.6);
            } else {
                c.border(
                    check,
                    8.,
                    p.text.fade(if t.projected { 0.35 } else { 0.7 }),
                    1.4,
                );
            }
            let time = t.start(h).map(clock).unwrap_or_default();
            let tw = if time.is_empty() {
                0.
            } else {
                c.measure(&time, 12., NORMAL) + 2.
            };
            t.title(
                c,
                t.title.text(),
                r(
                    check.right() + 10.,
                    b.y,
                    b.right() - check.right() - 20. - tw,
                    b.h,
                ),
                13.,
                p.text.fade(t.alpha(0.55)),
                MEDIUM,
            );
            c.text(
                &time,
                r(b.right() - 8. - tw, b.y, tw, b.h),
                12.,
                dim,
                NORMAL,
                LEFT,
            );
            add(
                h,
                id,
                shown,
                if t.projected {
                    Rect::default()
                } else {
                    check.inset(-4.).clipped(area)
                },
            );
        }
        c.pop();
        thumb(c, area, area.right() + 4., scroll, a.day, 16.);
    }
    let up = l.upcoming;
    if !up.visible() {
        return;
    }
    c.line(up.x, up.y, up.right(), up.y, WHITE.fade(0.14), 1.);
    c.text(
        "近期安排",
        r(up.x, up.y + 10., up.w - 40., 28.),
        12.,
        dim,
        SEMI,
        LEFT,
    );
    let cols = if up.w >= 520. { 2 } else { 1 };
    let w = (up.w - 16. * (cols - 1) as f32) / cols as f32;
    let area = r(up.x, up.y + 42., up.w, (up.h - 42.).max(0.));
    a.upcoming = (upcoming.len().div_ceil(cols) as f32 * 50. - 6. - area.h).max(0.);
    let scroll = v.upcoming_scroll.clamp(0., a.upcoming);
    if upcoming.is_empty() {
        c.text(
            if v.usable {
                "未来两周没有安排"
            } else {
                "日程暂不可用"
            },
            r(up.x, up.y + 44., up.w, 20.),
            13.,
            dim,
            NORMAL,
            LEFT,
        );
    }
    c.clip(area);
    for (i, (id, d)) in upcoming.into_iter().enumerate() {
        let b = r(
            up.x + (i % cols) as f32 * (w + 16.),
            area.y + 2. + (i / cols) as f32 * 50. - scroll,
            w,
            42.,
        );
        let shown = b.clipped(area);
        if !shown.visible() {
            continue;
        }
        let t = h.get(id);
        c.round(r(b.x, b.y + 2., 3., b.h - 4.), 1.5, t.tint(1.));
        c.text(
            &t.when(h, d, m.today),
            r(b.x + 12., b.y, b.w - 12., 16.),
            11.,
            dim,
            NORMAL,
            LEFT,
        );
        c.text(
            t.title.text(),
            r(b.x + 12., b.y + 17., b.w - 12., 22.),
            14.,
            p.text,
            SEMI,
            TRIM,
        );
        add(h, id, shown, Rect::default());
    }
    c.pop();
    thumb(c, area, area.right() + 4., scroll, a.upcoming, 16.);
}
