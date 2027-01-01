//! Pure decisions for a plain middle click. Keep Windows ordinal comparison
//! and the host's whitespace table for UTF-16 path and accessibility strings.
use super::tray::{Bounds, Point};
use crate::widgets::paint::Wide;

fn span(s: &[u16]) -> Wide {
    Wide {
        data: s.as_ptr(),
        len: s.len(),
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TextOps {
    ordinal: extern "C" fn(Wide, Wide) -> bool,
    space: extern "C" fn(u16) -> bool,
}
impl TextOps {
    fn same(self, a: &[u16], b: &[u16]) -> bool {
        !a.is_empty() && a.len() == b.len() && a.len() < 4096 && (self.ordinal)(span(a), span(b))
    }
    fn trim(self, mut v: &[u16]) -> &[u16] {
        while v.first().is_some_and(|&c| (self.space)(c)) {
            v = &v[1..];
        }
        while v.last().is_some_and(|&c| (self.space)(c)) {
            v = &v[..v.len() - 1];
        }
        v
    }
    fn named(self, v: &[u16], expected: &str) -> bool {
        let mut text = [0; 48];
        let mut len = 0;
        for c in expected.encode_utf16() {
            let Some(slot) = text.get_mut(len) else {
                return false;
            };
            *slot = c;
            len += 1;
        }
        self.same(v, &text[..len])
    }
    fn after<'a>(self, s: &'a [u16], prefix: &str) -> Option<&'a [u16]> {
        self.named(s.get(..prefix.len())?, prefix)
            .then(|| &s[prefix.len()..])
    }
    fn handle(self, s: &[u16]) -> Option<usize> {
        let token = self.trim(self.after(s, "Window:")?);
        let digits = self.after(token, "0x")?;
        if digits.is_empty() || digits.len() > 2 * size_of::<usize>() {
            return None;
        }
        digits.iter().try_fold(0usize, |n, &c| {
            let digit = char::from_u32(u32::from(c))?.to_digit(16)?;
            Some(16 * n + digit as usize)
        })
    }
    // Never infer a running program from a pinned shortcut or a partial caption.
    fn label(self, name: &[u16]) -> Option<&[u16]> {
        let split = name
            .windows(3)
            .rposition(|w| w == [b' ' as u16, b'-' as u16, b' ' as u16])?;
        let suffix = self.trim(&name[split + 3..]);
        if suffix.first().copied() != Some(b'1' as u16) {
            return None;
        }
        let mut normalized: Vec<_> = suffix
            .iter()
            .copied()
            .filter(|&c| !(self.space)(c) && !matches!(c, 0xa0 | 0x202f | 0x3000))
            .collect();
        for tail in [
            "pinned",
            "已固定",
            "已釘選",
            "已固定到任务栏",
            "已釘選到工作列",
        ] {
            let at = normalized.len().saturating_sub(tail.encode_utf16().count());
            if at > 0 && self.named(&normalized[at..], tail) {
                normalized.truncate(at);
                while matches!(normalized.last(), Some(44 | 0xff0c | 45)) {
                    normalized.pop();
                }
                break;
            }
        }
        [
            "1runningwindow",
            "1个正在运行的窗口",
            "1个运行的窗口",
            "1个运行中窗口",
            "1个运行中的窗口",
            "1个正在运行窗口",
            "1个运行窗口",
            "1个打开的窗口",
            "1個執行中的視窗",
            "1個正在執行的視窗",
            "1個執行中視窗",
            "1個正在運行的視窗",
            "1個開啟的視窗",
        ]
        .iter()
        .any(|k| self.named(&normalized, k))
        .then(|| self.trim(&name[..split]))
    }
    fn matches(self, app: &Candidate, id: &[u16], label: &[u16]) -> bool {
        if app.app.len != 0 {
            return self.same(app.app.units(), id);
        }
        let path = app.image.units();
        if path.is_empty() {
            return false;
        }
        if self.same(path, id) {
            return true;
        }
        let file = path
            .rsplit(|c| *c == b'/' as u16 || *c == b'\\' as u16)
            .next()
            .unwrap_or_default();
        let stem = &file[..file
            .iter()
            .rposition(|&c| c == b'.' as u16)
            .unwrap_or(file.len())];
        if !self.same(stem, label) {
            return false;
        }
        if self.same(file, id) || self.same(stem, id) {
            return true;
        }
        // Known-folder IDs are accepted only with a matching executable stem
        // and a full relative suffix starting at a path separator.
        id.len() > 39
            && id[0] == b'{' as u16
            && id[37] == b'}' as u16
            && id[38] == b'\\' as u16
            && id.len() - 38 < path.len()
            && self.same(&path[path.len() - (id.len() - 38)..], &id[38..])
    }
}

