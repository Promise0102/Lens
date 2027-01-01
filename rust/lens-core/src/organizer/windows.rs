//! Organizer windows and management-page commands. Only metadata is needed
//! for these edits. The native host keeps the item vectors and window handles.
use super::*;
use serde::de::{Error, MapAccess, Visitor};
use serde_json::{Value, json};
use std::fmt;

pub(super) fn message(raw: &str) -> Result<Option<(usize, String)>, ()> {
    // The bridge ignores other scopes and malformed envelopes. Once a flat,
    // unique-key organizerWindows command is recognized, reject bad fields.
    if !raw.contains("\"organizerWindows\"") || raw.encode_utf16().count() > 1536 {
        return Ok(None);
    }
    struct Flat;
    impl<'de> Visitor<'de> for Flat {
        type Value = HashMap<String, Value>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("flat window command")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Self::Value, A::Error> {
            let mut obj = HashMap::new();
            while let Some((name, value)) = input.next_entry::<String, Value>()? {
                if value.is_array() || value.is_object() || obj.insert(name, value).is_some() {
                    return Err(A::Error::custom("nested or duplicate field"));
                }
            }
            Ok(obj)
        }
    }
    let mut deserializer =
        serde_json::Deserializer::from_str(raw.strip_prefix('\u{feff}').unwrap_or(raw));
    let Ok(obj) = serde::Deserializer::deserialize_map(&mut deserializer, Flat) else {
        return Ok(None);
    };
    let field = |name: &str| obj.get(name).and_then(Value::as_str);
    if deserializer.end().is_err() || field("scope") != Some("organizerWindows") {
        return Ok(None);
    }
    if obj.len() != 4 || obj.get("version").and_then(Value::as_i64) != Some(1) {
        return Err(());
    }
    let op = match field("action") {
        Some("create") => return Ok(Some((0, title(field("title").ok_or(())?).ok_or(())?))),
        Some("select") => 1,
        Some("show") => 2,
        Some("hide") => 3,
        Some("remove") => 4,
        Some("detach") => 5,
        _ => return Err(()),
    };
    Ok(Some((op, field("id").ok_or(())?.to_owned())))
}

pub(super) struct Page<'a> {
    pub selected: &'a str,
    pub error: &'a str,
    pub counts: &'a [usize],
    pub live: &'a [(&'a str, i32, bool)],
    pub load: i32,
    pub applied: bool,
    pub saved: bool,
}

