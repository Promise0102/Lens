//! User gestures are single staged transactions. Only an external batch pin
//! may report a full bar while still committing an accepted prefix.
use super::*;
use op::*;
use std::sync::atomic::{AtomicU32, Ordering};

impl Store {
    fn pin_batch(&mut self, r: &Request, paths: &[String]) -> Result<(bool, bool), Change> {
        let mut changed = false;
        for (offset, path) in paths.iter().enumerate() {
            let request = Request {
                slot: r.slot.wrapping_add(offset),
                ..*r
            };
            match self.pin(&request, Action::PinAt, path) {
                Ok(moved) => changed |= moved,
                Err(Change::Limit) => return Ok((changed, true)),
                Err(_) => continue,
            }
        }
        Ok((changed, false))
    }

    fn remove_recycled(&mut self, r: &Request, removed: &[String]) -> Result<bool, Change> {
        let desktop: HashSet<_> = strings(&r.desktop)
            .ok_or(Change::Invalid)?
            .iter()
            .map(|p| r.key(p))
            .collect();
        let mut changed = false;
        for path in removed {
            changed |= self.pin(r, Action::Unpin, path)?;
            let key = r.key(path);
            for group in &mut self.groups {
                let n = group.paths.len();
                group.paths.retain(|p| r.key(p) != key);
                changed |= group.paths.len() != n;
            }
            // A full hidden-items list only fails that flat-grid removal.
            // The bar and collection cleanup above still applies.
            changed |= self
                .remove_entry(r, path, Some(desktop.contains(&key)))
                .unwrap_or(false);
        }
        Ok(changed)
    }

