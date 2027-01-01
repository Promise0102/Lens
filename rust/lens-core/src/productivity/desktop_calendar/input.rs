use super::super::calendar::lens_calendar_change;
use super::*;
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Input {
    pub mode: i32,
    pub focus: i32,
    pub agenda_focus: i32,
    pub count: i32,
    pub available: bool,
    pub scroll: f32,
    pub board: f32,
    pub day: f32,
    pub upcoming: f32,
    pub zoom: f32,
    pub cells: [f32; 42],
    pub hover: i32,
    pub pressed: i32,
    pub aligned: u32,
    pub keyboard: bool,
    pub agenda: bool,
}
const _: () = assert!(size_of::<Input>() == 224);
fn visible(m: &Calendar, i: usize) -> bool {
    m.grid
        .get(i)
        .is_some_and(|cell| cell.selectable && (m.theme == SPACIOUS || cell.current))
}
fn lens_calendar_activate(m: &mut Calendar, s: &mut Input, kind: i32, index: i32) {
    s.agenda_focus = -1;
    match kind {
        4 => s.focus = 45,
        5 => s.focus = 46,
        8 => s.board = -1.,
        7 => {
            lens_calendar_change(m, 7, Date::default(), 0);
            s.focus = -1;
            s.board = -1.;
        }
        1 | 3 => {
            let delta = if kind == 1 { -1 } else { 1 };
            s.focus = kind - 1;
            if m.theme == TODO && matches!(s.mode, 1 | WEEK) {
                if let Some(day) = m.selection.add(delta * if s.mode == WEEK { 7 } else { 1 }) {
                    lens_calendar_change(m, 1, day, 0);
                    lens_calendar_change(m, 3, day, 0);
                }
            } else {
                lens_calendar_change(m, 2, Date::default(), delta);
            }
        }
        _ => {}
    }
    if kind == 7 {
        lens_calendar_change(m, 3, m.today, 0);
    }
    if kind == 6 && visible(m, index as usize) {
        lens_calendar_change(m, 3, m.grid[index as usize].date, 0);
        s.focus = index + 3;
        s.scroll = 0.;
        s.day = 0.;
        s.board = -1.;
    }
}
// Only the host performs operations that can dispatch window callbacks.
// 0 = ignore, 1 = repaint, 2 = reveal, 3 = agenda action,
// 4 = picker, 5 = new item, 6 = toggle agenda, 7 = restore today.
fn lens_calendar_key(m: &mut Calendar, l: &Layout, s: &mut Input, key: u32, back: bool) -> i32 {
    let island = m.theme == ISLAND;
    if key == 9 {
        let step = if back { -1 } else { 1 };
        if island {
            let mut stops = vec![1];
            if l.today.visible() {
                stops.push(TODAY)
            }
            if m.anchor.year != 1 || m.anchor.month != 1 {
                stops.push(0)
            }
            if m.anchor.year != 9999 || m.anchor.month != 12 {
                stops.push(2)
            }
            for i in 0..42 {
                if visible(m, i) {
                    stops.push(i as i32 + 3)
                }
            }
            let n = stops.len() as i32;
            let index = stops
                .iter()
                .position(|&f| f == s.focus)
                .map_or(if back { 0 } else { -1 }, |i| i as i32);
            s.focus = stops[(index + step).rem_euclid(n) as usize];
            return 1;
        }
        let base = if s.available && l.list.visible() {
            47
        } else if s.available && l.create.visible() {
            46
        } else {
            45
        };
        let n = base + if m.theme < 2 { s.count * 3 } else { 0 };
        let focus = if s.agenda_focus < 0 {
            s.focus
        } else {
            base + s.agenda_focus
        };
        let next = (focus + step).rem_euclid(n);
        s.focus = if next < base { next } else { 46 };
        s.agenda_focus = if next < base { -1 } else { next - base };
        return 2;
    }
    let activate = matches!(key, 13 | 32);
    if s.agenda_focus >= 0 && s.count > 0 {
        if activate {
            return 3;
        }
        if m.theme < 2 {
            let step = match key {
                37 => -1,
                39 => 1,
                38 => -3,
                40 => 3,
                _ => return 0,
            };
            s.agenda_focus = (s.agenda_focus + step).clamp(0, s.count * 3 - 1);
            return 2;
        }
    }
    if activate {
        return match s.focus {
            TODAY if island && l.today.visible() => 7,
            45 if l.create.visible() => 5,
            46 if l.list.visible() => 6,
            1 => 4,
            0 | 2 => 8 + s.focus,
            3..=44 => {
                let i = (s.focus - 3) as usize;
                if visible(m, i) {
                    lens_calendar_change(m, 3, m.grid[i].date, 0);
                    s.scroll = 0.;
                }
                1
            }
            _ => 0,
        };
    }
    if !(3..45).contains(&s.focus) {
        return 0;
    }
    let delta = match key {
        37 => -1,
        39 => 1,
        38 => -7,
        40 => 7,
        _ => return 0,
    };
    let mut i = (s.focus - 3 + delta).clamp(0, 41);
    while (0..42).contains(&i) && !visible(m, i as usize) {
        i -= delta.signum();
    }
    if !(0..42).contains(&i) {
        return 0;
    }
    lens_calendar_change(m, 3, m.grid[i as usize].date, 0);
    s.focus = i + 3;
    1
}
#[repr(C)]
struct Wheel {
    grid: Rect,
    min_zoom: f32,
    scroll: f32,
    max: f32,
    day: f32,
    up: f32,
}
fn lens_calendar_wheel(
    l: &Layout,
    s: &mut Input,
    a: &Wheel,
    cell_max: &[f32; 42],
    x: f32,
    y: f32,
    delta: f32,
    ctrl: bool,
) -> bool {
    match s.mode {
        ALL if l.day.contains(x, y) => s.day = (s.day + delta * 34.).clamp(0., a.day),
        ALL if l.upcoming.contains(x, y) => s.upcoming = (s.upcoming + delta * 50.).clamp(0., a.up),
        MONTH => {
            let (6, i) = l.hit(x, y) else { return false };
            let i = i as usize;
            s.cells[i] = (s.cells[i] + delta * 38.).clamp(0., cell_max[i]);
        }
        1 | WEEK => {
            let base = if s.board < 0. { a.scroll } else { s.board };
            if ctrl {
                let old = s.zoom.max(a.min_zoom).max(f32::EPSILON);
                let anchor = (y - a.grid.y).clamp(0., a.grid.h);
                s.zoom = (old * if delta < 0. { 1.2 } else { 1. / 1.2 }).clamp(a.min_zoom, 3.);
                s.board = ((base + anchor) * s.zoom / old - anchor).max(0.);
            } else {
                s.board = (base + delta * 48.).clamp(0., a.max);
            }
        }
        _ => return false,
    }
    true
}
fn lens_calendar_agenda_hit(rows: *const render::Row, count: usize, x: f32, y: f32) -> i32 {
    if count == 0 {
        return -1;
    }
    // SAFETY: CalendarAgendaLayout retains its row vector during this read.
    let rows = unsafe { std::slice::from_raw_parts(rows, count) };
    for (i, row) in rows.iter().enumerate() {
        for (action, area) in [row.check, row.edit, row.remove].iter().enumerate() {
            if area.contains(x, y) {
                return (i * 3 + action) as i32;
            }
        }
    }
    -1
}
#[repr(C)]
pub struct AgendaView {
    area: Rect,
    list: Rect,
    grid: Rect,
    min_zoom: f32,
    scroll: f32,
    pub maximum: f32,
    day: f32,
    upcoming: f32,
    cells: [f32; 42],
    rows: *const render::Row,
    pub count: usize,
}
impl Default for AgendaView {
    fn default() -> Self {
        Self {
            area: Rect::default(),
            list: Rect::default(),
            grid: Rect::default(),
            min_zoom: 0.25,
            scroll: 0.,
            maximum: 0.,
            day: 0.,
            upcoming: 0.,
            cells: [0.; 42],
            rows: std::ptr::null(),
            count: 0,
        }
    }
}
impl AgendaView {
    /// # Safety
    /// The row vector must belong to the current immutable calendar frame.
    pub unsafe fn click(&self, board: bool, x: f32, y: f32) -> Option<i32> {
        if !self.area.contains(x, y) {
            return None;
        }
        if self.list.contains(x, y) {
            let item = lens_calendar_agenda_hit(self.rows, self.count, x, y);
            if item >= 0 {
                return Some(item);
            }
        }
        (!board).then_some(if self.list.contains(x, y) { -1 } else { -2 })
    }
    /// # Safety
    /// No repaint may replace the rows between taking the view and this call.
    pub unsafe fn reveal(&self, nav: &mut Input, execute: bool) -> bool {
        if nav.agenda_focus < 0 || self.count == 0 {
            return false;
        }
        let last = (self.count as i32) * 3 - 1;
        if execute && nav.agenda_focus > last {
            return false;
        }
        nav.agenda_focus = nav.agenda_focus.min(last);
        let row = unsafe { &*self.rows.add((nav.agenda_focus / 3) as usize) };
        let r = [row.check, row.edit, row.remove][(nav.agenda_focus % 3) as usize];
        if execute {
            return r.visible();
        }
        if r.y < self.list.y {
            nav.scroll = (nav.scroll + r.y - self.list.y).max(0.)
        } else if r.bottom() > self.list.bottom() {
            nav.scroll = (nav.scroll + r.bottom() - self.list.bottom()).min(self.maximum)
        }
        true
    }
}
impl CalendarView {
    pub fn today(&self) -> Date {
        self.0.today
    }
    pub fn anchor(&self) -> Date {
        self.0.anchor
    }
    pub fn selection(&self) -> Date {
        self.0.selection
    }
    pub fn set_date(&mut self, day: Date) {
        lens_calendar_change(&mut self.0, 1, day, 0);
        lens_calendar_change(&mut self.0, 3, day, 0);
    }
    pub fn update(&mut self, day: Date) {
        lens_calendar_change(&mut self.0, 6, day, 0);
    }
    pub fn theme(&mut self, theme: i32) {
        lens_calendar_change(&mut self.0, 5, Date::default(), theme);
    }
    pub fn month(&mut self, year: i32, month: i32, board: bool) -> bool {
        let day = Date::new(year, month, 1);
        lens_calendar_change(&mut self.0, 1, day, 0);
        if board && !self.0.selection.same_month(day) {
            lens_calendar_change(&mut self.0, 3, day, 0);
            true
        } else {
            false
        }
    }
    pub fn step(&mut self, delta: i32) {
        lens_calendar_change(&mut self.0, 2, Date::default(), delta);
    }
    pub fn hit(&self, layout: &GridLayout, x: f32, y: f32) -> (i32, i32) {
        let (kind, index) = layout.0.hit(x, y);
        if kind == 6
            && self.0.theme != SPACIOUS
            && !self.0.grid.get(index as usize).is_some_and(|c| c.current)
        {
            (0, -1)
        } else {
            (kind, index)
        }
    }
    pub fn activate(&mut self, nav: &mut Input, kind: i32, index: i32) {
        lens_calendar_activate(&mut self.0, nav, kind, index)
    }
    pub fn key(&mut self, layout: &GridLayout, nav: &mut Input, key: u32, back: bool) -> i32 {
        lens_calendar_key(&mut self.0, &layout.0, nav, key, back)
    }
}
impl GridLayout {
    pub fn title(&self) -> Rect {
        self.0.title
    }
    pub fn picker(&self) -> Rect {
        self.0.picker
    }
    pub fn corner(&self) -> f32 {
        self.0.corner
    }
    pub fn nav(&self) -> [Rect; 2] {
        [self.0.previous, self.0.next]
    }
    pub fn covered(&self, index: i32) -> bool {
        self.0
            .cells
            .get(index as usize)
            .is_some_and(|r| r.clipped(self.0.picker).visible())
    }
    pub fn create(&self) -> bool {
        self.0.create.w > 0.
    }
    pub fn list(&self) -> bool {
        self.0.list.w > 0.
    }
    pub fn wheel(
        &self,
        s: &mut Input,
        a: &AgendaView,
        x: f32,
        y: f32,
        delta: f32,
        ctrl: bool,
    ) -> bool {
        let limits = Wheel {
            grid: a.grid,
            min_zoom: a.min_zoom,
            scroll: a.scroll,
            max: a.maximum,
            day: a.day,
            up: a.upcoming,
        };
        lens_calendar_wheel(&self.0, s, &limits, &a.cells, x, y, delta, ctrl)
    }
}
const _: () = assert!(size_of::<AgendaView>() == 256);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn board_navigation_follows_selected_day() {
        let mut m = Calendar {
            today: Date::default(),
            selection: Date::new(2024, 2, 28),
            anchor: Date::new(2024, 2, 1),
            theme: TODO,
            grid: [Default::default(); 42],
        };
        let mut s = Input {
            mode: 1,
            focus: 1,
            agenda_focus: -1,
            count: 0,
            available: true,
            scroll: 0.,
            board: -1.,
            day: 0.,
            upcoming: 0.,
            zoom: 1.,
            cells: [0.; 42],
            hover: -1,
            pressed: -1,
            aligned: 0,
            keyboard: false,
            agenda: false,
        };
        lens_calendar_activate(&mut m, &mut s, 3, -1);
        assert_eq!(m.selection, Date::new(2024, 2, 29));
        s.mode = WEEK;
        lens_calendar_activate(&mut m, &mut s, 3, -1);
        assert_eq!(m.selection, Date::new(2024, 3, 7));
        assert!(m.selection.same_month(m.anchor));
        let a = Wheel {
            grid: r(0., 60., 100., 400.),
            min_zoom: 0.3,
            scroll: 100.,
            max: 2000.,
            day: 0.,
            up: 0.,
        };
        assert!(lens_calendar_wheel(
            &Layout::default(),
            &mut s,
            &a,
            &[0.; 42],
            0.,
            160.,
            -1.,
            true
        ));
        assert!((s.board - 140.).abs() < 0.001);
    }
}
