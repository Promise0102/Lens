//! Shared menu layout, native keyboard/mouse navigation and motion.
//! Each modal root owns the complete tree for the duration of its child popups.
use super::canvas::{Bounds, Canvas, Primitive::*, Text};

mod model;
pub mod popup;
mod weather;

impl Default for Text {
    fn default() -> Self {
        Self {
            data: std::ptr::null(),
            len: 0,
        }
    }
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Motion {
    pub opened: u64,
    pub changed: u64,
    pub target: i32,
    previous: i32,
    entry: f32,
    mix: f32,
    from: f32,
    leaving: f32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_surface_highlight(m: &Motion, item: i32) -> f32 {
    if item < 0 {
        0.
    } else if item == m.target {
        m.from + (1. - m.from) * m.mix
    } else if item == m.previous {
        m.leaving * (1. - m.mix)
    } else {
        0.
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_surface_opacity(m: &Motion) -> u8 {
    (144. + 111. * m.entry) as u8
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_surface_move(m: &mut Motion, next: i32) {
    let from = lens_surface_highlight(m, next);
    m.leaving = lens_surface_highlight(m, m.target);
    m.previous = m.target;
    m.target = next;
    m.from = from;
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_surface_tick(m: &mut Motion, now: u64) -> bool {
    let repaint = m.changed != 0;
    let advance = |start: &mut u64, duration: u64| {
        let elapsed = now.wrapping_sub(*start);
        if *start == 0 || elapsed >= duration {
            *start = 0;
            1.
        } else {
            let t = 1. - elapsed as f32 / duration as f32;
            1. - t * t
        }
    };
    m.entry = advance(&mut m.opened, 150);
    m.mix = advance(&mut m.changed, 100);
    repaint
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_surface_finish(m: &mut Motion) {
    m.entry = 1.;
    m.mix = 1.;
    m.opened = 0;
    m.changed = 0;
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_surface_start(
    m: &mut Motion,
    next: i32,
    enter: bool,
    armed: bool,
    now: u64,
) {
    if enter {
        lens_surface_finish(m);
        m.target = -1;
        m.previous = -1;
        if armed {
            m.entry = 0.;
            m.opened = now;
        }
    } else {
        lens_surface_move(m, next);
        if armed {
            m.changed = now;
            m.mix = 0.;
        } else {
            lens_surface_finish(m);
        }
    }
}

#[cfg(test)]
#[test]
fn disabled_motion_and_timer_failure_keep_the_live_target() {
    let mut m = Motion::default();
    lens_surface_start(&mut m, -1, true, true, 100);
    lens_surface_start(&mut m, 2, false, true, 125);
    lens_surface_tick(&mut m, 175);
    assert_eq!(lens_surface_highlight(&m, 2), 0.75);
    lens_surface_start(&mut m, 5, false, false, 180);
    assert_eq!((m.opened, m.changed, m.target, m.previous), (0, 0, 5, 2));
    assert_eq!(lens_surface_highlight(&m, 5), 1.);
    assert_eq!(lens_surface_opacity(&m), 255);
    lens_surface_start(&mut m, -1, true, false, 200);
    assert_eq!((m.target, m.previous), (-1, -1));
    assert_eq!(lens_surface_highlight(&m, 5), 0.);
}

#[repr(C)]
pub struct Item {
    label: Text,
    command: u32,
    submenu: i32,
    icon: i32,
    separator: bool,
    checked: bool,
    enabled: bool,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Menu {
    items: *const Item,
    len: usize,
    scale: f64,
    kind: i32,
    width: i32,
    row_height: i32,
    offset: i32,
    visible: i32,
    hover: i32,
    compact: bool,
}
impl Menu {
    fn items(&self) -> &[Item] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: menu owns the descriptor list until the operation returns.
        unsafe { std::slice::from_raw_parts(self.items, self.len) }
    }
    fn px(&self, dip: i32) -> i32 {
        (f64::from(dip) * self.scale).round() as i32
    }
    fn padding(&self) -> i32 {
        if self.compact { 6 } else { 8 }
    }
    fn rows(&self) -> impl Iterator<Item = (i32, &Item, Bounds)> {
        let mut top = self.px(self.padding());
        let side = self.px(5);
        self.items()
            .iter()
            .enumerate()
            .skip(self.offset.max(0) as usize)
            .take(self.visible.max(0) as usize)
            .map(move |(i, item)| {
                let h = self.px(if !item.separator {
                    self.row_height
                } else if self.compact {
                    7
                } else {
                    9
                });
                let area = Bounds {
                    left: side,
                    top,
                    right: self.width - side,
                    bottom: top + h,
                };
                top += h;
                (i as i32, item, area)
            })
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_menu_action(kind: i32) -> bool {
    matches!(kind, 3..=13)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_menu_scroll(m: &Menu, delta: i32) -> i32 {
    if !matches!(m.kind, 1 | 9..=11) || m.len as i32 <= m.visible {
        return -1;
    }
    let direction = if delta > 0 { -1 } else { 1 };
    (m.offset + direction).clamp(0, m.len as i32 - m.visible)
}
/// # Safety
/// All rows and their labels are borrowed from the host until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_menu_height(m: &Menu) -> i32 {
    m.px(2 * m.padding()) + m.rows().map(|(_, _, b)| b.bottom - b.top).sum::<i32>()
}
/// # Safety
/// Menu descriptors remain live throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_menu_item(m: &Menu, index: i32) -> Bounds {
    m.rows()
        .find(|(i, _, _)| *i == index)
        .map(|(_, _, b)| b)
        .unwrap_or_default()
}
/// # Safety
/// Menu descriptors remain live throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_menu_hit(m: &Menu, x: i32, y: i32) -> i32 {
    m.rows()
        .find_map(|(i, item, b)| (b.contains(x, y) && item.enabled && !item.separator).then_some(i))
        .unwrap_or(-1)
}
#[repr(C)]
pub struct Placement {
    visible: i32,
    offset: i32,
    width: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_menu_layout(m: &Menu, height: i32, percent: i32) -> Placement {
    let rows = ((height - m.px(m.padding() * 2)) / m.px(m.row_height).max(1)).max(5);
    let visible = rows.min(m.len as i32);
    let offset = if m.kind == 1 {
        (((percent - 50) / 10).clamp(0, 25) - visible / 2).clamp(0, m.len as i32 - visible)
    } else {
        0
    };
    Placement {
        visible,
        offset,
        width: m.px(m.width),
    }
}
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_menu_position(
    m: &Menu,
    mut p: Point,
    work: Bounds,
    parent_left: i32,
    h: i32,
) -> Point {
    if lens_menu_action(m.kind) && p.x + m.width > work.right {
        p.x = parent_left - m.width + m.px(10);
    }
    p.x = p.x.min(work.right - m.width).max(work.left);
    p.y = p.y.min(work.bottom - h).max(work.top);
    p
}
#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Action {
    kind: i32,
    index: i32,
    offset: i32,
    command: u32,
}

/// # Safety
/// Menu descriptors are live until return. 0 is a mouse release on the pressed
/// row. Other keys are native virtual-key codes, including arrows and home/end.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_menu_input(m: &Menu, key: u32, pressed: i32, hit: i32) -> Action {
    let mut action = Action {
        kind: 0,
        index: m.hover,
        offset: m.offset,
        command: 0,
    };
    let rows = m.items();
    let count = rows.len() as i32;
    match key {
        27 => action.kind = 2,
        38 | 40 | 36 | 35 => {
            action.kind = 1;
            let step = if matches!(key, 38 | 35) { -1 } else { 1 };
            let mut next = m.hover;
            if matches!(key, 36 | 35) || next < 0 {
                next = if step > 0 { -1 } else { 0 };
            }
            for _ in 0..count {
                next = (next + step + count) % count;
                let item = &rows[next as usize];
                if item.separator || !item.enabled {
                    continue;
                }
                action.kind = 3;
                action.index = next;
                if next < action.offset {
                    action.offset = next;
                }
                if next >= action.offset + m.visible {
                    action.offset = next - m.visible + 1;
                }
                break;
            }
        }
        0 | 13 | 32 | 39 => {
            if key == 0 && pressed != hit {
                action.kind = 1;
                return action;
            }
            let index = if key == 0 { hit } else { m.hover };
            let Some(item) = rows.get(index as usize) else {
                return action;
            };
            action.kind = 1;
            if item.enabled && !item.separator {
                if item.command != 0 && key != 39 {
                    action.kind = 2;
                    action.command = item.command;
                } else if item.command == 0 && item.submenu != 0 {
                    action.kind = 4;
                    action.index = index;
                }
            }
        }
        _ => {}
    }
    action
}

#[repr(C)]
pub struct Theme {
    background: u32,
    panel: u32,
    foreground: u32,
    secondary: u32,
    hover: u32,
    divider: u32,
    accent: u32,
    dark: bool,
    transparency: bool,
}
fn argb(rgb: u32, a: u8) -> u32 {
    (rgb & 0xffffff) | (u32::from(a) << 24)
}
fn icon(index: i32) -> Option<i32> {
    // Translate MenuIcon to the host's icon_art::Icon masks.
    [13, 14, 15, 16, 9, 17, 18, 19, 20, 21, 22, 10]
        .get(index.wrapping_sub(1) as usize)
        .copied()
}

/// # Safety
/// The row and UTF-16 label descriptors must remain valid through all commands.
/// The GDI+ adapter consumes each command synchronously without retaining it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_menu_draw(
    c: &Canvas,
    m: &Menu,
    motion: &Motion,
    t: &Theme,
    w: i32,
    h: i32,
) {
    let dip = |v: i32| (f64::from(v) / m.scale) as f32;
    c.draw(Rect, [0., 0., dip(w), dip(h)], argb(t.panel, 255), 0.);
    for (i, item, row) in m.rows() {
        let x = dip(row.left);
        let y = dip(row.top);
        let width = dip(row.right - row.left);
        let height = dip(row.bottom - row.top);
        let cy = y + height / 2.;
        if item.separator {
            c.draw(
                Line,
                [x + 4., cy, x + width - 4., cy],
                argb(t.divider, if t.dark { 42 } else { 32 }),
                1.,
            );
            continue;
        }
        let ink = lens_surface_highlight(motion, i);
        if ink > 0. {
            let alpha = (if t.dark { 28. } else { 18. } * ink) as u8;
            c.draw(Round, [x, y, width, height], argb(t.hover, alpha), 5.);
        }
        if let Some(icon) = icon(item.icon) {
            c.icon(
                icon,
                [x + 12., y + (height - 18.) / 2., 18., 18.],
                argb(t.foreground, if item.enabled { 255 } else { 105 }),
            );
        }
        let (left, right, size) = if m.compact {
            (12., 12., 13.)
        } else {
            (42., 26., 14.)
        };
        c.label(
            item.label,
            [x + left, y, width - left - right, height],
            argb(
                if item.enabled {
                    t.foreground
                } else {
                    t.secondary
                },
                255,
            ),
            size,
        );
        let mark = argb(t.foreground, if t.dark { 220 } else { 180 });
        if item.command == 0 && item.submenu != 0 {
            let at = x + width - 17.;
            c.draw(Line, [at - 2., cy - 4., at + 2., cy], mark, 1.5);
            c.draw(Line, [at + 2., cy, at - 2., cy + 4.], mark, 1.5);
        }
        if item.checked {
            let at = x + width - 21.;
            c.draw(Line, [at - 4., cy, at - 1., cy + 3.], mark, 1.5);
            c.draw(Line, [at - 1., cy + 3., at + 5., cy - 4.], mark, 1.5);
        }
    }
    if motion.entry < 1. {
        c.draw(
            Rect,
            [0., 0., w as f32, h as f32],
            argb(t.panel, 255 - lens_surface_opacity(motion)),
            0.,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn motion_reverses_without_jumping() {
        let mut m = Motion {
            opened: 100,
            changed: 100,
            target: 1,
            previous: -1,
            ..Default::default()
        };
        assert!(lens_surface_tick(&mut m, 150));
        assert_eq!(lens_surface_highlight(&m, 1), 0.75);
        lens_surface_move(&mut m, 2);
        m.mix = 0.;
        assert_eq!(lens_surface_highlight(&m, 1), 0.75);
        lens_surface_tick(&mut m, 250);
        assert_eq!(lens_surface_opacity(&m), 255);
    }
    #[test]
    fn navigation_skips_inactive_rows_and_scrolls() {
        let rows = [0, 1, 2, 3].map(|i| Item {
            label: Text {
                data: std::ptr::null(),
                len: 0,
            },
            command: i + 1,
            submenu: 0,
            icon: 0,
            separator: i == 1,
            checked: false,
            enabled: i != 0,
        });
        let mut m = Menu {
            items: rows.as_ptr(),
            len: 4,
            scale: 1.25,
            kind: 0,
            width: 300,
            row_height: 42,
            offset: 0,
            visible: 2,
            hover: -1,
            compact: false,
        };
        // SAFETY: all row descriptors are local and remain live.
        unsafe {
            assert_eq!(lens_menu_hit(&m, 25, 20), -1);
            assert_eq!(lens_menu_scroll(&m, -120), -1);
            m.kind = 9;
            assert_eq!(lens_menu_scroll(&m, 120), 0);
            assert_eq!(lens_menu_scroll(&m, -120), 1);

            let a = lens_menu_input(&m, 40, 0, 0);
            assert_eq!((a.kind, a.index, a.offset), (3, 2, 1));
            m.hover = a.index;
            m.offset = a.offset;
            assert_eq!(lens_menu_input(&m, 13, 0, 0).command, 3);
            assert_eq!(lens_menu_input(&m, 0, 3, 2).command, 0);
        }
    }
}
