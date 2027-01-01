//! System measurements for mini widgets. Read local time every frame,
//! battery state once a second, and the system volume every 15 seconds.
use windows_sys::Win32::{
    Foundation::SYSTEMTIME,
    Storage::FileSystem::{GetDiskFreeSpaceExW, GetVolumePathNameW},
    System::{
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        SystemInformation::{GetLocalTime, GetTickCount64, GetWindowsDirectoryW},
    },
};

#[repr(C)]
#[derive(Default)]
struct Update {
    refreshed: u64,
    disk_at: u64,
    disk: f64,
    battery: u32,
    has_battery: bool,
    plugged: bool,
    charging: bool,
    disk_read: bool,
}
const _: () = assert!(size_of::<Update>() == 32);
fn volume() -> Option<(u64, u64)> {
    let mut directory = [0; 260];
    let mut root = [0; 260];
    let (mut size, mut free) = (0, 0);
    unsafe {
        let len = GetWindowsDirectoryW(directory.as_mut_ptr(), directory.len() as u32);
        if len == 0
            || len as usize >= directory.len()
            || GetVolumePathNameW(directory.as_ptr(), root.as_mut_ptr(), root.len() as u32) == 0
            || GetDiskFreeSpaceExW(root.as_ptr(), std::ptr::null_mut(), &mut size, &mut free) == 0
        {
            return None;
        }
    }
    Some((size, free))
}
fn power() -> Option<SYSTEM_POWER_STATUS> {
    let mut status = SYSTEM_POWER_STATUS::default();
    (unsafe { GetSystemPowerStatus(&mut status) } != 0).then_some(status)
}
fn poll(
    out: &mut Update,
    now: u64,
    battery: impl FnOnce() -> Option<SYSTEM_POWER_STATUS>,
    disk: impl FnOnce() -> Option<(u64, u64)>,
) -> bool {
    if out.refreshed != 0 && now.wrapping_sub(out.refreshed) < 1000 {
        return false;
    }
    out.refreshed = now;
    out.battery = u32::MAX;
    out.plugged = false;
    out.has_battery = false;
    out.charging = false;
    if let Some(p) = battery() {
        out.has_battery = p.BatteryFlag != 255 && p.BatteryFlag & 128 == 0;
        out.plugged = p.ACLineStatus == 1;
        out.charging = out.has_battery && p.BatteryFlag & 8 != 0;
        if out.has_battery && p.BatteryLifePercent <= 100 {
            out.battery = p.BatteryLifePercent.into();
        }
    }
    out.disk_read = out.disk_at == 0 || now.wrapping_sub(out.disk_at) >= 15_000;
    if out.disk_read {
        out.disk_at = now;
        out.disk = match disk() {
            Some((size, free)) if size > 0 && free <= size => {
                (1. - free as f64 / size as f64) * 100.
            }
            _ => f64::NAN,
        };
    }
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_compact_refresh(time: &mut SYSTEMTIME, out: &mut Update) -> bool {
    unsafe {
        GetLocalTime(time);
    }
    poll(out, unsafe { GetTickCount64() }, power, volume)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_polling_and_missing_samples() {
        let mut out = Update::default();
        let charging = || {
            Some(SYSTEM_POWER_STATUS {
                BatteryFlag: 8,
                BatteryLifePercent: 59,
                ACLineStatus: 1,
                ..Default::default()
            })
        };
        assert!(poll(&mut out, 1024, charging, || Some((400, 100))));
        assert_eq!((out.battery, out.disk), (59, 75.));
        assert!(out.charging && out.has_battery && out.plugged && out.disk_read);
        assert!(!poll(&mut out, 2023, || panic!(), || panic!()));
        assert!(poll(&mut out, 2024, || None, || panic!()));
        assert!(!out.has_battery && !out.plugged && !out.disk_read);
        assert_eq!(out.battery, u32::MAX);
        assert_eq!(out.disk, 75.);
        assert!(poll(&mut out, 16024, charging, || None));
        assert!(out.disk_read && out.disk.is_nan());
        let absent = || {
            Some(SYSTEM_POWER_STATUS {
                BatteryFlag: 255,
                BatteryLifePercent: 100,
                ACLineStatus: 1,
                ..Default::default()
            })
        };
        assert!(poll(&mut out, 31024, absent, || Some((0, 0))));
        assert!(!out.has_battery && !out.charging && out.plugged && out.disk.is_nan());
    }
}
