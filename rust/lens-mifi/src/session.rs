//! The native reader never inspects a WebView profile or stores a password.
//! Only an explicit "remember" click permits a current-user DPAPI session.
//! Entropy binds the encrypted value to the exact scheme, host and port.
use std::{fs, io::Read, path::Path};
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::*,
    },
    core::PCWSTR,
};
use zeroize::{Zeroize, Zeroizing};

const FILE: &str = "native-session.dpapi";
const MAX: u64 = 16_384;

fn crypt(data: &[u8], origin: &str, seal: bool) -> Option<Zeroizing<Vec<u8>>> {
    if data.is_empty() || data.len() as u64 > MAX || origin.len() > 1024 {
        return None;
    }
    let entropy = format!("Lens/WiFi/native-token/v1/{origin}");
    let blob = |buffer: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: buffer.len() as u32,
        pbData: buffer.as_ptr().cast_mut(),
    };
    let input = blob(data);
    let salt = blob(entropy.as_bytes());
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI only reads input and entropy for the duration of this call.
    // The returned block belongs to LocalAlloc and is wiped before release.
    unsafe {
        if seal {
            CryptProtectData(
                &input,
                PCWSTR::null(),
                Some(&salt),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
            .ok()?;
        } else {
            CryptUnprotectData(
                &input,
                None,
                Some(&salt),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
            .ok()?;
        }
        if output.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let copy = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        Some(copy)
    }
}

pub fn restore(home: &Path, origin: &str) -> Option<Zeroizing<String>> {
    if cfg!(feature = "fixture") {
        return None;
    }
    let mut cipher = Vec::new();
    fs::File::open(home.join(FILE))
        .ok()?
        .take(MAX + 1)
        .read_to_end(&mut cipher)
        .ok()?;
    let clear = crypt(&cipher, origin, false)?;
    Some(Zeroizing::new(std::str::from_utf8(&clear).ok()?.to_owned()))
}

pub fn forget(home: &Path) -> bool {
    match fs::remove_file(home.join(FILE)) {
        Ok(_) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

pub fn remember(home: &Path, origin: &str, proof: &str) -> bool {
    if cfg!(feature = "fixture") {
        return false;
    }
    let Some(cipher) = crypt(proof.as_bytes(), origin, true) else {
        return false;
    };
    let tmp = home.join("native-session.new");
    if fs::write(&tmp, &*cipher).is_ok() && fs::rename(&tmp, home.join(FILE)).is_ok() {
        return true;
    }
    let _ = fs::remove_file(tmp);
    false
}

#[cfg(all(test, not(feature = "fixture")))]
#[test]
fn only_reopen_from_the_saved_origin() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let origin = "http://127.0.0.1:16777/";
    let proof = "simulated-token-for-test";
    assert!(restore(home, origin).is_none());
    assert!(remember(home, origin, proof));
    let bytes = fs::read(home.join(FILE)).unwrap();
    assert!(!bytes.windows(proof.len()).any(|v| v == proof.as_bytes()));
    assert!(restore(home, "https://127.0.0.1:16777/").is_none());
    assert!(restore(home, "http://127.0.0.1:16778/").is_none());
    assert_eq!(restore(home, origin).unwrap().as_str(), proof);
    fs::write(home.join(FILE), &bytes[..bytes.len() / 2]).unwrap();
    assert!(restore(home, origin).is_none());
    assert!(forget(home) && forget(home));
}
