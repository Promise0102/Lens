//! Desktop timer and event settings files, page actions and tick effects.
use super::*;
use crate::{
    productivity::{
        countdown::{LunarMatch, lens_countdown},
        timer::{Settings, Timer, lens_timer},
    },
    widgets::{
        session::{color, extra, number, read},
        settings::Files,
    },
};
use serde_json::{Value, json};

#[repr(C)]
#[derive(Clone, Copy)]
struct Stored {
    settings: Settings,
    look: Look,
    completed: i32,
    day: i32,
}
fn load_look(j: &Value, style: i32) -> Look {
    Look {
        style,
        color: number(j, "color", 0, 0xffffff, 0xffffff) as u32,
        alpha: number(j, "alpha", 0, 255, 255),
    }
}
fn settings(j: &Value) -> Settings {
    Settings {
        focus: number(j, "focus", 1, 120, 25),
        short: number(j, "shortBreak", 1, 60, 5),
        long: number(j, "longBreak", 1, 60, 15),
        rounds: number(j, "rounds", 2, 8, 4),
        auto_start: j["autoStart"].as_bool().unwrap_or(true),
        sound: j["sound"].as_bool().unwrap_or(true),
    }
}
impl Stored {
    fn load(j: &Value, today: i32) -> Self {
        let style = match (number(j, "version", 1, 2, 1), number(j, "style", 1, 3, 1)) {
            (1, 3) | (2, 2) => 2,
            _ => 1,
        };
        let completed = if number(j, "day", 0, 3000000, 0) == today {
            number(j, "completed", 0, 10000, 0)
        } else {
            0
        };
        Self {
            settings: settings(j),
            look: load_look(j, style),
            completed,
            day: today,
        }
    }
    fn save(&self, files: &Files, path: Str) -> bool {
        let s = self.settings;
        let data = json!({"version":2,"focus":s.focus,"shortBreak":s.short,"longBreak":s.long,"rounds":s.rounds,
            "autoStart":s.auto_start,"sound":s.sound,"style":self.look.style,"color":self.look.color,"alpha":self.look.alpha,
            "completed":self.completed,"day":self.day});
        path.get()
            .is_some_and(|p| files.replace(p, &data.to_string()))
    }
}
#[repr(C)]
struct Pomodoro {
    stored: Stored,
    timer: Timer,
    shown: i64,
    hover: i32,
    pressed: i32,
}
const SAVE_ERROR: i32 = -1;
const SNAPSHOT: i32 = -2;
const ACCEPT: i32 = 1;
const PAINT: i32 = 2;
const REFIT: i32 = 4;
const NOTIFY: i32 = 8;
const SOUND: i32 = 16;
fn seconds(n: i64) -> i64 {
    n.max(0).saturating_add(999) / 1000
}
#[unsafe(no_mangle)]
extern "C" fn lens_pomodoro_load(p: &mut Pomodoro, files: &Files, path: Str, today: Date) {
    p.stored = Stored::load(&read(files, path, 4096), today.epoch_days());
    lens_timer(&mut p.timer, 0, 0, Some(&p.stored.settings));
    lens_timer(&mut p.timer, 7, p.stored.completed as i64, None);
}
#[unsafe(no_mangle)]
extern "C" fn lens_pomodoro_extra(p: &Pomodoro, out: Writer) {
    let s = p.stored.settings;
    let t = &p.timer.state;
    extra(
        json!({"style":p.stored.look.style.to_string(),"color":color(p.stored.look.color),
        "focus":s.focus,"shortBreak":s.short,"longBreak":s.long,"rounds":s.rounds,"autoStart":s.auto_start,
        "sound":s.sound,"phase":match t.phase{0=>"focus",1=>"shortBreak",_=>"longBreak"},
        "timing":t.running,"round":t.round,"completed":t.completed,"remaining":seconds(t.remaining)}),
        out,
    )
}
impl Pomodoro {
    fn persist(&mut self, files: &Files, path: Str, day: i32) {
        let completed = self.timer.state.completed;
        if completed == self.stored.completed && day == self.stored.day {
            return;
        }
        let next = Stored {
            completed,
            day,
            ..self.stored
        };
        if next.save(files, path) {
            self.stored = next
        }
    }
    fn tick(&mut self, files: &Files, path: Str, day: i32, now: i64) -> i32 {
        let mut flags = ACCEPT;
        if self.stored.day != day {
            lens_timer(&mut self.timer, 7, 0, None);
            self.persist(files, path, day);
            flags |= PAINT | NOTIFY
        }
        let running = self.timer.state.running;
        if lens_timer(&mut self.timer, 8, now, None) {
            self.shown = seconds(self.timer.state.remaining);
            self.persist(files, path, day);
            return flags | PAINT | NOTIFY | if self.stored.settings.sound { SOUND } else { 0 };
        }
        if running {
            flags |= PAINT;
            let next = seconds(self.timer.state.remaining);
            if self.shown != next && self.timer.state.remaining % 60000 < 1000 {
                flags |= NOTIFY
            }
            self.shown = next;
        }
        flags
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_pomodoro_edit(
    p: &mut Pomodoro,
    files: &Files,
    path: Str,
    id: i32,
    now: i64,
    today: Date,
    running: bool,
    rgb: u32,
    alpha: i32,
) -> i32 {
    let mut next = p.stored;
    let day = today.epoch_days();
    let mut configure = false;
    let mut effect = ACCEPT | PAINT;
    match id {
        -1 => return p.tick(files, path, day, now),
        -2 => {
            if p.timer.state.running {
                lens_timer(&mut p.timer, 3, now, None);
            }
            return ACCEPT;
        }
        1..=3 | 2964310..=2964312 => {
            if !running {
                return SNAPSHOT;
            }
            let button = id <= 3;
            let action = if button { id } else { id - 2964309 };
            match action {
                1 => lens_timer(&mut p.timer, 4, now, None),
                2 => lens_timer(&mut p.timer, 6, now, None),
                _ => lens_timer(&mut p.timer, 5, i64::from(!button), None),
            };
            p.shown = seconds(p.timer.state.remaining);
            if !button || action != 1 {
                p.persist(files, path, day)
            }
            return effect | if button { NOTIFY } else { 0 };
        }
        2964056 => {
            next.settings = settings(&Value::Null);
            next.look = load_look(&Value::Null, next.look.style);
            configure = true;
        }
        2964057..=2964058 => {
            next.look.style = id - 2964056;
            if next.look.style == p.stored.look.style {
                return ACCEPT;
            }
            effect = ACCEPT | REFIT;
        }
        2964059..=2964309 => {
            configure = true;
            match id {
                2964059..=2964178 => next.settings.focus = id - 2964058,
                2964179..=2964238 => next.settings.short = id - 2964178,
                2964239..=2964298 => next.settings.long = id - 2964238,
                2964299..=2964305 => next.settings.rounds = id - 2964297,
                2964306 | 2964307 => next.settings.auto_start = id == 2964306,
                _ => next.settings.sound = id == 2964308,
            }
        }
        2964313 => {
            next.look.color = rgb;
            next.look.alpha = alpha;
        }
        _ => return 0,
    }
    if !next.save(files, path) {
        return SAVE_ERROR;
    }
    p.stored = next;
    if configure {
        lens_timer(&mut p.timer, 1, now, Some(&next.settings));
    }
    if effect & REFIT != 0 {
        p.hover = 0;
        p.pressed = 0;
    }
    effect
}
#[unsafe(no_mangle)]
extern "C" fn lens_pomodoro_event(p: &mut Pomodoro, id: u32, over: i32) -> i32 {
    match id {
        0x200 | 0x2a3 => {
            let dirty = p.hover != over;
            p.hover = over;
            i32::from(dirty)
        }
        0x215 if p.pressed != 0 => {
            p.pressed = 0;
            1
        }
        0x201 | 0x203 if over != 0 => {
            p.pressed = over;
            1 | 2 | 8
        }
        0x202 if p.pressed != 0 => {
            let released = std::mem::take(&mut p.pressed);
            4 | 8 | if released == over { released << 4 } else { 1 }
        }
        _ => 0,
    }
}

use std::ffi::{CStr, c_char};
const PRESETS: [(&CStr, &CStr); 8] = [
    (c"custom", c"倒数日"),
    (c"newYear", c"元旦"),
    (c"springFestival", c"春节"),
    (c"labourDay", c"劳动节"),
    (c"dragonBoat", c"端午节"),
    (c"midAutumn", c"中秋节"),
    (c"nationalDay", c"国庆节"),
    (c"christmas", c"圣诞节"),
];
fn preset(name: &str) -> Option<i32> {
    PRESETS
        .iter()
        .position(|(n, _)| n.to_bytes() == name.as_bytes())
        .map(|i| i as i32)
}
fn tag(index: i32, title: bool) -> &'static CStr {
    let &(name, label) = PRESETS.get(index as usize).unwrap_or(&PRESETS[0]);
    if title { label } else { name }
}
#[unsafe(no_mangle)]
extern "C" fn lens_countdown_tag(index: i32, title: bool) -> *const c_char {
    tag(index, title).as_ptr()
}
#[unsafe(no_mangle)]
extern "C" fn lens_countdown_parse(name: Str) -> i32 {
    name.get().and_then(preset).unwrap_or(-1)
}
#[unsafe(no_mangle)]
extern "C" fn lens_countdown_valid(index: i32, date: i32, size: usize) -> bool {
    PRESETS.get(index as usize).is_some() && size <= 120 && (0..=2932896).contains(&date)
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Event {
    preset: i32,
    title: Str,
    date: i32,
    yearly: bool,
    up: bool,
    look: CountdownLook,
}
#[repr(C)]
struct Target {
    ctx: Ptr,
    put: extern "C" fn(Ptr, &Event) -> bool,
}
impl Event {
    fn load(j: &Value) -> Self {
        let preset = j["preset"].as_str().and_then(preset).unwrap_or(2);
        let title = j["title"].as_str().filter(|s| s.len() <= 120).unwrap_or("");
        Self {
            preset,
            title: Str::new(title),
            date: number(j, "date", 0, 2932896, 0),
            yearly: j["yearly"].as_bool().unwrap_or_default(),
            up: j["countUp"].as_bool().unwrap_or_default(),
            look: CountdownLook {
                look: load_look(j, number(j, "style", 1, 3, 1)),
                accent: number(j, "accent", 0, 0xffffff, 0xffffff) as u32,
                accent_alpha: number(j, "accentAlpha", 0, 255, 255),
            },
        }
    }
    fn label(&self) -> &str {
        if self.preset == 0 {
            if let Some(title) = self.title.get().filter(|s| !s.is_empty()) {
                return title;
            }
        }
        tag(self.preset, true).to_str().unwrap_or_default()
    }
    fn reading(&self, today: Date, lunar: LunarMatch) -> Reading {
        let mut r = Reading::default();
        lens_countdown(
            self.preset,
            self.date,
            self.yearly,
            self.up,
            today,
            lunar,
            &mut r,
        );
        r
    }
    fn save(&self, files: &Files, path: Str) -> bool {
        let Some(title) = self.title.get() else {
            return false;
        };
        if !lens_countdown_valid(self.preset, self.date, title.len()) {
            return false;
        }
        let preset = tag(self.preset, false).to_str().unwrap_or_default();
        let p = self.look;
        let data = json!({"version":1,"preset":preset,"title":title,"date":self.date,"yearly":self.yearly,"countUp":self.up,
            "style":p.look.style,"color":p.look.color,"alpha":p.look.alpha,"accent":p.accent,"accentAlpha":p.accent_alpha});
        path.get()
            .is_some_and(|path| files.replace(path, &data.to_string()))
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_countdown_load(files: &Files, path: Str, out: Target) {
    let data = read(files, path, 8192);
    (out.put)(out.ctx, &Event::load(&data));
}
#[unsafe(no_mangle)]
extern "C" fn lens_countdown_extra(p: &Event, today: Date, lunar: LunarMatch, out: Writer) {
    let reading = p.reading(today, lunar);
    extra(
        json!({"style":p.look.look.style.to_string(),"color":color(p.look.look.color),"accent":color(p.look.accent),
        "preset":tag(p.preset,false).to_str().unwrap_or_default(),"title":p.label(),"date":if reading.set{reading.target.epoch_days()}else{0},
        "yearly":p.yearly,"mode":if p.up{"up"}else{"down"},"days":reading.days,"set":reading.set}),
        out,
    )
}
#[unsafe(no_mangle)]
extern "C" fn lens_countdown_edit(
    p: &Event,
    files: &Files,
    path: Str,
    id: i32,
    today: Date,
    lunar: LunarMatch,
    out: Target,
) -> i32 {
    let mut next = *p;
    let mut effect = ACCEPT | PAINT;
    match id {
        2964335 => {
            let style = p.look.look.style;
            next.look = Event::load(&Value::Null).look;
            next.look.look.style = style;
        }
        2964336..=2964338 => {
            let style = id - 2964335;
            if style == p.look.look.style {
                return ACCEPT;
            }
            if (style == 1) != (p.look.look.style == 1) {
                effect = ACCEPT | REFIT
            }
            next.look.look.style = style;
        }
        2964339..=2964346 => {
            next.preset = id - 2964339;
            if next.preset == 0 && p.preset != 0 {
                let r = p.reading(today, lunar);
                next.title = Str::new(p.label());
                if r.set {
                    next.date = r.target.epoch_days()
                }
            } else if next.preset != 0 {
                next.up = false
            }
        }
        2964347 | 2964348 => next.yearly = id == 2964347,
        2964349 | 2964350 => {
            next.up = id == 2964349;
            if next.up && next.preset != 0 {
                next.preset = 0;
                next.title = Str::new("纪念日");
                next.date = today.epoch_days()
            }
        }
        2964370..=5897266 => {
            next.preset = 0;
            next.date = id - 2964370;
            if next.title.get() == Some("") {
                next.title = Str::new(p.label())
            }
        }
        2964351..=2964353 => {} // Committed editor or picker value in p.
        _ => return 0,
    }
    if !(out.put)(out.ctx, &next) || !next.save(files, path) {
        return SAVE_ERROR;
    }
    effect
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compatibility_and_render_ports() {
        assert_eq!(std::mem::size_of::<Pomodoro>(), 128);
        assert_eq!(Stored::load(&json!({"style":3}), 0).look.style, 2);
        assert_eq!(Stored::load(&json!({"style":2}), 0).look.style, 1);
        let panel = Panel::probe();
        let s = Snapshot {
            phase: 0,
            running: false,
            round: 1,
            rounds: 4,
            completed: 0,
            remaining: 60000,
            length: 60000,
        };
        for style in 1..=2 {
            lens_pomodoro_draw(
                &panel,
                320.,
                152.,
                &s,
                &load_look(&Value::Null, style),
                0,
                0,
            )
        }
        let j = json!({"title":"新年","preset":"custom","date":1000});
        let mut event = Event::load(&j);
        extern "C" fn lunar(_: i32, _: *const u8, _: usize) -> bool {
            false
        }
        let today = Date::from_epoch(980).unwrap();
        let r = event.reading(today, lunar);
        assert_eq!(r.days, 20);
        for style in 1..=3 {
            event.look.look.style = style;
            lens_countdown_draw(&panel, 320., 152., &r, event.title, &event.look);
        }
    }
}
