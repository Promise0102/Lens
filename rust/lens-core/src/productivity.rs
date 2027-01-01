//! Models shared by the calendar, task editor, notes and timer widgets.
//! Host callbacks borrow their arguments synchronously and never retain them.
mod calendar;
pub(crate) mod countdown;
mod date;
pub mod desktop_calendar;
mod history;
mod notes;
pub(crate) mod profiles;
mod schedule;
mod sheet;
mod storage;
mod text;
pub(crate) mod timer;
mod todo;

pub use date::{Date, lens_month_length as month_length};
