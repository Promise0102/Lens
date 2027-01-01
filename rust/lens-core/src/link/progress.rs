//! UI-thread projection. The host alone retains the process, UIA runtime
//! identity, worker cancellation epoch and the selected provider.
use super::Text;
use serde::Serialize;

#[derive(Serialize)]
struct Item {
    id: String,
    name: String,
    percent: i32,
}
#[derive(Default)]
pub struct Progress {
    items: Vec<Item>,
    pub(super) watching: String,
    pub(super) status: &'static str,
}
impl Progress {
    pub(super) fn rows(&self) -> serde_json::Value {
        serde_json::json!(self.items)
    }
    fn add(&mut self, id: &str, app: &str, percent: i32) -> bool {
        if self.items.len() >= 16
            || id.is_empty()
            || app.is_empty()
            || !(0..100).contains(&percent)
            || self.items.iter().any(|row| row.id == id)
        {
            return false;
        }
        self.items.push(Item {
            id: id.into(),
            name: format!("{app}  #{}", self.items.len() + 1),
            percent,
        });
        self.status = "";
        true
    }
    fn select(&mut self, id: &str) -> Option<usize> {
        if self.status == "scanning" || id.is_empty() || self.watching == id {
            return None;
        }
        let i = self
            .items
            .iter()
            .position(|row| row.id == id && row.percent < 100)?;
        self.watching = id.to_owned();
        self.status = "watching";
        Some(i)
    }
    fn update(&mut self, percent: i32) -> Change {
        let Some(i) = self.items.iter().position(|row| row.id == self.watching) else {
            return Change::None;
        };
        if !(0..=100).contains(&percent) {
            self.items.remove(i);
            self.watching.clear();
            self.status = "lost";
            return Change::Lost(i);
        }
        self.items[i].percent = percent;
        if percent == 100 {
            self.watching.clear();
            self.status = "done";
            return Change::Done(i);
        }
        Change::Updated
    }
}
#[derive(Debug, PartialEq)]
enum Change {
    None,
    Updated,
    Lost(usize),
    Done(usize),
}

#[unsafe(no_mangle)]
extern "C" fn lens_link_percent(low: f64, high: f64, value: f64) -> i32 {
    let range = high - low;
    if !range.is_finite() || range <= 0. || !(low..=high).contains(&value) {
        return -1;
    }
    if value == high {
        100
    } else {
        ((value - low) / range * 100.).clamp(0., 99.) as i32
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_progress_new() -> *mut Progress {
    Box::into_raw(Box::default())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_link_progress_free(p: *mut Progress) {
    drop(unsafe { Box::from_raw(p) })
}

#[repr(i32)]
#[allow(dead_code)] // Constructed by the native progress worker.
enum Reset {
    Stop,
    Scan,
    Scanned,
    Failed,
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_progress_reset(p: &mut Progress, why: Reset) -> bool {
    if matches!(why, Reset::Scan) && p.status == "scanning" {
        return false;
    }
    if !matches!(why, Reset::Failed) {
        p.items.clear()
    }
    p.watching.clear();
    p.status = match why {
        Reset::Stop => "",
        Reset::Scan => "scanning",
        Reset::Scanned | Reset::Failed => "unsupported",
    };
    true
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_progress_add(p: &mut Progress, id: Text, app: Text, n: i32) -> bool {
    id.read(16)
        .zip(app.read(64))
        .is_some_and(|(id, app)| p.add(id, app, n))
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_progress_select(p: &mut Progress, id: Text) -> usize {
    id.read(16).and_then(|s| p.select(s)).unwrap_or(usize::MAX)
}
#[repr(i32)]
enum ResultKind {
    Ignored,
    Updated,
    Lost,
    Completed,
}
#[unsafe(no_mangle)]
extern "C" fn lens_link_progress_update(p: &mut Progress, n: i32, index: &mut usize) -> ResultKind {
    match p.update(n) {
        Change::None => ResultKind::Ignored,
        Change::Updated => ResultKind::Updated,
        Change::Lost(i) => {
            *index = i;
            ResultKind::Lost
        }
        Change::Done(i) => {
            *index = i;
            ResultKind::Completed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_selected_maximum_completes_once() {
        let mut p = Progress::default();
        assert!(p.add("a", "app", 45));
        assert!(p.add("b", "app", 55));
        assert_eq!(p.select("b"), Some(1));
        assert_eq!(p.select("b"), None);
        assert_eq!(p.update(99), Change::Updated);
        assert_eq!(p.update(100), Change::Done(1));
        assert_eq!(p.update(100), Change::None);
        assert_eq!(p.select("b"), None);
        assert_eq!(p.select("a"), Some(0));
        assert_eq!(p.update(-1), Change::Lost(0));
        assert_eq!(p.items[0].id, "b");
        assert_eq!(p.update(100), Change::None);
    }
    #[test]
    fn range_and_rounding() {
        assert_eq!(lens_link_percent(2., 102., 101.99999), 99);
        assert_eq!(lens_link_percent(2., 102., 102.), 100);
        for v in [f64::INFINITY, f64::NAN, -1., 110.] {
            assert_eq!(lens_link_percent(2., 102., v), -1);
        }
        assert_eq!(lens_link_percent(-f64::MAX, f64::MAX, 0.), -1);
        assert_eq!(lens_link_percent(1., 1., 1.), -1);
    }
}
