//! Only a canonical application identity or an enumerated compact widget
//! selects a local PNG. No path or message from a notification is opened.
use super::{Bytes, Pixels, wic};
use std::{
    ffi::c_void,
    fs::File,
    io::Read,
    ptr::{null, null_mut},
    slice,
};
use windows::Win32::{Graphics::Imaging::*, UI::WindowsAndMessaging::HICON};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::GetDriveTypeW,
    System::{Diagnostics::ToolHelp::*, RemoteDesktop::ProcessIdToSessionId, Threading::*},
    UI::{Shell::SHDefExtractIconW, WindowsAndMessaging::DestroyIcon},
};

const MARKS: [&str; 17] = [
    "qq",
    "wechat",
    "water",
    "stand",
    "sleep",
    "severe",
    "rain",
    "temperature",
    "preview",
    "off-work",
    "lume",
    "ai-codex",
    "ai-chatgpt",
    "ai-claude",
    "ai-cursor",
    "ai-gemini",
    "battery",
];
const WIDGETS: [&str; 13] = [
    "files",
    "weather",
    "temperatureRange",
    "humidity",
    "windSpeed",
    "windDirection",
    "uv",
    "sunriseSunset",
    "pressure",
    "temperature",
    "visibility",
    "feelsLike",
    "precipitation",
];
const MAX_BYTES: usize = 512 * 1024;
type Icon = (u32, u32, Vec<u32>);

