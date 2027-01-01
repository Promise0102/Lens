//! One UI-thread record per attached Android view. The model is decoded on
//! bind, never while animating, measuring, or handling pointer samples.
//! Handles are opaque integers, not pointers. Detach invalidates a handle.
use super::{
    access::{MEASURE, PROBE},
    android::paint,
    ease, layout, mix,
};
use jni::{
    JNIEnv,
    objects::{JByteArray, JFloatArray, JObject},
    sys::{jint, jlong},
};
use serde_json::Value;
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::atomic::{AtomicI64, Ordering},
};

const DRAW: i32 = 0;
const DOWN: i32 = 1;
const MOVE: i32 = 2;
const UP: i32 = 3;
const HOLD: i32 = 4;
const CANCEL: i32 = 5;
// Input requests return a packed set of platform effects followed by an
// optional one-based action index. Plain touch probes keep returning the ID.
const INPUT: i32 = 0x100;
const HANDLED: i32 = 1;
const INVALIDATE: i32 = 2;
const STOP_TIMER: i32 = 4;
const START_TIMER: i32 = 8;
const CLICK: i32 = 16;
const LONG_CLICK: i32 = 32;

#[derive(Default)]
struct Session {
    model: Rc<Value>,
    changed: Option<i64>,
    from: [f32; 2],
    to: [f32; 2],
    pressed: i32,
    busy_at: Option<i64>,
    origin: [f32; 2],
    released: Option<i64>,
}

fn elapsed(now: i64, since: Option<i64>) -> f32 {
    since.map_or(-1., |t| now.saturating_sub(t).max(0) as f32)
}

impl Session {
    fn bind(&mut self, mut data: Value, now: i64) {
        let delay = data["busyDelay"].as_i64().unwrap_or(0);
        if delay <= 0 {
            self.busy_at = None;
        } else if self.model["busyDelay"] != data["busyDelay"] {
            self.busy_at = Some(now.saturating_add(delay));
        }
        if delay > 0 {
            data["busy"] = self.busy_at.is_some_and(|deadline| deadline <= now).into();
        }
        let selected = data["selection"].as_f64().map_or_else(
            || u8::from(data["open"] == true) as f32,
            |x| (x as f32).clamp(0., 65_536.),
        );
        let progress = (data["progress"].as_f64().unwrap_or(-1.) as f32).clamp(-1., 1.);
        let target = [selected, progress];
        if self.model.is_null() {
            self.from = target;
        } else if target != self.to {
            let t = ease(elapsed(now, self.changed));
            self.from = [
                mix(self.from[0], self.to[0], t),
                mix(self.from[1].max(0.), self.to[1].max(0.), t),
            ];
            self.changed = Some(now);
        }
        if self.pressed > 0 {
            let index = (self.pressed - 1) as usize;
            if self.model["actions"][index] != data["actions"][index]
                || self.model["kind"] != data["kind"]
            {
                self.pressed = 0;
                self.released = None;
            }
        }
        self.model = Rc::new(data);
        self.to = target;
    }

    fn pending_busy(&mut self, now: i64) -> bool {
        let Some(deadline) = self.busy_at else {
            return false;
        };
        if now < deadline {
            return true;
        }
        if self.model["busy"] != true {
            Rc::make_mut(&mut self.model)["busy"] = true.into();
        }
        false
    }

    fn metrics(&self, width: f32, scale: f32, motion: bool, now: i64) -> [f32; 8] {
        [
            width,
            scale,
            if motion {
                elapsed(now, self.changed)
            } else {
                -1.
            },
            self.from[0],
            if motion || self.released.is_none() {
                self.pressed as f32
            } else {
                0.
            },
            if motion {
                elapsed(now, self.released)
            } else {
                -1.
            },
            self.from[1].max(0.),
            if motion {
                (now % 1800) as f32 / 1800.
            } else {
                -1.
            },
        ]
    }

    fn input(&mut self, event: i32, m: &[f32; 8], sample: &[f32; 7], now: i64) -> i32 {
        let id = self.touch(event, m, sample, now);
        let hold = id > 0 && self.model["actions"][(id - 1) as usize][3] == true;
        let refresh = HANDLED | INVALIDATE | STOP_TIMER;
        match event {
            DOWN if id == 0 => STOP_TIMER,
            DOWN if hold => refresh | START_TIMER,
            MOVE if id > 0 => HANDLED,
            UP if id > 0 => refresh | CLICK | (id << 8),
            HOLD if hold => refresh | LONG_CLICK | (id << 8),
            _ => refresh,
        }
    }

