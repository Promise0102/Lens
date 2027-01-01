use super::date::{Date, Grid, lens_month_grid};
const ISLAND: i32 = 3;
#[repr(C)]
pub(super) struct Calendar {
    pub today: Date,
    pub anchor: Date,
    pub selection: Date,
    pub theme: i32,
    pub grid: Grid,
}
impl Calendar {
    pub(super) fn summary(&self) -> Date {
        if self.anchor.same_month(self.today) {
            self.today
        } else {
            self.anchor
        }
    }
    fn refresh(&mut self) {
        let monday = matches!(self.theme, 0 | ISLAND);
        lens_month_grid(
            self.anchor.year,
            self.anchor.month,
            self.today,
            i32::from(monday),
            &mut self.grid,
        );
        if self.theme < ISLAND && !self.selection.same_month(self.anchor) {
            self.selection = if self.anchor.same_month(self.today) {
                self.today
            } else {
                Date {
                    day: 1,
                    ..self.anchor
                }
            };
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_summary(model: &Calendar, out: &mut Date) {
    *out = model.summary()
}
// Operations correspond to the native CalendarModel methods. Navigation
// changes the anchor, but selection only changes within selectable cells.
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_calendar_change(
    m: &mut Calendar,
    op: i32,
    date: Date,
    value: i32,
) -> bool {
    match op {
        0 => {
            m.today = if date.valid() { date } else { Date::default() };
            m.anchor = m.today;
            m.selection = m.today;
            m.theme = if (0..8).contains(&value) { value } else { 0 };
        }
        1 if date.valid() => m.anchor = Date { day: 1, ..date },
        2 => {
            let Some(month) = m.anchor.step_month(value) else {
                return false;
            };
            m.anchor = Date { day: 1, ..month };
        }
        3 if m.grid.iter().any(|c| c.selectable && c.date == date) => {
            m.selection = date;
            return true;
        }
        4 if matches!(value, -7 | -1 | 1 | 7) => {
            let mut dates = m.grid.iter().filter(|c| c.selectable).map(|c| c.date);
            let Some(first) = dates.next() else {
                return false;
            };
            let last = dates.next_back().unwrap_or(first);
            if !(first..=last).contains(&m.selection) {
                return false;
            }
            let next = m
                .selection
                .add(value)
                .unwrap_or(if value < 0 { first } else { last })
                .clamp(first, last);
            if next == m.selection {
                return false;
            }
            m.selection = next;
            return true;
        }
        5 if (0..8).contains(&value) && value != m.theme => m.theme = value,
        6 if date.valid() && date != m.today => {
            if m.theme == ISLAND && m.selection == m.today {
                m.selection = date;
            }
            if m.anchor.same_month(m.today) {
                m.anchor = date;
            }
            m.today = date;
        }
        7 => {
            m.anchor = Date { day: 1, ..m.today };
            if m.theme == ISLAND {
                m.selection = m.today;
            }
        }
        _ => return false,
    }
    m.refresh();
    true
}
