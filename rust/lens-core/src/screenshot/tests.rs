use super::*;
use input::*;

fn deliver(e: &mut Editor, kind: i32, p: Point, n: i32) -> Effect {
    let result = lens_shot_event(e, kind, p, n);
    if result.flags & (REFRESH | PAINT) != 0 {
        let area = e.bounds;
        lens_shot_layout(e, area, &mut Layout::default());
    }
    result
}
fn send(e: &mut Editor, kind: i32, n: i32) -> Effect {
    deliver(e, kind, pt(0, 0), n)
}
fn drag(e: &mut Editor, start: Point, end: Point) {
    assert_ne!(deliver(e, DOWN, start, 0).flags & CAPTURE, 0);
    assert!(!e.exportable());
    deliver(e, MOTION, end, 0);
    assert_ne!(deliver(e, UP, end, 0).flags & RELEASE, 0);
}
fn selected() -> Editor {
    let mut e = Editor::new();
    lens_shot_reset(&mut e, rect(0, 0, 800, 600));
    drag(&mut e, pt(700, 350), pt(50, 50));
    assert_eq!(e.selection, rect(50, 50, 700, 350));
    e
}
fn click_option(e: &mut Editor, id: i32) {
    let b = e.layout.options().iter().find(|b| b.id == id).unwrap().area;
    deliver(e, DOWN, pt(b.left + b.w() / 2, b.top + b.h() / 2), 0);
}

#[test]
fn handles_keyboard_and_capture_loss() {
    let mut e = selected();
    assert_eq!(lens_shot_cursor(&e, pt(50, 50)), 2);
    drag(&mut e, pt(50, 50), pt(100, 100));
    assert_eq!(e.selection, rect(100, 100, 700, 350));
    drag(&mut e, pt(300, 200), pt(800, 599));
    assert_eq!(e.selection, rect(200, 350, 800, 600));
    deliver(&mut e, KEY, pt(0, 1), 37);
    assert_eq!(e.selection, rect(190, 350, 790, 600));
    assert_eq!(send(&mut e, CONTROL_KEY, 38).flags, SKIP);
    send(&mut e, COMMAND, PEN - 1);
    let down = deliver(&mut e, DOWN, pt(300, 450), 0);
    assert!(down.dirty.valid() && down.dirty.w() < 24);
    let dirty = deliver(&mut e, MOTION, pt(330, 480), 0).dirty;
    assert!(dirty.contains(pt(300, 450)) && dirty.contains(pt(330, 480)));
    send(&mut e, CAPTURE_LOST, 0);
    assert!(e.exportable());
    assert_eq!(e.history.items().len(), 1);
    assert_eq!(send(&mut e, UP, 0).flags, 0);
}

#[test]
fn tools_palette_latest_and_history() {
    let mut e = selected();
    let b = e.layout.buttons[2];
    deliver(&mut e, DOWN, pt(b.left + 2, b.top + 2), 0);
    assert_eq!(e.style.tool, PEN);
    click_option(&mut e, 0);
    assert!(e.layout.popup.valid() && e.layout.controls[3].valid());
    send(&mut e, STROKE, 12);
    send(&mut e, CLOSE_SIZE, 13);
    drag(&mut e, pt(100, 100), pt(260, 215));
    click_option(&mut e, 28);
    assert_eq!(e.history.items()[0].style.color, COLORS[8]);
    send(&mut e, WHEEL, 1);
    assert_eq!(e.history.items()[0].style.width, 13);
    send(&mut e, COMMAND, MOSAIC - 1);
    assert_eq!(e.style.variant, 2);
    for (i, v) in VARIANTS.into_iter().enumerate() {
        click_option(&mut e, 10 + i as i32);
        assert_eq!(e.style.variant, v)
    }
    send(&mut e, STROKE, 65);
    send(&mut e, STRENGTH, 9);
    drag(&mut e, pt(130, 160), pt(190, 210));
    assert_eq!(e.history.items()[1].style.brush, 65);
    assert_eq!(e.history.items()[1].style.width, 9);
    deliver(&mut e, KEY, pt(1, 0), 90);
    assert!(e.history.can_redo());
    deliver(&mut e, KEY, pt(1, 1), 90);
    assert_eq!(e.history.items().len(), 2);
    send(&mut e, COMMAND, PEN - 1);
    assert_eq!(e.stroke(), 13);
    send(&mut e, COMMAND, MARKER - 1);
    assert_eq!(e.style.color, 0xffff00);
    click_option(&mut e, 44);
    assert!(e.busy);
    send(&mut e, COLOR, 0x12ab34);
    assert_eq!(e.style.color, 0x12ab34);
}

