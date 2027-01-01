//! Build candidate settings only. The controller owns runtime apply,
//! save, rollback and the final commit of the validated candidate.
mod preferences;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Clock {
    pub x: i32,
    pub y: i32,
    pub scale: i32,
    pub color: i32,
    pub alpha: i32,
    pub custom: bool,
    pub locked: bool,
    pub material: i32,
    pub legacy: bool,
    pub width: i32,
    pub height: i32,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Action {
    pub kind: i32,
    pub value: i32,
    pub second: i32,
    pub width: i32,
    pub height: i32,
    pub scale: i32,
}
fn scale(s: i32) -> bool {
    (40..=300).contains(&s) && s % 10 == 0
}
fn extent(v: i32) -> bool {
    (76..=720).contains(&v)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_clock_valid(p: &Clock) -> bool {
    i16::try_from(p.x).is_ok()
        && i16::try_from(p.y).is_ok()
        && scale(p.scale)
        && (0..=0xffffff).contains(&p.color)
        && u8::try_from(p.alpha).is_ok()
        && (0..=3).contains(&p.material)
        && ((p.width == 0 && p.height == 0) || (extent(p.width) && extent(p.height)))
}
impl Clock {
    fn resize(&mut self, card: bool, mut target: i32) -> bool {
        if !scale(target) {
            return false;
        }
        if card && self.width != 0 {
            if !scale(self.scale) || !extent(self.width) || !extent(self.height) {
                return false;
            }
            // Clamp the control itself so moving the slider back is reversible.
            let narrow = 10 * self.width.min(self.height);
            let wide = 10 * self.width.max(self.height);
            let low = 10 * ((self.scale * 76 + narrow - 1) / narrow);
            let high = 10 * (self.scale * 720 / wide);
            target = target.clamp(low, high);
            let factor = f64::from(target) / f64::from(self.scale);
            self.width = (f64::from(self.width) * factor).round() as i32;
            self.height = (f64::from(self.height) * factor).round() as i32;
        } else if !card || self.height == 0 {
            self.legacy = false;
        }
        self.scale = target;
        true
    }
}
#[unsafe(no_mangle)]
pub(crate) extern "C" fn lens_clock_change(
    enabled: &mut bool,
    style: &mut i32,
    profiles: &mut [Clock; 12],
    a: &Action,
    defaults: &Clock,
) -> bool {
    let Some(p) = profiles.get_mut(*style as usize) else {
        return false;
    };
    let card = *style >= 7;
    let v = a.value;
    match a.kind {
        0 if matches!(v, 0 | 1) => *enabled = v == 1,
        1 if (0..12).contains(&v) && !matches!(v, 3 | 4) => {
            let pos = (p.x, p.y);
            *style = v;
            let target = &mut profiles[v as usize];
            (target.x, target.y) = pos;
            if !(0..=3).contains(&target.material) {
                target.material = 1;
            }
        }
        2 => {
            if !p.resize(card, v) {
                return false;
            }
        }
        3 => (p.x, p.y) = (v, a.second),
        4 => (p.color, p.alpha, p.custom) = (v, a.second, true),
        5 if matches!(v, 0 | 1) => p.locked = v == 1,
        6 => {
            *p = Clock {
                x: p.x,
                y: p.y,
                locked: p.locked,
                ..*defaults
            }
        }
        9 => p.material = v,
        12 if card && !p.locked && extent(a.width) && extent(a.height) => {
            (p.x, p.y, p.width, p.height) = (v, a.second, a.width, a.height);
        }
        13 if !card && scale(a.scale) => {
            (p.x, p.y) = (v, a.second);
            p.scale = if p.legacy {
                ((a.scale * 8 + 50) / 100) * 10
            } else {
                a.scale
            };
            p.legacy = false;
        }
        _ => return false,
    }
    lens_clock_valid(&profiles[*style as usize])
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Profile {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub positioned: bool,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Appearance {
    pub material: i32,
    pub text: [i32; 2],
    pub highlight: [i32; 2],
    pub panel: [i32; 2],
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Preferences {
    pub enabled: bool,
    pub theme: i32,
    pub board: i32,
    pub locked: bool,
    pub profiles: [Profile; 8],
    pub looks: [Appearance; 8],
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct CalendarAction {
    pub kind: i32,
    pub value: i32,
    pub second: i32,
    pub width: i32,
    pub height: i32,
    pub automatic: bool,
}
impl Preferences {
    pub fn index(&self) -> usize {
        slot(self.theme).unwrap_or_default()
    }
    pub fn profile(&self) -> Profile {
        self.profiles[self.index()]
    }
    pub fn look(&self) -> Appearance {
        self.looks[self.index()]
    }
    pub fn valid(&self) -> bool {
        preferences::lens_calendar_valid(self)
    }
    pub fn minimum(&self) -> (i32, i32) {
        (
            if self.theme >= 4 { 152 } else { 320 },
            if self.theme == 2 { 240 } else { 152 },
        )
    }
}
fn slot(theme: i32) -> Option<usize> {
    [0, 1, 3, 2, 4, 5, 6, 7].get(theme as usize).copied()
}
#[unsafe(no_mangle)]
extern "C" fn lens_calendar_edit(
    s: &mut Preferences,
    a: &CalendarAction,
    inherit: bool,
    defaults: &Preferences,
) -> bool {
    let Some(i) = slot(s.theme) else {
        return false;
    };
    let p = &mut s.profiles[i];
    let style = &mut s.looks[i];
    let v = a.value;
    let color = [v, a.second];
    match a.kind {
        0 if matches!(v, 0 | 1) => s.enabled = v == 1,
        1 => {
            let Some(index) = slot(v) else {
                return false;
            };
            s.theme = v;
            if inherit && p.positioned {
                let pos = (p.x, p.y, true);
                let target = &mut s.profiles[index];
                (target.x, target.y, target.positioned) = pos;
            }
        }
        2 => style.material = v,
        3 => style.text = color,
        4 => style.highlight = color,
        5 if matches!(v, 0 | 1) => s.locked = v == 1,
        6 => {
            *p = Profile {
                x: v,
                y: a.second,
                width: a.width,
                height: a.height,
                positioned: true,
            }
        }
        7 => {
            *style = defaults.looks[i];
            p.width = defaults.profiles[i].width;
            p.height = defaults.profiles[i].height;
            if s.theme == 2 {
                s.board = defaults.board;
            }
        }
        8 if (0..4).contains(&v) => s.board = v,
        9 => {
            style.panel = color;
            style.material = 2;
        }
        11 => (p.width, p.height) = (a.width, a.height),
        _ => return false,
    }
    true
}
