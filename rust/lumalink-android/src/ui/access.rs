//! The Android host shapes private strings and exposes focusable views. The
//! same Rust frame supplies text constraints, final glyph placement, pointer
//! hit targets and accessible bounds, including unavailable actions.
use super::{Frame, Op, Panel, Rect};

pub(super) const PROBE: i32 = 0x200;
pub(super) const MEASURE: i32 = 0x400;
const LOCAL: i32 = 0x10000;

impl<'a> Panel<'a> {
    pub(super) fn height(&self, slot: usize, minimum: f32) -> f32 {
        self.data["heights"]
            .as_array()
            .and_then(|v| v.get(slot))
            .and_then(|value| value.as_f64())
            .map_or(minimum, |h| minimum.max(h as f32))
    }
    pub(super) fn action_height(&self, key: &str, minimum: f32) -> f32 {
        self.action(key)
            .map_or(minimum, |(id, _, _)| self.height(id as usize + 3, minimum))
    }
    // Slots 0..3 are heading, detail, status and hint. Remaining slots are
    // indexed by action ID, independent of which actions are visible.
    pub(super) fn local(
        &mut self,
        slot: usize,
        text: &'a str,
        rect: Rect,
        size: f32,
        color: u32,
        style: i32,
    ) {
        let Rect(x, y, width, _) = rect;
        if self.flag("shaped") {
            if !text.is_empty() && width > 0. {
                self.frame.ops.push(Op::Text(
                    "",
                    [x, y, width, size],
                    color,
                    // Bits 0..3 carry style, 4..15 the private slot,
                    // bits 18..20 a line limit, bit 21 a monospace face.
                    LOCAL | (slot as i32) << 4 | (style & 15) | ((style & 240) << 14),
                ));
            }
        } else {
            self.text(text, x, y, width, size, color, style & 7);
        }
    }
    pub(super) fn local_action(
        &mut self,
        key: &str,
        rect: Rect,
        size: f32,
        color: u32,
        style: i32,
    ) {
        if let Some((id, label, _)) = self.action(key) {
            self.local(id as usize + 3, label, rect, size, color, style)
        }
    }
}

impl Frame<'_> {
    pub(super) fn mirror(&mut self, w: f32) {
        for (rect, _) in self.targets.iter_mut().chain(&mut self.disabled) {
            rect.0 = w - rect.0 - rect.2;
        }
        for op in &mut self.ops {
            match op {
                Op::Box(r, _, _) | Op::Paragraph(r, _) => r.0 = w - r.0 - r.2,
                Op::Line(points, _, _) => {
                    points[0] = w - points[0];
                    points[2] = w - points[2];
                }
                Op::Text(_, b, _, _) => b[0] = w - b[0] - b[2],
            }
        }
    }

    pub(super) fn constraints(&self, n: usize) -> Vec<f32> {
        let mut values = vec![0.; n * 3];
        for op in &self.ops {
            if let Op::Text(_, [_, _, width, size], _, tag) = op {
                if tag & LOCAL == 0 {
                    continue;
                }
                let i = ((tag & 0xffff) >> 4) as usize;
                if i < n {
                    let style = tag & 15 | ((tag >> 14) & 240);
                    values[3 * i..3 * i + 3].copy_from_slice(&[*width, *size, style as f32]);
                }
            }
        }
        values
    }

    pub(super) fn bounds(&self, count: usize) -> Vec<f32> {
        let mut values = vec![0.; count * 4];
        for (r, id) in self.targets.iter().chain(&self.disabled) {
            if *id > 0 && (*id as usize) <= count && r.1 + r.3 <= self.height + 0.01 {
                let i = (*id as usize - 1) * 4;
                values[i..i + 4].copy_from_slice(&[r.0, r.1, r.2, r.3]);
            }
        }
        values
    }
}
