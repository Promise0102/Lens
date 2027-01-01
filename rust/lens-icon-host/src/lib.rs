//! Out-of-process icon and context-menu service. CMake supplies the same
//! Windows resources and CRT startup as the desktop application.
#![cfg(windows)]

mod image;
mod ipc;
mod menu;
mod shell;

use std::sync::atomic::AtomicI32;
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        System::{
            Com::{
                COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
            },
            Diagnostics::Debug::{
                SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX, SetErrorMode,
            },
            Environment::GetCommandLineW,
        },
        UI::Shell::CommandLineToArgvW,
    },
    core::PCWSTR,
};

#[cfg(test)]
mod tests;

// Windows paths are opaque UTF-16, including unpaired surrogates. Keep the
// terminator in owned storage for the whole duration of each Shell call.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Wide(Vec<u16>);
impl Wide {
    fn new(s: &[u16]) -> Self {
        let mut units = s.to_owned();
        units.push(0);
        Self(units)
    }
    fn from_str(s: &str) -> Self {
        Self(s.encode_utf16().chain([0]).collect())
    }
    fn buffer(units: &[u16]) -> Option<Self> {
        let end = units.iter().position(|&x| x == 0)?;
        (end != 0).then(|| Self::new(&units[..end]))
    }
    fn units(&self) -> &[u16] {
        &self.0[..self.0.len() - 1]
    }
    fn ptr(&self) -> PCWSTR {
        PCWSTR(self.0.as_ptr())
    }
    fn matches(&self, s: &str) -> bool {
        self.units().len() == s.len() && self.ends(s)
    }
    fn ends(&self, ascii: &str) -> bool {
        let data = self.units();
        data.len() >= ascii.len()
            && data[data.len() - ascii.len()..]
                .iter()
                .zip(ascii.bytes())
                .all(|(&a, b)| a < 128 && (a as u8).eq_ignore_ascii_case(&b))
    }
    fn native(&self) -> bool {
        self.ends(".exe") || self.ends(".ico")
    }
    fn handle(&self) -> Option<usize> {
        let value = self.units().iter().try_fold(0usize, |n, &c| {
            let digit = c.checked_sub(48)?;
            if digit > 9 {
                return None;
            }
            n.checked_mul(10)?.checked_add(digit as usize)
        })?;
        (value != 0 && value != usize::MAX).then_some(value)
    }
    fn number(&self) -> Option<i32> {
        String::from_utf16(self.units())
            .ok()?
            .trim_start_matches(|c: char| c.is_ascii_whitespace())
            .parse()
            .ok()
    }
}

struct Apartment;
impl Apartment {
    fn init(shell: bool) -> Option<Self> {
        let flags = if shell {
            COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE
        } else {
            COINIT_APARTMENTTHREADED
        };
        unsafe {
            CoInitializeEx(None, flags).ok().ok()?;
        }
        Some(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

#[derive(Debug)]
struct Menu {
    owner: usize,
    x: i32,
    y: i32,
    paths: Vec<Wide>,
    dock: Option<menu::Dock>,
}

enum Mode {
    Open(Wide),
    Menu(Menu),
    Worker([usize; 4], bool),
    #[cfg(feature = "fixture")]
    Probe(Menu),
}

fn parse(args: &[Wide]) -> Option<Mode> {
    let first = args.first()?;
    if args.len() == 2 && first.matches("--open") {
        return Some(Mode::Open(args[1].clone()));
    }
    if (5..=4 + ipc::MAX_PATHS).contains(&args.len()) && first.matches("--context-menu") {
        return Some(Mode::Menu(Menu {
            owner: args[1].handle()?,
            x: args[2].number()?,
            y: args[3].number()?,
            paths: args[4..].to_vec(),
            dock: None,
        }));
    }
    #[cfg(feature = "fixture")]
    if args.len() >= 2
        && (first.matches("--probe-context-menu") || first.matches("--probe-dock-context-menu"))
    {
        let dock = first
            .matches("--probe-dock-context-menu")
            .then_some(menu::Dock {
                actions: 1 << 5,
                material: 0,
                english: true,
            });
        return Some(Mode::Probe(Menu {
            owner: 0,
            x: 0,
            y: 0,
            paths: args[1..].to_vec(),
            dock,
        }));
    }
    let menus = args.len() == 5 && first.matches("--context-menu-server");
    let [mapping, request, reply, quit] = &args[usize::from(menus)..] else {
        return None;
    };
    let handles = [
        mapping.handle()?,
        request.handle()?,
        reply.handle()?,
        quit.handle()?,
    ];
    // Each valid client transfers four separately owned kernel handles.
    if handles
        .iter()
        .enumerate()
        .any(|(i, h)| handles[..i].contains(h))
    {
        return None;
    }
    Some(Mode::Worker(handles, menus))
}

fn run(args: &[Wide]) -> i32 {
    match parse(args) {
        Some(Mode::Open(path)) => {
            if shell::open(&path) {
                0
            } else {
                10
            }
        }
        Some(Mode::Worker(handles, menus)) => ipc::serve(handles, menus),
        Some(Mode::Menu(request)) => {
            if menu::show(request, None, false).is_some() {
                0
            } else {
                11
            }
        }
        #[cfg(feature = "fixture")]
        Some(Mode::Probe(request)) => {
            if menu::show(request, None, true).is_some() {
                0
            } else {
                12
            }
        }
        None => 2,
    }
}

#[cfg_attr(not(test), unsafe(export_name = "WinMain"))]
pub extern "system" fn entry(_: usize, _: usize, _: usize, _: i32) -> i32 {
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        let mut count = 0;
        let argv = CommandLineToArgvW(GetCommandLineW(), &mut count);
        if argv.is_null() {
            return 2;
        }
        let args: Vec<_> = std::slice::from_raw_parts(argv, count as usize)
            .iter()
            .skip(1)
            .map(|arg| Wide::new(arg.as_wide()))
            .collect();
        LocalFree(Some(HLOCAL(argv.cast())));
        run(&args)
    }
}
