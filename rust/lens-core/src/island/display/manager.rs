//! Display targeting, preview and manager responses use the same display codec.
//! Native operations execute synchronously, including rollback on failure.
mod projection;
use super::{
    Bytes, COUNTDOWN, Display, FOCUS, Tags, c_void, decode_layout, document, json, readings,
    released,
};
use crate::island::{Text, preferences::Writer};

#[repr(C)]
struct Monitor {
    identity: Text,
    name: Text,
    primary: bool,
}
#[repr(C)]
struct Inventory {
    data: *const c_void,
    count: usize,
    read: extern "C" fn(*const c_void, usize) -> Monitor,
}
#[repr(C)]
#[derive(PartialEq, Debug)]
struct Selection {
    first: usize,
    count: usize,
    shown: i32,
    bind: bool,
}
impl Inventory {
    fn at(&self, i: usize) -> Monitor {
        debug_assert!(i < self.count);
        (self.read)(self.data, i)
    }
    fn select(&self, screen: i32, identity: Text) -> Selection {
        if screen == 0 {
            return Selection {
                first: 0,
                count: self.count,
                shown: 0,
                bind: false,
            };
        }
        let slot = (screen > 0 && screen as usize <= self.count).then(|| screen as usize - 1);
        let primary = || (0..self.count).find(|&i| self.at(i).primary).unwrap_or(0);
        let matched = if screen < 0 {
            Some(primary())
        } else if identity.size == 0 {
            slot
        } else {
            (0..self.count).find(|&i| self.at(i).identity.view() == identity.view())
        };
        // Unplugged: render on the primary but report an offline slot. Never
        // replace a remembered monitor identity with the fallback's identity.
        let shown = matched.map_or_else(
            || screen.max(self.count as i32 + 1).min(64),
            |i| i as i32 + 1,
        );
        Selection {
            first: matched.unwrap_or_else(primary),
            count: usize::from(self.count != 0),
            shown,
            bind: identity.size == 0 && slot.is_some(),
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_screens(list: Inventory, screen: i32, identity: Text) -> Selection {
    list.select(screen, identity)
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_screen_valid(list: Inventory, screen: i32, before: Text) -> bool {
    screen == 0
        || (screen > 0
            && screen as usize <= list.count
            && list.at(screen as usize - 1).identity.view() == before.view())
}

#[repr(C)]
struct State {
    title: Bytes,
    error: Bytes,
    identity: Text,
    layout: u32,
    remaining: u32,
    load: u32,
    enabled: bool,
    running: bool,
    locked: bool,
    expanded: bool,
    focusing: bool,
    finished: bool,
    applied: bool,
    saved: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_display_state(d: &Display, list: Inventory, s: &State, out: Writer) {
    let mut j = document(d, 1, s.layout, s.title);
    let names: Vec<_> = (0..list.count.max(1))
        .map(|i| {
            if i >= list.count {
                return String::new();
            }
            let name = list.at(i).name;
            let units = name.view();
            String::from_utf16(&units[..units.len().min(128)]).unwrap_or_default()
        })
        .collect();
    j["type"] = "dynamicIsland-state".into();
    j["enabled"] = s.enabled.into();
    j["running"] = s.running.into();
    j["locked"] = s.locked.into();
    j["expanded"] = s.expanded.into();
    j["focusing"] = s.focusing.into();
    j["finished"] = s.finished.into();
    j["screen"] = list.select(d.screen, s.identity).shown.into();
    j["screens"] = json!((1..=names.len()).collect::<Vec<_>>());
    j["screenNames"] = json!(names);
    j["remaining"] = s.remaining.into();
    j["loadStatus"] = match s.load {
        1 => "loaded",
        2 => "recovered",
        3 => "failed",
        _ => "fresh",
    }
    .into();
    j["error"] = s.error.string().into();
    j["result"] = if s.applied { "applied" } else { "snapshot" }.into();
    j["saved"] = s.saved.into();
    out.put(j);
}
#[repr(C)]
struct Preview {
    image: Bytes,
    layout: u32,
    width: u32,
    height: u32,
    expanded: bool,
    animating: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_display_preview(
    d: &Display,
    p: &Preview,
    s: &readings::Sample,
    out: Writer,
) {
    let mut j = document(d, 2, p.layout, Bytes::new(""));
    let image = p.image.string();
    let rendered = !image.is_empty();
    j["type"] = "dynamicIsland-preview".into();
    j["mode"] = if p.expanded { "expanded" } else { "compact" }.into();
    j["width"] = if rendered { p.width } else { 0 }.into();
    j["height"] = if rendered { p.height } else { 0 }.into();
    j["image"] = image.into();
    j["animating"] = (p.animating && rendered).into();
    j["readings"] = s.values();
    j["error"] = if rendered { "" } else { "render" }.into();
    out.write(readings::ascii(j).as_bytes());
}

#[repr(u32)]
#[derive(Debug, PartialEq, Clone, Copy)]
enum Step {
    Project,
    Save,
    Restore,
}
fn commit(mode: u32, enabled: bool, mut run: impl FnMut(Step) -> bool) -> &'static str {
    // Widget changes always apply to the live host. Display changes only
    // project when enabled. Popup saves never rebuild the active windows.
    let widget = mode == 1;
    let popup = mode == 2;
    let refresh = mode == 3;
    let startup = mode == 4;
    let live = widget || startup || (enabled && !popup);
    if live && !run(Step::Project) {
        let restored = run(Step::Restore);
        return if restored { "runtime" } else { "rollback" };
    }
    if !refresh && !startup && !run(Step::Save) {
        return if !live || run(Step::Restore) {
            "save"
        } else {
            "rollback"
        };
    }
    ""
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_countdown_valid(d: &Display, title_size: usize) -> bool {
    (0..=2_932_896).contains(&d.date)
        && title_size <= 2000
        && d.colors.iter().all(|&n| n <= 0xffffff)
        && d.alphas.iter().all(|&n| n <= 255)
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_countdown_due(d: &Display, today: i64, last: i32, layout: u32) -> bool {
    d.reminder
        && d.date > 0
        && today == i64::from(d.date)
        && last != d.date
        && decode_layout(layout).is_some_and(|ids| ids.contains(&COUNTDOWN))
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_weather_active(
    enabled: bool,
    layout: u32,
    severe: bool,
    rain: bool,
    drop: bool,
) -> bool {
    enabled
        && (severe
            || rain
            || drop
            || decode_layout(released(layout)).is_some_and(|ids| ids.contains(&1)))
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_island_focus_visible(enabled: bool, layout: u32) -> bool {
    enabled && decode_layout(released(layout)).is_some_and(|ids| ids.contains(&FOCUS))
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_material(action: u32, t: &Tags, d: &mut Display) -> i32 {
    d.material = match action {
        12 => 1,
        13 => 2,
        17 => 3,
        _ => 0,
    };
    t.common.saturating_add(20 + d.material as i32)
}
const _: () = assert!(
    size_of::<Monitor>() == 40
        && size_of::<Inventory>() == 24
        && size_of::<Selection>() == 24
        && size_of::<State>() == 72
        && size_of::<Preview>() == 32
);

#[cfg(test)]
mod tests {
    use super::*;
    fn inventory(count: usize) -> Inventory {
        extern "C" fn read(_: *const c_void, i: usize) -> Monitor {
            let id = &[65u16, 66, 67][i];
            Monitor {
                identity: Text { ptr: id, size: 1 },
                name: Text::default(),
                primary: i == 1,
            }
        }
        Inventory {
            data: std::ptr::null(),
            count,
            read,
        }
    }
    #[test]
    fn unplugged_selection_never_rebinds_to_an_occupied_slot() {
        let items = inventory(3);
        let id = items.at(2).identity;
        assert_eq!(
            items.select(1, id),
            Selection {
                first: 2,
                count: 1,
                shown: 3,
                bind: false
            }
        );
        assert_eq!(
            inventory(2).select(1, id),
            Selection {
                first: 1,
                count: 1,
                shown: 3,
                bind: false
            }
        );
        assert_eq!(
            items.select(1, Text::default()),
            Selection {
                first: 0,
                count: 1,
                shown: 1,
                bind: true
            }
        );
        assert_eq!(items.select(0, id).count, 3);
        assert_eq!(inventory(0).select(-1, id).count, 0);
        assert!(!lens_island_screen_valid(inventory(2), 1, id));
        assert!(lens_island_screen_valid(inventory(3), 3, id));
    }
    #[test]
    fn failed_window_projection_skips_save_and_restores_the_original() {
        use Step::*;
        let mut steps = Vec::new();
        let failure = commit(0, true, |op| {
            steps.push(op);
            op != Project
        });
        assert_eq!(failure, "runtime");
        assert_eq!(steps, [Project, Restore]);
        steps.clear();
        let failure = commit(0, true, |op| {
            steps.push(op);
            op == Project
        });
        assert_eq!(failure, "rollback");
        assert_eq!(steps, [Project, Save, Restore]);
        steps.clear();
        assert_eq!(
            commit(2, true, |op| {
                steps.push(op);
                false
            }),
            "save"
        );
        assert_eq!(steps, [Save]);
        assert_eq!(commit(3, false, |_| panic!()), "");
    }
    #[test]
    fn countdown_and_weather_respect_hidden_or_omitted_cards() {
        let mut d = Display {
            date: 12,
            reminder: true,
            ..Default::default()
        };
        let countdown = crate::pages::encode_layout(&[6]);
        assert!(lens_island_countdown_due(&d, 12, 11, countdown));
        assert!(!lens_island_countdown_due(&d, 12, 12, countdown));
        assert!(!lens_island_countdown_due(&d, 12, 11, 1));
        assert!(lens_island_countdown_valid(&d, 2000));
        d.alphas[0] = 256;
        assert!(!lens_island_countdown_valid(&d, 0));
        assert!(lens_island_weather_active(true, 1, false, true, false));
        assert!(!lens_island_weather_active(false, 1, true, true, true));
        assert!(!lens_island_focus_visible(true, 3));
    }
}
