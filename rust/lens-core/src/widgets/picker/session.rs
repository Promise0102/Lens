//! Interpret editor input before the adapter changes focus, captures the
//! mouse or destroys native controls. No Rust borrow spans an HWND callback.
use super::*;

#[repr(C)]
struct Picker {
    model: Model,
    first: u32,
    drag: i32,
    use_hex: bool,
    accepted: bool,
    done: bool,
}

#[unsafe(no_mangle)]
extern "C" fn lens_picker_init(color: Color, first: u32) -> Picker {
    let mut model = Model {
        color,
        ..Default::default()
    };
    lens_picker_sync(&mut model);
    Picker {
        model,
        first,
        drag: 0,
        use_hex: true,
        accepted: false,
        done: false,
    }
}

type Buffer = [u16; 16];
fn write(out: &mut Buffer, value: &str) {
    for (dst, code) in out.iter_mut().zip(value.encode_utf16().chain([0])) {
        *dst = code;
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_picker_text(s: &Picker, fields: &mut [Buffer; 5]) {
    let Color { r, g, b, a } = s.model.color;
    write(&mut fields[0], &format!("#{r:02X}{g:02X}{b:02X}"));
    for (field, value) in fields[1..].iter_mut().zip([r, g, b, a]) {
        write(field, &value.to_string());
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_picker_change(s: &mut Picker, field: i32, synchronizing: bool) {
    // Alpha is common to HEX and RGB, and programmatic notifications cannot
    // change which fields are authoritative.
    if !synchronizing && (0..=3).contains(&field) {
        s.use_hex = field == 0;
    }
}

#[repr(i32)]
#[derive(Clone, Copy, PartialEq)]
#[allow(dead_code)]
enum Input {
    Down,
    Move,
    Up,
    Lost,
    Accept,
    Cancel,
    Destroyed,
}
#[repr(C)]
#[derive(Default)]
struct Effects {
    capture: bool,
    release: bool,
    refresh: bool,
    repaint: bool,
    destroy: bool,
}

#[unsafe(no_mangle)]
extern "C" fn lens_picker_event(
    s: &mut Picker,
    event: Input,
    x: f64,
    y: f64,
    captured: bool,
    fields: &[Text; 5],
) -> Effects {
    use Input::*;
    let mut out = Effects::default();
    let action = match event {
        Down => lens_picker_hit(x, y),
        Move if captured => s.drag,
        Move => 0,
        Up | Lost => {
            s.drag = 0;
            out.release = event == Up && captured;
            0
        }
        Accept => -2,
        Cancel => -1,
        Destroyed => {
            s.done = true;
            0
        }
    };
    if action == -2 || (event == Down && action == 3) {
        // Apply pending edits once before an opacity drag or confirmation.
        // SAFETY: the native stack buffers remain live for the entire call.
        unsafe { lens_picker_parse(&mut s.model, fields, s.use_hex) };
        out.refresh = true;
    }
    if action < 0 {
        if action == -2 {
            s.accepted = true;
        }
        out.destroy = true;
    } else if action > 0 {
        if event == Down && action <= 3 {
            s.drag = action;
            out.capture = true;
        }
        lens_picker_drag(&mut s.model, action, x, y, s.first);
        out.refresh = true;
        out.repaint = true;
    }
    out
}

#[repr(C)]
struct Position {
    scale: f64,
    x: i32,
    y: i32,
    accepted: bool,
    done: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_position_init(x: i32, y: i32, dpi: u32) -> Position {
    Position {
        scale: if dpi == 0 { 1. } else { f64::from(dpi) / 96. },
        x,
        y,
        accepted: false,
        done: false,
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_position_text(s: &Position, fields: &mut [Buffer; 2]) {
    write(&mut fields[0], &s.x.to_string());
    write(&mut fields[1], &s.y.to_string());
}
#[unsafe(no_mangle)]
extern "C" fn lens_position_event(s: &mut Position, submit: bool, fields: &[Text; 2]) -> i32 {
    if submit {
        let mut values = [0; 2];
        for (index, &field) in fields.iter().enumerate() {
            // SAFETY: both native edit buffers are live until the decision returns.
            if !unsafe { lens_position_parse(field, &mut values[index]) } {
                return index as i32;
            }
        }
        [s.x, s.y] = values;
        s.accepted = true;
    }
    s.done = true;
    -1
}

#[cfg(test)]
mod tests {
    use super::*;
    fn text<const N: usize>(v: &[Vec<u16>; N]) -> [Text; N] {
        v.each_ref().map(|t| Text {
            data: t.as_ptr(),
            len: t.len(),
        })
    }
    fn fields<const N: usize>(v: [&str; N]) -> [Vec<u16>; N] {
        v.map(|s| s.encode_utf16().collect())
    }
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn editor_abi_matches_windows_host() {
        assert_eq!(size_of::<Picker>(), 40);
        assert_eq!(size_of::<Effects>(), 5);
        assert_eq!(size_of::<Position>(), 24);
        assert_eq!(size_of::<Buffer>(), 32);
    }
    #[test]
    fn pending_color_is_used_only_on_first_alpha_press_and_capture_loss_stops_drag() {
        let data = fields(["#111111", "12", "200", "9", "77"]);
        let v = text(&data);
        let mut s = lens_picker_init(Color::default(), 0);
        lens_picker_change(&mut s, 1, false);
        lens_picker_change(&mut s, 0, true);
        lens_picker_change(&mut s, 4, false);
        let down = lens_picker_event(&mut s, Input::Down, 160., 370., false, &v);
        assert!(down.capture && down.refresh && down.repaint);
        assert_eq!(s.model.color, Color::from_rgb(0x0cc809, 128));
        lens_picker_event(&mut s, Input::Move, 400., 300., true, &[Text::default(); 5]);
        assert_eq!(s.model.color, Color::from_rgb(0x0cc809, 255));
        lens_picker_event(&mut s, Input::Lost, 0., 0., false, &v);
        assert!(!lens_picker_event(&mut s, Input::Move, 0., 0., true, &v).repaint);
        let mut fmt = [[0; 16]; 5];
        lens_picker_text(&s, &mut fmt);
        assert_eq!(String::from_utf16(&fmt[0][..7]).unwrap(), "#0CC809");
        assert!(lens_picker_event(&mut s, Input::Cancel, 0., 0., false, &v).destroy);
        assert!(!s.accepted);
    }
    #[test]
    fn return_and_accept_button_commit_the_same_fields() {
        let data = fields(["#ABCDEF", "0", "1", "2", "221"]);
        for event in [Input::Down, Input::Accept] {
            let mut s = lens_picker_init(Color::default(), 0);
            assert!(lens_picker_event(&mut s, event, 240., 590., false, &text(&data)).destroy);
            assert!(s.accepted && !s.done);
            lens_picker_event(&mut s, Input::Destroyed, 0., 0., false, &text(&data));
            assert!(s.done && s.accepted);
            assert_eq!(s.model.color, Color::from_rgb(0xabcdef, 221));
        }
    }
    #[test]
    fn coordinates_commit_together_and_report_first_invalid_field() {
        let mut s = lens_position_init(-1, 5, 0);
        for (a, b, index) in [("", "bad", 0), ("23", "32768", 1)] {
            let input = fields([a, b]);
            assert_eq!(lens_position_event(&mut s, true, &text(&input)), index);
            assert_eq!((s.x, s.y, s.accepted, s.done), (-1, 5, false, false));
        }
        let input = fields(["－1", "0"]);
        assert_eq!(lens_position_event(&mut s, true, &text(&input)), 0);
        let input = fields(["-32768", "３２７６７"]);
        assert_eq!(lens_position_event(&mut s, true, &text(&input)), -1);
        lens_position_event(&mut s, false, &text(&input));
        assert_eq!((s.x, s.y, s.accepted, s.done), (-32768, 32767, true, true));
        let mut fmt = [[0; 16]; 2];
        lens_position_text(&s, &mut fmt);
        assert_eq!(String::from_utf16(&fmt[0][..6]).unwrap(), "-32768");
    }
}