#[repr(C)]
pub struct Candidate {
    app: Wide,
    image: Wide,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_middle_handle(ops: TextOps, id: Wide) -> usize {
    if id.len > 1100 {
        return 0;
    }
    ops.handle(id.units()).unwrap_or(0)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_middle_label(ops: TextOps, name: Wide) -> Wide {
    if name.len > 1200 {
        return span(&[]);
    }
    span(ops.label(name.units()).unwrap_or_default())
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_middle_app(ops: TextOps, id: Wide) -> Wide {
    if id.len > 1100 {
        return span(&[]);
    }
    span(
        ops.after(id.units(), "Appid:")
            .map(|v| ops.trim(v))
            .filter(|v| v.len() <= 1024)
            .unwrap_or_default(),
    )
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_middle_select(
    ops: TextOps,
    id: Wide,
    label: Wide,
    items: *const Candidate,
    len: usize,
) -> usize {
    if items.is_null()
        || !(1..=128).contains(&len)
        || !(1..=1024).contains(&id.len)
        || !(1..=1200).contains(&label.len)
    {
        return len;
    }
    // SAFETY: the host owns the array and its strings through this call.
    let rows = unsafe { std::slice::from_raw_parts(items, len) };
    let mut hits = rows
        .iter()
        .enumerate()
        .filter(|(_, a)| ops.matches(a, id.units(), label.units()));
    match (hits.next(), hits.next()) {
        (Some((i, _)), None) => i,
        _ => len,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_middle_class(ops: TextOps, class: Wide, explorer: bool) -> bool {
    let name = class.units();
    if name.is_empty() {
        return false;
    }
    if explorer {
        return ops.named(name, "CabinetWClass") || ops.named(name, "ExploreWClass");
    }
    ![
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "Progman",
        "WorkerW",
        "Windows.UI.Core.CoreWindow",
    ]
    .iter()
    .any(|cls| ops.named(name, cls))
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_middle_style(style: usize, owned: bool) -> bool {
    const APP: usize = 0x40000;
    const TOOL_OR_INACTIVE: usize = 0x80 | 0x08000000;
    style & APP != 0 || (!owned && style & TOOL_OR_INACTIVE == 0)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_middle_click(
    a: Point,
    b: Point,
    rect: Bounds,
    elapsed: u32,
    modified: bool,
    dx: i32,
    dy: i32,
) -> bool {
    !modified
        && elapsed < 650
        && rect.contains(a)
        && rect.contains(b)
        && i64::from(a.x.abs_diff(b.x)) <= i64::from(dx)
        && i64::from(a.y.abs_diff(b.y)) <= i64::from(dy)
}
#[repr(C)]
pub struct Target {
    window: usize,
    pid: u32,
    bar: usize,
    bounds: Bounds,
    id: Wide,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_middle_confirm(a: &Target, b: &Target, elapsed: u64) -> bool {
    elapsed <= 250
        && a.window != 0
        && a.pid != 0
        && a.bar != 0
        && a.window == b.window
        && a.pid == b.pid
        && a.bar == b.bar
        && a.bounds == b.bounds
        && a.id.units() == b.id.units()
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(
    size_of::<Target>() == 56 && size_of::<Candidate>() == 32 && size_of::<TextOps>() == 16
);

#[cfg(test)]
mod tests {
    use super::*;
    extern "C" fn ordinal(a: Wide, b: Wide) -> bool {
        String::from_utf16_lossy(a.units())
            .eq_ignore_ascii_case(&String::from_utf16_lossy(b.units()))
    }
    extern "C" fn space(c: u16) -> bool {
        matches!(c, 9..=13 | 32)
    }
    const OPS: TextOps = TextOps { ordinal, space };
    fn utf(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    #[test]
    fn group_requires_one_explicitly_running_window() {
        for suffix in [
            "1 running window, pinned",
            "1\u{a0}个运行中的窗口，已固定到任务栏",
            "1 個正在運行的視窗 已釘選",
        ] {
            let name = utf(&format!("  App - name - {suffix}"));
            assert_eq!(OPS.label(&name), Some(utf("App - name").as_slice()));
        }
        for name in [
            "App - 2 running windows",
            "App - pinned",
            "App - 1 running window malicious",
            "App - 1 fenêtre",
        ] {
            assert_eq!(OPS.label(&utf(name)), None);
        }
        assert_eq!(OPS.handle(&utf("window: 0XFF ")), Some(255));
        assert_eq!(OPS.handle(&utf("Window: 0x2f:")), None);
        assert_eq!(OPS.handle(&utf("Window: 0x10000000000000000")), None);
    }
    #[test]
    fn exact_app_precedes_image_and_ambiguous_matches_cancel() {
        let path = utf(r"C:\apps\foo.exe");
        let wrong = utf("Other");
        let id = utf(r"{FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF}\apps\foo.exe");
        let label = utf("FOO");
        let mut apps = [
            Candidate {
                app: span(&wrong),
                image: span(&path),
            },
            Candidate {
                app: span(&[]),
                image: span(&path),
            },
        ];
        let choose = |rows: &[Candidate]| unsafe {
            lens_middle_select(OPS, span(&id), span(&label), rows.as_ptr(), rows.len())
        };
        assert_eq!(choose(&apps), 1);
        apps[0].app = span(&[]);
        assert_eq!(choose(&apps), 2);
        assert!(!OPS.matches(&apps[0], &id, &wrong));
        assert!(!lens_middle_style(0x80, false));
        assert!(lens_middle_style(0x40080, true));
        assert!(!lens_middle_class(OPS, span(&utf("Progman")), false));
    }
    #[test]
    fn final_identity_and_position_are_rechecked() {
        let bounds = Bounds {
            left: -20,
            top: 0,
            right: 20,
            bottom: 10,
        };
        let p = Point { x: -1, y: 1 };
        assert!(lens_middle_click(p, p, bounds, 649, false, 1, 2));
        assert!(!lens_middle_click(p, p, bounds, 650, false, 1, 2));
        let target = Target {
            window: 1,
            pid: 2,
            bar: 3,
            bounds,
            id: span(&[]),
        };
        assert!(lens_middle_confirm(&target, &target, 250));
        assert!(!lens_middle_confirm(&target, &target, 251));
        assert!(!lens_middle_confirm(
            &target,
            &Target { pid: 4, ..target },
            1
        ));
    }
}
