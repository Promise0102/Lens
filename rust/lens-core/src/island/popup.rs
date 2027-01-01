//! Standalone reminder presenter. Coordinates are DIPs, colors are packed
//! ARGB. The host executes drawing commands and lends strings for one render.
mod delivery;
use super::{
    Text, c_void,
    paint::{NORMAL, Rect, SEMIBOLD, rect, wide},
};

#[repr(C)]
struct Geometry {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    step: i32,
    capacity: u32,
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_geometry(
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    dpi: u32,
) -> Geometry {
    let px = |value: f32| (value * dpi.max(1) as f32 / 96.).round() as i32;
    let (width, height, margin, gap) = (px(360.), px(204.), px(16.), px(12.));
    let x = right.saturating_sub(margin).saturating_sub(width);
    let y = bottom.saturating_sub(margin).saturating_sub(height);
    let w = i64::from(right) - i64::from(left) - 2 * i64::from(margin);
    let h = i64::from(bottom) - i64::from(top) - 2 * i64::from(margin);
    let step = height.saturating_add(gap);
    let capacity = if w < i64::from(width) {
        0
    } else {
        ((h + i64::from(gap)) / i64::from(step)).clamp(0, 3) as u32
    };
    Geometry {
        x,
        y,
        width,
        height,
        step,
        capacity,
    }
}
#[repr(C)]
struct Placement {
    y: i32,
    show: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_place(g: &Geometry, index: usize, ready: bool) -> Placement {
    Placement {
        y: g.y.saturating_sub((index as i32).saturating_mul(g.step)),
        show: ready && index < g.capacity as usize,
    }
}

#[repr(C)]
#[derive(Default)]
struct Buttons {
    close: Rect,
    open: Rect,
}
#[repr(C)]
#[derive(Default)]
struct Pointer {
    hover: i32,
    pressed: i32,
    pending: bool,
}
#[repr(C)]
#[derive(Default)]
struct Response {
    action: i32,
    capture: bool,
    release: bool,
    repaint: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_pointer(
    s: &mut Pointer,
    b: &Buttons,
    event: u32,
    x: i32,
    y: i32,
    dpi: u32,
) -> Response {
    let scale = dpi as f32 / 96.;
    let (x, y) = (x as f32 / scale, y as f32 / scale);
    let hit = if b.close.contains(x, y) {
        1
    } else if b.open.contains(x, y) {
        2
    } else {
        0
    };
    let mut out = Response {
        repaint: true,
        ..Response::default()
    };
    match event {
        0 => {
            out.repaint = s.hover != hit;
            s.hover = hit;
        }
        1 => s.hover = 0,
        2 => {
            s.pressed = hit;
            out.capture = hit != 0
        }
        3 => {
            out.release = true;
            if !s.pending && s.pressed == hit {
                out.action = hit
            }
            s.pressed = 0;
        }
        4 => s.pressed = 0,
        5 => {
            if !s.pending {
                out.action = 1
            }
            out.repaint = false
        }
        _ => return Response::default(),
    }
    out
}
#[repr(C)]
struct Card {
    title: Text,
    time: Text,
    status: Text,
    width: f32,
    height: f32,
    foreground: u32,
    accent: u32,
    hover: i32,
    pressed: i32,
}
#[repr(u32)]
#[derive(Default, PartialEq, Debug, Clone, Copy)]
enum Op {
    #[default]
    Round,
    Curve,
    Segment,
    Stroke,
    Arc,
    Line,
    Text,
}
#[repr(C)]
#[derive(Default)]
struct Cmd {
    op: Op,
    color: u32,
    border: u32,
    size: f32,
    area: Rect,
    control: Rect,
    text: Text,
    weight: u32,
    multiline: bool,
}
#[repr(C)]
struct Surface {
    ctx: *mut c_void,
    emit: extern "C" fn(*mut c_void, &Cmd),
}
fn argb(color: u32, alpha: u32) -> u32 {
    alpha << 24 | (color & 255) << 16 | (color & 0xff00) | ((color >> 16) & 255)
}
fn draw(card: &Card, mut send: impl FnMut(Cmd)) -> Buttons {
    let (width, height, fg) = (card.width, card.height, card.foreground);
    let light = (fg & 255) * 299 + ((fg >> 8) & 255) * 587 + ((fg >> 16) & 255) * 114 >= 128000;
    send(Cmd {
        op: Op::Round,
        color: if light { 0xff23272e } else { 0xffeff1f5 },
        area: rect(0., 0., width, height),
        size: 22.,
        ..Cmd::default()
    });
    let compact = height < 190.;
    let (x, top, space, heading) = if compact {
        (14., 10., 6., 25.)
    } else {
        (18., 16., 10., 56.)
    };
    let (bx, by) = (x + 12., top + 14.);
    // Two cubic segments form the outline, followed by the base and clapper.
    let accent = argb(card.accent, 255);
    send(Cmd {
        op: Op::Curve,
        area: rect(bx - 6., by + 4., bx - 4., by + 1.),
        control: rect(bx - 6., by - 6., bx, by - 6.),
        ..Cmd::default()
    });
    send(Cmd {
        op: Op::Curve,
        area: rect(bx, by - 6., bx + 6., by - 6.),
        control: rect(bx + 4., by + 1., bx + 6., by + 4.),
        ..Cmd::default()
    });
    send(Cmd {
        op: Op::Segment,
        area: rect(bx + 6., by + 4., bx - 6., by + 4.),
        ..Cmd::default()
    });
    send(Cmd {
        op: Op::Stroke,
        color: accent,
        size: 1.7,
        ..Cmd::default()
    });
    send(Cmd {
        op: Op::Arc,
        color: accent,
        size: 1.7,
        area: rect(bx - 2., by + 4., 4., 4.),
        control: rect(0., 180., 0., 0.),
        ..Cmd::default()
    });
    let text = |value: &[u16], area: Rect, alpha: u32, title: bool| Cmd {
        op: Op::Text,
        area,
        color: argb(fg, alpha),
        text: Text {
            ptr: value.as_ptr(),
            size: value.len(),
        },
        size: if !title {
            12.
        } else if compact {
            17.
        } else {
            20.
        },
        weight: if title { SEMIBOLD } else { NORMAL },
        multiline: title && !compact,
        ..Cmd::default()
    };
    send(text(
        &wide("Lens · 日程提醒"),
        rect(x + 32., top, width - 2. * x - 68., 28.),
        255,
        false,
    ));
    let close = rect(width - x - 28., top, 28., 28.);
    if card.hover == 1 || card.pressed == 1 {
        send(Cmd {
            op: Op::Round,
            color: argb(fg, if card.pressed == 1 { 38 } else { 20 }),
            area: close,
            size: 6.,
            ..Cmd::default()
        });
    }
    let (cx, cy) = (close.x + 14., close.y + 14.);
    for offset in [-4.5, 4.5] {
        send(Cmd {
            op: Op::Line,
            color: argb(fg, 255),
            size: 1.5,
            area: rect(cx + offset, cy - 4.5, cx - offset, cy + 4.5),
            ..Cmd::default()
        });
    }
    let title_y = top + 28. + space;
    let title = rect(x, title_y, width - 2. * x, heading);
    if card.title.size == 0 {
        send(text(&wide("日程提醒"), title, 255, true))
    } else {
        send(text(card.title.view(), title, 255, true))
    }
    send(text(
        card.time.view(),
        rect(x, title_y + heading + space, width - 2. * x, 18.),
        199,
        false,
    ));
    let footer_y = (top + 28.).max(height - top - 30.);
    let open = rect(width - x - 74., footer_y, 74., 30.);
    let alpha = if card.pressed == 2 {
        55
    } else if card.hover == 2 {
        42
    } else {
        30
    };
    send(Cmd {
        op: Op::Round,
        color: argb(fg, alpha),
        border: argb(fg, 56),
        size: 6.,
        area: open,
        ..Cmd::default()
    });
    send(text(
        &wide("查看日程"),
        rect(open.x + 10., footer_y, 58., 30.),
        255,
        false,
    ));
    send(text(
        card.status.view(),
        rect(x, footer_y, (open.x - x - 10.).max(0.), 30.),
        217,
        false,
    ));
    Buttons { close, open }
}
#[unsafe(no_mangle)]
extern "C" fn lens_reminder_draw(card: &Card, surface: Surface) -> Buttons {
    draw(card, |cmd| (surface.emit)(surface.ctx, &cmd))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contrast_and_compaction_match_at_boundaries() {
        for (height, fg, bg, size) in [
            (189., 0x7f7f7f, 0xffeff1f5, 17.),
            (190., 0x808080, 0xff23272e, 20.),
        ] {
            let card = Card {
                title: Text::default(),
                time: Text::default(),
                status: Text::default(),
                width: 360.,
                height,
                foreground: fg,
                accent: 0x030201,
                hover: 0,
                pressed: 0,
            };
            let mut letters = vec![];
            let mut count = 0;
            let b = draw(&card, |c| {
                if count == 0 {
                    assert_eq!(c.color, bg)
                }
                if c.op == Op::Text {
                    letters.push((String::from_utf16_lossy(c.text.view()), c.size, c.multiline))
                }
                if c.op == Op::Stroke {
                    assert_eq!(c.color, 0xff010203)
                }
                count += 1;
            });
            assert_eq!(letters.len(), 5);
            assert_eq!(letters[1], ("日程提醒".into(), size, height >= 190.));
            assert_eq!(letters[3].0, "查看日程");
            let mut state = Pointer::default();
            let x = b.open.x as i32 * 2;
            let y = b.open.y as i32 * 2;
            assert!(lens_reminder_pointer(&mut state, &b, 2, x, y, 192).capture);
            assert_eq!(
                lens_reminder_pointer(&mut state, &b, 3, x + 148, y, 192).action,
                0
            );
            lens_reminder_pointer(&mut state, &b, 2, x, y, 192);
            assert_eq!(
                lens_reminder_pointer(&mut state, &b, 3, x, y, 192).action,
                2
            );
            state.pending = true;
            assert_eq!(lens_reminder_pointer(&mut state, &b, 5, 0, 0, 96).action, 0);
        }
    }
    #[test]
    fn capacity_clips_hidden_overflow() {
        assert_eq!(lens_reminder_geometry(0, 0, 391, 800, 96).capacity, 0);
        let area = lens_reminder_geometry(-392, 0, 0, 452, 96);
        assert_eq!(area.capacity, 2);
        assert_eq!(area.x, -376);
        assert_eq!(lens_reminder_place(&area, 1, true).y, 16);
        assert!(!lens_reminder_place(&area, 2, true).show);
    }
}
