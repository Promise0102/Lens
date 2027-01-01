//! Monoline symbols on a 24-unit grid. Android only replays the returned
//! path. Mirroring applies to navigation, never to text or transfer direction.
use jni::{
    JNIEnv,
    objects::{JObject, JString},
    sys::{jboolean, jfloatArray},
};
use std::ptr;

#[derive(Default)]
struct Path(Vec<f32>);

impl Path {
    fn line(&mut self, points: &[(f32, f32)]) {
        for (i, &(x, y)) in points.iter().enumerate() {
            self.0.extend([if i == 0 { 0. } else { 1. }, x, y]);
        }
    }

    fn circle(&mut self, x: f32, y: f32, r: f32) {
        self.0.extend([2., x, y, r])
    }

    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        self.0.extend([3., x, y, x + w, y + h, radius])
    }

    fn arc(&mut self, x: f32, y: f32, r: f32, angle: f32, sweep: f32) {
        self.0
            .extend([4., x - r, y - r, x + r, y + r, angle, sweep])
    }

    fn curve(&mut self, points: [f32; 6]) {
        self.0.push(5.);
        self.0.extend(points);
    }

    fn vertical(&mut self, x: f32, top: f32, bottom: f32, up: bool, head: f32) {
        let at = if up { top } else { bottom };
        let base = at + if up { head } else { -head };
        self.line(&[(x, top), (x, bottom)]);
        self.line(&[(x - head, base), (x, at), (x + head, base)]);
    }
}

