//! LumaDrop receiver protocol for the WindSend Android app.

mod bridge;
mod files;
mod forms;
mod history;
mod legacy;
mod lifecycle;
mod notice;
mod pool;
mod protocol;
mod range;
mod rpc;
mod runtime;
mod session;
mod storage;
mod stream;
mod transfer;
mod ui;
mod vault;
mod wire;
mod workers;
mod workflow;

#[cfg(test)]
mod tests;

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use std::net::Ipv4Addr;
use zeroize::Zeroizing;

fn private_ip(value: &str) -> Option<[u8; 4]> {
    // An IPv4 literal only. Never resolve names, accept relay addresses or use a proxy.
    let ip = value.trim().parse::<Ipv4Addr>().ok()?;
    let octets = ip.octets();
    (ip.is_private() || matches!(octets, [100, 64..=127, _, _])).then_some(octets)
}

fn forbidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn phone_name(model: &str) -> String {
    let model = model.trim();
    match model.to_ascii_uppercase().as_str() {
        "PGU110" | "OPPO PGU110" => "OPPO Find N2".into(),
        "23127PN0CC" | "23127PN0CG" | "23127PN0GC" | "23127PN0G" | "23127PN0CC/G" | "XIAOMI 14" => {
            "小米 14".into()
        }
        _ => {
            let clean = model.replace(forbidden, "");
            let name = clean.trim();
            if name.is_empty() || name.len() > 120 {
                "Android"
            } else {
                name
            }
            .into()
        }
    }
}

fn login(
    files_only: bool,
    key_hex: &[u8],
    challenge: &[u8],
    install: &[u8],
    model: &str,
) -> Option<Vec<u8>> {
    if challenge.len() != 32 || install.len() != 32 || !session::valid_key(key_hex) {
        return None;
    }
    let mut key = Zeroizing::new([0u8; 32]);
    for (byte, pair) in key.iter_mut().zip(key_hex.chunks_exact(2)) {
        *byte = u8::from_str_radix(str::from_utf8(pair).ok()?, 16).ok()?;
    }
    let name = phone_name(model);
    let mut packet = Vec::with_capacity(66 + name.len());
    packet.extend_from_slice(install);
    packet.extend_from_slice(&(name.len() as u16).to_be_bytes());
    packet.extend_from_slice(name.as_bytes());
    let mut mac = Hmac::<Sha256>::new_from_slice(&key[..]).ok()?;
    let domain: &[u8] = if files_only {
        b"LumaDrop/1-files"
    } else {
        b"LumaDrop/1"
    };
    mac.update(domain);
    mac.update(challenge);
    mac.update(&packet);
    packet.extend_from_slice(&mac.finalize().into_bytes());
    Some(packet)
}

fn header_limit(files_only: bool, kind: i32) -> i32 {
    match kind {
        0 => 0,
        1 => 1024,
        2 if !files_only => 8192,
        _ => -1,
    }
}

/// Validate a complete header before creating a file or notifying the user.
/// File bytes remain in one JVM byte array, never copied into Rust memory.
fn decode(files_only: bool, kind: i32, bytes: &[u8], length: i64) -> Option<Vec<u8>> {
    let limit = header_limit(files_only, kind);
    if limit <= 0 || bytes.is_empty() || bytes.len() > limit as usize {
        return None;
    }
    let text = str::from_utf8(bytes).ok()?;
    if kind == 1 {
        return storage::plan(text, length);
    }
    notice::work(text)
}

fn next_retry(files_only: bool, current_ms: i64) -> i64 {
    current_ms
        .saturating_mul(2)
        .clamp(1000, if files_only { 8000 } else { 20000 })
}
