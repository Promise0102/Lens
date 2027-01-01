//! Minimize animation preferences use ordinals relative to MinimizeEnable.
mod session;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct Minimize {
    enabled: bool,
    duration_ms: i32,
    restore: bool,
    launch: bool,
    multi_monitor: bool,
    unhide_taskbar: bool,
    unhide_duration_ms: i32,
    engine: i32,
    dock_only: bool,
    close: bool,
}
impl Minimize {
    fn edit(&mut self, command: i32) -> bool {
        match command {
            0 | 1 => self.enabled = command == 0,
            2 | 3 => self.restore = command == 2,
            4 | 5 => self.launch = command == 4,
            6 | 7 => self.multi_monitor = command == 6,
            8 | 9 => self.unhide_taskbar = command == 8,
            10 | 11 => self.engine = command - 10,
            12 => {
                *self = Self {
                    enabled: self.enabled,
                    engine: self.engine,
                    duration_ms: 450,
                    restore: true,
                    launch: true,
                    multi_monitor: false,
                    unhide_taskbar: true,
                    unhide_duration_ms: 450,
                    dock_only: false,
                    close: false,
                }
            }
            13..=1963 => self.duration_ms = command - 13 + 50,
            1964..=6964 => self.unhide_duration_ms = command - 1964,
            _ => return false,
        }
        true
    }
}
/// # Safety
/// A non-null pointer must reference one exclusive native Preferences value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_minimize_edit(prefs: *mut Minimize, command: i32) -> bool {
    unsafe { prefs.as_mut() }.is_some_and(|p| p.edit(command))
}