impl State {
    pub(super) fn shown(&self, selected: &str) -> Option<usize> {
        self.host(selected)
            .filter(|&i| !self.archived(&self.collections[i]))
            .or_else(|| self.first_window())
    }
    pub(super) fn instances(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.collections
            .iter()
            .enumerate()
            .filter(|(_, c)| c.parent.is_empty() && !self.archived(c))
            .flat_map(|(h, host)| {
                std::iter::once(h)
                    .chain(self.children(&host.id))
                    .map(move |tab| (h, tab))
            })
    }
    pub(super) fn page(&self, p: Page) -> Option<String> {
        if p.counts.len() != self.collections.len() {
            return None;
        }
        let shown = self.shown(p.selected);
        let host = shown.map(|i| &self.collections[i]);
        let active = shown.map(|i| self.active(i));
        let tab = active.map(|i| &self.collections[i]);
        let collapsed = host.is_some_and(|c| c.mode == Mode::Collapsed);
        let b = host.and_then(|c| c.bounds);
        let (w, h) = if collapsed {
            (260, 44)
        } else {
            (
                b.map_or(420, |b| b.width).clamp(120, 1200),
                b.map_or(392, |b| b.height).clamp(216, 720),
            )
        };
        let mut status = "inactive";
        for &(_, material, bare) in p.live {
            if bare {
                continue;
            }
            match material {
                3 => {
                    status = "transparent-fallback";
                    break;
                }
                2 if status == "inactive" => status = "native-ready",
                2 => {}
                _ => status = "native-starting",
            }
        }
        let material = match host {
            Some(c) if c.transparent => "none",
            Some(c) if c.acrylic => "acrylic",
            Some(c) if c.frosted == Some(true) => "frosted-glass",
            _ => "liquid-glass",
        };
        let load = match p.load {
            1 => "loaded",
            2 => "recovered",
            3 => "failed",
            _ => "fresh",
        };
        let mut collections = Vec::new();
        for (i, c) in self
            .collections
            .iter()
            .enumerate()
            .filter(|(_, c)| !self.archived(c))
        {
            let owner = self.host(&c.id);
            let id = owner.map_or(&c.id, |h| &self.collections[h].id);
            collections.push(json!({
                "id":c.id,"title":c.title,"enabled":c.enabled,"hostId":id,"count":p.counts[i],
                "visible":owner.is_some_and(|h|self.collections[h].visible()),
                "active":owner.is_some_and(|h|self.active(h)==i),
                "running":owner.is_some()&&p.live.iter().any(|(key,_,_)|*key==id),
            }));
        }
        let instance = self
            .instances()
            .position(|(h, t)| shown == Some(h) && active == Some(t))
            .map_or(0, |i| i + 1);
        let value = json!({
            "version":1,"type":"organizer-state","enabled":self.find(DEFAULT).is_some_and(|i|self.collections[i].enabled),
            "running":!p.live.is_empty(),"locked":host.is_some_and(|c|c.locked==Some(true)),
            "material":material,"materialStatus":status,"loadStatus":load,"error":p.error,
            "width":w,"height":h,"result":if p.applied{"applied"}else{"snapshot"},"saved":p.saved,
            "selectedCollectionId":tab.map_or("",|c|c.id.as_str()),"title":tab.map_or("",|c|c.title.as_str()),
            "count":active.map_or(0,|i|p.counts[i]),"mode":if collapsed{"collapsed"}else{"expanded"},
            "layout":if host.is_some_and(|c|c.layout==Layout::List){"list"}else{"icons"},
            "collections":collections,"iconScale":host.map_or(70,|c|c.icon_scale),
            "iconSpacing":host.map_or(8,|c|c.icon_spacing),"showNames":host.is_none_or(|c|c.show_names),
            "instance":instance,"instances":self.instances().count(),"collectNew":false
        });
        serde_json::to_string(&value).ok()
    }

    pub(super) fn setting(
        &mut self,
        selected: &str,
        command: usize,
        argument: u32,
        bounds: Bounds,
    ) -> Change {
        let Some(root) = self.find(DEFAULT) else {
            return Change::Invalid;
        };
        let h = self.shown(selected);
        if command <= 1 {
            self.collections[root].enabled = command == 0 && self.first_window().is_some();
            if command == 0 && !self.has_visible() {
                if let Some(h) = h {
                    self.collections[h].enabled = true;
                    self.collections[h].window_hidden = false;
                }
            }
            return Change::Changed;
        }
        let Some(h) = h else {
            return if (2..=10).contains(&command) {
                Change::Changed
            } else {
                Change::Invalid
            };
        };
        let active = self.active(h);
        let host = &mut self.collections[h];
        // Stable ordinals mirror ffi::Setting. Host settings propagate to child
        // tabs through sync_groups, while accent and title belong to each tab.
        match command {
            2..=5 => {
                host.frosted = Some(command == 3);
                host.acrylic = command == 4;
                host.transparent = command == 5;
            }
            6 | 7 => host.show_names = command == 6,
            8 | 11 => {
                let title = host.title.clone();
                let accent = host.accent;
                host.reset();
                host.title = title;
                if command == 11 {
                    if active != h {
                        host.accent = accent;
                    }
                    self.collections[active].accent = Accent::None;
                }
            }
            9 if argument <= 70 => host.icon_scale = 50 + argument as i32,
            10 if argument <= 24 => host.icon_spacing = argument as i32,
            12 => host.locked = Some(!host.locked.unwrap_or(false)),
            13 => host.bounds = Some(bounds),
            14 => host.mode = Mode::Collapsed,
            15 => host.mode = Mode::Expanded,
            16 => host.layout = Layout::List,
            17 => host.layout = Layout::Icons,
            _ => return Change::Invalid,
        }
        self.sync_groups();
        Change::Changed
    }