    pub(super) fn edit_session(&mut self, r: &Request) -> Result<(bool, bool), Change> {
        let id = utf8(&r.id).ok_or(Change::Invalid)?;
        let entry = utf8(&r.entry).ok_or(Change::Invalid)?;
        let operation = |action| Request { action, ..*r };
        let on_bar = self.dock.iter().any(|s| s == id);
        let result = match r.action {
            CREATE_FIRST => {
                // Create at the front of the launchpad, optionally pinned.
                static SEQUENCE: AtomicU32 = AtomicU32::new(0);
                let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
                let id = format!("c{}_{sequence}", r.from);
                let create = Request {
                    action: CREATE,
                    id: bytes(&id),
                    entry: bytes("新建收纳"),
                    ..*r
                };
                self.apply(&create)?;
                self.order.insert(0, format!("collection:{id}"));
                if r.slot != 0 {
                    self.apply(&Request {
                        action: PIN_GROUP,
                        ..create
                    })?;
                }
                true
            }
            DELETE_AND_RESTORE => {
                // Removing a pinned group restores its members to the front.
                let members = self
                    .groups
                    .iter()
                    .find(|g| g.id == id && on_bar)
                    .map(|g| g.paths.clone());
                let changed = self.apply(&operation(DELETE))?;
                if let Some(paths) = members {
                    self.pin_batch(&Request { slot: 0, ..*r }, &paths)?;
                }
                changed
            }
            UNPIN_GROUP => {
                self.dock.retain(|s| s != id);
                on_bar
            }
            DROP_INTO => {
                // Drop into a collection. The manager has its own icon.
                let changed = self.apply(&operation(if on_bar { MOVE_INTO } else { ADD_TO }))?;
                if changed && !entry.is_empty() {
                    let manager = r.key(entry);
                    if strings(&r.paths)
                        .ok_or(Change::Invalid)?
                        .iter()
                        .any(|s| r.key(s) == manager)
                    {
                        self.fields.lumeVisible = false;
                        self.added.retain(|s| r.key(s) != manager);
                    }
                }
                changed
            }
            DROP_OUT => {
                let manager = r.paths.slice().first().and_then(utf8).unwrap_or_default();
                if !manager.is_empty() && r.key(manager) == r.key(entry) {
                    let changed = self.apply(&operation(REMOVE_FROM))?;
                    if changed {
                        self.fields.lumeVisible = true;
                        self.fields.lumePosition = r.slot.min(self.pinned.len()) as i32;
                    }
                    changed
                } else {
                    self.apply(&operation(MOVE_OUT))?
                }
            }
            DROP_PINS => return self.pin_batch(r, &strings(&r.paths).ok_or(Change::Invalid)?),
            RECYCLED => self.remove_recycled(r, &strings(&r.paths).ok_or(Change::Invalid)?)?,
            PLACE_PIN => {
                let previous = self.fields.lumePosition;
                let changed = self.pin(r, Action::PinAt, entry)?;
                if self.fields.lumeVisible && r.from != usize::MAX {
                    self.fields.lumePosition = r.from.min(self.pinned.len()) as i32;
                }
                changed || previous != self.fields.lumePosition
            }
            PLACE_MANAGER | REVEAL_MANAGER => {
                if r.action == PLACE_MANAGER && r.slot == usize::MAX {
                    return Ok((false, false));
                }
                let position = r.slot.min(self.pinned.len()) as i32;
                let changed = position != self.fields.lumePosition
                    || (r.action == REVEAL_MANAGER && !self.fields.lumeVisible);
                self.fields.lumePosition = position;
                self.fields.lumeVisible |= r.action == REVEAL_MANAGER;
                changed
            }
            SET_MANAGER => {
                self.fields.lumeVisible = r.slot != 0;
                true
            }
            ARRANGE_LAUNCHPAD => {
                self.apply(&operation(if id.is_empty() { ARRANGE } else { REORDER }))?
            }
            FLAT_MENU => self.apply(&operation(match r.from {
                20 => PIN,
                21 => UNPIN,
                23 => HIDE,
                42 => REMOVE_FROM,
                _ => return Ok((false, false)),
            }))?,
            _ => return Err(Change::Invalid),
        };
        Ok((result, false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern "C" fn identity(_: *mut c_void, text: Text, _: bool) -> Text {
        text
    }
    extern "C" fn no_publish(_: *mut c_void, _: *const Snapshot, _: Text) -> bool {
        false
    }
    fn request(action: u32) -> Request {
        Request {
            action,
            status: std::ptr::null(),
            id: bytes("group"),
            entry: bytes(""),
            paths: span(&[]),
            from: 0,
            slot: 0,
            context: std::ptr::null_mut(),
            lookup: identity,
            publish: no_publish,
            desktop: span(&[]),
        }
    }
    fn fixture(pins: usize, on_bar: bool) -> Store {
        Store {
            fields: Settings {
                lumeVisible: true,
                lumePosition: (pins / 2) as i32,
                ..Settings::default()
            },
            pinned: (0..pins).map(|i| format!("app{i}")).collect(),
            groups: vec![Group {
                id: "group".into(),
                title: "收纳".into(),
                paths: vec!["fileA".into(), "app1".into(), "fileB".into()],
            }],
            dock: if on_bar { vec!["group".into()] } else { vec![] },
            identity: String::new(),
            added: vec![],
            order: vec!["collection:group".into(), "fileB".into()],
            removed: vec![],
        }
    }

    #[test]
    fn pinned_and_grid_deletion_match_sequential_model_including_full_bar() {
        for on_bar in [false, true] {
            for n in 0..=MAX_PINNED {
                for position in 0..=n {
                    let mut expected = fixture(n, on_bar);
                    expected.fields.lumePosition = position as i32;
                    let paths = expected.groups[0].paths.clone();
                    expected.apply(&request(DELETE)).unwrap();
                    if on_bar {
                        for (slot, path) in paths.iter().enumerate() {
                            if expected.apply(&Request {
                                slot,
                                entry: bytes(path),
                                ..request(PIN_AT)
                            }) == Err(Change::Limit)
                            {
                                break;
                            }
                        }
                    }
                    let mut actual = fixture(n, on_bar);
                    actual.fields.lumePosition = position as i32;
                    assert_eq!(
                        actual.edit_session(&request(DELETE_AND_RESTORE)),
                        Ok((true, false))
                    );
                    assert_eq!(actual.encode().unwrap(), expected.encode().unwrap());
                    assert_eq!(
                        actual.edit_session(&request(DELETE_AND_RESTORE)),
                        Ok((false, false))
                    );
                }
            }
        }
    }

    #[test]
    fn failed_restoration_does_not_publish_a_partially_deleted_group() {
        extern "C" fn mark(ctx: *mut c_void, _: *const Snapshot, _: Text) -> bool {
            // SAFETY: the test owns this flag through the synchronous call.
            unsafe {
                *(ctx as *mut bool) = true;
            }
            true
        }
        let mut called = false;
        let added: Vec<_> = (0..MAX_ADDED).map(|n| n.to_string()).collect();
        let added = views(&added);
        let paths = [bytes("new")];
        let groups = [CollectionView {
            id: bytes("group"),
            title: bytes("收纳"),
            paths: span(&paths),
        }];
        let snapshot = Snapshot {
            fields: Settings::default(),
            identity: bytes(""),
            pinned: span(&[]),
            removed: span(&[]),
            order: span(&[]),
            groups: span(&groups),
            added: span(&added),
            dock: span(&[]),
        };
        let request = Request {
            context: (&mut called as *mut bool).cast(),
            publish: mark,
            ..request(DELETE_AND_RESTORE)
        };
        // SAFETY: all views remain valid until the call returns.
        assert_eq!(
            unsafe { lens_dock_preferences(&snapshot, &request) },
            Change::Limit as i32
        );
        assert!(!called);
    }
    #[test]
    fn drops_restore_manager_position_and_accept_partial_pin_batch() {
        let mut store = fixture(2, true);
        let manager = [bytes("manager")];
        assert_eq!(
            store.edit_session(&Request {
                entry: manager[0],
                paths: span(&manager),
                ..request(DROP_INTO)
            }),
            Ok((true, false))
        );
        assert!(!store.fields.lumeVisible);
        assert!(!store.added.iter().any(|p| p == "manager"));
        assert_eq!(
            store.edit_session(&Request {
                entry: manager[0],
                paths: span(&manager),
                slot: 99,
                ..request(DROP_OUT)
            }),
            Ok((true, false))
        );
        assert!(store.fields.lumeVisible);
        assert_eq!(store.fields.lumePosition, 2);
        let mut store = fixture(MAX_PINNED - 1, false);
        let batch = [bytes(""), bytes("one"), bytes("two")];
        assert_eq!(
            store.edit_session(&Request {
                paths: span(&batch),
                ..request(DROP_PINS)
            }),
            Ok((true, true))
        );
        assert_eq!(store.pinned.len(), MAX_PINNED);
        assert_eq!(store.pinned[1], "one");
        assert!(store.pinned.iter().all(|p| p != "two"));
    }
    #[test]
    fn recycled_paths_clean_pins_groups_and_only_hide_desktop_items() {
        let mut store = fixture(2, true);
        store.added = store.groups[0].paths.clone();
        let batch = [bytes("app1"), bytes("fileB")];
        let desktop = [bytes("fileB")];
        assert_eq!(
            store.edit_session(&Request {
                paths: span(&batch),
                desktop: span(&desktop),
                ..request(RECYCLED)
            }),
            Ok((true, false))
        );
        assert_eq!(store.pinned, ["app0"]);
        assert_eq!(store.groups[0].paths, ["fileA"]);
        assert_eq!(store.added, ["fileA"]);
        assert_eq!(store.removed, ["fileB"]);
        assert_eq!(store.order, ["collection:group"]);
    }
}
