//! Manager glass preferences. Never reads the wallpaper or desktop widget settings.

use serde::{Deserialize, Deserializer, Serialize};
use std::{
    ffi::{CStr, CString, c_char},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const LIMIT: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Material {
    #[default]
    LiquidGlass,
    FrostedGlass,
    Acrylic,
    None,
}

impl Material {
    fn name(self) -> &'static CStr {
        match self {
            Self::LiquidGlass => c"liquid-glass",
            Self::FrostedGlass => c"frosted-glass",
            Self::Acrylic => c"acrylic",
            Self::None => c"none",
        }
    }
}

// Missing material means an old two-field file. Explicit null is invalid.
fn material<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Material>, D::Error> {
    // A JSON object wrapping a unit enum is not a valid scalar preference.
    let name = String::deserialize(input)?;
    let kind = match name.as_str() {
        "liquid-glass" => Material::LiquidGlass,
        "frosted-glass" => Material::FrostedGlass,
        "acrylic" => Material::Acrylic,
        "none" => Material::None,
        _ => return Err(serde::de::Error::custom("unsupported material")),
    };
    Ok(Some(kind))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    version: u8,
    transparency: u8,
    #[serde(default, deserialize_with = "material")]
    material: Option<Material>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    version: u8,
    scope: String,
    action: String,
    #[serde(default, deserialize_with = "percent")]
    value: Option<u8>,
    #[serde(default, deserialize_with = "material")]
    material: Option<Material>,
}

fn percent<'de, D: Deserializer<'de>>(input: D) -> Result<Option<u8>, D::Error> {
    u8::deserialize(input).map(Some)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Settings {
    transparency: u8,
    material: Material,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            transparency: 100,
            material: Material::LiquidGlass,
        }
    }
}

