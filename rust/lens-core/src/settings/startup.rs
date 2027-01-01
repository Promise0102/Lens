//! Preserve raw registration bytes across failed writes. Compare executable
//! paths with ASCII case and separator folding, never expand environment or
//! resolve arbitrary paths supplied in an existing registration.
use super::*;

#[derive(Default, Debug, Clone, PartialEq)]
pub(super) struct Entry {
    pub value: Option<(u32, Vec<u8>)>,
}
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(i32)]
pub(super) enum Kind {
    Missing,
    Current,
    Legacy,
    OtherInstallation,
    Foreign,
}
impl Kind {
    pub fn conflict(self) -> bool {
        matches!(self, Self::OtherInstallation | Self::Foreign)
    }
}
const TRAY: &str = " --tray-only";
pub(super) fn command(exe: &[u16]) -> Option<Vec<u16>> {
    let drive =
        exe.len() >= 4 && matches!(exe[0],65..=90|97..=122) && exe[1] == 58 && separator(exe[2]);
    let unc = exe.len() > 4 && exe.starts_with(&[92, 92]);
    if !(drive || unc) || exe.len() > 260 - TRAY.len() - 2 || exe.iter().any(|&c| c < 32 || c == 34)
    {
        return None;
    }
    let mut out = vec![34];
    out.extend_from_slice(exe);
    out.push(34);
    out.extend(TRAY.encode_utf16());
    Some(out)
}
fn separator(c: u16) -> bool {
    matches!(c, 47 | 92)
}
fn fold(c: u16) -> u16 {
    match c {
        47 => 92,
        65..=90 => c + 32,
        _ => c,
    }
}
fn same(a: &[u16], b: &[u16]) -> bool {
    a.iter().copied().map(fold).eq(b.iter().copied().map(fold))
}
fn split(s: &[u16]) -> (&[u16], &[u16]) {
    s.split_at(s.iter().rposition(|&u| separator(u)).map_or(0, |i| i + 1))
}
impl Entry {
    pub fn enabled(cmd: &[u16]) -> Self {
        let bytes = cmd
            .iter()
            .copied()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        Self {
            value: Some((1, bytes)),
        }
    }
    pub fn kind(&self, exe: &[u16]) -> Kind {
        let Some((ty, bytes)) = &self.value else {
            return Kind::Missing;
        };
        if *ty != 1 || bytes.len() % 2 != 0 || bytes.len() > 522 {
            return Kind::Foreign;
        }
        let raw: Vec<_> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let Some(body) = raw.strip_prefix(&[34]).and_then(|s| s.strip_suffix(&[0])) else {
            return Kind::Foreign;
        };
        let Some(end) = body.iter().position(|&c| c == 34) else {
            return Kind::Foreign;
        };
        let path = &body[..end];
        if command(path).is_none() {
            return Kind::Foreign;
        }
        let args = &body[end + 1..];
        let tray = args.iter().copied().eq(TRAY.encode_utf16());
        if tray && same(path, exe) {
            return Kind::Current;
        }
        let (folder, name) = split(path);
        let (own, actual) = split(exe);
        let is = |s: &str| name.iter().copied().map(fold).eq(s.encode_utf16());
        let lens = actual
            .iter()
            .copied()
            .map(fold)
            .eq("lens.exe".encode_utf16());
        if (is("lume.exe") && args.iter().copied().eq(" -tray-only".encode_utf16()))
            || (is("lumadesk.exe") && tray && lens)
        {
            if !own.is_empty() && same(folder, own) {
                Kind::Legacy
            } else {
                Kind::OtherInstallation
            }
        } else if tray && (is("lens.exe") || is("lumadesk.exe") || is("lumeshell.exe")) {
            Kind::OtherInstallation
        } else {
            Kind::Foreign
        }
    }
}

#[repr(C)]
pub(super) struct Registration {
    exists: bool,
    ty: u32,
    data: *const u8,
    len: usize,
}
impl Registration {
    pub fn view(entry: &Entry) -> Self {
        let (ty, bytes) = entry
            .value
            .as_ref()
            .map_or((0, &[][..]), |(ty, v)| (*ty, v.as_slice()));
        Self {
            exists: entry.value.is_some(),
            ty,
            data: bytes.as_ptr(),
            len: bytes.len(),
        }
    }
    pub fn copy(&self) -> Option<Entry> {
        if !self.exists {
            return Some(Entry::default());
        }
        if self.len > isize::MAX as usize || (self.len != 0 && self.data.is_null()) {
            return None;
        }
        // SAFETY: the native registration owns this buffer throughout the callback.
        let bytes = if self.len == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(self.data, self.len) }.to_vec()
        };
        Some(Entry {
            value: Some((self.ty, bytes)),
        })
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_command(
    exe: Wide,
    ctx: Ptr,
    write: extern "C" fn(Ptr, Wide) -> bool,
) -> bool {
    command(exe.units()).is_some_and(|v| {
        write(
            ctx,
            Wide {
                data: v.as_ptr(),
                len: v.len(),
            },
        )
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_enabled(
    cmd: Wide,
    ctx: Ptr,
    write: extern "C" fn(Ptr, &Registration) -> bool,
) -> bool {
    let entry = Entry::enabled(cmd.units());
    write(ctx, &Registration::view(&entry))
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_same(left: &Registration, right: &Registration) -> bool {
    left.copy()
        .is_some_and(|a| right.copy().is_some_and(|b| a == b))
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_classify(entry: &Registration, exe: Wide) -> Kind {
    entry.copy().map_or(Kind::Foreign, |s| s.kind(exe.units()))
}
