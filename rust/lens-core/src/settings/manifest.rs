//! Offline manifest validation for the existing test-only native policy API.
//! The shipping page has no update commands, transport or installer.
use super::*;
fn version(s: &str) -> Option<[u32; 4]> {
    if s.len() > 43 || !s.contains('.') {
        return None;
    }
    let mut out = [0; 4];
    for (index, part) in s.split('.').enumerate() {
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *out.get_mut(index)? = part.parse().ok()?;
    }
    Some(out)
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_compare(a: Str, b: Str) -> i32 {
    match (a.get().and_then(version), b.get().and_then(version)) {
        (Some(a), Some(b)) => a.cmp(&b) as i32,
        _ => 2,
    }
}
fn official(url: &str) -> bool {
    url.len() <= 4096
        && url
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'\\' | b'#'))
        && matches!(
            url.strip_prefix("https://").and_then(|s| s.split_once('/')),
            Some((
                "lumedesktop.com" | "www.lumedesktop.com" | "static.lumedesktop.com",
                _
            ))
        )
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_official(url: Str) -> bool {
    url.get().is_some_and(official)
}
#[repr(C)]
struct Manifest {
    status: Str,
    version: Str,
    error: Str,
    url: Str,
    sha: Str,
    size: u64,
}
fn inspect(data: &Value, current: &str, runtime: &str, channel: &str) -> Option<Manifest> {
    let name = data["version"].as_str()?;
    let report = |status: &'static str, error: &'static str| Manifest {
        status: Str::new(status),
        version: Str::new(name),
        error: Str::new(error),
        url: Str::default(),
        sha: Str::default(),
        size: 0,
    };
    let (Some(v), Some(base)) = (version(name), version(current)) else {
        return Some(Manifest {
            version: Str::default(),
            ..report("error", "update-version")
        });
    };
    if v <= base {
        return Some(report("current", ""));
    }
    if data["runtime"] != runtime || data["channel"] != channel {
        return Some(report("incompatible", "update-incompatible"));
    }
    let url = data["downloadUrl"].as_str()?;
    let sha = data["sha256"].as_str()?;
    let size = data["size"].as_u64().unwrap_or_default();
    if !official(url)
        || !url.split('?').next()?.ends_with(".exe")
        || sha.len() != 64
        || !sha.bytes().all(|b| b.is_ascii_hexdigit())
        || !(2..=1073741824).contains(&size)
    {
        return Some(report("error", "update-manifest"));
    }
    Some(Manifest {
        url: Str::new(url),
        sha: Str::new(sha),
        size,
        ..report("available", "")
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_settings_manifest(
    bytes: Str,
    current: Str,
    runtime: Str,
    channel: Str,
    ctx: Ptr,
    copy: extern "C" fn(Ptr, &Manifest) -> bool,
) -> bool {
    let Some(value) = bytes.get().and_then(codec::object) else {
        return false;
    };
    inspect(
        &value,
        current.get().unwrap_or_default(),
        runtime.get().unwrap_or_default(),
        channel.get().unwrap_or_default(),
    )
    .is_some_and(|m| copy(ctx, &m))
}