    fn touch(&mut self, event: i32, m: &[f32; 8], sample: &[f32; 7], now: i64) -> i32 {
        let [width, height, _, slop, _, x, y] = *sample;
        if event != DOWN && (self.pressed == 0 || self.released.is_some()) {
            return 0;
        }
        let hit = |x, y| {
            if x >= 0. && x < width && y >= 0. && y < height {
                layout(&self.model, m).hit(x, y)
            } else {
                0
            }
        };
        if event == DOWN {
            self.pressed = hit(x, y);
            self.origin = [x, y];
            self.released = None;
            return self.pressed;
        }
        let [u, v] = self.origin;
        let moved = (u - x).abs().max((v - y).abs()) > slop;
        if event == MOVE && !moved {
            return self.pressed;
        }
        self.released = Some(now);
        let target = match event {
            UP if !moved => hit(x, y),
            HOLD => hit(u, v),
            CANCEL | MOVE | UP => 0,
            _ => return 0,
        };
        let flags = i32::from(target > 0) | (i32::from(target == self.pressed) << 1);
        if super::controls::command(5, flags) == 7 {
            target
        } else {
            0
        }
    }
}

thread_local! {
    static SESSIONS: RefCell<HashMap<i64, Session>> = RefCell::new(HashMap::new());
}