#[test]
fn edit_commit_cancel_and_modal_result() {
    let mut e = selected();
    send(&mut e, COMMAND, TEXT - 1);
    let edit = deliver(&mut e, DOWN, pt(100, 100), 0).edit;
    assert_eq!(edit, rect(100, 100, 220, 134));
    assert!(!e.exportable());
    send(&mut e, FAMILY, 5);
    send(&mut e, FONT_SIZE, 10);
    for id in [7, 8, 9] {
        click_option(&mut e, id)
    }
    assert_eq!(send(&mut e, COMMAND, COPY).flags, FINISH_TEXT | AGAIN);
    assert_eq!(deliver(&mut e, EDIT_KEY, pt(0, 1), 13).flags, SKIP);
    assert_eq!(send(&mut e, EDIT_KEY, 13).flags, FINISH_TEXT);
    let value: Vec<u16> = "一二\n🦀".encode_utf16().collect();
    lens_shot_text(&mut e, value.as_slice().into());
    let a = &e.history.items()[0];
    assert_eq!(a.text, value);
    assert_eq!(a.style.size, 48);
    assert!(a.style.bold && a.style.italic && a.style.outline);
    assert_eq!(String::from_utf16_lossy(&a.family), "Arial");
    assert_eq!(send(&mut e, COMMAND, COPY).output, COPY);
    assert!(e.busy);
    assert_eq!(send(&mut e, COMMAND, SAVE).output, 0);
    send(&mut e, EXPORT, 2);
    assert!(e.exportable() && !e.error.is_empty());
    assert_eq!(send(&mut e, COMMAND, SAVE).output, SAVE);
    send(&mut e, EXPORT, 0);
    assert!(e.exportable() && e.error.is_empty());
    deliver(&mut e, DOWN, pt(160, 130), 0);
    lens_shot_text(&mut e, (&[][..]).into());
    assert_eq!(e.history.items().len(), 1);
    assert_eq!(send(&mut e, COMMAND, COPY).output, COPY);
    assert_eq!(send(&mut e, EXPORT, 1).flags, STOP)
}

#[test]
fn incomplete_redactions_never_export() {
    let mut e = selected();
    send(&mut e, COMMAND, MOSAIC - 1);
    deliver(&mut e, DOWN, pt(110, 100), 0);
    for cmd in [COPY, SAVE, PIN] {
        assert_eq!(send(&mut e, COMMAND, cmd).output, 0)
    }
    // Seed a full path directly to avoid timing-dependent mouse delivery.
    e.pending
        .as_mut()
        .unwrap()
        .points
        .resize(20000, pt(110, 100));
    deliver(&mut e, MOTION, pt(111, 100), 0);
    deliver(&mut e, UP, pt(160, 125), 0);
    assert!(!e.exportable() && e.history.items().is_empty());
    for cmd in [COPY, SAVE, PIN] {
        assert_eq!(send(&mut e, COMMAND, cmd).output, 0)
    }
    send(&mut e, COMMAND, UNDO);
    for _ in 0..256 {
        drag(&mut e, pt(100, 100), pt(150, 150))
    }
    assert!(e.exportable());
    drag(&mut e, pt(100, 100), pt(150, 150));
    assert!(!e.exportable());
    send(&mut e, COMMAND, REDO);
    assert!(!e.exportable());
    send(&mut e, COMMAND, UNDO);
    drag(&mut e, pt(100, 100), pt(150, 150));
    assert!(e.exportable())
}

#[test]
fn scaled_layout_and_pin_limits() {
    for (width, height) in [(320, 480), (800, 900), (1440, 900)] {
        for dpi in [96, 120, 144, 192, 240] {
            let b = rect(0, 0, width, height);
            let mut e = Editor::new();
            lens_shot_reset(&mut e, b);
            send(&mut e, DPI, dpi);
            drag(&mut e, pt(20, 20), pt(width - 20, height - 60));
            for cmd in 0..7 {
                send(&mut e, COMMAND, cmd);
                for &r in &e.layout.buttons {
                    assert_eq!(r.intersect(b), r);
                    assert!(r.valid())
                }
                for choice in e.layout.options() {
                    assert_eq!(choice.area.intersect(b), choice.area)
                }
                for r in e.layout.controls.into_iter().filter(|r| r.valid()) {
                    assert!(r.left >= 0 && r.right <= width && r.top >= 0 && r.top < height)
                }
            }
        }
    }
    let mut e = selected();
    assert_eq!(
        deliver(&mut e, PIN_LIMIT, pt(64 * 1024 * 1024, 0), 11).flags,
        0
    );
    assert_eq!(
        deliver(&mut e, PIN_LIMIT, pt(64 * 1024 * 1024 + 1, 0), 11).flags,
        PAINT
    );
    assert_eq!(send(&mut e, PIN_LIMIT, 12).flags, PAINT);
    let mut zoom = 1.;
    for _ in 0..50 {
        lens_shot_zoom(pt(100, 200), &mut zoom, -120);
    }
    assert_eq!(zoom, 0.1);
    assert_eq!(lens_shot_zoom(pt(100, 200), &mut zoom, 0), pt(100, 200));
    assert_eq!(zoom, 1.);
}