fn glyph(name: &str, rtl: bool) -> Vec<f32> {
    let mut p = Path::default();
    // Stroke width and fill flag precede the path.
    p.0.extend([1.8, 0.]);
    macro_rules! line {
        ($($x:literal $y:literal),+) => {p.line(&[$(($x as f32,$y as f32)),+])};
    }
    match name {
        "back" => {
            line!(3 12,21 12);
            if rtl {
                line!(13 4,21 12,13 20)
            } else {
                line!(11 4,3 12,11 20)
            }
        }
        "chevron_right" => {
            if rtl {
                line!(15 5,8 12,15 19)
            } else {
                line!(9 5,16 12,9 19)
            }
        }
        "expand_more" => line!(5 9,12 16,19 9),
        "arrow_downward" | "arrow_upward" => p.vertical(12., 3., 21., name == "arrow_upward", 7.),
        "download" => {
            p.vertical(12., 3., 16., false, 5.);
            line!(3 16,3 20,21 20,21 16)
        }
        "add" => {
            line!(4 12,20 12);
            line!(12 4,12 20)
        }
        "close" => {
            line!(5 5,19 19);
            line!(19 5,5 19)
        }
        "check" => line!(3 12,9 18,21 5),
        "more" => {
            p.0[1] = 1.;
            for y in [5., 12., 19.] {
                p.circle(12., y, 1.85)
            }
        }
        "search" => {
            p.circle(10., 10., 7.);
            line!(15 15,21 21)
        }
        "refresh" => {
            p.arc(12., 12., 9., -38., 315.);
            line!(14 7,20 7,20 1);
        }
        "history" => {
            p.arc(12., 12., 9., -155., 319.);
            line!(2 4,3 9,8 8);
            line!(12 7,12 12,16 15)
        }
        "edit" | "edit_note" => {
            line!(4 15,16 3,21 8,9 20,3 21,4 15);
            line!(13 6,18 11);
            if name == "edit_note" {
                line!(14 20,21 20)
            }
        }
        "info" => {
            p.circle(12., 12., 9.5);
            line!(12 11,12 17);
            p.circle(12., 7., 0.45)
        }
        "warning" => {
            line!(12 3,22 20,2 20,12 3);
            line!(12 9,12 13);
            p.circle(12., 16.5, 0.35)
        }
        "play" => {
            p.0[1] = 1.;
            line!(6 3,21 12,6 21,6 3)
        }
        "settings" | "light_mode" | "brightness_auto" => {
            let gear = name == "settings";
            if gear {
                p.circle(12., 12., 7.5)
            }
            if name == "brightness_auto" {
                line!(9 16,12 8,15 16);
                line!(10 14,14 14)
            } else {
                p.circle(12., 12., if gear { 3. } else { 5. })
            }
            for i in 0..8 {
                let (y, x) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                p.line(&[
                    (12. + x * 7.5, 12. + y * 7.5),
                    (12. + x * 10., 12. + y * 10.),
                ])
            }
        }
        "dark_mode" => {
            line!(10 2);
            p.curve([5., 3., 1., 9., 3., 15.]);
            p.curve([6., 24., 19., 24., 22., 13.]);
            p.curve([14., 17., 6., 10., 10., 2.]);
        }
        "share" => {
            for (x, y) in [(5., 12.), (18., 5.), (18., 19.)] {
                p.circle(x, y, 2.8)
            }
            line!(8 11,15 6);
            line!(8 13,15 18)
        }
        "delete" | "delete_sweep" => {
            line!(4 6,20 6);
            line!(9 3,15 3);
            line!(6 6,7 21,17 21,18 6);
            line!(10 10,10 17);
            line!(14 10,14 17);
            if name == "delete_sweep" {
                line!(20 11,22 11);
                line!(20 15,21 15)
            }
        }
        "folder" => line!(2 5,9 5,12 8,22 8,22 20,2 20,2 5),
        "description" | "file_present" => {
            line!(5 2,14 2,20 8,20 22,5 22,5 2);
            line!(14 2,14 8,20 8);
            if name == "description" {
                line!(9 12,16 12);
                line!(9 16,14 16)
            }
        }
        "image" => {
            p.rect(2.5, 3., 19., 18., 3.);
            p.circle(8., 9., 2.);
            line!(4 19,10 14,13 16,18 11,21 14)
        }
        "computer" | "devices" => {
            if name == "devices" {
                line!(11 17,2 17,2 4,18 4,18 7);
                line!(8 17,8 21);
                line!(5 21,11 21);
                p.rect(14., 9., 8., 13., 1.5);
                line!(17 19,19 19)
            } else {
                p.rect(2., 3., 20., 14., 2.);
                line!(12 17,12 21);
                line!(7 21,17 21)
            }
        }
        "smartphone" => {
            p.rect(6., 2., 12., 20., 2.);
            line!(11 18,13 18)
        }
        "open_in_new" => {
            line!(10 4,3 4,3 21,20 21,20 14);
            line!(13 3,21 3,21 11);
            line!(21 3,10 14)
        }
        "content_copy" => {
            p.rect(7., 7., 14., 15., 2.);
            line!(16 3,3 3,3 17)
        }
        "content_paste" => {
            line!(8 5,4 5,4 22,20 22,20 5,16 5);
            p.rect(8., 2., 8., 5., 1.5);
            line!(8 12,16 12);
            line!(8 16,13 16)
        }
        "push_pin" | "push_pin_outlined" => {
            if name == "push_pin" {
                p.0[1] = 1.
            }
            line!(6 3,18 3,16 6,16 11,20 15,4 15,8 11,8 6,6 3);
            if name == "push_pin" {
                line!(11 15,12 23,13 15,11 15)
            } else {
                line!(12 15,12 22)
            }
        }
        "language" => {
            p.circle(12., 12., 10.);
            line!(2 12,22 12);
            line!(12 2);
            p.curve([6., 7., 6., 17., 12., 22.]);
            p.curve([18., 17., 18., 7., 12., 2.])
        }
        "link" => {
            line!(9 9,13 5);
            p.arc(16., 8., 4.25, 225., 180.);
            line!(19 11,15 15);
            line!(5 13,9 9);
            p.arc(8., 16., 4.25, 45., 180.);
            line!(11 19,15 15);
            line!(8 16,16 8)
        }
        "cloud" | "backup" => {
            line!(6 19);
            p.curve([0., 19., 0., 9., 6., 9.]);
            p.curve([7., 1., 18., 2., 18., 10.]);
            p.curve([24., 10., 23., 19., 18., 19.]);
            line!(18 19,6 19);
            if name == "backup" {
                p.vertical(12., 9., 16., true, 3.)
            }
        }
        "calendar_today" => {
            p.rect(3., 5., 18., 16., 2.);
            line!(7 2,7 8);
            line!(17 2,17 8);
            line!(3 11,21 11)
        }
        "storage" => {
            for y in [3., 12.] {
                p.rect(2., y, 20., 7., 1.5);
                p.circle(6., y + 3.5, 0.5)
            }
        }
        "security" => {
            line!(12 2,21 6,20 15,17 19,12 22,7 19,4 15,3 6,12 2);
            line!(8 11,11 14,16 9)
        }
        "key" => {
            p.circle(7., 12., 4.5);
            line!(12 12,22 12,22 16);
            line!(18 12,18 15)
        }
        "sync_alt" => {
            line!(3 8,21 8,16 3);
            line!(21 16,3 16,8 21)
        }
        "sync" => {
            p.arc(12., 12., 8., -90., 142.);
            p.arc(12., 12., 8., 90., 142.);
            line!(16 1,12 4,16 7);
            line!(8 17,12 20,8 23)
        }
        "radar" => {
            p.circle(12., 12., 9.5);
            p.arc(12., 12., 5., 0., 265.);
            line!(12 12,19 5);
            p.circle(12., 12., 0.8)
        }
        "code" => {
            line!(7 6,2 12,7 18);
            line!(17 6,22 12,17 18);
            line!(14 3,10 21)
        }
        "send" => line!(2 3,22 12,2 21,5 12,13 12,5 12,2 3),
        "favorite" => {
            line!(12 21);
            p.curve([7., 16., 2., 13., 2., 8.]);
            p.curve([2., 2., 9., 1., 12., 7.]);
            p.curve([15., 1., 22., 2., 22., 8.]);
            p.curve([22., 13., 17., 16., 12., 21.])
        }
        "drag_handle" => {
            line!(4 9,20 9);
            line!(4 15,20 15)
        }
        "sort" => {
            line!(3 6,21 6);
            line!(3 12,16 12);
            line!(3 18,11 18)
        }
        "filter_list_off" => {
            line!(10 5,21 5);
            line!(16 11,18 11);
            line!(6 11,8 11);
            line!(9 17,13 17);
            line!(3 3,21 21)
        }
        "tune" => {
            for (x, y) in [(8., 5.), (16., 12.), (10., 19.)] {
                p.line(&[(3., y), (x - 2., y)]);
                p.line(&[(x + 2., y), (21., y)]);
                p.circle(x, y, 2.)
            }
        }
        "quick_settings" => {
            for x in [3., 13.] {
                for y in [3., 13.] {
                    p.rect(x, y, 8., 8., 2.)
                }
            }
        }
        "cleaning_services" => {
            line!(18 2,13 10);
            line!(10 8,18 13,15 22,3 16,10 8);
            line!(7 18,11 13)
        }
        "visibility" | "visibility_off" => {
            line!(2 12);
            p.curve([7., 3., 17., 3., 22., 12.]);
            p.curve([17., 21., 7., 21., 2., 12.]);
            p.circle(12., 12., 3.);
            if name == "visibility_off" {
                line!(3 3,21 21)
            }
        }
        "star" => line!(12 2,15 9,22 9,17 14,18 21,12 17,6 21,7 14,2 9,9 9,12 2),
        "bug_report" => {
            line!(8 2,10 5);
            line!(16 2,14 5);
            p.rect(6., 5., 12., 16., 5.);
            for y in [9., 13., 17.] {
                p.line(&[(3., y), (6., y)]);
                p.line(&[(18., y), (21., y)])
            }
            line!(6 11,18 11);
            line!(12 11,12 21)
        }
        "palette" | "color_lens" => {
            line!(12 22);
            p.curve([0., 22., -2., 4., 11., 2.]);
            p.curve([21., 1., 27., 15., 16., 15.]);
            p.curve([9., 15., 19., 22., 12., 22.]);
            for (x, y) in [(7., 13.), (9., 8.), (15., 8.)] {
                p.circle(x, y, 0.8)
            }
        }
        _ => return Vec::new(),
    }
    p.0
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_doraemon_windsend_ui_rust_RustUi_glyph(
    mut env: JNIEnv,
    _: JObject,
    name: JString,
    rtl: jboolean,
) -> jfloatArray {
    let Ok(name) = env.get_string(&name) else {
        return ptr::null_mut();
    };
    let commands = glyph(&String::from(name), rtl != 0);
    let Ok(path) = env.new_float_array(commands.len() as i32) else {
        return ptr::null_mut();
    };
    if env.set_float_array_region(&path, 0, &commands).is_err() {
        return ptr::null_mut();
    }
    path.into_raw()
}

#[test]
fn only_directional_navigation_mirrors() {
    for name in ["back", "chevron_right"] {
        assert_ne!(glyph(name, false), glyph(name, true));
    }
    for name in ["arrow_upward", "sync", "expand_more", "open_in_new", "play"] {
        assert!(!glyph(name, false).is_empty());
        assert_eq!(glyph(name, false), glyph(name, true));
    }
    assert!(glyph("", false).is_empty());
}
