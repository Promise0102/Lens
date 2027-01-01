#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("Lens setup requires Windows x64.");
}

#[cfg(windows)]
fn main() {
    setup::run();
}

#[cfg(windows)]
mod install;
#[cfg(windows)]
mod paths;
#[cfg(windows)]
mod payload;
#[cfg(windows)]
mod release;
#[cfg(windows)]
mod retired;
#[cfg(windows)]
mod setup;
#[cfg(windows)]
mod shortcut;
#[cfg(all(test, windows))]
mod tests;