fn bind(handle: i64, data: Option<Value>, now: i64) -> i64 {
    static NEXT: AtomicI64 = AtomicI64::new(1);
    SESSIONS.with_borrow_mut(|sessions| {
        let Some(data) = data.filter(Value::is_object) else {
            sessions.remove(&handle);
            return 0;
        };
        if handle == 0 {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let mut session = Session::default();
            session.bind(data, now);
            sessions.insert(id, session);
            id
        } else if let Some(session) = sessions.get_mut(&handle) {
            session.bind(data, now);
            handle
        } else {
            0
        }
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_ui_rust_RustUi_panel(
    env: JNIEnv,
    _: JObject,
    handle: jlong,
    input: JByteArray,
    now: jlong,
) -> jlong {
    let data = if input.is_null() {
        None
    } else {
        env.convert_byte_array(input)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    };
    bind(handle, data, now)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_ui_rust_RustUi_frame(
    mut env: JNIEnv,
    _: JObject,
    handle: jlong,
    event: jint,
    now: jlong,
    metrics: JFloatArray,
    surface: JObject,
) -> jint {
    let mut sample = [0.; 7];
    if env
        .get_float_array_region(&metrics, 0, &mut sample)
        .is_err()
        || sample.iter().any(|v| !v.is_finite())
        || sample[3] < 0.
    {
        return 0;
    }
    // Host-shaping mode uses one numeric buffer for the constraints and
    // measured heights of all labels, then the native child positions.
    let (slots, controls) = if matches!(event, PROBE | MEASURE) {
        let Ok(n) = env.get_array_length(&metrics) else {
            return 0;
        };
        let Some(counts) = SESSIONS.with_borrow(|sessions| {
            let model = &sessions.get(&handle)?.model;
            let count = model["actions"].as_array()?.len();
            let fields = if model["kind"] == "connection" {
                count
            } else {
                0
            };
            let slots = 4 + count + fields;
            (model["shaped"] == true && count <= 512 && n as usize == 7 + 3 * slots + 4 * count)
                .then_some((slots, count))
        }) else {
            return 0;
        };
        counts
    } else {
        (0, 0)
    };
    let mut heights = None;
    if event == MEASURE {
        let mut values = vec![0.; slots * 3];
        if env
            .get_float_array_region(&metrics, 7, &mut values)
            .is_err()
        {
            return 0;
        }
        let mut rows = vec![];
        for &v in values.iter().step_by(3) {
            if !(0.0..=1_000_000.).contains(&v) {
                return 0;
            }
            rows.push(v);
        }
        heights = Some(rows);
    }
    // Drop the mutable borrow before invoking any platform method.
    let state = SESSIONS.with_borrow_mut(|sessions| {
        let s = sessions.get_mut(&handle).ok_or(0)?;
        let mut m = s.metrics(sample[0], sample[2], sample[4] > 0., now);
        if slots != 0 {
            if let Some(rows) = heights {
                let same = s.model["heights"].as_array().is_some_and(|old| {
                    old.len() == rows.len()
                        && old
                            .iter()
                            .zip(&rows)
                            .all(|(a, b)| a.as_f64() == Some(f64::from(*b)))
                });
                if !same {
                    Rc::make_mut(&mut s.model)["heights"] = rows.into();
                }
            } else {
                // Probe even collapsed rows so the first frame of expansion
                // already has real line heights. Do not change session time.
                m[2] = 0.;
                m[3] = 1.;
            }
            return Ok((s.model.clone(), m, false));
        }
        if event & INPUT != 0 {
            return Err(s.input(event & !INPUT, &m, &sample, now));
        }
        if event != DRAW {
            return Err(s.touch(event, &m, &sample, now));
        }
        let pending = s.pending_busy(now);
        Ok((s.model.clone(), m, pending))
    });
    let (model, m, pending) = match state {
        Ok(state) => state,
        Err(result) => return result,
    };
    let frame = layout(&model, &m);
    if event == PROBE {
        if env
            .set_float_array_region(&metrics, 7, &frame.constraints(slots))
            .is_err()
        {
            return 0;
        }
    } else if event == MEASURE
        && env
            .set_float_array_region(&metrics, 7 + (3 * slots) as i32, &frame.bounds(controls))
            .is_err()
    {
        return 0;
    }
    if !surface.is_null() && paint(&mut env, &surface, &frame.ops).is_err() {
        return 0;
    }
    let height = frame.height.ceil() as i32;
    if event != PROBE && (frame.animate || pending) {
        -height
    } else {
        height
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn model(enabled: bool) -> Value {
        json!({"kind": "button", "actions": [["main", "Send", enabled]]})
    }

    #[test]
    fn busy_delay_survives_unrelated_binds_and_clears_when_the_operation_stops() {
        let mut session = Session::default();
        session.bind(json!({"kind":"device","busyDelay":180}), 100);
        assert!(session.pending_busy(115));
        session.bind(json!({"kind":"device","open":true,"busyDelay":180}), 168);
        assert!(session.pending_busy(279));
        assert_eq!(session.model["busy"], false);
        assert!(!session.pending_busy(280));
        assert_eq!(session.model["busy"], true);
        session.bind(json!({"kind":"device","busyDelay":0,"busy":false}), 290);
        assert!(!session.pending_busy(500));
        assert_eq!(session.model["busy"], false);
        session.bind(json!({"kind":"device","busyDelay":180}), 520);
        assert!(session.pending_busy(599));
    }

    #[test]
    fn stale_handles_and_wrong_threads_never_alias_a_view() {
        let id = bind(0, Some(model(true)), 0);
        assert_ne!(id, 0);
        assert_eq!(
            std::thread::spawn(move || bind(id, Some(model(true)), 1))
                .join()
                .unwrap(),
            0
        );
        assert_eq!(bind(id, None, 2), 0);
        assert_eq!(bind(id, Some(model(true)), 3), 0);
        assert!(SESSIONS.with_borrow(HashMap::is_empty));
    }

    #[test]
    fn panel_dispatch_pairs_each_timer_with_one_action_and_rejects_stale_holds() {
        let mut s = Session::default();
        let long = json!({"kind":"button","actions":[["main","Send",true,true]]});
        s.bind(long.clone(), 0);
        let m = s.metrics(320., 1., true, 0);
        let sample = [320., 54., 1., 8., 1., 50., 22.];
        let refresh = HANDLED | INVALIDATE | STOP_TIMER;
        assert_eq!(s.input(DOWN, &m, &sample, 1), refresh | START_TIMER);
        assert_eq!(s.input(MOVE, &m, &sample, 2), HANDLED);
        assert_eq!(s.input(HOLD, &m, &sample, 500), refresh | LONG_CLICK | 256);
        assert_eq!(s.input(UP, &m, &sample, 501), refresh);
        assert_eq!(s.input(DOWN, &m, &sample, 600), refresh | START_TIMER);
        s.bind(model(true), 601);
        assert_eq!(s.input(HOLD, &m, &sample, 1100), refresh);
        assert_eq!(s.input(DOWN, &m, &sample, 1200), refresh);
        assert_eq!(s.input(UP, &m, &sample, 1220), refresh | CLICK | 256);
        s.bind(model(false), 1230);
        assert_eq!(s.input(DOWN, &m, &sample, 1300), STOP_TIMER);
        s.bind(long, 1400);
        assert_eq!(s.input(DOWN, &m, &sample, 1401), refresh | START_TIMER);
        assert_eq!(s.input(CANCEL, &m, &sample, 1402), refresh);
        assert_eq!(s.input(HOLD, &m, &sample, 1901), refresh);
    }

    #[test]
    fn hold_drag_cancel_and_disabled_updates_do_not_also_tap() {
        let mut s = Session::default();
        s.bind(model(true), 0);
        let m = s.metrics(320., 1., true, 0);
        let sample = [320., 54., 1., 8., 1., 50., 22.];
        for (event, result) in [(CANCEL, 0), (HOLD, 1), (UP, 1)] {
            assert_eq!(s.touch(DOWN, &m, &sample, 1), 1);
            assert_eq!(s.touch(event, &m, &sample, 100), result);
            assert_eq!(s.touch(UP, &m, &sample, 101), 0);
        }
        let mut drag = sample;
        drag[5] += 9.;
        assert_eq!(s.touch(DOWN, &m, &sample, 1), 1);
        assert_eq!(s.touch(MOVE, &m, &drag, 2), 0);
        assert_eq!(s.touch(UP, &m, &sample, 3), 0);
        assert_eq!(s.touch(DOWN, &m, &sample, 4), 1);
        s.bind(model(false), 5);
        assert_eq!(s.touch(UP, &m, &sample, 6), 0);
        assert_eq!(s.touch(DOWN, &m, &sample, 7), 0);
    }

    #[test]
    fn reversal_and_progress_retarget_keep_the_actual_displayed_sample() {
        let mut s = Session::default();
        s.bind(json!({"open":false,"progress":0.}), 0);
        s.bind(json!({"open":true,"progress":1.}), 10);
        s.bind(json!({"open":false,"progress":0.95}), 40);
        assert_eq!(s.from, [ease(30.), ease(30.)]);
        let m = s.metrics(312., 1., false, 41);
        assert_eq!((m[2], m[5], m[7]), (-1., -1., -1.));
    }
}