    pub(super) fn merge_drop(&mut self, source: &str, target: &str, one: bool) -> Change {
        let (Some(from), Some(to)) = (self.host(source), self.host(target)) else {
            return Change::Invalid;
        };
        if from == to {
            return Change::Invalid;
        }
        if one && self.children(&self.collections[from].id).next().is_some() {
            let detached = self.detach(
                source,
                Bounds {
                    x: 0,
                    y: 0,
                    width: 420,
                    height: 392,
                },
            );
            if detached != Change::Changed {
                return detached;
            }
        }
        self.merge(source, target)
    }
    pub(super) fn move_slot(&mut self, id: &str, slot: usize, rekey: &mut String) -> Change {
        let Some(h) = self.host(id) else {
            return Change::Invalid;
        };
        let old = self.collections[h].id.clone();
        let Some(from) = std::iter::once(h)
            .chain(self.children(&old))
            .position(|i| self.collections[i].id == id)
        else {
            return Change::Invalid;
        };
        let result = self.move_tab(id, if slot > from { slot - 1 } else { slot });
        if result == Change::Invalid {
            return result;
        }
        let Some(next) = self.host(id) else {
            return Change::Invalid;
        };
        if old != self.collections[next].id {
            rekey.clone_from(&self.collections[next].id);
        }
        // A release on the same slot still runs the session save, as before.
        Change::Changed
    }
    pub(super) fn detach_drop(&mut self, id: &str, cursor: Bounds, dpi: u32) -> Change {
        if self.window_count() >= MAX_WINDOWS {
            return Change::Limit;
        }
        let dpi = if dpi == 0 { 96 } else { dpi as i64 };
        let px = |n: i64| ((n * dpi + 48) / 96) as i32;
        self.detach(
            id,
            Bounds {
                x: cursor.x.saturating_sub(px(80)),
                y: cursor.y.saturating_sub(px(20)),
                width: cursor.width.clamp(120, 1200),
                height: cursor.height.clamp(216, 720),
            },
        )
    }
    pub(super) fn close_window(&mut self, id: &str) -> Change {
        let (Some(h), Some(root)) = (self.host(id), self.find(DEFAULT)) else {
            return Change::Invalid;
        };
        self.collections[h].window_hidden = true;
        if !self.has_visible() {
            self.collections[root].enabled = false;
        }
        Change::Changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "00000000-0000-4000-8000-000000000001";
    const B: &str = "00000000-0000-4000-8000-000000000002";
    const C: &str = "00000000-0000-4000-8000-000000000003";
    fn fixture() -> State {
        let mut s = State::default();
        s.custom_windows();
        for id in [A, B, C] {
            assert_eq!(
                s.create(id, "收纳", Some(Bounds::new_window())),
                Change::Changed
            );
        }
        s.collections[0].enabled = true;
        assert_eq!(s.merge(B, A), Change::Changed);
        s.sync_groups();
        s
    }
    #[test]
    fn commands_ignore_foreign_duplicate_nested_and_malformed_envelopes() {
        let raw =
            r#"{"scope":"organizerWindows","version":1,"action":"create","title":"  分类  "}"#;
        assert_eq!(message(raw), Ok(Some((0, "分类".to_owned()))));
        for s in [
            raw.replace("organizerWindows", "dock"),
            raw.replace("1,", "1,\"version\":1,"),
            raw.replace("1,", "[], "),
            raw.replace("1,", "{}, "),
            format!("{raw} extra"),
            format!("{raw}{}", " ".repeat(1537)),
        ] {
            assert_eq!(message(&s), Ok(None));
        }
        for s in [
            raw.replace("1,", "1.0,"),
            raw.replace("分类", " "),
            raw.replace("create", "remove"),
            raw.replace("version", "v"),
        ] {
            assert_eq!(message(&s), Err(()));
        }
        for (i, name) in ["select", "show", "hide", "remove", "detach"]
            .iter()
            .enumerate()
        {
            let cmd = json!({"scope":"organizerWindows","version":1,"action":name,"id":B});
            assert_eq!(message(&cmd.to_string()), Ok(Some((i + 1, B.to_owned()))));
        }
    }
    #[test]
    fn tab_slot_and_merge_match_original_group_operations() {
        for (from, id) in [A, B].into_iter().enumerate() {
            for slot in 0..=3 {
                let mut old = fixture();
                let mut now = fixture();
                old.move_tab(id, if slot > from { slot - 1 } else { slot });
                let mut rekey = String::new();
                assert_eq!(now.move_slot(id, slot, &mut rekey), Change::Changed);
                assert_eq!(now, old);
                assert_eq!(
                    rekey,
                    if now.collections[now.host(id).unwrap()].id == A {
                        ""
                    } else {
                        B
                    }
                );
            }
            for one in [false, true] {
                let mut old = fixture();
                let mut now = fixture();
                if one {
                    old.detach(
                        id,
                        Bounds {
                            x: 0,
                            y: 0,
                            width: 420,
                            height: 392,
                        },
                    );
                }
                old.merge(id, C);
                assert_eq!(now.merge_drop(id, C, one), Change::Changed);
                assert_eq!(now, old);
            }
        }
        let mut s = fixture();
        let before = store::encode(&s).unwrap();
        assert_eq!(s.merge_drop(B, "gone", true), Change::Invalid);
        assert_eq!(s.merge_drop(B, A, true), Change::Invalid);
        assert_eq!(store::encode(&s).unwrap(), before);
    }
    #[test]
    fn detach_scales_cursor_and_last_close_hides_without_deleting() {
        let mut s = fixture();
        let cursor = Bounds {
            x: -70,
            y: 99,
            width: 20,
            height: 900,
        };
        assert_eq!(s.detach_drop(B, cursor, 144), Change::Changed);
        assert_eq!(
            s.collections[s.host(B).unwrap()].bounds,
            Some(Bounds {
                x: -190,
                y: 69,
                width: 120,
                height: 720
            })
        );
        assert_eq!(s.close_window(A), Change::Changed);
        assert_eq!(s.close_window(C), Change::Changed);
        assert!(s.collections[0].enabled);
        assert_eq!(s.close_window(B), Change::Changed);
        assert!(!s.collections[0].enabled);
        assert_eq!(s.window_count(), 3);
        assert_eq!(s.setting(B, 0, 0, cursor), Change::Changed);
        assert!(s.collections[0].enabled);
        assert!(s.collections[s.host(B).unwrap()].visible());
        assert!(!s.collections[s.host(A).unwrap()].visible());
    }
    #[test]
    fn group_settings_snapshot_hidden_tabs_and_material_priority() {
        let mut s = fixture();
        let pos = Bounds::new_window();
        for (setting, n) in [(4, 0), (7, 0), (9, 70), (10, 24), (14, 0)] {
            assert_eq!(s.setting(A, setting, n, pos), Change::Changed);
        }
        let before = store::encode(&s).unwrap();
        assert_eq!(s.setting(A, 9, 71, pos), Change::Invalid);
        assert_eq!(s.setting(A, 10, 25, pos), Change::Invalid);
        assert_eq!(store::encode(&s).unwrap(), before);
        assert_eq!(s.close_window(C), Change::Changed);
        let value = s
            .page(Page {
                selected: A,
                error: "",
                counts: &[0, 4, 7, 11],
                live: &[(C, 2, false), (A, 3, false)],
                load: 2,
                applied: true,
                saved: false,
            })
            .unwrap();
        let v: Value = serde_json::from_str(&value).unwrap();
        assert_eq!(v["material"], "acrylic");
        assert_eq!(v["materialStatus"], "transparent-fallback");
        assert_eq!(v["loadStatus"], "recovered");
        assert_eq!(v["selectedCollectionId"], B);
        assert_eq!(v["instance"], 2);
        assert_eq!(v["instances"], 3);
        assert_eq!(v["iconScale"], 120);
        assert_eq!(v["iconSpacing"], 24);
        assert_eq!(v["showNames"], false);
        assert_eq!(v["count"], 7);
        assert_eq!(v["width"], 260);
        assert_eq!(v["height"], 44);
        assert_eq!(v["collections"][2]["visible"], false);
        assert!(!value.contains(DEFAULT));
    }
}
