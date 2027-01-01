//! Interpret editor input before the adapter changes focus, captures the
//! mouse or destroys native controls. No Rust borrow spans an HWND callback.
use super::*;

#[derive(Clone, Copy)]
pub struct Picker {
    model: Model,
    first: u32,
    drag: i32,
    use_hex: bool,
    accepted: bool,
    pub done: bool,
}

pub fn color_init(color: Color, first: u32) -> Picker {
    let mut model = Model {
        color,
        ..Default::default()
    };
    color_sync(&mut model);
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
pub fn color_text(s: &Picker, fields: &mut [Buffer; 5]) {
    let Color { r, g, b, a } = s.model.color;
    write(&mut fields[0], &format!("#{r:02X}{g:02X}{b:02X}"));
    for (field, value) in fields[1..].iter_mut().zip([r, g, b, a]) {
        write(field, &value.to_string());
    }
}
pub fn color_change(s: &mut Picker, field: i32, synchronizing: bool) {
    // Alpha is common to HEX and RGB, and programmatic notifications cannot
    // change which fields are authoritative.
    if !synchronizing && (0..=3).contains(&field) {
        s.use_hex = field == 0;
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Input {
    Down,
    Move,
    Up,
    Lost,
    Accept,
    Cancel,
    Destroyed,
}
#[derive(Default)]
pub struct Effects {
    pub capture: bool,
    pub release: bool,
    pub refresh: bool,
    pub repaint: bool,
    pub destroy: bool,
}

pub fn color_event(
    s: &mut Picker,
    event: Input,
    x: f64,
    y: f64,
    captured: bool,
    fields: &[&[u16]; 5],
) -> Effects {
    use Input::*;
    let mut out = Effects::default();
    let action = match event {
        Down => color_hit(x, y),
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
        color_parse(&mut s.model, fields, s.use_hex);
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
        color_drag(&mut s.model, action, x, y, s.first);
        out.refresh = true;
        out.repaint = true;
    }
    out
}

#[derive(Clone, Copy)]
pub struct Position {
    pub scale: f64,
    x: i32,
    y: i32,
    accepted: bool,
    pub done: bool,
}
pub fn position_init(x: i32, y: i32, dpi: u32) -> Position {
    Position {
        scale: if dpi == 0 { 1. } else { f64::from(dpi) / 96. },
        x,
        y,
        accepted: false,
        done: false,
    }
}
pub fn position_text(s: &Position, fields: &mut [Buffer; 2]) {
    write(&mut fields[0], &s.x.to_string());
    write(&mut fields[1], &s.y.to_string());
}
pub fn position_event(s: &mut Position, submit: bool, fields: &[&[u16]; 2]) -> i32 {
    if submit {
        let mut values = [0; 2];
        for (index, &field) in fields.iter().enumerate() {
            if !position_parse(field, &mut values[index]) {
                return index as i32;
            }
        }
        [s.x, s.y] = values;
        s.accepted = true;
    }
    s.done = true;
    -1
}

impl Picker {
    pub fn result(self) -> Option<Color> {
        self.accepted.then_some(self.model.color)
    }
    pub fn draw(self, painter: &impl Painter) {
        color_draw(painter, &self.model, self.first);
    }
}
impl Position {
    pub fn result(self) -> Option<(i32, i32)> {
        self.accepted.then_some((self.x, self.y))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn text<const N: usize>(v: &[Vec<u16>; N]) -> [&[u16]; N] {
        v.each_ref().map(Vec::as_slice)
    }
    fn fields<const N: usize>(v: [&str; N]) -> [Vec<u16>; N] {
        v.map(|s| s.encode_utf16().collect())
    }
    #[test]
    fn native_color_and_utf16_buffer_layout() {
        assert_eq!(size_of::<Color>(), 4);
        assert_eq!(size_of::<Buffer>(), 32);
    }
    #[test]
    fn pending_color_is_used_only_on_first_alpha_press_and_capture_loss_stops_drag() {
        let data = fields(["#111111", "12", "200", "9", "77"]);
        let v = text(&data);
        let mut s = color_init(Color::default(), 0);
        color_change(&mut s, 1, false);
        color_change(&mut s, 0, true);
        color_change(&mut s, 4, false);
        let down = color_event(&mut s, Input::Down, 160., 370., false, &v);
        assert!(down.capture && down.refresh && down.repaint);
        assert_eq!(s.model.color, Color::from_rgb(0x0cc809, 128));
        color_event(&mut s, Input::Move, 400., 300., true, &[&[]; 5]);
        assert_eq!(s.model.color, Color::from_rgb(0x0cc809, 255));
        color_event(&mut s, Input::Lost, 0., 0., false, &v);
        assert!(!color_event(&mut s, Input::Move, 0., 0., true, &v).repaint);
        let mut fmt = [[0; 16]; 5];
        color_text(&s, &mut fmt);
        assert_eq!(String::from_utf16(&fmt[0][..7]).unwrap(), "#0CC809");
        assert!(color_event(&mut s, Input::Cancel, 0., 0., false, &v).destroy);
        assert!(!s.accepted);
    }
    #[test]
    fn return_and_accept_button_commit_the_same_fields() {
        let data = fields(["#ABCDEF", "0", "1", "2", "221"]);
        for event in [Input::Down, Input::Accept] {
            let mut s = color_init(Color::default(), 0);
            assert!(color_event(&mut s, event, 240., 590., false, &text(&data)).destroy);
            assert!(s.accepted && !s.done);
            color_event(&mut s, Input::Destroyed, 0., 0., false, &text(&data));
            assert!(s.done && s.accepted);
            assert_eq!(s.model.color, Color::from_rgb(0xabcdef, 221));
        }
    }
    #[test]
    fn coordinates_commit_together_and_report_first_invalid_field() {
        let mut s = position_init(-1, 5, 0);
        for (a, b, index) in [("", "bad", 0), ("23", "32768", 1)] {
            let input = fields([a, b]);
            assert_eq!(position_event(&mut s, true, &text(&input)), index);
            assert_eq!((s.x, s.y, s.accepted, s.done), (-1, 5, false, false));
        }
        let input = fields(["－1", "0"]);
        assert_eq!(position_event(&mut s, true, &text(&input)), 0);
        let input = fields(["-32768", "３２７６７"]);
        assert_eq!(position_event(&mut s, true, &text(&input)), -1);
        position_event(&mut s, false, &text(&input));
        assert_eq!((s.x, s.y, s.accepted, s.done), (-32768, 32767, true, true));
        let mut fmt = [[0; 16]; 2];
        position_text(&s, &mut fmt);
        assert_eq!(String::from_utf16(&fmt[0][..6]).unwrap(), "-32768");
    }
}
