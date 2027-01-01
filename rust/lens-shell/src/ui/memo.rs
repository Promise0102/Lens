//! Multi-line text input for task notes. Text offsets are Unicode scalar
//! positions. The host enforces its limit in UTF-16 code units.
use super::{canvas::*, collections::Name, *};
use std::ops::Range;

const ROWS: usize = 8;
const LINE: f32 = 24.;
const CELL: f32 = 8.35;

fn cells(c: char) -> usize {
    match c {
        '\t' => 4,
        '\r' | '\n' => 0,
        c if c.is_ascii() => 1,
        _ => 2,
    }
}
impl Name {
    fn rows(&self) -> Vec<Range<usize>> {
        let mut start = 0;
        let mut width = 0;
        let mut lines = vec![];
        for (i, &c) in self.chars.iter().enumerate() {
            if c == '\n' || width + cells(c) > 58 {
                lines.push(start..i);
                start = i + usize::from(c == '\n');
                width = 0;
            }
            width += cells(c);
        }
        lines.push(start..self.chars.len());
        lines
    }
    fn line(&self, rows: &[Range<usize>]) -> usize {
        let row = rows
            .partition_point(|line| line.start <= self.cursor)
            .saturating_sub(1);
        if self.wrap_end && row > 0 && rows[row - 1].end == self.cursor {
            row - 1
        } else {
            row
        }
    }
    fn insert_memo(&mut self, c: char) {
        if self.selected {
            *self = Self::default();
        }
        if self.chars.iter().map(|ch| ch.len_utf16()).sum::<usize>() + c.len_utf16() <= 10_000 {
            self.wrap_end = false;
            self.chars.insert(self.cursor, c);
            self.cursor += 1;
        }
    }
    fn move_lines(&mut self, amount: isize) {
        let rows = self.rows();
        let here = self.line(&rows);
        let next = here.saturating_add_signed(amount).min(rows.len() - 1);
        let column = self.cursor - rows[here].start;
        let row = &rows[next];
        self.cursor = (row.start + column).min(row.end);
        self.wrap_end = self.cursor == row.end;
        self.selected = false;
    }
}
fn first_line(current: usize, len: usize) -> usize {
    current
        .saturating_sub(ROWS / 2)
        .min(len.saturating_sub(ROWS))
}
impl Ui {
    pub(super) fn memo(&self) -> bool {
        self.prompt == Some(Prompt::Edit(board::SCOPE, "notes"))
    }
    pub(super) fn memo_text(&mut self, c: char) {
        if self.board_writable() && (!c.is_control() || c == '\n') {
            self.name.insert_memo(c);
        }
    }
    pub(super) fn memo_click(&mut self, field: Box2, x: f32, y: f32) {
        let rows = self.name.rows();
        let start = first_line(self.name.line(&rows), rows.len());
        let line = start + ((y - field.y - 9.) / LINE) as usize;
        let index = line.min(rows.len() - 1);
        let row = &rows[index];
        let mut left = field.x + 12.;
        self.name.cursor = row.start;
        for &c in &self.name.chars[row.clone()] {
            let step = CELL * cells(c) as f32;
            if x < left + step / 2. {
                break;
            }
            self.name.cursor += 1;
            left += step;
        }
        self.name.selected = false;
        self.name.wrap_end = self.name.cursor == row.end;
    }
    pub(super) fn memo_key(&mut self, key: u32) -> Option<Action> {
        match key {
            0x2000d => return self.answer(true),
            27 => return self.answer(false),
            9 | 0x10009 => self.select_focus(key != 9),
            13 | 0x1000d => self.memo_text('\n'),
            38 => self.name.move_lines(-1),
            40 => self.name.move_lines(1),
            33 => self.name.move_lines(-(ROWS as isize)),
            34 => self.name.move_lines(ROWS as isize),
            0x20024 | 0x20023 => {
                self.name.wrap_end = false;
                self.name.key(key & 255);
            }
            35 | 36 => {
                let rows = self.name.rows();
                let line = self.name.line(&rows);
                let row = &rows[line];
                self.name.cursor = if key == 36 { row.start } else { row.end };
                self.name.wrap_end = key == 35;
                self.name.selected = false;
            }
            8 | 46 if !self.board_writable() => {}
            _ => {
                if matches!(key, 8 | 46 | 37 | 39 | 0x20041) {
                    self.name.wrap_end = false;
                }
                self.name.key(key)
            }
        }
        None
    }
}
impl Scene<'_> {
    pub fn memo_field(&mut self, b: Box2) {
        let editor = &self.ui.name;
        let rows = editor.rows();
        let current = editor.line(&rows);
        let first = first_line(current, rows.len());
        let focused = self.ui.focus == "dialog/name";
        self.hit(b, "dialog/name", Control::NameField);
        self.panel(b, 10., TILE, if focused { ACCENT } else { EDGE });
        for (i, line) in rows.iter().enumerate().skip(first).take(ROWS) {
            let y = b.y + 9. + (i - first) as f32 * LINE;
            if editor.selected && focused {
                self.fill(rect(b.x + 6., y, b.w - 12., LINE), 4., 0x77536ef2);
            }
            // GDI+ fonts disagree on glyph advances. Use the exact same cell
            // positions for painting, hit testing, and the insertion caret.
            let mut left = b.x + 12.;
            let mut caret = left;
            for pos in line.clone() {
                let c = editor.chars[pos];
                let advance = CELL * cells(c) as f32;
                if !c.is_whitespace() {
                    self.font(
                        rect(left - 4., y, advance + 8., LINE),
                        &c.to_string(),
                        15.,
                        TEXT,
                        false,
                        1,
                        if c.is_ascii() { "Consolas" } else { "" },
                    );
                }
                left += advance;
                if pos < editor.cursor {
                    caret = left;
                }
            }
            if focused && !editor.selected && current == i {
                self.fill(rect(caret, y + 3., 1.5, LINE - 6.), 0., ACCENT);
            }
        }
        if rows.len() > ROWS {
            let height = b.h - 16.;
            self.fill(
                rect(
                    b.right() - 8.,
                    b.y + 8. + height * first as f32 / rows.len() as f32,
                    3.,
                    (height * ROWS as f32 / rows.len() as f32).max(3.),
                ),
                1.5,
                ACCENT,
            );
        }
        let length: usize = editor.chars.iter().map(|c| c.len_utf16()).sum();
        self.label(
            rect(b.x, b.end() + 20., b.w - 310., 36.),
            &format!("{} / 10000", length),
            13.,
            if length >= 10_000 { ACCENT } else { DIM },
            false,
            0,
        );
    }
}

#[cfg(test)]
#[test]
fn wrapped_caret_has_consistent_hit_targets_and_newlines_start_at_column_zero() {
    let mut ui = Ui::new();
    let text = format!("短\n{}🧰后续\n\n末行", "汉".repeat(28));
    ui.name = Name::selected(&text, 10000);
    let rows = ui.name.rows();
    assert_eq!(rows, [0..1, 2..31, 31..33, 34..34, 35..37]);
    let field = rect(0., 0., 546., 210.);
    ui.memo_click(field, 533., 12. + LINE);
    assert_eq!(ui.name.cursor, 31);
    assert_eq!(ui.name.line(&rows), 1);
    ui.memo_key(36);
    assert_eq!(ui.name.cursor, 2);
    ui.memo_key(35);
    assert_eq!(ui.name.cursor, 31);
    assert_eq!(ui.name.line(&rows), 1);
    ui.memo_click(field, 12., 12. + LINE * 2.);
    assert_eq!(ui.name.cursor, 31);
    assert_eq!(ui.name.line(&rows), 2);
    ui.memo_key(40);
    assert_eq!(ui.name.cursor, 34);
    assert_eq!(ui.name.raw(), text);
}
