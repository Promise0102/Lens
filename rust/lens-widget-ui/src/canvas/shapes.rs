use super::*;

fn style(draw: &ID2D1Factory, dashed: bool) -> Option<ID2D1StrokeStyle> {
    let spec = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 10.,
        dashOffset: 0.,
        dashStyle: if dashed {
            D2D1_DASH_STYLE_CUSTOM
        } else {
            D2D1_DASH_STYLE_SOLID
        },
    };
    unsafe {
        draw.CreateStrokeStyle(&spec, if dashed { Some(&[4., 3.]) } else { None })
            .ok()
    }
}

fn outline(draw: &ID2D1Factory, path: &ID2D1PathGeometry, round: f32) -> Option<ID2D1PathGeometry> {
    unsafe {
        let stroke = style(draw, false)?;
        let outline = draw.CreatePathGeometry().ok()?;
        let sink = outline.Open().ok()?;
        path.Widen(
            round,
            &stroke,
            None,
            D2D1_DEFAULT_FLATTENING_TOLERANCE,
            &sink,
        )
        .ok()?;
        sink.Close().ok()?;
        // Draw the union once to avoid double opacity on antialiased edges.
        let result = draw.CreatePathGeometry().ok()?;
        let merged = result.Open().ok()?;
        path.CombineWithGeometry(
            &outline,
            D2D1_COMBINE_MODE_UNION,
            None,
            D2D1_DEFAULT_FLATTENING_TOLERANCE,
            &merged,
        )
        .ok()?;
        merged.Close().ok()?;
        Some(result)
    }
}

#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_canvas_rounded(
    c: &mut Canvas,
    r: Rect,
    radius: f32,
    rgb: u32,
    alpha: f32,
) {
    if r.valid()
        && let Some(s) = c.active()
    {
        unsafe {
            s.target
                .FillRoundedRectangle(&r.rounded(radius), s.ink(rgb, alpha))
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_dash(
    c: &mut Canvas,
    r: Rect,
    radius: f32,
    rgb: u32,
    alpha: f32,
    thickness: f32,
) {
    if !r.valid() || thickness <= 0. {
        return;
    }
    let Some(s) = c.surface.as_ref().filter(|s| s.drawing) else {
        return;
    };
    if c.stroke.is_none()
        && let Some(f) = &c.factories
    {
        c.stroke = style(&f.draw, true)
    }
    if let Some(stroke) = &c.stroke {
        unsafe {
            s.target
                .DrawRoundedRectangle(&r.rounded(radius), s.ink(rgb, alpha), thickness, stroke)
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_canvas_ellipse(c: &mut Canvas, r: Rect, rgb: u32, alpha: f32) {
    if r.valid()
        && let Some(s) = c.active()
    {
        let ellipse = D2D1_ELLIPSE {
            point: Vector2 {
                X: r.x + r.width / 2.,
                Y: r.y + r.height / 2.,
            },
            radiusX: r.width / 2.,
            radiusY: r.height / 2.,
        };
        unsafe { s.target.FillEllipse(&ellipse, s.ink(rgb, alpha)) }
    }
}
#[unsafe(no_mangle)]
pub(super) extern "C" fn lens_canvas_line(
    c: &mut Canvas,
    x: f32,
    y: f32,
    x2: f32,
    y2: f32,
    rgb: u32,
    alpha: f32,
    thickness: f32,
) {
    if let Some(s) = c.active() {
        unsafe {
            s.target.DrawLine(
                Vector2 { X: x, Y: y },
                Vector2 { X: x2, Y: y2 },
                s.ink(rgb, alpha),
                thickness,
                None,
            )
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_canvas_sector(
    c: &mut Canvas,
    x: f32,
    y: f32,
    inner: f32,
    outer: f32,
    start: f32,
    sweep: f32,
    rgb: u32,
    alpha: f32,
) {
    if [x, y, inner, outer, start, sweep, alpha]
        .iter()
        .any(|v| !v.is_finite())
        || inner < 0.
        || outer <= inner
        || sweep <= 0.
        || sweep > 360.
    {
        return;
    }
    let Some((s, f, _)) = c.parts() else { return };
    unsafe {
        let Ok(path) = f.draw.CreatePathGeometry() else {
            return;
        };
        let Ok(sink) = path.Open() else { return };
        let rem = start % 360.;
        let start = if rem.abs() > 180. {
            rem - 360f32.copysign(rem)
        } else {
            rem
        };
        let point = |r: f32, degrees: f32| {
            let a = degrees * std::f32::consts::PI / 180.;
            Vector2 {
                X: x + a.sin() * r,
                Y: y - a.cos() * r,
            }
        };
        let arcs = (sweep / 180.).ceil() as i32;
        let step = sweep / arcs as f32;
        let add = |radius: f32, i: i32, direction| {
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: point(radius, start + i as f32 * step),
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.,
                sweepDirection: direction,
                arcSize: D2D1_ARC_SIZE_SMALL,
            })
        };
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        sink.BeginFigure(point(outer, start), D2D1_FIGURE_BEGIN_FILLED);
        for i in 1..=arcs {
            add(outer, i, D2D1_SWEEP_DIRECTION_CLOCKWISE)
        }
        if inner > 0. {
            sink.AddLine(point(inner, start + sweep));
            for i in (0..arcs).rev() {
                add(inner, i, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE)
            }
        } else {
            sink.AddLine(Vector2 { X: x, Y: y })
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        if sink.Close().is_ok() {
            s.target.FillGeometry(&path, s.ink(rgb, alpha), None)
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn lens_canvas_polygon(
    c: &mut Canvas,
    ptr: *const f32,
    n: usize,
    rgb: u32,
    alpha: f32,
    round: f32,
) {
    let Some((s, f, _)) = c.parts() else { return };
    if ptr.is_null()
        || n < 6
        || n % 2 != 0
        || !alpha.is_finite()
        || !round.is_finite()
        || round < 0.
    {
        return;
    }
    unsafe {
        let points = std::slice::from_raw_parts(ptr, n);
        if points.iter().any(|v| !v.is_finite()) {
            return;
        }
        let Ok(path) = f.draw.CreatePathGeometry() else {
            return;
        };
        let Ok(sink) = path.Open() else { return };
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        sink.BeginFigure(
            Vector2 {
                X: points[0],
                Y: points[1],
            },
            D2D1_FIGURE_BEGIN_FILLED,
        );
        for pair in points[2..].chunks_exact(2) {
            sink.AddLine(Vector2 {
                X: pair[0],
                Y: pair[1],
            })
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        if sink.Close().is_err() {
            return;
        }
        let path = if round > 0. {
            outline(&f.draw, &path, round).unwrap_or(path)
        } else {
            path
        };
        s.target.FillGeometry(&path, s.ink(rgb, alpha), None)
    }
}
