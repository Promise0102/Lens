//! Caption preferences and preview lifetime belong to one UI-thread session.
//! Only the seven preference fields ever reach the host's atomic file writer.
use super::{Text, c_void, display::Bytes, preferences::Writer};
use serde_json::{Value, json};

const PREVIEW_MS: u64 = 7000;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Preferences {
    enabled: bool,
    fullscreen: bool,
    online: bool,
    local: bool,
    size: i32,
    offset: i32,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: true,
            fullscreen: true,
            online: false,
            local: true,
            size: 13,
            offset: 0,
        }
    }
}

fn parse(raw: &str) -> Option<Value> {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut value: Value = serde_json::from_str(raw).ok()?;
    // nlohmann accepts the integer token -0. serde_json preserves its sign
    // as a float, so normalize just that token outside strings. Decimal and
    // exponent forms must still fail integer validation.
    if raw.contains("-0") {
        let mut bytes = raw.as_bytes().to_vec();
        let mut quoted = false;
        let mut escaped = false;
        for i in 0..bytes.len() {
            if escaped {
                escaped = false;
                continue;
            }
            match bytes[i] {
                b'\\' if quoted => escaped = true,
                b'"' => quoted = !quoted,
                b'-' if !quoted
                    && bytes.get(i + 1) == Some(&b'0')
                    && (i == 0 || !matches!(bytes[i - 1], b'e' | b'E'))
                    && !matches!(bytes.get(i + 2), Some(b'.' | b'e' | b'E')) =>
                {
                    bytes[i] = b' '
                }
                _ => {}
            }
        }
        value = serde_json::from_slice(&bytes).ok()?;
    }
    (value["version"].as_u64() == Some(1)).then_some(value)
}
fn integer(v: &Value, low: i32, high: i32) -> Option<i32> {
    let n = i32::try_from(v.as_i64()?).ok()?;
    (low..=high).contains(&n).then_some(n)
}
impl Preferences {
    fn read(raw: &str) -> Option<Self> {
        if raw.len() > 4096 {
            return None;
        }
        let v = parse(raw)?;
        let count = v.as_object()?.len();
        let enabled = v["enabled"].as_bool()?;
        // Import the standalone scale once. Before independent local reading,
        // turning captions off also disabled the local player.
        let legacy =
            count == 6 && matches!(v["position"].as_str(), Some("top" | "center" | "bottom"));
        let size = if legacy {
            let old = integer(&v["fontSize"], 16, 36)?;
            (13 + (old - 24) / 3).clamp(11, 17)
        } else {
            integer(&v["fontSize"], 11, 17)?
        };
        let (online, local) = match count {
            5 => (false, enabled),
            6 if legacy => (false, enabled),
            6 => (v["online"].as_bool()?, enabled),
            7 => (v["online"].as_bool()?, v["localPlayer"].as_bool()?),
            _ => return None,
        };
        Some(Self {
            enabled,
            fullscreen: v["fullscreen"].as_bool()?,
            online,
            local,
            size,
            offset: integer(&v["offsetMs"], -3000, 3000)?,
        })
    }
    fn value(self) -> Value {
        json!({"version":1, "enabled":self.enabled, "fullscreen":self.fullscreen,
            "online":self.online, "localPlayer":self.local, "fontSize":self.size, "offsetMs":self.offset})
    }
    fn edit(mut self, key: &str, value: &Value) -> Option<Self> {
        match key {
            "enabled" => self.enabled = value.as_bool()?,
            "fullscreen" => self.fullscreen = value.as_bool()?,
            "online" => self.online = value.as_bool()?,
            "localPlayer" => self.local = value.as_bool()?,
            "fontSize" => self.size = integer(value, 11, 17)?,
            "offsetMs" => self.offset = integer(value, -3000, 3000)?,
            _ => return None,
        }
        Some(self)
    }
}

