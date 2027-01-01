//! Outbound Shell drags. Folder entries are borrowed references. Only the
//! explicit tray handoff may offer MOVE, and dropping over the desktop can
//! return an icon to the grid without copying the file next to itself.
use std::{
    cell::Cell,
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows::{
    Win32::{
        Foundation::{
            DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND,
            RPC_E_CHANGED_MODE, S_OK,
        },
        Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IDataObject},
            Ole::{DROPEFFECT, IDropSource, IDropSource_Impl, OleInitialize, OleUninitialize},
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::Shell::{
            BHID_DataObject, CLSID_DragDropHelper, Common::ITEMIDLIST, IDragSourceHelper,
            SHCreateShellItemArrayFromIDLists, SHParseDisplayName,
        },
    },
    core::{BOOL, ComObject, HRESULT, Interface, PCWSTR, implement},
};
use windows_sys::Win32::{
    Foundation::POINT,
    System::Threading::GetCurrentProcessId,
    UI::WindowsAndMessaging::{
        GA_ROOT, GetAncestor, GetClassNameW, GetCursorPos, GetPropW, GetShellWindow,
        GetWindowThreadProcessId, IDC_ARROW, LoadCursorW, SetCursor, WindowFromPoint,
    },
};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Properties {
    shelf: *const u16,
    receiver: *const u16,
}
#[repr(C)]
#[derive(Debug, PartialEq, Default)]
pub struct Destination {
    desktop: bool,
    organizer: bool,
    program: bool,
}
fn classify(
    class: &[u16],
    shell: bool,
    same_process: bool,
    organizer: bool,
    receiver: bool,
) -> Destination {
    let named = |name: &str| class.iter().copied().eq(name.encode_utf16());
    let desktop = shell && (named("WorkerW") || named("Progman"));
    let program = !desktop
        && if same_process {
            organizer || receiver
        } else {
            !named("Shell_TrayWnd") && !named("Shell_SecondaryTrayWnd")
        };
    Destination {
        desktop,
        organizer,
        program,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_organizer_destination(point: POINT, props: Properties) -> Destination {
    // The property keys are static strings in the Windows host. Read the root
    // once so a moving pointer cannot combine two different window identities.
    unsafe {
        let root = GetAncestor(WindowFromPoint(point), GA_ROOT);
        if root.is_null() {
            return Destination::default();
        }
        let mut pid = 0;
        let mut shell = 0;
        GetWindowThreadProcessId(root, &mut pid);
        GetWindowThreadProcessId(GetShellWindow(), &mut shell);
        let mut name = [0; 32];
        let n = GetClassNameW(root, name.as_mut_ptr(), 32).max(0) as usize;
        classify(
            &name[..n],
            shell != 0 && shell == pid,
            pid == GetCurrentProcessId(),
            !props.shelf.is_null() && !GetPropW(root, props.shelf).is_null(),
            !props.receiver.is_null() && !GetPropW(root, props.receiver).is_null(),
        )
    }
}
fn cursor(props: Properties) -> Destination {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) } == 0 {
        Destination::default()
    } else {
        lens_organizer_destination(pt, props)
    }
}
fn desktop() -> bool {
    cursor(Properties {
        shelf: null(),
        receiver: null(),
    })
    .desktop
}
fn query(escape: bool, held: bool, over: impl FnOnce() -> bool) -> (HRESULT, bool) {
    if escape {
        (DRAGDROP_S_CANCEL, false)
    } else if held {
        (S_OK, false)
    } else if over() {
        (DRAGDROP_S_CANCEL, true)
    } else {
        (DRAGDROP_S_DROP, false)
    }
}
#[implement(IDropSource, Agile = false)]
struct Source {
    returned: Cell<bool>,
}
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        let (hr, returned) = query(escape.as_bool(), keys.0 & 1 != 0, desktop);
        if returned {
            self.returned.set(true)
        }
        hr
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        if !desktop() {
            return DRAGDROP_S_USEDEFAULTCURSORS;
        }
        unsafe {
            SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
        }
        S_OK
    }
}
struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { OleUninitialize() }
        }
    }
}
#[derive(Default)]
struct Items(Vec<*const ITEMIDLIST>);
impl Drop for Items {
    fn drop(&mut self) {
        for &pidl in &self.0 {
            unsafe { CoTaskMemFree(Some(pidl.cast())) }
        }
    }
}
#[repr(C)]
pub struct Wide {
    data: *const u16,
    len: usize,
}
#[repr(C)]
#[derive(Default)]
pub struct ResultFlags {
    effect: u32,
    desktop: bool,
    organizer: bool,
}

// Preserve the exact HRESULT. The projected Shell API returns only the
// effect for every success code, including DRAGDROP_S_CANCEL.
#[link(name = "shell32")]
unsafe extern "system" {
    fn SHDoDragDrop(
        hwnd: HWND,
        data: *mut c_void,
        source: *mut c_void,
        allowed: u32,
        effect: *mut u32,
    ) -> HRESULT;
}