fn resolve(key: &[u8], app: &[u16]) -> Option<usize> {
    let id = if key == b"ai" {
        let (_, id) = [
            ("Codex", "ai-codex"),
            ("ChatGPT", "ai-chatgpt"),
            ("Claude", "ai-claude"),
            ("Cursor", "ai-cursor"),
            ("Gemini", "ai-gemini"),
        ]
        .into_iter()
        .find(|(name, _)| name.encode_utf16().eq(app.iter().copied()))?;
        id.as_bytes()
    } else {
        key
    };
    MARKS.iter().position(|value| value.as_bytes() == id)
}
fn dimensions(key: &str, w: u32, h: u32, compact: bool) -> Option<(u32, u32)> {
    if compact {
        return ((w, h) == (64, 64)).then_some((64, 64));
    }
    if key.starts_with("ai-") && (w, h) == (640, 640) {
        return Some((128, 128));
    }
    ((1..=256).contains(&w) && (1..=256).contains(&h)).then_some((w, h))
}
fn convert(
    f: &IWICImagingFactory,
    src: &IWICBitmapSource,
    key: &str,
    compact: bool,
) -> Option<Icon> {
    let (mut width, mut height) = (0, 0);
    unsafe {
        src.GetSize(&mut width, &mut height).ok()?;
        let (w, h) = dimensions(key, width, height, compact)?;
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(
            src,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let mut pixels = vec![0u32; (w * h) as usize];
        let raw = slice::from_raw_parts_mut(pixels.as_mut_ptr().cast(), pixels.len() * 4);
        if width == w && height == h {
            conv.CopyPixels(null(), w * 4, raw).ok()?;
        } else {
            // The bundled Lobe marks use 640-pixel art. Scale only after premultiplication.
            let scale = f.CreateBitmapScaler().ok()?;
            scale
                .Initialize(&conv, w, h, WICBitmapInterpolationModeFant)
                .ok()?;
            scale.CopyPixels(null(), w * 4, raw).ok()?;
        }
        Some((w, h, pixels))
    }
}
fn png(f: &IWICImagingFactory, key: &str, bytes: &[u8], compact: bool) -> Option<Icon> {
    if bytes.len() > MAX_BYTES || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    unsafe {
        let stream = f.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = f
            .CreateDecoderFromStream(&stream, null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        if decoder.GetContainerFormat().ok()? != GUID_ContainerFormatPng
            || decoder.GetFrameCount().ok()? != 1
        {
            return None;
        }
        let frame = decoder.GetFrame(0).ok()?;
        convert(f, &frame, key, compact)
    }
}
fn bundled(f: &IWICImagingFactory, key: &str, compact: bool) -> Option<Icon> {
    let root = std::env::current_exe().ok()?;
    let dir = if compact {
        "ui/assets/icons/island-compact"
    } else {
        "ui/assets/notifications"
    };
    let file = File::open(root.parent()?.join(dir).join(format!("{key}.png"))).ok()?;
    let mut bytes = vec![];
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    png(f, key, &bytes, compact)
}

fn matches_name(s: &[u16], name: &[u8]) -> bool {
    s.len() == name.len()
        && s.iter()
            .zip(name)
            .all(|(&a, b)| a <= 127 && (a as u8).eq_ignore_ascii_case(b))
}
fn chat_name(key: &str, s: &[u16]) -> Option<&'static [u8]> {
    match key {
        "qq" if matches_name(s, b"QQ.exe") => Some(b"QQ.exe"),
        "wechat" if matches_name(s, b"WeChat.exe") => Some(b"WeChat.exe"),
        "wechat" if matches_name(s, b"Weixin.exe") => Some(b"Weixin.exe"),
        _ => None,
    }
}
fn local_image(path: &[u16], expected: &[u8], fixed: impl FnOnce(&[u16; 4]) -> bool) -> bool {
    if path.len() < 4
        || path[0] > 127
        || !(path[0] as u8).is_ascii_alphabetic()
        || path[1..3] != [58, 92]
        || path.contains(&0)
        || path[2..].contains(&58)
    {
        return false;
    }
    let Some(leaf) = path.rsplit(|&ch| ch == 92).next() else {
        return false;
    };
    matches_name(leaf, expected) && fixed(&[path[0], 58, 92, 0])
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn session(pid: u32) -> Option<u32> {
    let mut id = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0).then_some(id)
}
fn image_path(pid: u32, current: u32) -> Option<Vec<u16>> {
    if session(pid)? != current {
        return None;
    }
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return None;
    }
    let process = Handle(raw);
    // Recheck the session after acquiring the handle in case the PID was recycled.
    if session(pid)? != current {
        return None;
    }
    let mut path = vec![0u16; 32768];
    let mut count = path.len() as u32;
    if unsafe { QueryFullProcessImageNameW(process.0, 0, path.as_mut_ptr(), &mut count) } == 0 {
        return None;
    }
    path.get(..count as usize)?;
    path.truncate(count as usize);
    Some(path)
}
pub(super) fn find_process<T>(
    cancelled: impl Fn() -> bool,
    matches: impl Fn(&[u16]) -> bool,
    inspect: impl Fn(&[u16], Vec<u16>) -> Option<T>,
) -> Option<T> {
    unsafe {
        let id = session(GetCurrentProcessId())?;
        let raw = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if raw == INVALID_HANDLE_VALUE || raw.is_null() {
            return None;
        }
        let snapshot = Handle(raw);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot.0, &mut entry);
        while more != 0 && !cancelled() {
            let name = entry.szExeFile.split(|&ch| ch == 0).next()?;
            if matches(name)
                && let Some(path) = image_path(entry.th32ProcessID, id)
                && !cancelled()
                && let Some(value) = inspect(name, path)
            {
                return Some(value);
            }
            more = Process32NextW(snapshot.0, &mut entry);
        }
        None
    }
}
fn chat(f: &IWICImagingFactory, key: &str) -> Option<Icon> {
    find_process(
        || false,
        |name| chat_name(key, name).is_some(),
        |name, mut path| {
            let expected = chat_name(key, name)?;
            const DRIVE_FIXED: u32 = 3;
            if !local_image(&path, expected, |root| unsafe {
                GetDriveTypeW(root.as_ptr()) == DRIVE_FIXED
            }) {
                return None;
            }
            path.push(0);
            unsafe {
                let mut icon = null_mut();
                SHDefExtractIconW(path.as_ptr(), 0, 0, &mut icon, null_mut(), 128);
                if icon.is_null() {
                    return None;
                }
                let result = f.CreateBitmapFromHICON(HICON(icon));
                DestroyIcon(icon);
                let bitmap = result.ok()?;
                convert(f, &bitmap, key, false)
            }
        },
    )
}
fn load(key: &str, local: bool) -> Option<Icon> {
    if key == "battery" {
        return crate::canvas::notice::battery();
    }
    let factory = wic::factory()?;
    let key = match key {
        "qq" | "wechat" => {
            if local && let Some(icon) = chat(&factory, key) {
                return Some(icon);
            }
            if key == "qq" {
                "chat-blue"
            } else {
                "chat-green"
            }
        }
        _ => key,
    };
    bundled(&factory, key, false)
}