struct Overlay {
    prefs: Preferences,
    source: String,
    preview_until: u64,
    stopped: bool,
    save_error: bool,
}
impl Default for Overlay {
    fn default() -> Self {
        Self {
            prefs: Preferences::default(),
            source: "waiting".into(),
            preview_until: 0,
            stopped: false,
            save_error: false,
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct Change {
    handled: bool,
    folder: bool,
    clear_online: bool,
    inactive: bool,
    missing_island: bool,
    drop_sources: bool,
    clear_readers: bool,
    refresh: bool,
}
#[repr(C)]
struct Style {
    size: i32,
    offset: i32,
    fullscreen: bool,
    enabled: bool,
    online: bool,
    local: bool,
    show_fullscreen: bool,
    stopped: bool,
}
impl Overlay {
    fn style(&self) -> Style {
        let p = self.prefs;
        let enabled = !self.stopped && p.enabled;
        Style {
            size: p.size,
            offset: p.offset,
            fullscreen: p.fullscreen,
            enabled,
            online: enabled && p.online,
            local: p.local && !self.stopped,
            show_fullscreen: enabled && p.fullscreen,
            stopped: self.stopped,
        }
    }
    fn state(&self, error: &str) -> Value {
        let mut value = self.prefs.value();
        value["type"] = "lyric-overlay-state".into();
        value["source"] = self.source.as_str().into();
        value["error"] = if self.save_error { "save" } else { error }.into();
        value
    }
    fn handle(
        &mut self,
        raw: &str,
        now: u64,
        running: bool,
        save: impl FnOnce(&str) -> bool,
    ) -> Option<Change> {
        if !raw.contains("\"lyricOverlay\"") {
            return None;
        }
        let cmd = parse(raw)?;
        if cmd["scope"] != "lyricOverlay" {
            return None;
        }
        let action = cmd["action"].as_str()?;
        let count = cmd.as_object()?.len();
        if action == "openFolder" && count == 3 {
            return Some(Change {
                handled: true,
                folder: true,
                ..Default::default()
            });
        }
        if self.stopped {
            return None;
        }
        match (action, count) {
            ("snapshot", 3) => {}
            ("preview", 3) => {
                self.preview_until = if self.preview_until > now {
                    0
                } else {
                    now.saturating_add(PREVIEW_MS)
                };
            }
            ("reset", 3) | ("set", 5) => {
                let next = if action == "reset" {
                    Preferences::default()
                } else {
                    self.prefs.edit(cmd["key"].as_str()?, &cmd["value"])?
                };
                self.save_error = !save(&next.value().to_string());
                if !self.save_error {
                    self.prefs = next;
                    if !next.enabled || action == "reset" {
                        self.preview_until = 0;
                    }
                }
            }
            _ => return None,
        }
        if !running {
            self.preview_until = 0;
            self.source = "off".into();
        }
        let style = self.style();
        Some(Change {
            handled: true,
            folder: false,
            clear_online: !style.online,
            inactive: !running,
            missing_island: !running && action == "preview",
            drop_sources: running && !style.enabled,
            clear_readers: running && !style.local,
            refresh: running && action != "snapshot",
        })
    }
    fn preview(&self, now: u64) -> Option<f64> {
        let left = self.preview_until.checked_sub(now)?;
        if self.stopped || left == 0 || left > PREVIEW_MS {
            return None;
        }
        Some((PREVIEW_MS - left) as f64 * 0.001)
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_overlay_new() -> *mut Overlay {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_overlay_free(session: *mut Overlay) {
    // IslandLyrics is noncopyable, and destroys its unique handle exactly once.
    unsafe { drop(Box::from_raw(session)) }
}
#[unsafe(no_mangle)]
extern "C" fn lens_overlay_restore(o: &mut Overlay, raw: Bytes) {
    if !o.stopped
        && let Some(p) = Preferences::read(raw.string())
    {
        o.prefs = p;
        o.source = if p.enabled { "waiting" } else { "off" }.into();
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_overlay_stop(o: &mut Overlay, shutdown: bool) {
    o.preview_until = 0;
    if shutdown {
        o.stopped = true;
        o.source = "off".into();
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_overlay_style(o: &Overlay) -> Style {
    o.style()
}
#[unsafe(no_mangle)]
extern "C" fn lens_overlay_source(o: &mut Overlay, source: Bytes) -> bool {
    let s = source.string();
    if o.source == s {
        return false;
    }
    s.clone_into(&mut o.source);
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_overlay_state(o: &Overlay, error: Bytes, out: Writer) {
    out.put(o.state(error.string()));
}
#[unsafe(no_mangle)]
extern "C" fn lens_overlay_command(
    o: &mut Overlay,
    input: Text,
    now: u64,
    running: bool,
    context: *const c_void,
    save: extern "C" fn(*const c_void, Bytes) -> bool,
) -> Change {
    if input.size == 0 || input.size > 512 || input.ptr.is_null() {
        return Change::default();
    }
    String::from_utf16(input.view())
        .ok()
        .and_then(|s| o.handle(&s, now, running, |raw| save(context, Bytes::new(raw))))
        .unwrap_or_default()
}

// Static instructional labels only. The native adapter shares one immutable
// DirectWrite cue vector and borrows these UTF-8 strings during construction.
const INSTRUCTIONS: &[&[(f64, &str)]] = &[
    &[(0.60, "灵动岛"), (1.21, "歌词"), (1.75, "预览")],
    &[(2.2, "歌词"), (2.8, "随播放"), (3.1, "进度"), (3.5, "滚动")],
    &[(3.85, "展开"), (4.25, "查看"), (4.7, "五行歌词")],
    &[(5.15, "当前行"), (5.5, "随进度"), (5.8, "高亮")],
    &[(6.2, "即将返回"), (6.6, "当前"), (7.0, "播放")],
];
#[unsafe(no_mangle)]
extern "C" fn lens_overlay_instructions(
    ctx: *mut c_void,
    append: extern "C" fn(*mut c_void, bool, f64, f64, Bytes),
) {
    let mut start = 0.;
    for line in INSTRUCTIONS {
        for (i, &(end, text)) in line.iter().enumerate() {
            append(ctx, i == 0, start, end, Bytes::new(text));
            start = end;
        }
    }
}
#[repr(C)]
struct Presentation {
    session: u64,
    app: Bytes,
    id: Bytes,
    title: Bytes,
    artist: Bytes,
    position: f64,
    duration: f64,
    offset: i32,
    measured: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_overlay_presentation(o: &Overlay, now: u64, live: bool) -> Presentation {
    if live {
        return Presentation {
            session: 0x7fff0012,
            app: Bytes::new("LumaDesk:caption"),
            id: Bytes::new("visible-line"),
            title: Bytes::new("网易云音乐"),
            artist: Bytes::new(""),
            position: 0.,
            duration: 0.,
            offset: o.prefs.offset,
            measured: false,
        };
    }
    let position = o.preview(now);
    Presentation {
        session: if position.is_some() { 0x7fff0011 } else { 0 },
        app: Bytes::new("LumaDesk:preview"),
        id: Bytes::new("caption-preview"),
        title: Bytes::new("歌词预览"),
        artist: Bytes::new("Lens"),
        position: position.unwrap_or_default(),
        duration: PREVIEW_MS as f64 * 0.001,
        offset: 0,
        measured: true,
    }
}
const _: () = assert!(
    size_of::<Change>() == 8 && size_of::<Style>() == 16 && size_of::<Presentation>() == 96
);

#[cfg(test)]
mod tests {
    use super::*;
    const PREVIEW: &str = r#"{"version":1,"scope":"lyricOverlay","action":"preview"}"#;
    const RESET: &str = r#"{"version":1,"scope":"lyricOverlay","action":"reset"}"#;
    const DISABLE: &str =
        r#"{"version":1,"scope":"lyricOverlay","action":"set","key":"enabled","value":false}"#;

    #[test]
    fn imports_each_schema_without_granting_extra_sources() {
        let mut j =
            json!({"version":1,"enabled":false,"fullscreen":false,"fontSize":12,"offsetMs":-3000});
        let read = |v: &Value| Preferences::read(&v.to_string());
        let old = read(&j).unwrap();
        assert!(!old.local && !old.online && !old.enabled && !old.fullscreen);
        j["position"] = "top".into();
        for (size, expected) in [(16, 11), (22, 13), (26, 13), (36, 17)] {
            j["fontSize"] = size.into();
            assert_eq!(read(&j).unwrap().size, expected);
        }
        j["online"] = true.into();
        assert!(read(&j).is_none());
        j.as_object_mut().unwrap().remove("position");
        j["fontSize"] = 17.into();
        assert_eq!(
            read(&j),
            Some(Preferences {
                size: 17,
                online: true,
                ..old
            })
        );
        j["localPlayer"] = true.into();
        let mut o = Overlay::default();
        lens_overlay_restore(&mut o, Bytes::new(&j.to_string()));
        assert!(o.style().local && !o.style().online);
        assert_eq!(o.source, "off");
        assert_eq!(o.prefs.value(), j);
    }

    #[test]
    fn only_a_successful_replace_commits_or_cancels_preview() {
        let mut o = Overlay::default();
        o.handle(PREVIEW, 123, true, |_| panic!()).unwrap();
        assert_eq!(o.preview(122), None);
        assert_eq!(o.preview(123), Some(0.));
        assert!(o.preview(7122).is_some());
        assert_eq!(o.preview(7123), None);
        let failed = o.handle(DISABLE, 126, true, |_| false).unwrap();
        assert!(!failed.drop_sources && o.style().enabled && o.preview(127).is_some());
        assert_eq!(o.state("folder")["error"], "save");
        let saved = o
            .handle(DISABLE, 130, true, |raw| {
                let value: Value = serde_json::from_str(raw).unwrap();
                assert_eq!(value.as_object().unwrap().len(), 7);
                assert_eq!(value["enabled"], false);
                assert_eq!(value["localPlayer"], true);
                true
            })
            .unwrap();
        assert!(saved.drop_sources && !saved.clear_readers);
        assert_eq!(o.preview(130), None);
        assert_eq!(o.state("folder")["error"], "folder");
        o.handle(RESET, 140, true, |_| true).unwrap();
        assert_eq!(o.prefs, Preferences::default());
    }

    #[test]
    fn strict_command_shape_and_legacy_integer_zero() {
        let mut o = Overlay::default();
        let edit = DISABLE.replace("enabled", "offsetMs");
        for invalid in [
            "0.0", "-0.0", "-0e0", "1e-0", "3001", "-3001", "true", "\"-0\"",
        ] {
            assert!(
                o.handle(&edit.replace("false", invalid), 0, true, |_| panic!())
                    .is_none()
            );
        }
        for valid in ["-3000", "-0", "0", "3000"] {
            assert!(
                o.handle(&edit.replace("false", valid), 0, true, |_| true)
                    .is_some()
            );
        }
        let off = o.handle(PREVIEW, 10, false, |_| panic!()).unwrap();
        assert!(off.inactive && off.missing_island && !off.refresh);
        assert_eq!(o.preview(11), None);
        o.handle(PREVIEW, 20, true, |_| panic!()).unwrap();
        o.handle(PREVIEW, 21, true, |_| panic!()).unwrap();
        assert_eq!(o.preview(22), None);
        lens_overlay_stop(&mut o, true);
        assert!(o.handle(RESET, 30, true, |_| panic!()).is_none());
        assert!(!o.style().local && !o.style().enabled);
    }
}
