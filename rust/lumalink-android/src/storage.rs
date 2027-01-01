//! Only validated metadata and destination names reach Android storage.
//! Android owns descriptors and MediaStore. The session drives publication.

use serde_json::json;

fn admissible(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= super::header_limit(false, 1) as usize
        && name.trim() == name
        && !name.ends_with('.')
        && !name
            .chars()
            .any(|c| super::forbidden(c) || "/\\:*?\"<>|".contains(c))
}

pub(super) fn plan(name: &str, length: i64) -> Option<Vec<u8>> {
    if !(0..=4 * 1024_i64.pow(3)).contains(&length) || !admissible(name) {
        return None;
    }
    let extension = name
        .rsplit_once('.')
        .map_or(String::new(), |(_, ext)| ext.to_lowercase());
    serde_json::to_vec(&json!({
        "name": name,
        "folder": "棱光互联",
        "extension": extension,
        "defaultMime": "application/octet-stream"
    }))
    .ok()
}

/// A leading dot is not a suffix. Each failed no-replace move requests one
/// candidate. The original plus 9,999 retries is the limit.
pub(super) fn collision_name(name: &str, index: i32) -> Option<Vec<u8>> {
    if !(1..=9999).contains(&index) || !admissible(name) {
        return None;
    }
    let split = name
        .rfind('.')
        .filter(|&pos| pos != 0)
        .unwrap_or(name.len());
    let (base, suffix) = name.split_at(split);
    Some(format!("{base} ({index}){suffix}").into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_preserve_last_extension_and_never_override() {
        for (original, expected) in [
            ("a.b.TXT", "a.b (1).TXT"),
            (".env", ".env (1)"),
            ("README", "README (1)"),
            ("图纸📐.PDF", "图纸📐 (1).PDF"),
        ] {
            assert_eq!(collision_name(original, 1).unwrap(), expected.as_bytes());
        }
        assert_eq!(collision_name("x", 9999).unwrap(), b"x (9999)");
        for index in [-1, 0, 10_000, i32::MAX] {
            assert!(collision_name("x", index).is_none());
        }
        for name in [
            "",
            "..",
            "x.",
            " x",
            "x/y",
            "x\\y",
            "..\\file",
            "x\u{202e}.doc",
            "a?b",
        ] {
            assert!(collision_name(name, 1).is_none());
            assert!(plan(name, 0).is_none());
        }
    }

    #[test]
    fn media_store_metadata_is_derived_from_the_validated_name() {
        let file: serde_json::Value =
            serde_json::from_slice(&plan("草稿.PdF", 75).unwrap()).unwrap();
        assert_eq!(
            file,
            json!({
                "name":"草稿.PdF","folder":"棱光互联","extension":"pdf",
                "defaultMime":"application/octet-stream"
            })
        );
        let file: serde_json::Value = serde_json::from_slice(&plan("无后缀", 0).unwrap()).unwrap();
        assert_eq!(file["extension"], "");
    }
}