// A bit is claimed before calling COM. Recursive loads of the same key never
// repeat I/O, including when the asset was absent or invalid.
unsafe fn claim(attempted: *mut u32, index: usize) -> bool {
    let bit = 1u32 << index;
    let old = unsafe { attempted.read() };
    unsafe {
        attempted.write(old | bit);
    }
    old & bit == 0
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_notice_icon(
    attempted: *mut u32,
    key: Bytes,
    app: *const u16,
    len: usize,
    local: bool,
    out: *mut c_void,
    emit: Pixels,
) -> u32 {
    let app = if app.is_null() || len > 32 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(app, len) }
    };
    let Some(index) = unsafe { key.read(32) }.and_then(|key| resolve(key, app)) else {
        return u32::MAX;
    };
    if unsafe { claim(attempted, index) }
        && let Some((w, h, p)) = load(MARKS[index], local)
    {
        emit(out, p.as_ptr(), w, h);
    }
    index as u32
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_compact_icon(
    attempted: *mut u32,
    kind: u32,
    out: *mut c_void,
    emit: Pixels,
) {
    let Some(key) = kind.checked_sub(18).and_then(|i| WIDGETS.get(i as usize)) else {
        return;
    };
    if unsafe { claim(attempted, kind as usize) }
        && let Some((w, h, p)) = wic::factory().and_then(|f| bundled(&f, key, true))
    {
        emit(out, p.as_ptr(), w, h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    #[test]
    fn only_enumerated_aliases_can_select_assets() {
        for (idx, key) in MARKS.iter().enumerate() {
            assert_eq!(resolve(key.as_bytes(), &[]), Some(idx));
        }
        for key in ["", "../qq", "QQ", "ai-uhoh", "qq\0", "chat-blue"] {
            assert_eq!(resolve(key.as_bytes(), &[]), None);
        }
        assert_eq!(resolve(b"ai", &wide("Claude")), Some(13));
        assert_eq!(resolve(b"ai", &wide("Claude.exe")), None);
        let mut seen = 0;
        for idx in 0..31 {
            assert!(unsafe { claim(&mut seen, idx) });
            assert!(!unsafe { claim(&mut seen, idx) });
        }
        assert_eq!(seen, 0x7fffffff);
    }
    #[test]
    fn local_chat_extraction_is_bound_to_exact_name_and_fixed_drive() {
        let qq = chat_name("qq", &wide("Qq.exe")).unwrap();
        assert!(chat_name("wechat", &wide("Weixin.exe")).is_some());
        assert!(chat_name("qq", &wide("WeChat.exe")).is_none());
        assert!(local_image(&wide(r"D:\Apps\QQ.exe"), qq, |r| *r == [68, 58, 92, 0]));
        assert!(!local_image(&wide(r"D:\QQ.exe"), qq, |_| false));
        for path in [
            r"\\host\share\QQ.exe",
            r"\\?\D:\QQ.exe",
            r"F:\other.exe",
            r"D:\QQ.exe:x",
            r"7:\QQ.exe",
        ] {
            assert!(!local_image(&wide(path), qq, |_| panic!(
                "must reject before querying a drive"
            )));
        }
    }
    #[test]
    fn notifications_are_png_only_bounded_and_premultiplied() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        {
            let factory = wic::factory().unwrap();
            let src = vec![0x80402010; 64 * 64];
            let bytes = wic::encode(&src, 64, 64, false).unwrap();
            let (_, _, pixels) = png(&factory, "water", &bytes, true).unwrap();
            assert_eq!(pixels, src);
            assert!(png(&factory, "water", &bytes[..10], false).is_none());
            assert!(
                png(
                    &factory,
                    "water",
                    &wic::encode(&src, 64, 64, true).unwrap(),
                    false
                )
                .is_none()
            );
            assert_eq!(dimensions("ai-claude", 640, 640, false), Some((128, 128)));
            assert_eq!(dimensions("water", 640, 640, false), None);
            assert_eq!(dimensions("ai-claude", 640, 639, false), None);
            assert_eq!(dimensions("water", 0, 64, false), None);
            assert_eq!(dimensions("files", 65, 64, true), None);
        }
        unsafe {
            CoUninitialize();
        }
    }
}
