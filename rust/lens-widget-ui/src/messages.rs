//! Shared Win32 message IDs remain defined once in the protocol headers.
//! Evaluate their literal offsets at compile time, with no runtime file I/O.
use windows_sys::Win32::UI::WindowsAndMessaging::WM_APP;

const fn read(header: &[u8], declaration: &[u8]) -> u32 {
    let mut i = 0;
    while i < header.len() {
        let mut pos = i;
        let mut n = 0;
        while pos < header.len() && n < declaration.len() {
            let c = header[pos];
            pos += 1;
            if c.is_ascii_whitespace() {
                continue;
            }
            if c != declaration[n] {
                break;
            }
            n += 1;
        }
        if n == declaration.len() {
            while header[pos].is_ascii_whitespace() {
                pos += 1;
            }
            let radix = if header[pos] == b'0' && header[pos + 1] == b'x' {
                pos += 2;
                16
            } else {
                10
            };
            let start = pos;
            while header[pos].is_ascii_hexdigit() {
                pos += 1;
            }
            let part = header.split_at(pos).0.split_at(start).1;
            let Ok(number) = str::from_utf8(part) else {
                panic!("invalid window message")
            };
            let Ok(offset) = u32::from_str_radix(number, radix) else {
                panic!("invalid offset")
            };
            while header[pos].is_ascii_whitespace() {
                pos += 1;
            }
            assert!(header[pos] == b';' && offset < 0x4000);
            return WM_APP + offset;
        }
        i += 1;
    }
    panic!("shared window message declaration missing")
}

macro_rules! protocol {
    ($header:literal, $name:literal) => {
        read(
            include_bytes!(concat!(
                "../../../Lumedesktop-1.1.7/native-rebuild/platform/windows/",
                $header
            )),
            concat!("constexprUINT", $name, "=WM_APP+").as_bytes(),
        )
    };
}
pub const TRAY_OPEN: u32 = protocol!("lume_window_ids.h", "TrayOpenMessage");
pub const SHELL_WAKE: u32 = protocol!("lume_window_ids.h", "ShellWakeMessage");
pub const MATERIAL: u32 = protocol!(
    "material/material_api.h",
    "LumeMaterialStatusChangedMessage"
);
pub const ACRYLIC: u32 = protocol!("material/acrylic_background.h", "LumeAcrylicChangedMessage");
pub const SNAP: u32 = protocol!("widget_ui/widget_snap_protocol.h", "Message");

#[test]
fn compatible_with_installed_senders() {
    assert_eq!(
        [TRAY_OPEN, SHELL_WAKE, MATERIAL, ACRYLIC, SNAP].map(|id| id - WM_APP),
        [42, 43, 0x5a0, 0x6b2, 0x6a4]
    );
}
