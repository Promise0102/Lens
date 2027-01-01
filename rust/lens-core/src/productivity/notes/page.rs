//! Notes-page navigation, save-on-close handshake and Win32 interaction rules.
use super::{Text, Value};
use crate::widgets::{
    paint::{Wide, Writer},
    settings::Window,
};
use std::collections::VecDeque;

const URL: &str = "https://lume.local/notes.html";
const MENU: i32 = -20;
const DESTROY: i32 = -21;
const SKIP: i32 = -22;
const EMPTY: i32 = -23;
const CLOSE: i32 = 20;
const CAPTION: i32 = 2;
const CLIENT: i32 = 1;
const LEFT: i32 = 10;
const RIGHT: i32 = 11;
const TOP: i32 = 12;
const TOP_LEFT: i32 = 13;
const TOP_RIGHT: i32 = 14;
const BOTTOM: i32 = 15;
const BOTTOM_LEFT: i32 = 16;
const BOTTOM_RIGHT: i32 = 17;

#[unsafe(no_mangle)]
extern "C" fn lens_notes_page_url(url: Wide) -> bool {
    let units = url.units();
    let n = URL.len();
    units.len() >= n
        && units[..n].iter().copied().eq(URL.encode_utf16())
        && (units.len() == n || units[n] == b'#' as u16)
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_page_target(key: Text, edit: bool, out: Writer) {
    if key.len == 0 {
        out.send(URL);
    } else {
        out.send(&format!(
            "{URL}#sticky={}{}",
            key.prefix(),
            if edit { "&edit=1" } else { "" }
        ));
    }
}

fn window_action(input: &[u16]) -> Option<i32> {
    if input.len() > 256 || input.iter().any(|&c| c > 127) {
        return None;
    }
    let ascii = input.iter().map(|&c| c as u8).collect::<Vec<_>>();
    let value = serde_json::from_slice::<Value>(&ascii).ok()?;
    let n = value.as_object()?.len();
    if value.get("version")?.as_f64()? as i32 != 1 {
        return None;
    }
    let action = value.get("action")?.as_str()?;
    if n == 3 && action == "closeReady" && value.get("scope")? == "notes" {
        return Some(DESTROY);
    }
    if value.get("type")? != "notes-window" {
        return None;
    }
    match (n, action) {
        (3, "close") => Some(CLOSE),
        (3, "drag") => Some(CAPTION),
        (3, "menu") => Some(MENU),
        (4, "resize") => Some(match value.get("edge")?.as_str()? {
            "n" => TOP,
            "ne" => TOP_RIGHT,
            "e" => RIGHT,
            "se" => BOTTOM_RIGHT,
            "s" => BOTTOM,
            "sw" => BOTTOM_LEFT,
            "w" => LEFT,
            "nw" => TOP_LEFT,
            _ => return None,
        }),
        _ => None,
    }
}

#[derive(Default)]
struct Page {
    inbox: VecDeque<Vec<u16>>,
    closing: bool,
}
impl Page {
    fn deliver(&mut self, locked: bool, mut send: impl FnMut(&[u16])) -> i32 {
        let Some(input) = self.inbox.pop_front() else {
            return EMPTY;
        };
        match window_action(&input) {
            Some(DESTROY) if !self.closing => SKIP,
            Some(CAPTION | LEFT..=BOTTOM_RIGHT) if locked => SKIP,
            Some(action) => action,
            None => {
                send(&input);
                0
            }
        }
    }
    fn observe(&mut self, json: &[u16]) {
        if !self.closing {
            return;
        }
        if let Ok(text) = String::from_utf16(json)
            && let Some(value) = Text::new(&text).json()
            && value.get("type").and_then(Value::as_str) == Some("notes-state")
            && value
                .get("savedId")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
            && value.get("saved").and_then(Value::as_bool) == Some(false)
        {
            self.closing = false;
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_page_new() -> *mut Page {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_notes_page_drop(page: *mut Page) {
    // SAFETY: the native State owns the page through a unique_ptr with this deleter.
    unsafe {
        drop(Box::from_raw(page));
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_page_queue(page: &mut Page, input: Wide) -> bool {
    if input.len > 8192 || page.inbox.len() >= 64 {
        return false;
    }
    page.inbox.push_back(input.units().to_vec());
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_page_undo(page: &mut Page) {
    page.inbox.pop_back();
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_page_clear(page: &mut Page) {
    page.inbox.clear();
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_page_deliver(
    page: &mut Page,
    locked: bool,
    ctx: *mut std::ffi::c_void,
    copy: extern "C" fn(*mut std::ffi::c_void, Wide),
) -> i32 {
    page.deliver(locked, |units| {
        copy(
            ctx,
            Wide {
                data: units.as_ptr(),
                len: units.len(),
            },
        )
    })
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_page_close(page: &mut Page, requested: bool) {
    page.closing = requested;
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_page_observe(page: &mut Page, message: Wide) {
    page.observe(message.units());
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_material_status(
    acrylic: bool,
    painted: bool,
    transparent: bool,
    material: i32,
    out: Writer,
) {
    let status = match (acrylic, painted, transparent, material) {
        (true, true, _, _) | (false, _, true, 2) => "ready",
        (false, _, true, 1) => "starting",
        _ => "fallback",
    };
    out.send(&format!(
        r#"{{"version":1,"type":"notes-material","status":"{status}"}}"#
    ));
}

type Rect = [i32; 4];
type Point = [i32; 2];
fn scale(dip: i32, dpi: u32) -> i32 {
    let pixels = (i64::from(dip) * i64::from(dpi) + 48) / 96;
    i32::try_from(pixels).unwrap_or(-1)
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_track_limit(compact: bool, maximum: bool, dpi: u32, out: &mut Point) {
    let dpi = if dpi == 0 { 96 } else { dpi };
    *out = match (compact, maximum) {
        (false, true) => [32767; 2],
        (true, true) => [scale(720, dpi); 2],
        (true, false) => [scale(220, dpi), scale(160, dpi)],
        (false, false) => [scale(720, dpi), scale(480, dpi)],
    };
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_frame(
    compact: bool,
    prefs: &Window,
    dpi: u32,
    work: &Rect,
    out: &mut Rect,
) {
    let [l, t, r, b] = *work;
    let width = scale(if compact { prefs.width } else { 1100 }, dpi).min(r - l);
    let height = scale(if compact { prefs.height } else { 720 }, dpi).min(b - t);
    let (x, y) = if compact && prefs.placed {
        (
            prefs.x.max(l).min(r - width),
            prefs.y.max(t).min(b - height),
        )
    } else {
        (l + (r - l - width) / 2, t + (b - t - height) / 2)
    };
    *out = [x, y, x + width, y + height];
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_hit(locked: bool, point: &Point, client: &Rect, dpi: u32) -> i32 {
    if locked {
        return CLIENT;
    }
    let [x, y] = *point;
    let edge = scale(8, dpi);
    let (left, right) = (x < edge, x >= client[2] - edge);
    let (top, bottom) = (y < edge, y >= client[3] - edge);
    match (top, bottom, left, right) {
        (true, _, true, _) => TOP_LEFT,
        (true, _, _, true) => TOP_RIGHT,
        (_, true, true, _) => BOTTOM_LEFT,
        (_, true, _, true) => BOTTOM_RIGHT,
        (_, _, true, _) => LEFT,
        (_, _, _, true) => RIGHT,
        (true, _, _, _) => TOP,
        (_, true, _, _) => BOTTOM,
        _ => CLIENT,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_notes_move(bounds: &mut Rect, origin: &Rect, anchor: &Point, cursor: &Point) {
    let [l, t, r, b] = *bounds;
    let x = origin[0] + cursor[0] - anchor[0];
    let y = origin[1] + cursor[1] - anchor[1];
    *bounds = [x, y, x + (r - l), y + (b - t)];
}

#[cfg(test)]
mod tests {
    use super::*;
    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    #[test]
    fn queue_bounds_lock_and_failed_save_veto() {
        let mut page = Page::default();
        let next = |p: &mut Page| p.deliver(true, |_| {});
        let ready = units(r#"{"version":1,"scope":"notes","action":"closeReady"}"#);
        page.inbox.push_back(ready.clone());
        assert_eq!(next(&mut page), SKIP);
        page.closing = true;
        page.observe(&units(
            r#"{"type":"notes-state","savedId":"n-1","saved":false}"#,
        ));
        page.inbox.push_back(ready.clone());
        assert_eq!(next(&mut page), SKIP);
        page.closing = true;
        page.inbox.push_back(ready);
        assert_eq!(next(&mut page), DESTROY);
        page.inbox.push_back(units(
            r#"{"type":"notes-window","version":1,"action":"drag"}"#,
        ));
        assert_eq!(next(&mut page), SKIP);
        let data = [0u16; 8193];
        let input = |len| Wide {
            data: data.as_ptr(),
            len,
        };
        assert!(!lens_notes_page_queue(&mut page, input(8193)));
        for _ in 0..64 {
            assert!(lens_notes_page_queue(&mut page, input(1)));
        }
        assert!(!lens_notes_page_queue(&mut page, input(1)));
        lens_notes_page_undo(&mut page);
        assert!(lens_notes_page_queue(&mut page, input(8192)));
    }
    #[test]
    fn window_actions_and_locked_resize() {
        for (edge, expected) in [
            ("n", TOP),
            ("ne", TOP_RIGHT),
            ("e", RIGHT),
            ("se", BOTTOM_RIGHT),
            ("s", BOTTOM),
            ("sw", BOTTOM_LEFT),
            ("w", LEFT),
            ("nw", TOP_LEFT),
        ] {
            let message = units(&format!(
                r#"{{"version":1,"type":"notes-window","action":"resize","edge":"{edge}"}}"#
            ));
            let mut page = Page::default();
            page.inbox.push_back(message.clone());
            page.inbox.push_back(message);
            assert_eq!(page.deliver(false, |_| panic!()), expected);
            assert_eq!(page.deliver(true, |_| panic!()), SKIP);
        }
        for action in ["menu", "close", "drag"] {
            let message = units(&format!(
                r#"{{"version":1,"type":"notes-window","action":"{action}","extra":true}}"#
            ));
            assert_eq!(window_action(&message), None);
        }
    }
    #[test]
    fn trusted_page_and_dpi_geometry() {
        let valid = |url: &str| {
            let s = units(url);
            lens_notes_page_url(Wide {
                data: s.as_ptr(),
                len: s.len(),
            })
        };
        assert!(valid(URL) && valid(&format!("{URL}#sticky=n-1&edit=1")));
        assert!(!valid(&format!("{URL}/other")) && !valid(&format!("{URL}?redirect=1")));
        let mut out = [0; 4];
        let work = [-1920, 0, 0, 1080];
        lens_notes_frame(false, &Window::default(), 120, &work, &mut out);
        assert_eq!(out, [-1648, 90, -273, 990]);
        lens_notes_frame(
            true,
            &Window {
                placed: true,
                x: -10,
                y: -100,
                ..Window::default()
            },
            144,
            &work,
            &mut out,
        );
        assert_eq!(out, [-600, 0, 0, 285]);
        assert_eq!(
            lens_notes_hit(false, &[8, 11], &[0, 0, 320, 200], 144),
            TOP_LEFT
        );
        assert_eq!(
            lens_notes_hit(true, &[8, 11], &[0, 0, 320, 200], 144),
            CLIENT
        );
        lens_notes_move(&mut out, &work, &[10, 10], &[33, 70]);
        assert_eq!(out, [-1897, 60, -1297, 345]);
    }
}
