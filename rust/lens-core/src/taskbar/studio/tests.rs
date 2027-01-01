use super::*;
extern "C" fn shown(_: Ptr, kind: u32) -> u32 {
    if kind == 9 { 177 } else { kind }
}
extern "C" fn glass(_: u32, _: *const Studio, _: *const f32) {}
extern "C" fn acrylic(_: u32, _: *const [u32; 4]) {}
const HOST: Host = Host {
    context: std::ptr::null_mut(),
    shown,
    glass,
    acrylic,
};
fn model() -> Model {
    let d = Defaults {
        glass: Studio::default(),
        acrylic: [0x203942, 66, 60, 12],
        corner: 22.,
        min: 0.,
        max: 48.,
    };
    let mut m = unsafe { Box::from_raw(lens_studio_new(&d)) };
    for (name, slots) in [("almanac", &[9u32, 177][..]), ("mifi", &[16][..])] {
        unsafe { lens_studio_kind(&mut m, Str::new(name), slots.as_ptr(), slots.len()) };
    }
    *m
}
fn msg(m: &mut Model, key: &str, v: Value, settled: bool) -> Reply {
    m.message(&HOST,&json!({"scope":"glass-settings","version":1,"action":"set","component":"almanac","key":key,"value":v,"final":settled}).to_string())
}
#[test]
fn preserve_sparse_slots_and_acrylic_reset() {
    let mut m = model();
    m.restore(&HOST,r#"{"components":{"mifi.1":{"cornerRadius":8},"almanac":{"cornerRadius":11},"almanac.01":{"acrylicOpacity":74},"almanac.1":{"refThickness":99,"cornerRadius":31}}}"#);
    assert_eq!(m.rows.len(), 2);
    assert_eq!(
        m.document(None)["components"]["almanac"],
        json!({"cornerRadius":11.0})
    );
    let state = m.document(Some(&HOST));
    let view = &state["components"]["almanac"];
    assert_eq!(view["refThickness"], 80.);
    assert_eq!(view["acrylicOpacity"], 74);
    assert_eq!(view["cornerRadius"], 31.);
    assert_eq!(m.message(&HOST,r#"{"scope":"glass-settings","action":"reset","version":1,"target":"acrylic","component":"almanac"}"#),Reply::Flush);
    assert_eq!(m.rows[&177].corner, Some(31.));
    assert!(m.rows[&177].acrylic.is_none());
    lens_studio_copy(&mut m, &HOST, 177, 9);
    assert_eq!(m.rows[&9].corner, Some(31.));
    lens_studio_reset(&mut m, &HOST, 0, Str::new("almanac"));
    assert!(!m.rows.contains_key(&177));
}
#[test]
fn fractional_acrylic_and_invalid_edits_do_not_create_records() {
    let mut m = model();
    for (key, v) in [
        ("acrylicColor", json!(0x1000000)),
        ("acrylicBlur", json!(11.2)),
        ("blurEdge", json!(0)),
        ("cornerRadius", json!(48.25)),
        ("unknown", json!(1)),
    ] {
        assert_eq!(msg(&mut m, key, v, true), Reply::State);
    }
    assert!(!m.dirty && m.rows.is_empty());
    assert!(m.flush(|_| panic!()));
}
#[test]
fn drag_rounding_and_failed_commit_retry() {
    let mut m = model();
    assert_eq!(msg(&mut m, "shadowX", json!(-1.2347), false), Reply::Ignore);
    assert_eq!(msg(&mut m, "acrylicGrain", json!(12.0), true), Reply::Flush);
    assert!(!m.flush(|_| false));
    assert_eq!(m.document(Some(&HOST))["saved"], false);
    assert!(m.flush(|s| {
        let obj: Value = serde_json::from_str(s).unwrap();
        obj["components"]["almanac.1"]["shadowX"] == -1.235
    }));
    assert!(!m.dirty && !m.failed);
}
