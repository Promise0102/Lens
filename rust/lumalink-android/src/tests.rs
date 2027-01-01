use super::*;
use serde_json::{Value, json};

#[test]
fn private_network_only() {
    for addr in [
        "10.1.2.3",
        "100.64.1.1",
        "100.127.255.255",
        "172.16.1.1",
        "172.31.0.0",
        "192.168.2.1",
    ] {
        assert!(private_ip(addr).is_some(), "{addr}");
    }
    for addr in [
        "127.0.0.1",
        "localhost",
        "::1",
        "10.00.0.1",
        "10.0.0.256",
        "10.0.0.1:80",
        "100.63.255.255",
        "100.128.0.0",
        "172.32.3.4",
        "1.1.1.1",
    ] {
        assert!(private_ip(addr).is_none(), "{addr}");
    }
}

#[test]
fn file_only_and_background_use_different_authentication_domains() {
    let key = b"000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
    // Independent HMAC-SHA256 vectors for a synthetic installation and challenge.
    for (files_only, expected) in [
        (
            false,
            "8d918bd1cb8b9eda5a67dd78b1acd884fd6e56bdbaf807127a55dc32a7432b9b",
        ),
        (
            true,
            "48b1db1e63be36c7475239c757c3d029005fd1ac44bd5ef841a436f84d70e26a",
        ),
    ] {
        let reply = login(files_only, key, &[0x42; 32], &[0x16; 32], "手机").unwrap();
        assert_eq!(&reply[..32], &[0x16; 32]);
        assert_eq!(&reply[32..40], "\0\u{6}手机".as_bytes());
        let hex: String = reply[40..].iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, expected);
    }
    assert!(login(false, key, &[0; 31], &[0; 32], "phone").is_none());
    assert!(login(false, key, &[0; 32], &[0; 31], "phone").is_none());
    assert!(login(false, &[b'z'; 64], &[0; 32], &[0; 32], "phone").is_none());
}

#[test]
fn filename_path_and_size_rules_apply_before_acceptance() {
    let max_size = 4_i64 << 30;
    for files_only in [true, false] {
        for name in [
            "",
            ".",
            "..",
            "a.",
            " file.txt",
            "a/b",
            "a\\b",
            "a:b",
            "a\0b",
            "a\u{202e}b",
            "a\u{2068}b",
        ] {
            assert!(
                decode(files_only, 1, name.as_bytes(), 0).is_none(),
                "{name}"
            );
        }
        assert!(decode(files_only, 1, &[0xff], 0).is_none());
        assert!(decode(files_only, 1, &[b'x'; 1025], 0).is_none());
        assert!(decode(files_only, 1, b"x", max_size + 1).is_none());
        assert!(decode(files_only, 1, b"x", -1).is_none());
        assert!(decode(files_only, 1, &[b'x'; 1024], max_size).is_some());
        let file: Value =
            serde_json::from_slice(&decode(files_only, 1, "文件🫧.pdf".as_bytes(), 0).unwrap())
                .unwrap();
        assert_eq!(file["name"], "文件🫧.pdf");
    }
}

#[test]
fn foreground_rejects_notices_and_background_sanitizes() {
    let msg = br#"{"kind":"choice","app":"Lens","title":"ok\u202e","question":"a\nb","options":["a","\u2068b"]}"#;
    assert!(decode(true, 2, msg, 0).is_none());
    assert_eq!(header_limit(true, 2), -1);
    assert_eq!(header_limit(false, 2), 8192);
    let notice: Value = serde_json::from_slice(&decode(false, 2, msg, 0).unwrap()).unwrap();
    assert_eq!(
        notice,
        json!({"title":"待选择 · ok","text":"ab\n1. a\n2. b"})
    );
    for bad in [
        json!({"app":"Lens","kind":"execute"}),
        json!({"app":"  ","kind":"done"}),
        json!({"app":"xx\n","kind":"done"}),
        json!({"app":"x".repeat(65),"kind":"done"}),
        json!({"app":"x","kind":"choice","options":[false]}),
        json!({"app":"x","kind":"choice","options":vec!["";65]}),
    ] {
        assert!(decode(false, 2, bad.to_string().as_bytes(), 0).is_none());
    }
    assert!(decode(false, 2, &[b' '; 8193], 0).is_none());
    assert_eq!(header_limit(false, 0), 0);
    assert_eq!(header_limit(false, 3), -1);
}

#[test]
fn model_cleanup_and_retry_limits() {
    assert_eq!(phone_name("OPPO PGU110"), "OPPO Find N2");
    assert_eq!(phone_name("23127PN0CC"), "小米 14");
    assert_eq!(phone_name(" \u{2068}Pixel🫧 "), "Pixel🫧");
    assert_eq!(phone_name(&"中".repeat(41)), "Android");
    assert_eq!(next_retry(true, 1000), 2000);
    assert_eq!(next_retry(true, 8000), 8000);
    assert_eq!(next_retry(false, 16000), 20000);
}
