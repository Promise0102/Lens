//! Desktop widgets have stable storage slots and dense, one-based page
//! numbers. A hidden slot belongs to its group until explicitly closed.
//! Session calls may synchronously publish a new snapshot, so the controller
//! is shared on one UI thread and no mutable reference spans a host call.
use super::{
    paint::{Wide, Writer},
    wire::{Ptr, Str},
};
use std::{cell::Cell, fs, io::Read, path::Path};

const LIMIT: usize = 16;

// Restrict cleanup to files reserved by the preference stores. In
// particular, a manual copy beside a slot is not the slot's stale state.
fn slot_file(suffix: &str) -> bool {
    let suffix = suffix.strip_prefix(".look").unwrap_or(suffix);
    matches!(
        suffix,
        "" | ".bak" | ".tmp" | ".bak.tmp" | ".cache" | ".corrupt"
    ) || suffix
        .strip_prefix(".corrupt.")
        .is_some_and(|n| n.parse::<u32>().is_ok())
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Slot {
    window: Ptr,
    present: bool,
    enabled: bool,
}
#[repr(i32)]
enum Action {
    Create,
    Release,
    Restore,
    ResetScope,
    Changed,
}
#[repr(i32)]
enum ReadMode {
    State,
    Page,
    NewWidget,
}
#[repr(C)]
struct Host {
    ctx: Ptr,
    slot: extern "C" fn(Ptr, usize) -> Slot,
    act: extern "C" fn(Ptr, usize, Action, Str) -> bool,
    read: extern "C" fn(Ptr, usize, ReadMode, i32, Writer) -> bool,
    notify: extern "C" fn(Ptr, Wide, bool),
}
struct Group {
    host: Host,
    root: String,
    select: i32,
    enable: i32,
    paused: Cell<u16>,
    selected: Cell<usize>,
    announced: Cell<usize>,
    loaded: Cell<bool>,
    creating: Cell<bool>,
}
impl Group {
    fn new(host: Host, root: String, select: i32, enable: i32) -> Self {
        Self {
            host,
            root,
            select,
            enable,
            paused: Cell::default(),
            selected: Cell::default(),
            announced: Cell::default(),
            loaded: Cell::default(),
            creating: Cell::default(),
        }
    }
    fn slot(&self, i: usize) -> Slot {
        (self.host.slot)(self.host.ctx, i)
    }
    fn act(&self, i: usize, action: Action) -> bool {
        (self.host.act)(self.host.ctx, i, action, Str::default())
    }
    fn make(&self, i: usize) -> bool {
        (self.host.act)(self.host.ctx, i, Action::Create, Str::new(&self.path(i)))
    }
    fn read(&self, i: usize, how: ReadMode, command: i32) -> Option<Vec<u16>> {
        Writer::receive(|out| (self.host.read)(self.host.ctx, i, how, command, out))
    }
    fn notify(&self, units: &[u16], attention: bool) {
        (self.host.notify)(
            self.host.ctx,
            Wide {
                data: units.as_ptr(),
                len: units.len(),
            },
            attention,
        );
    }
    fn path(&self, i: usize) -> String {
        if i == 0 {
            self.root.clone()
        } else {
            format!("{}.instance-{i}.json", self.root)
        }
    }
    fn paused_file(&self) -> String {
        format!("{}.paused", self.root)
    }
    fn load_paused(&self) {
        let Ok(f) = fs::File::open(self.paused_file()) else {
            return;
        };
        let mut raw = String::new();
        if f.take(4096).read_to_string(&mut raw).is_err() {
            return;
        }
        let mut mask = 0;
        for value in raw.split_ascii_whitespace() {
            let Ok(i) = value.parse::<usize>() else {
                break;
            };
            if (1..LIMIT).contains(&i) && Path::new(&self.path(i)).exists() {
                mask |= 1 << i;
            }
        }
        self.paused.set(mask);
    }
    fn save_paused(&self) {
        if self.root.is_empty() {
            return;
        }
        let path = self.paused_file();
        let mask = self.paused.get();
        if mask == 0 {
            let _ = fs::remove_file(path);
            return;
        }
        let data: String = (1..LIMIT)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| format!("{i}\r\n"))
            .collect();
        let _ = fs::write(path, data);
    }
    fn forget(&self, i: usize) {
        if self.root.is_empty() || i == 0 {
            return;
        }
        self.act(i, Action::ResetScope);
        let path = self.path(i);
        let file = Path::new(&path);
        let (Some(parent), Some(name)) = (file.parent(), file.file_name().and_then(|s| s.to_str()))
        else {
            return;
        };
        let Ok(entries) = fs::read_dir(parent) else {
            return;
        };
        // Sidecars (look, backup, cache) share a complete preference name.
        // Never walk through a symlink or a sibling with only a partial match.
        for entry in entries.flatten() {
            let filename = entry.file_name();
            let Some(suffix) = filename.to_str().and_then(|s| s.strip_prefix(name)) else {
                continue;
            };
            if !slot_file(suffix) {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && suffix == ".cache" {
                let _ = fs::remove_dir_all(entry.path());
            } else if kind.is_file() {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    fn shown(&self) -> usize {
        let selected = self.selected.get();
        if self.slot(selected).enabled {
            return selected;
        }
        (0..LIMIT).find(|&i| self.slot(i).enabled).unwrap_or(0)
    }
    fn announce(&self) {
        let shown = self.shown();
        if self.announced.replace(shown) != shown {
            self.act(shown, Action::Changed);
        }
    }
    fn tag(&self, mut text: Vec<u16>) -> Vec<u16> {
        if text.last() != Some(&(b'}' as u16)) {
            return text;
        }
        let shown = self.shown();
        let (mut count, mut position) = (0, 1);
        for i in 0..LIMIT {
            if self.slot(i).enabled {
                count += 1;
                if i == shown {
                    position = count;
                }
            }
        }
        text.pop();
        text.extend(
            format!(",\"instance\":{position},\"instances\":{}}}", count.max(1)).encode_utf16(),
        );
        text
    }
    fn state(&self) -> Vec<u16> {
        self.tag(
            self.read(self.shown(), ReadMode::State, 0)
                .unwrap_or_default(),
        )
    }
    fn notified(&self, i: usize, units: &[u16], attention: bool) {
        if i == self.selected.get() && self.slot(i).enabled {
            self.notify(&self.tag(units.to_owned()), attention);
        } else {
            self.announce();
            self.notify(&self.state(), false);
        }
    }
    fn restore(&self) -> bool {
        let ok = self.act(0, Action::Restore);
        if self.loaded.replace(true) {
            for i in 1..LIMIT {
                if self.slot(i).present {
                    self.act(i, Action::Restore);
                }
            }
        } else if !self.root.is_empty() {
            self.load_paused();
            for i in 1..LIMIT {
                if Path::new(&self.path(i)).exists() && self.make(i) {
                    self.act(i, Action::Restore);
                    if !self.slot(i).enabled {
                        self.act(i, Action::Release);
                    }
                }
            }
        }
        ok
    }
    fn pause(&self, command: i32, done: usize) {
        for i in 0..LIMIT {
            if i != done {
                if !self.slot(i).enabled {
                    continue;
                }
                self.read(i, ReadMode::Page, command);
            }
            if i != 0 && !self.slot(i).enabled {
                self.paused.set(self.paused.get() | 1 << i);
            }
        }
        self.save_paused();
    }
    fn resume(&self) {
        if !self.slot(0).enabled {
            self.read(0, ReadMode::Page, self.enable);
        }
        if self.paused.get() == 0 {
            return;
        }
        for i in 1..LIMIT {
            if self.paused.get() & (1 << i) == 0 {
                continue;
            }
            if !self.slot(i).present {
                if !self.make(i) {
                    continue;
                }
                self.act(i, Action::Restore);
            }
            self.read(i, ReadMode::Page, self.enable);
            if self.slot(i).enabled {
                self.paused.set(self.paused.get() & !(1 << i));
            } else {
                self.act(i, Action::Release);
            }
        }
        self.save_paused();
    }
    fn create(&self) {
        if self.creating.replace(true) {
            return;
        }
        if let Some(i) =
            (1..LIMIT).find(|i| self.paused.get() & (1 << i) == 0 && !self.slot(*i).enabled)
        {
            self.act(i, Action::Release);
            self.forget(i);
            if self.make(i) {
                self.act(i, Action::Restore);
                self.read(i, ReadMode::NewWidget, self.enable);
                if !self.slot(i).enabled {
                    self.act(i, Action::Release);
                }
                self.notify(&self.state(), false);
            }
        }
        self.creating.set(false);
    }
    fn show(&self, path: &str) {
        if let Some(i) = (0..LIMIT).find(|&i| self.slot(i).enabled && self.path(i) == path)
            && self.selected.replace(i) != i
        {
            self.announce();
            self.notify(&self.state(), false);
        }
    }
    fn page(&self, command: i32, source: Ptr) -> Option<Vec<u16>> {
        let choice = command.wrapping_sub(self.select) as usize;
        if choice < LIMIT {
            if let Some(i) = (0..LIMIT).filter(|&i| self.slot(i).enabled).nth(choice) {
                self.selected.set(i);
            }
            self.announce();
            return Some(self.state());
        }
        let shown = self.shown();
        let target = if source.is_null() {
            shown
        } else {
            (0..LIMIT)
                .find(|&i| self.slot(i).window == source)
                .unwrap_or(shown)
        };
        let was_on = self.slot(target).enabled;
        let reply = self.read(target, ReadMode::Page, command)?;
        if source.is_null() {
            if command == self.enable {
                self.resume();
            } else if was_on && !self.slot(target).enabled {
                self.pause(command, target);
            }
        }
        if target == shown && target == self.shown() {
            return Some(self.tag(reply));
        }
        self.announce();
        let mut snapshot = self.state();
        if target == shown {
            let from: Vec<_> = "\"result\":\"snapshot\"".encode_utf16().collect();
            if let Some(n) = snapshot.windows(from.len()).position(|s| s == from) {
                snapshot.splice(n..n + from.len(), "\"result\":\"applied\"".encode_utf16());
            }
        }
        Some(snapshot)
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_instances_new(host: Host, root: Str, select: i32, enable: i32) -> *mut Group {
    Box::into_raw(Box::new(Group::new(
        host,
        root.owned().unwrap_or_default(),
        select,
        enable,
    )))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_instances_drop(raw: *mut Group) {
    if !raw.is_null() {
        unsafe { drop(Box::from_raw(raw)) };
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_instances_shown(group: &Group) -> usize {
    group.shown()
}
#[unsafe(no_mangle)]
extern "C" fn lens_instances_restore(group: &Group) -> bool {
    group.restore()
}
#[unsafe(no_mangle)]
extern "C" fn lens_instances_create(group: &Group) {
    group.create()
}
#[unsafe(no_mangle)]
extern "C" fn lens_instances_show(group: &Group, path: Str) {
    if let Some(path) = path.get() {
        group.show(path);
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_instances_notify(group: &Group, i: usize, state: Wide, attention: bool) {
    if i < LIMIT {
        group.notified(i, state.units(), attention);
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_instances_state(group: &Group, out: Writer) {
    out.send_units(&group.state());
}
#[unsafe(no_mangle)]
extern "C" fn lens_instances_page(group: &Group, command: i32, source: Ptr, out: Writer) -> bool {
    let Some(state) = group.page(command, source) else {
        return false;
    };
    out.send_units(&state);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null_mut;
    // The fixture owns the session state until all synchronous callbacks return.
    #[derive(Default)]
    struct Sessions {
        on: Cell<u16>,
        present: Cell<u16>,
        failed: Cell<u16>,
    }
    extern "C" fn slot(ctx: Ptr, i: usize) -> Slot {
        let s = unsafe { &*ctx.cast::<Sessions>() };
        Slot {
            window: (i + 1) as Ptr,
            present: s.present.get() & (1 << i) != 0,
            enabled: s.on.get() & (1 << i) != 0,
        }
    }
    extern "C" fn act(ctx: Ptr, i: usize, op: Action, _: Str) -> bool {
        let s = unsafe { &*ctx.cast::<Sessions>() };
        let mask = 1 << i;
        match op {
            Action::Create => s.present.set(s.present.get() | mask),
            Action::Release => s.present.set(s.present.get() & !mask),
            _ => {}
        }
        true
    }
    extern "C" fn read(ctx: Ptr, i: usize, mode: ReadMode, command: i32, out: Writer) -> bool {
        let s = unsafe { &*ctx.cast::<Sessions>() };
        let mask = 1 << i;
        if matches!(mode, ReadMode::State) {
            out.send(r#"{"result":"snapshot"}"#);
            return true;
        }
        match command {
            1 if s.failed.get() & mask == 0 => s.on.set(s.on.get() | mask),
            2 => s.on.set(s.on.get() & !mask),
            _ => return false,
        }
        out.send(r#"{"result":"applied"}"#);
        true
    }
    extern "C" fn notify(_: Ptr, _: Wide, _: bool) {}
    #[test]
    fn hidden_slots_stay_reserved_and_retry_a_failed_resume() {
        let sessions = Sessions::default();
        sessions.present.set(1);
        let host = Host {
            ctx: (&raw const sessions).cast_mut().cast(),
            slot,
            act,
            read,
            notify,
        };
        let g = Group::new(host, String::new(), 100, 1);
        let page = |cmd| String::from_utf16(&g.page(cmd, null_mut()).unwrap()).unwrap();
        page(1);
        g.create();
        g.create();
        assert!(page(102).contains(r#""instance":3,"instances":3"#));
        assert_eq!(g.shown(), 2);
        let routed = g.page(2, 2 as Ptr).unwrap();
        assert!(
            String::from_utf16(&routed)
                .unwrap()
                .contains(r#""instance":2,"instances":2"#)
        );
        assert_eq!(g.paused.get(), 0);
        page(2);
        assert_eq!(g.paused.get(), 4);
        assert_eq!(sessions.on.get(), 0);
        sessions.failed.set(4);
        page(1);
        assert_eq!(g.paused.get(), 4);
        g.create();
        g.create();
        assert_eq!(sessions.on.get(), 0b1011);
        sessions.failed.set(0);
        page(1);
        assert_eq!(sessions.on.get(), 0b1111);
        assert_eq!(g.paused.get(), 0);
        assert_eq!(g.shown(), 2);
    }
    #[test]
    fn reset_does_not_claim_unrelated_names() {
        for name in [
            "",
            ".look",
            ".bak",
            ".look.bak",
            ".corrupt.5",
            ".tmp",
            ".cache",
        ] {
            assert!(slot_file(name));
        }
        for name in [
            "-old",
            ".personal",
            ".backup-copy",
            ".lookalike",
            ".corrupt.notes",
        ] {
            assert!(!slot_file(name));
        }
    }
}
