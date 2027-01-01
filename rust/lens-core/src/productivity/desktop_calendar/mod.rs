//! Desktop calendar and editor. All geometry is DIP. The host owns windows,
//! raster targets, raw input, time-zone conversion and immutable task snapshots.
mod board;
mod draft;
mod draw;
mod editor;
mod input;
mod lanes;
mod layout;
mod month;
mod pixels;
mod popup;
mod render;
mod session;
mod sheet;

pub use super::profiles::{Appearance, CalendarAction, Preferences, Profile};
pub use super::schedule::Local;
use super::{Date, calendar::Calendar, month_length};
pub use draft::{Draft, Pending};
use draw::*;
pub use draw::{Command, Palette};
pub use editor::EditorLayout;
pub use input::{AgendaView, Input as Navigation};
pub use layout::Rect;
use layout::{Layout, r};
pub use month::{CalendarView, GridLayout, Month};
pub use popup::Popup;
pub use session::{REMINDERS, SheetCommand, SheetError, SheetFields, SheetModel, StepField};
pub use sheet::{Hint, Metrics, Sheet};
use std::ffi::c_void;

// Values shared with calendar_types.h and calendar_layout.h.
const SPACIOUS: i32 = 0;
const TODO: i32 = 2;
const ISLAND: i32 = 3;
const ALL: i32 = 0;
const WEEK: i32 = 2;
const MONTH: i32 = 3;
const TODAY: i32 = 47;