fn paths(input: &[Wide]) -> Vec<Vec<u16>> {
    input
        .iter()
        .filter_map(|p| {
            if p.data.is_null() || !(1..=32767).contains(&p.len) {
                return None;
            }
            // SAFETY: host-owned wide strings are borrowed only until this copy.
            let text = unsafe { std::slice::from_raw_parts(p.data, p.len) };
            if text.contains(&0) {
                return None;
            }
            let mut owned = text.to_vec();
            owned.push(0);
            Some(owned)
        })
        .collect()
}
fn accepted(status: HRESULT, effect: u32, allowed: u32) -> u32 {
    if status == DRAGDROP_S_DROP {
        effect & allowed & 7
    } else {
        0
    }
}
/// # Safety
/// input points to count readable UTF-16 descriptors. The property names must
/// remain valid until SHDoDragDrop returns, including any nested messages.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_organizer_drag_out(
    hwnd: HWND,
    input: *const Wide,
    count: usize,
    properties: Properties,
    return_to_desktop: bool,
    allowed: u32,
) -> ResultFlags {
    let allowed = allowed & 7;
    if count == 0
        || count > isize::MAX as usize / std::mem::size_of::<Wide>()
        || count > u32::MAX as usize
        || input.is_null()
        || allowed == 0
    {
        return ResultFlags::default();
    }
    // A Shell operation may pump messages and invalidate the original entries.
    let owned = paths(unsafe { std::slice::from_raw_parts(input, count) });
    if owned.is_empty() {
        return ResultFlags::default();
    }
    let _ole = match unsafe { OleInitialize(None) } {
        Ok(()) => Apartment(true),
        Err(e) if e.code() == RPC_E_CHANGED_MODE => Apartment(false),
        Err(_) => return ResultFlags::default(),
    };
    let mut items = Items::default();
    for value in owned {
        let path = PCWSTR(value.as_ptr());
        if unsafe { GetFileAttributesW(path) } == INVALID_FILE_ATTRIBUTES {
            continue;
        }
        let mut id = null_mut();
        if unsafe { SHParseDisplayName(path, None, &mut id, 0, None) }.is_ok() && !id.is_null() {
            items.0.push(id)
        }
    }
    if items.0.is_empty() {
        return ResultFlags::default();
    }
    let Ok(array) = (unsafe { SHCreateShellItemArrayFromIDLists(&items.0) }) else {
        return ResultFlags::default();
    };
    let Ok(data): windows::core::Result<IDataObject> =
        (unsafe { array.BindToHandler(None, &BHID_DataObject) })
    else {
        return ResultFlags::default();
    };
    let _image = if return_to_desktop && !hwnd.0.is_null() {
        let image = unsafe {
            CoCreateInstance::<_, IDragSourceHelper>(
                &CLSID_DragDropHelper,
                None,
                CLSCTX_INPROC_SERVER,
            )
        }
        .ok();
        if let Some(helper) = &image {
            let _ = unsafe { helper.InitializeFromWindow(Some(hwnd), None, &data) };
        }
        image
    } else {
        None
    };
    let source = return_to_desktop.then(|| {
        ComObject::new(Source {
            returned: Cell::new(false),
        })
    });
    let interface = source.as_ref().map(|s| s.to_interface::<IDropSource>());
    let mut effect = 0;
    let status = unsafe {
        SHDoDragDrop(
            hwnd,
            data.as_raw(),
            interface.as_ref().map_or(null_mut(), Interface::as_raw),
            allowed,
            &mut effect,
        )
    };
    let effect = accepted(status, effect, allowed);
    ResultFlags {
        effect,
        desktop: source.is_some_and(|s| s.returned.get()),
        organizer: effect != 0 && cursor(properties).organizer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_return_only_on_release_and_never_a_copy() {
        assert_eq!(query(true, false, || panic!()), (DRAGDROP_S_CANCEL, false));
        assert_eq!(query(false, true, || panic!()), (S_OK, false));
        assert_eq!(query(false, false, || true), (DRAGDROP_S_CANCEL, true));
        assert_eq!(query(false, false, || false), (DRAGDROP_S_DROP, false));
        assert_eq!(accepted(DRAGDROP_S_CANCEL, 1, 5), 0);
        assert_eq!(accepted(DRAGDROP_S_DROP, 2, 5), 0);
        assert_eq!(accepted(DRAGDROP_S_DROP, 2, 7), 2);
    }
    #[test]
    fn shell_class_and_process_must_agree() {
        let name = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        assert!(classify(&name("WorkerW"), true, false, false, false).desktop);
        assert!(!classify(&name("WorkerW"), false, false, false, false).desktop);
        assert!(!classify(&name("Shell_SecondaryTrayWnd"), true, false, false, false).program);
        assert!(!classify(&[], false, true, false, false).program);
        assert!(classify(&[], false, true, false, true).program);
        assert!(classify(&[], false, true, true, false).organizer);
    }
    #[test]
    fn source_snapshot_owns_utf16_and_rejects_truncated_name() {
        let mut name = vec![0x4e00, 0xd83d, 0xde42];
        let snapshot = paths(&[Wide {
            data: name.as_ptr(),
            len: name.len(),
        }]);
        name[0] = 0;
        assert_eq!(snapshot, [vec![0x4e00, 0xd83d, 0xde42, 0]]);
        assert!(
            paths(&[Wide {
                data: name.as_ptr(),
                len: name.len()
            }])
            .is_empty()
        );
    }
}
