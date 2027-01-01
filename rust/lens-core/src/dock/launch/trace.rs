//! Per-launchpad opening and drag diagnostics. Only aggregate timing and
//! counts leave this state. A release can finish the drag while the current
//! pointer message is still unwinding, so flush only after its final sample.
use super::{Launch, Text};
use crate::dock::interaction::Page;
use std::fmt::Write;

#[repr(C)]
struct Start {
    now: f64,
    cpu: u64,
    count: usize,
    range: Page,
    page: i32,
    dpi: u32,
    width: u32,
    height: u32,
    timed: bool,
    frosted: bool,
    compact: bool,
    collection: bool,
    reduced: bool,
}
#[repr(C)]
struct Report {
    start: f64,
    refresh: f64,
    text: Text,
}
#[derive(Default)]
struct Counter {
    count: u64,
    total: f64,
    max: f64,
}
impl Counter {
    fn add(&mut self, ms: f64) {
        self.count += 1;
        self.total += ms;
        self.max = self.max.max(ms);
    }
    fn average(&self) -> f64 {
        self.total / self.count.max(1) as f64
    }
}
#[derive(Default)]
struct Metrics {
    releases: u64,
    pointer: Counter,
    last: Option<(f64, f64)>,
    distance: f64,
    frames: Counter,
    frame_at: f64,
    max_gap: f64,
    missed: u64,
    paint: Counter,
    draw: f64,
    readback: f64,
    upload: f64,
    compose: f64,
    drop: Counter,
    changes: u64,
    preview: Counter,
    copies: u64,
    items: u64,
    ghost: Counter,
    presented: bool,
}
struct Drag {
    start: Start,
    refresh: f64,
    outcome: Option<String>,
    metrics: Metrics,
}
pub(super) struct Trace {
    opening: Option<(f64, f64)>,
    refresh: f64,
    gaps: String,
    sequence: u64,
    drag: Option<Drag>,
    report: String,
}
impl Default for Trace {
    fn default() -> Self {
        Self {
            opening: None,
            refresh: 1000. / 60.,
            gaps: String::new(),
            sequence: 0,
            drag: None,
            report: String::new(),
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_launchpad_trace_open(a: &mut Launch, now: f64, hz: u32, reduced: bool) {
    let t = &mut a.trace;
    t.opening = (!reduced).then_some((now, 0.));
    t.gaps.clear();
    t.refresh = 1000. / (if hz > 1 { hz } else { 60 }) as f64;
}
#[unsafe(no_mangle)]
extern "C" fn lens_launchpad_trace_drag(a: &mut Launch, start: Start) {
    let t = &mut a.trace;
    t.sequence = t.sequence.wrapping_add(1);
    t.drag = Some(Drag {
        metrics: Metrics {
            frame_at: start.now,
            ..Default::default()
        },
        start,
        refresh: t.refresh,
        outcome: None,
    });
}
#[repr(u32)]
enum Sample {
    Pointer,
    Release,
    Frame,
    Paint,
    DropUpdate,
    GhostMove,
    Preview,
    Draw,
    Readback,
    Upload,
    Compose,
    DropChange,
    Ghost,
    Copy,
    DragFrame,
    OpenFrame,
}
const _: () = assert!(
    Sample::Pointer as u32 == 0
        && Sample::Release as u32 == 1
        && Sample::Frame as u32 == 2
        && Sample::Paint as u32 == 3
        && Sample::DropUpdate as u32 == 4
        && Sample::GhostMove as u32 == 5
        && Sample::Preview as u32 == 6
        && Sample::Draw as u32 == 7
        && Sample::Readback as u32 == 8
        && Sample::Upload as u32 == 9
        && Sample::Compose as u32 == 10
        && Sample::DropChange as u32 == 11
        && Sample::Ghost as u32 == 12
        && Sample::Copy as u32 == 13
        && Sample::DragFrame as u32 == 14
        && Sample::OpenFrame as u32 == 15
);

#[repr(C)]
struct Status {
    active: bool,
    pending: bool,
    opening: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_launchpad_trace_status(a: &Launch) -> Status {
    let t = &a.trace;
    Status {
        active: t.drag.as_ref().is_some_and(|d| d.outcome.is_none()),
        pending: t.drag.as_ref().is_some_and(|d| d.outcome.is_some()),
        opening: t.opening.is_some(),
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_launchpad_trace_sample(a: &mut Launch, kind: Sample, ms: f64, x: f64, y: f64) {
    let t = &mut a.trace;
    use Sample::*;
    if matches!(kind, OpenFrame) {
        if let Some((start, previous)) = &mut t.opening {
            if t.gaps.len() < 4096 {
                if *previous == 0. {
                    let _ = write!(t.gaps, " first={:.0}", ms - *start);
                } else if ms - *previous > t.refresh * 1.6 {
                    let _ = write!(t.gaps, " {:.0}@{:.0}", ms - *previous, *previous - *start);
                }
            }
            *previous = ms;
        }
        return;
    }
    let Some(d) = &mut t.drag else {
        return;
    };
    let m = &mut d.metrics;
    match kind {
        Pointer => {
            m.pointer.add(ms);
            if let Some((px, py)) = m.last.replace((x, y)) {
                m.distance += (x - px).hypot(y - py);
            }
        }
        Release => {
            m.releases += 1;
            m.pointer.add(ms);
        }
        Frame => m.frames.add(ms),
        Paint => m.paint.add(ms),
        DropUpdate => m.drop.add(ms),
        GhostMove => m.ghost.add(ms),
        Preview => m.preview.add(ms),
        Draw => m.draw += ms,
        Readback => m.readback += ms,
        Upload => m.upload += ms,
        Compose => m.compose += ms,
        DropChange => {
            if d.outcome.is_none() {
                m.changes += 1;
            }
        }
        Ghost => m.presented = ms != 0.,
        Copy => {
            m.copies += 1;
            m.items += ms as u64;
        }
        DragFrame => {
            if d.outcome.is_none() {
                if m.frame_at > 0. {
                    let gap = ms - m.frame_at;
                    m.max_gap = m.max_gap.max(gap);
                    m.missed += u64::from(gap > d.refresh * 1.6);
                }
                m.frame_at = ms;
            }
        }
        OpenFrame => {}
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_launchpad_trace_finish(a: &mut Launch, outcome: Text) {
    if let Some(d) = &mut a.trace.drag
        && d.outcome.is_none()
    {
        d.outcome = Some(String::from_utf8_lossy(outcome.slice()).into_owned());
    }
}
impl Trace {
    fn finish(&mut self, open: bool, now: f64, cpu: u64, timed: bool) -> Option<(f64, f64)> {
        if open {
            let (start, _) = self.opening.take()?;
            if !self.gaps.contains('@') {
                return None;
            }
            std::mem::swap(&mut self.gaps, &mut self.report);
            return Some((start, self.refresh));
        }
        self.drag.as_ref()?.outcome.as_ref()?;
        let d = self.drag.take()?;
        let s = d.start;
        let m = d.metrics;
        let cpu = if s.timed && timed {
            cpu.wrapping_sub(s.cpu) as f64 / 10000.
        } else {
            -1.
        };
        self.report = format!(
            concat!(
                "drag={} outcome={} duration_ms={:.1} ui_cpu_ms={:.1} dpi={} refresh_hz={:.1} material={} reduced_motion={} ",
                "compact={} collection={} panel_px={}x{} items={} page_items={} page_size={} page={}/{} ",
                "ghost={} pointer_moves={} pointer_releases={} pointer_avg_ms={:.3} pointer_max_ms={:.3} path_dip={:.1} ",
                "drop_updates={} drop_changes={} drop_avg_ms={:.3} drop_max_ms={:.3} frames={} slow_frame_gaps={} ",
                "frame_gap_max_ms={:.3} frame_avg_ms={:.3} frame_max_ms={:.3} paints={} paint_avg_ms={:.3} paint_max_ms={:.3} ",
                "draw_ms={:.3} readback_ms={:.3} upload_ms={:.3} compose_ms={:.3} preview_calls={} preview_source_items={} ",
                "preview_ms={:.3} preview_max_ms={:.3} ghost_moves={} ghost_ms={:.3} ghost_max_ms={:.3}"
            ),
            self.sequence,
            d.outcome?,
            (now - s.now).max(0.),
            cpu,
            s.dpi,
            1000. / d.refresh,
            if s.frosted { "frosted" } else { "liquid" },
            s.reduced as u8,
            s.compact as u8,
            s.collection as u8,
            s.width,
            s.height,
            s.count,
            s.range.count,
            s.range.size,
            s.page.saturating_add(1),
            s.range.pages,
            m.presented as u8,
            m.pointer.count - m.releases,
            m.releases,
            m.pointer.average(),
            m.pointer.max,
            m.distance,
            m.drop.count,
            m.changes,
            m.drop.average(),
            m.drop.max,
            m.frames.count,
            m.missed,
            m.max_gap,
            m.frames.average(),
            m.frames.max,
            m.paint.count,
            m.paint.average(),
            m.paint.max,
            m.draw,
            m.readback,
            m.upload,
            m.compose,
            m.copies,
            m.items,
            m.preview.total,
            m.preview.max,
            m.ghost.count,
            m.ghost.total,
            m.ghost.max
        );
        Some((s.now, d.refresh))
    }
}
// The UI thread copies the returned detail before its next call on Launch.
#[unsafe(no_mangle)]
extern "C" fn lens_launchpad_trace_report(
    a: &mut Launch,
    open: bool,
    now: f64,
    cpu: u64,
    timed: bool,
) -> Report {
    let result = a.trace.finish(open, now, cpu, timed);
    let text = if result.is_some() {
        a.trace.report.as_str()
    } else {
        ""
    };
    let (start, refresh) = result.unwrap_or_default();
    Report {
        start,
        refresh,
        text: Text {
            data: text.as_ptr(),
            len: text.len(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::{interaction::lens_launchpad_page, layout::lens_launchpad_grid};
    fn output(a: &mut Launch, open: bool) -> String {
        let report = lens_launchpad_trace_report(a, open, 180., 26000, true);
        String::from_utf8(report.text.slice().to_vec()).unwrap()
    }
    #[test]
    fn open_only_logs_drops_and_respects_reduced_motion() {
        let mut a = Launch::default();
        let sample =
            |a: &mut Launch, t| lens_launchpad_trace_sample(a, Sample::OpenFrame, t, 0., 0.);
        for reduced in [true, false] {
            lens_launchpad_trace_open(&mut a, 10., 100, reduced);
            sample(&mut a, 29.);
            sample(&mut a, 45.);
            sample(&mut a, 62.);
            assert_eq!(
                output(&mut a, true),
                if reduced { "" } else { " first=19 17@35" }
            );
            assert!(output(&mut a, true).is_empty());
        }
        lens_launchpad_trace_open(&mut a, 1., 0, false);
        sample(&mut a, 100.);
        assert!(output(&mut a, true).is_empty());
    }
    #[test]
    fn drag_counts_final_release_and_flushes_only_once() {
        let mut a = Launch::default();
        let grid = lens_launchpad_grid(520., 440., false, 100, false, false, true);
        let start = || Start {
            now: 100.,
            cpu: 1000,
            count: 4,
            range: lens_launchpad_page(&grid, 4, 0),
            page: 0,
            dpi: 96,
            width: 520,
            height: 440,
            timed: true,
            frosted: false,
            compact: false,
            collection: false,
            reduced: false,
        };
        lens_launchpad_trace_drag(&mut a, start());
        lens_launchpad_trace_sample(&mut a, Sample::Pointer, 1., 3., 4.);
        lens_launchpad_trace_sample(&mut a, Sample::Pointer, 2., 0., 0.);
        lens_launchpad_trace_sample(&mut a, Sample::DragFrame, 130., 0., 0.);
        assert!(output(&mut a, false).is_empty());
        let outcome = Text {
            data: b"cancel".as_ptr(),
            len: 6,
        };
        lens_launchpad_trace_finish(&mut a, outcome);
        lens_launchpad_trace_sample(&mut a, Sample::Release, 3., 0., 0.);
        let result = output(&mut a, false);
        assert!(result.contains("drag=1 outcome=cancel duration_ms=80.0 ui_cpu_ms=2.5"));
        assert!(result.contains("pointer_moves=2 pointer_releases=1 pointer_avg_ms=2.000 pointer_max_ms=3.000 path_dip=5.0"));
        assert!(result.contains("slow_frame_gaps=1 frame_gap_max_ms=30.000"));
        assert!(output(&mut a, false).is_empty());
        lens_launchpad_trace_drag(&mut a, start());
        lens_launchpad_trace_finish(&mut a, outcome);
        let result = output(&mut a, false);
        assert!(result.starts_with("drag=2 ") && result.contains("pointer_moves=0"));
    }
}