impl Settings {
    fn load(path: &Path) -> Option<Self> {
        let mut data = Vec::with_capacity(LIMIT + 1);
        File::open(path)
            .ok()?
            .take((LIMIT + 1) as u64)
            .read_to_end(&mut data)
            .ok()?;
        if data.len() > LIMIT {
            return None;
        }
        let saved: Saved =
            serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data)).ok()?;
        if saved.version != 1 || saved.transparency > 100 {
            return None;
        }
        let transparency = if saved.material.is_some() {
            saved.transparency
        } else {
            100 - saved.transparency
        };
        Some(Self {
            transparency,
            material: saved.material.unwrap_or_default(),
        })
    }

    fn save(self, path: &Path) -> io::Result<()> {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        if path.as_os_str().is_empty() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut temp = path.as_os_str().to_owned();
        temp.push(format!(
            ".tmp-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let temp = PathBuf::from(temp);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let data = serde_json::json!({"version":1, "transparency":self.transparency, "material":self.material});
        let written = file
            .write_all(data.to_string().as_bytes())
            .and_then(|()| file.sync_all());
        drop(file);
        let result = written.and_then(|()| publish(&temp, path));
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }
}

#[cfg(windows)]
fn publish(temp: &Path, path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (src, dst) = (wide(temp), wide(path));
    // Both NUL-terminated buffers live across this synchronous same-directory move.
    let ok = unsafe {
        MoveFileExW(
            src.as_ptr(),
            dst.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn publish(temp: &Path, path: &Path) -> io::Result<()> {
    fs::rename(temp, path)
}

pub struct Backdrop {
    file: PathBuf,
    settings: Settings,
    response: CString,
}

impl Backdrop {
    fn respond(&mut self, failed: bool) {
        let data = serde_json::json!({"version":1, "type":"home-backdrop-state",
            "transparency":self.settings.transparency, "material":self.settings.material,
            "error":if failed {"save"} else {""}});
        // JSON text cannot contain a raw NUL.
        self.response = CString::new(data.to_string()).expect("valid JSON response");
    }

    fn apply(&mut self, text: &str) -> bool {
        if !text.contains("\"homeBackdrop\"") {
            return false;
        }
        let Ok(cmd) = serde_json::from_str::<Command>(text) else {
            return false;
        };
        if cmd.version != 1 || cmd.scope != "homeBackdrop" {
            return false;
        }
        match (cmd.action.as_str(), cmd.value) {
            ("snapshot", None) => cmd.material.is_none(),
            ("set", Some(transparency)) if transparency <= 100 => {
                let next = Settings {
                    transparency,
                    material: cmd.material.unwrap_or(self.settings.material),
                };
                let failed = next != self.settings && next.save(&self.file).is_err();
                if !failed {
                    self.settings = next;
                }
                self.respond(failed);
                true
            }
            _ => false,
        }
    }
}

// Session ownership belongs to a single non-copyable native UI object. Returned
// strings are borrowed only until its next mutation and are copied on receipt.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_backdrop_new(path: *const c_char) -> *mut Backdrop {
    let file = unsafe { CStr::from_ptr(path) }
        .to_str()
        .unwrap_or_default()
        .into();
    let mut host = Box::new(Backdrop {
        file,
        settings: Settings::default(),
        response: CString::default(),
    });
    host.respond(false);
    Box::into_raw(host)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_backdrop_free(host: *mut Backdrop) {
    drop(unsafe { Box::from_raw(host) });
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_backdrop_restore(host: &mut Backdrop) {
    host.settings = Settings::load(&host.file).unwrap_or_default();
    host.respond(false);
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_backdrop_state(host: &Backdrop) -> *const c_char {
    host.response.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_backdrop_material(host: &Backdrop) -> *const c_char {
    if host.settings.transparency == 0 {
        Material::None
    } else {
        host.settings.material
    }
    .name()
    .as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_backdrop_receive(
    host: &mut Backdrop,
    raw: *const u16,
    len: usize,
) -> bool {
    if len == 0 || len > LIMIT {
        return false;
    }
    let words = unsafe { std::slice::from_raw_parts(raw, len) };
    String::from_utf16(words).is_ok_and(|text| host.apply(&text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_nested_duplicate_null_and_invalid_commands() {
        let mut session = Backdrop {
            file: PathBuf::new(),
            settings: Settings::default(),
            response: CString::default(),
        };
        for fields in [
            r#""value":23,"value":33"#,
            r#""value":23,"material":null"#,
            r#""value":23,"material":{"acrylic":null}"#,
            r#""value":23,"material":[] "#,
            r#""value":23,"extra":0"#,
            r#""value":0.0"#,
            r#""value":101"#,
            r#""value":null"#,
        ] {
            assert!(
                !session.apply(&format!(
                    r#"{{"version":1,"scope":"homeBackdrop","action":"set",{fields}}}"#
                )),
                "{fields}"
            );
        }
        assert_eq!(session.settings, Settings::default());
    }

    #[test]
    fn legacy_settings_and_failed_save_keep_the_last_acknowledged_value() {
        let path = std::env::temp_dir().join(format!("lens-background-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let file = path.join("设置.json");
        fs::write(&file, br#"{"version":1,"transparency":20}"#).unwrap();
        let mut session = Backdrop {
            file: file.clone(),
            settings: Settings::default(),
            response: CString::default(),
        };
        lens_backdrop_restore(&mut session);
        assert_eq!(session.settings.transparency, 80);
        assert!(session.apply(
            r#"{"version":1,"scope":"homeBackdrop","action":"set","value":0,"material":"acrylic"}"#
        ));
        assert_eq!(session.settings.material, Material::Acrylic);
        let material = lens_backdrop_material(&session);
        assert!(!material.is_null());
        // C string literals need not share an address across codegen units.
        assert_eq!(unsafe { CStr::from_ptr(material) }, Material::None.name());
        assert_eq!(Settings::load(&file), Some(session.settings));
        session.file = PathBuf::new();
        assert!(
            session.apply(r#"{"version":1,"scope":"homeBackdrop","action":"set","value":100}"#)
        );
        assert_eq!(session.settings.transparency, 0);
        assert!(
            session
                .response
                .to_str()
                .unwrap()
                .contains(r#""error":"save""#)
        );
        fs::remove_file(&file).unwrap();
        fs::remove_dir(&path).unwrap();
    }
}
