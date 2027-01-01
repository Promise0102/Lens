use super::*;

#[test]
fn canonical_path_and_unicode_title() {
    assert_eq!(normalize("D:/one//two/../.././x").as_deref(), Some("D:\\x"));
    assert_eq!(normalize("D:/../../").as_deref(), Some("D:\\"));
    assert!(normalize("D:/a:stream").is_none());
    assert_eq!(
        title("\u{feff}中文\n📁\u{3000}").as_deref(),
        Some("中文 📁")
    );
    assert!(title(&"📁".repeat(81)).is_none());
}

fn key(path: &str) -> String {
    path.to_ascii_lowercase()
}
fn item(id: &str, path: &str) -> Item {
    Item {
        id: id.into(),
        path: path.into(),
        name: display(path, Kind::File).into(),
        kind: Kind::File,
        desktop: false,
    }
}

#[test]
fn legacy_fields_migrate_but_invalid_shapes_never_replace_state() {
    let old = r#"{"collections":[{"id":"default","version":1,"title":"旧","bounds":null,"enabled":true,"mode":"expanded","layout":"icons","items":[]}],"version":2}"#;
    let migrated = store::decode(old.as_bytes(), &key).unwrap();
    let c = &migrated.collections[0];
    assert_eq!(
        (c.icon_scale, c.locked, c.frosted),
        (100, Some(false), Some(false))
    );
    assert_eq!(
        store::decode(&store::encode(&migrated).unwrap(), &key),
        Some(migrated)
    );
    for bad in [
        old.replace(r#""bounds":null,"#, ""),
        old.replace("null", "[640,320,0,0]"),
        old.replace("null", r#"{"x":0,"y":0,"width":420,"height":391,"x":1}"#),
        old.replace("null", r#"null,"locked":false"#),
        old.replace("null", r#"null,"locked":null,"frosted":false"#),
        old.replace("null", r#"null,"desktopRole":"none""#),
        old.replace("null", r#"null,"parent":"""#),
        old.replace("null", r#"null,"accent":{"none":null}"#),
        old.replace("null", r#"null,"ignored":[]"#),
        old.replace("null", r#"null,"iconScale":151"#),
        old.replace("null", r#"null,"items":[]"#),
        old.replace(
            r#""version":2"#,
            r#""version":2,"retiredDesktop":["files","files"]"#,
        ),
    ] {
        assert!(
            store::decode(bad.as_bytes(), &key).is_none(),
            "accepted {bad}"
        );
    }
}

#[test]
fn atomic_add_move_and_exact_permutation() {
    let mut s = State::desktop();
    let c = &mut s.collections[0];
    assert_eq!(
        c.add(vec![item(APPS, "D:/a"), item(FILES, "relative")], &key),
        Change::Invalid
    );
    assert!(c.items.is_empty());
    assert_eq!(
        c.add(
            vec![item(APPS, "D:/a"), item(FILES, "D:/b"), item(INBOX, "d:/A")],
            &key
        ),
        Change::Changed
    );
    assert_eq!(c.items.len(), 2);
    assert_eq!(
        permutation([APPS, FILES].into_iter(), &[FILES, APPS]),
        Some(vec![1, 0])
    );
    assert_eq!(
        permutation([APPS, FILES].into_iter(), &[FILES, FILES]),
        None
    );
    s.collections[1].items.push(item(FILES, "D:\\different"));
    let before = store::encode(&s).unwrap();
    assert_eq!(
        s.move_items(DEFAULT, FILES, &[APPS, FILES], &key),
        Change::Invalid
    );
    assert_eq!(store::encode(&s).unwrap(), before);
}

#[test]
fn grouping_keeps_root_switch_and_window_identity() {
    let mut s = State::desktop();
    s.collections[0].enabled = false;
    s.collections[0].glass_slot = 9;
    s.collections[0].active = INBOX.into();
    s.collections[1].accent = Accent::Blue;
    assert_eq!(s.move_tab(FILES, 0), Change::Changed);
    let h = s.host(DEFAULT).unwrap();
    assert_eq!(s.collections[h].glass_slot, 9);
    assert_eq!(s.collections[h].accent, Accent::Blue);
    assert_eq!(s.collections[s.active(h)].id, INBOX);
    assert!(!s.collections[s.find(DEFAULT).unwrap()].enabled);
    assert_eq!(s.delete(FILES, true), Change::Changed);
    assert!(!s.collections[s.find(DEFAULT).unwrap()].enabled);
    assert!(s.valid(&key));
}

#[test]
fn incomplete_scans_and_dismissals_do_not_resurrect_or_remove_references() {
    let entry = || desktop::Entry {
        item: item(APPS, "D:\\test"),
        application: false,
    };
    let mut s = State::desktop();
    assert!(s.sync_desktop(true, vec![entry()], &key, "").changed);
    let before = store::encode(&s).unwrap();
    assert!(!s.sync_desktop(false, vec![], &key, "").changed);
    assert_eq!(store::encode(&s).unwrap(), before);
    s.collections[1].items.clear();
    s.dismiss("D:\\test".into());
    assert!(!s.sync_desktop(true, vec![], &key, "").changed);
    assert!(!s.sync_desktop(true, vec![entry()], &key, "").changed);
    assert!(s.collections.iter().all(|c| c.items.is_empty()));
}

#[derive(Default)]
struct Memory {
    data: HashMap<String, Vec<u8>>,
    fail_rename_to: String,
    unreadable: bool,
}
impl store::Files for Memory {
    fn exists(&mut self, path: &str) -> bool {
        self.data.contains_key(path)
    }
    fn read_bounded(&mut self, path: &str) -> Option<Vec<u8>> {
        if self.unreadable {
            return None;
        }
        self.data
            .get(path)
            .filter(|v| v.len() <= store::LIMIT)
            .cloned()
    }
    fn write(&mut self, path: &str, data: &[u8]) -> bool {
        self.data.insert(path.into(), data.to_vec());
        true
    }
    fn rename(&mut self, path: &str, to: &str) -> bool {
        if to == self.fail_rename_to {
            return false;
        }
        let Some(data) = self.data.remove(path) else {
            return false;
        };
        self.data.insert(to.into(), data);
        true
    }
    fn remove(&mut self, path: &str) {
        self.data.remove(path);
    }
}

#[test]
fn unreadable_primary_and_failed_commit_keep_valid_data() {
    let mut files = Memory::default();
    let state = State::default();
    let original = store::encode(&state).unwrap();
    files.data.insert("settings".into(), original.clone());
    files.unreadable = true;
    assert!(!store::save(
        &mut files,
        "settings",
        &State::desktop(),
        &key
    ));
    assert_eq!(files.data["settings"], original);
    assert_eq!(files.data.len(), 1);
    files.unreadable = false;
    for name in ["settings.bak", "settings"] {
        files.fail_rename_to = name.into();
        assert!(!store::save(
            &mut files,
            "settings",
            &State::desktop(),
            &key
        ));
        assert_eq!(files.data["settings"], original);
        assert!(!files.data.keys().any(|p| p.ends_with(".tmp")));
    }
    files.fail_rename_to.clear();
    files.data.insert("settings".into(), b"{bad".to_vec());
    files
        .data
        .insert("settings.corrupt".into(), b"keep".to_vec());
    assert_eq!(
        store::load(&mut files, "settings", &key),
        (store::Load::Recovered, state)
    );
    assert!(store::save(&mut files, "settings", &State::desktop(), &key));
    assert_eq!(files.data["settings.corrupt"], b"keep");
    assert_eq!(files.data["settings.corrupt.1"], b"{bad");
    assert_eq!(files.data["settings.bak"], original);
}
