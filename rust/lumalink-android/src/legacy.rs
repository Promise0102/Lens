//! Direct, positional downloads on pre-MediaStore Android.
//! Use create_new and capture identity from the actual opened file. Never
//! truncate a pathname selected by an earlier existence check.
use jni::{
    JNIEnv,
    objects::{JByteArray, JObject, JString},
    sys::{jboolean, jint},
};
use std::{
    fs::{File, OpenOptions},
    io::ErrorKind,
};

#[cfg(unix)]
fn unix_id(meta: std::fs::Metadata) -> Option<Vec<u8>> {
    use std::os::unix::fs::MetadataExt;
    if !meta.is_file() {
        return None;
    }
    Some([meta.dev().to_le_bytes(), meta.ino().to_le_bytes(), [0; 8]].concat())
}

#[cfg(unix)]
fn identity(file: &File) -> Option<Vec<u8>> {
    unix_id(file.metadata().ok()?)
}
#[cfg(unix)]
fn current(path: &str) -> Option<Vec<u8>> {
    unix_id(std::fs::symlink_metadata(path).ok()?)
}

// Offline Windows JVM tests use the volume serial number and 128-bit file ID.
#[cfg(windows)]
fn current(path: &str) -> Option<Vec<u8>> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    identity(&file)
}

#[cfg(windows)]
fn identity(file: &File) -> Option<Vec<u8>> {
    use std::{ffi::c_void, os::windows::io::AsRawHandle};
    const FILE_ID_INFO: u32 = 18;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            handle: *mut c_void,
            class: u32,
            info: *mut c_void,
            length: u32,
        ) -> i32;
    }
    let mut info = [0u64; 3];
    // SAFETY: this live handle is borrowed only for the call and the aligned
    // output buffer is exactly the size of FILE_ID_INFO, including the volume.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FILE_ID_INFO,
            info.as_mut_ptr().cast(),
            std::mem::size_of_val(&info) as u32,
        )
    };
    (ok != 0).then(|| info.map(u64::to_le_bytes).concat())
}

const EXISTS: i32 = -1;
const PERMISSION: i32 = -2;
const IO_FAILURE: i32 = -3;

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_createDownload(
    mut env: JNIEnv,
    _: JObject,
    path: JString,
    expected: JByteArray,
) -> jint {
    if env.get_array_length(&expected).ok() != Some(24) {
        return IO_FAILURE;
    }
    let Ok(name) = env.get_string(&path) else {
        return IO_FAILURE;
    };
    let file = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(String::from(name))
    {
        Ok(file) => file,
        Err(e) => {
            return match e.kind() {
                ErrorKind::AlreadyExists => EXISTS,
                ErrorKind::PermissionDenied => PERMISSION,
                _ => IO_FAILURE,
            };
        }
    };
    let Some(id) = identity(&file) else {
        return IO_FAILURE;
    };
    let bytes: Vec<i8> = id.into_iter().map(|v| v as i8).collect();
    if env.set_byte_array_region(expected, 0, &bytes).is_err() {
        return IO_FAILURE;
    }
    #[cfg(target_os = "android")]
    {
        use std::os::fd::IntoRawFd;
        // ParcelFileDescriptor.adoptFd takes ownership immediately on return.
        file.into_raw_fd()
    }
    #[cfg(not(target_os = "android"))]
    {
        // Host JVM has no ParcelFileDescriptor. Reopen without CREATE or
        // TRUNCATE and revalidate before allowing any writes.
        -4
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_runtime_RustRuntime_finishDownload(
    mut env: JNIEnv,
    _: JObject,
    path: JString,
    expected: JByteArray,
    remove: jboolean,
) -> jboolean {
    (|| {
        let path = String::from(env.get_string(&path).ok()?);
        let expected = env.convert_byte_array(expected).ok()?;
        if current(&path)? != expected {
            return None;
        }
        // Unlink is a separate syscall. The app serializes creation and
        // cleanup, but cannot serialize renames made by an external process.
        if remove != 0 {
            std::fs::remove_file(path).ok()?;
        }
        Some(())
    })()
    .is_some()
    .into()
}
