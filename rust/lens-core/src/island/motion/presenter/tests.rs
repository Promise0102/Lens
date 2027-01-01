use super::*;

fn scene() -> Sample {
    [540., 236., 1., 0., 1., 1.].map(|target| Spring {
        target,
        ..Default::default()
    })
}
fn command(action: u32, at: i64) -> Drive {
    Drive {
        action,
        style: Style {
            speed: 1,
            bounce: 1,
        },
        at,
        frequency: 1000,
        transition: false,
    }
}
#[test]
fn all_six_axes_stop_together_and_the_drop_sheet_can_extend_the_motion() {
    let mut axes = scene();
    let mut track = Track::default();
    let mut view = Timeline::default();
    assert!(!lens_island_drive(
        &mut track,
        &mut axes,
        command(APPEAR, 0),
        &mut view
    ));
    assert_eq!(axes[WIDTH].target, 540.);
    assert_eq!(axes[WIDTH].value, 270.);
    assert_eq!(axes[HEIGHT].value, 236. * 0.72);
    assert_eq!(axes[PRESENCE].value, 0.);
    assert!(!lens_island_drive(
        &mut track,
        &mut axes,
        command(ADVANCE, 10),
        &mut view
    ));
    let mut hold = command(ADVANCE, 10_000);
    hold.transition = true;
    assert!(!lens_island_drive(&mut track, &mut axes, hold, &mut view));
    assert!(lens_island_drive(
        &mut track,
        &mut axes,
        command(ADVANCE, 10_010),
        &mut view
    ));
    assert!(axes.iter().all(|s| s.velocity == 0. && s.value == s.target));
    axes[PRESENCE].target = 0.;
    axes[FADE].target = 0.;
    assert!(lens_island_drive(
        &mut track,
        &mut axes,
        command(2, 10_020),
        &mut view
    ));
    assert_eq!(axes[FADE].value, 1.);
    assert_eq!(axes[PRESENCE].value, 0.);
}
#[test]
fn mask_and_hit_test_follow_the_lyric_retraction_and_nested_panels() {
    let mut axes = scene();
    axes.iter_mut().for_each(Spring::snap);
    axes[SHAPE].value = 1.3;
    axes[HEIGHT].value = 39.;
    let mut m = Measure {
        surface: Size {
            width: 800.,
            height: 440.,
        },
        draw: true,
        closing: true,
        dpi: 144,
        ..Default::default()
    };
    let measured = lens_island_measure(&axes, m);
    assert!(measured.closing);
    assert_eq!(measured.expansion, 0.);
    assert_eq!(measured.mask_height, 58.5);
    assert_eq!(measured.mask_mix, 1.);
    assert_eq!(measured.surface.width, 800.);
    axes[HEIGHT].value = 38.;
    axes[HEIGHT].target = 38.;
    let measured = lens_island_measure(&axes, m);
    assert!(!measured.closing);
    assert_eq!(measured.surface.width, 480.);
    assert_eq!(measured.expansion, 4. / 202.);
    m.draw = false;
    assert!(lens_island_measure(&axes, m).closing);
    m.draw = true;
    m.expanded = true;
    m.page = 4;
    m.history = Size {
        width: 760.,
        height: 330.,
    };
    m.surface = Size {
        width: 480.,
        height: 260.,
    };
    m.available = 600.;
    let measured = lens_island_measure(&axes, m);
    assert_eq!(measured.surface.width, (600_f32 * 1.18).ceil());
    assert_eq!(measured.surface.height, (330_f32 * 1.18).ceil());
    m.linking = true;
    m.link = Size {
        width: 2600.,
        height: 940.,
    };
    m.available = 1640.;
    let measured = lens_island_measure(&axes, m);
    assert_eq!(
        (measured.surface.width, measured.surface.height),
        (1536., 440.)
    );
}
#[test]
fn glass_timeline_is_pinned_until_retarget_or_shutdown() {
    let mut t = Track::default();
    let mut axes = scene();
    let mut motion = Timeline::default();
    let screen = Monitor {
        center: -1100,
        work_top: 20,
        top: 0,
        canvas_dpi: 144,
        dpi: 120,
        scale: 1.2,
    };
    let mut anchor = Anchor {
        left: -1600,
        top: 30,
        running: true,
        valid: false,
    };
    let initial = Material::default();
    let frosted = || Material {
        frosted: 1,
        contact: [0.4, 0.2],
        ..Default::default()
    };
    lens_island_drive(&mut t, &mut axes, command(APPEAR, 0), &mut motion);
    lens_island_drive(&mut t, &mut axes, command(ADVANCE, 50), &mut motion);
    let mut fallback = frosted();
    assert!(lens_island_glass(
        &mut t,
        &axes,
        &mut motion,
        screen,
        anchor,
        &initial,
        &mut fallback
    ));
    assert!(fallback.keys.is_null());
    assert_eq!(fallback.contact, [-0.62, -0.85]);
    anchor.valid = true;
    let mut first = frosted();
    assert!(lens_island_glass(
        &mut t,
        &axes,
        &mut motion,
        screen,
        anchor,
        &initial,
        &mut first
    ));
    assert!(first.count > 1 && !first.keys.is_null() && !first.shapes.is_null());
    assert_eq!((first.profile, first.scope, first.lens_override), (5, 2, 2));
    assert_eq!(first.lens[2], 270. * 1.2);
    assert_eq!(first.opacity, 0.);
    assert!(!lens_island_glass(
        &mut t,
        &axes,
        &mut motion,
        screen,
        anchor,
        &first,
        &mut frosted()
    ));
    let mut liquid = Material {
        contact: [-0.3, 0.6],
        ..Default::default()
    };
    assert!(lens_island_glass(
        &mut t,
        &axes,
        &mut motion,
        screen,
        anchor,
        &first,
        &mut liquid
    ));
    assert_eq!(liquid.contact, [-0.3, 0.6]);
    let mut reduced = Material {
        reduced: 1,
        ..frosted()
    };
    assert!(lens_island_glass(
        &mut t,
        &axes,
        &mut motion,
        screen,
        anchor,
        &first,
        &mut reduced
    ));
    assert!(reduced.keys.is_null());
    axes[HEIGHT].target = 34.;
    lens_island_drive(&mut t, &mut axes, command(ADVANCE, 130), &mut motion);
    assert!(motion.keys.is_null());
    let mut second = frosted();
    assert!(lens_island_glass(
        &mut t,
        &axes,
        &mut motion,
        screen,
        anchor,
        &first,
        &mut second
    ));
    assert_eq!(second.start, 130);
    lens_island_track_clear(&mut t);
    let mut stale = frosted();
    assert!(lens_island_glass(
        &mut t,
        &axes,
        &mut motion,
        screen,
        anchor,
        &second,
        &mut stale
    ));
    assert!(stale.keys.is_null());
}
