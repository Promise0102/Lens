// The Node bridge suite reads these exact acceptance masks. Validate each
// code against the same Rust predicates that guard incoming page messages.
use lens_core::pages::{decode_layout, valid_radial_shortcut};

#[test]
fn page_control_masks_match_native_predicates() {
    let mask = include_str!("../../../Lumedesktop-1.1.7/native-rebuild/ui/tests/page-controls.txt");
    let bits: Vec<_> = mask.lines().flat_map(str::bytes).collect();
    assert_eq!(bits.len(), 4096 + 11033);
    let (radial, layout) = bits.split_at(4096);
    for (code, &bit) in radial.iter().enumerate() {
        let valid = valid_radial_shortcut(code as u32);
        assert_eq!(bit, b'0' + u8::from(valid), "radial shortcut {code}");
    }
    for (code, &bit) in layout.iter().enumerate() {
        let valid = decode_layout(code as u32).is_some();
        assert_eq!(bit, b'0' + u8::from(valid), "expanded layout {code}");
    }
}
