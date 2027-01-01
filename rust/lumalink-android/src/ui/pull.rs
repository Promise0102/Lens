//! Nested scroll policy shared by device sync and history refresh. Only a
//! finger-up followed by pre-fling can commit. The platform's zero-velocity
//! fling after a cancelled gesture cannot authorize a clipboard write.
use super::controls::motion;
use jni::{
    JNIEnv,
    objects::{JFloatArray, JObject},
    sys::{jfloat, jint},
};

const DOWN: i32 = 1;
const UP: i32 = 2;
const CANCEL: i32 = 3;
const PRE_SCROLL: i32 = 4;
const POST_SCROLL: i32 = 5;
const FLING: i32 = 6;
const FRAME: i32 = 7;

const DRAGGED: i32 = 1;
const HAPTIC: i32 = 2;
const REBOUND: i32 = 4;
const SUBMIT: i32 = 8;
const CONSUME_FLING: i32 = 16;

// Input: touch phase, travel, fresh travel, armed, threshold, rebound (-1
// for an active drag). Output also contains consumption and visible progress.
fn step(event: i32, delta: f32, state: &mut [f32; 8]) -> i32 {
    let [touch, distance, fresh, armed, threshold, spring, _, _] = *state;
    state[6] = 0.;
    if !delta.is_finite() || !state.iter().all(|v| v.is_finite()) || threshold <= 0. {
        return 0;
    }
    match event {
        // Independent frame buffer. Never mutate the gesture authorization
        // state while an animation is running or after a re-grab.
        FRAME => {
            state[5] = motion(21, state[0], delta, state[1]);
            state[6] = motion(4, state[5], 0., threshold);
            0
        }
        DOWN | CANCEL | FLING => {
            state[0] = if event == DOWN { 1. } else { 0. };
            state[2] = 0.;
            state[3] = 0.;
            if spring >= 0. {
                return 0;
            }
            let mut effects = REBOUND;
            if event == FLING && distance > 0. {
                effects |= CONSUME_FLING;
                let flags = i32::from(touch == 2.) | (i32::from(armed == 1.) << 1);
                if super::controls::command(4, flags) == 6 {
                    effects |= SUBMIT;
                }
            }
            effects
        }
        UP if touch == 1. => {
            state[0] = 2.;
            0
        }
        PRE_SCROLL | POST_SCROLL if touch == 1. => {
            let amount = match event {
                PRE_SCROLL if delta < 0. && spring < 0. && distance > 0. => delta.max(-distance),
                POST_SCROLL if delta > 0. => delta,
                _ => return 0,
            };
            let travel = motion(
                3,
                if spring >= 0. { spring } else { distance },
                amount,
                threshold,
            );
            let new_fresh = motion(5, fresh, amount, travel);
            let ready = motion(6, new_fresh, armed, threshold);
            state[1] = travel;
            state[2] = new_fresh;
            state[3] = ready;
            state[6] = amount;
            state[7] = ready.max(new_fresh / threshold);
            if ready > armed {
                DRAGGED | HAPTIC
            } else {
                DRAGGED
            }
        }
        _ => 0,
    }
}

#[test]
fn native_pull_frames_keep_the_drag_anchor_and_never_submit() {
    let mut p = [1., 0., 0., 0., 96., -1., 0., 0.];
    assert_eq!(dispatch(POST_SCROLL, 96., &mut p), DRAGGED | HAPTIC);
    assert_eq!(p[5], 64.);
    let mut frame = [p[1], 64., 0., 0., 96., 0., 0., 0.];
    for elapsed in [0., 80., 260.] {
        assert_eq!(step(FRAME, elapsed, &mut frame), 0);
        assert!((48.0..=64.0).contains(&frame[6]));
    }
    assert_eq!(frame[5..7], [64., 48.]);
    frame[1] = 0.;
    assert_eq!(step(FRAME, -1., &mut frame), 0);
    assert_eq!(frame[5..7], [0., 0.]);
}

fn dispatch(event: i32, delta: f32, state: &mut [f32; 8]) -> i32 {
    let effects = step(event, delta, state);
    if effects & DRAGGED != 0 {
        // The host replaces the rebound input before each event, so return
        // the visible offset in that slot instead of a second JNI call.
        state[5] = motion(4, state[1], 0., state[4]);
    }
    effects
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_ui_rust_RustUi_pull(
    env: JNIEnv,
    _: JObject,
    event: jint,
    delta: jfloat,
    buffer: JFloatArray,
) -> jint {
    let mut state = [0.; 8];
    if env.get_float_array_region(&buffer, 0, &mut state).is_err() {
        return 0;
    }
    let effects = dispatch(event, delta, &mut state);
    if env.set_float_array_region(&buffer, 0, &state).is_err() {
        0
    } else {
        effects
    }
}

#[test]
fn inherited_position_never_counts_towards_a_new_submission() {
    for event in [DOWN, CANCEL, FLING] {
        let mut p = [0., 0., 0., 0., 96., 90., 0., 0.];
        assert_eq!(step(DOWN, 0., &mut p), 0);
        assert_eq!(step(POST_SCROLL, 42., &mut p), DRAGGED);
        assert_eq!(&p[1..4], &[132., 42., 0.]);
        p[5] = -1.;
        assert_eq!(step(POST_SCROLL, 55., &mut p), DRAGGED | HAPTIC);
        assert_eq!(step(UP, 0., &mut p), 0);
        let result = step(event, 0., &mut p);
        assert_eq!(result & SUBMIT != 0, event == FLING);
        assert_eq!(step(FLING, 0., &mut p) & SUBMIT, 0);
    }
}
