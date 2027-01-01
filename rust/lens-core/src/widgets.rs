//! Shared desktop widget controls. Keep native handles and DirectWrite resources
//! in the host, pass borrowed state and synchronous drawing callbacks only.
mod canvas;
mod instances;
mod menu;
pub use menu::popup;
pub use menu::{
    Motion, lens_surface_finish, lens_surface_highlight, lens_surface_opacity, lens_surface_start,
    lens_surface_tick,
};
pub use settings::{Limits, Window};
pub mod picker;
pub mod snap;

pub(crate) mod settings;
pub(crate) mod wire;

pub(crate) mod paint;

mod spectrum;

pub mod clock;

mod almanac;
pub mod performance;
mod timers;
mod today;

mod moments;

pub(crate) mod session;
pub use session::panel;
