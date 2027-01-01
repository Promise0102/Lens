//! Project player times without copying text or synthesizing word timing.
use super::super::c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Line {
    start: f64,
    end: f64,
    blank: bool,
}

#[repr(C)]
struct Lines {
    context: *const c_void,
    count: usize,
    read: extern "C" fn(*const c_void, usize) -> Line,
}
impl Lines {
    fn at(&self, index: usize) -> Line {
        debug_assert!(index < self.count);
        (self.read)(self.context, index)
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_island_line_at(lines: Lines, position: f64) -> usize {
    let mut selected = lines.count;
    let mut end = 0.;
    for i in 0..lines.count {
        let line = lines.at(i);
        if line.start > position + 0.15 {
            break;
        }
        selected = i;
        end = if line.end > line.start {
            line.end
        } else {
            line.start + 8.
        };
    }
    if position > end + 3. {
        lines.count
    } else {
        selected
    }
}

#[repr(C)]
#[derive(Default, Clone, Copy, Debug, PartialEq)]
struct Cue {
    index: usize,
    end: f64,
}

// BrimDeck.Core/Lyrics.cs, WithoutShortGaps (Apache-2.0). Short blank markers
// can extend the preceding row. Explicit breaks and a final stop are retained.
fn project(lines: Lines, cues: &mut [Cue]) -> usize {
    let mut next_text = 0;
    let mut count = 0;
    let mut any_text = false;
    for i in 0..lines.count {
        let line = lines.at(i);
        if line.blank {
            next_text = next_text.max(i + 1);
            while next_text < lines.count && lines.at(next_text).blank {
                next_text += 1;
            }
            if next_text < lines.count {
                let start = lines.at(next_text).start;
                if start - line.start < 5. {
                    if count > 0 && cues[count - 1].end == line.start {
                        cues[count - 1].end = start;
                    }
                    continue;
                }
            }
        } else {
            any_text = true;
        }
        let end = if line.end > line.start {
            line.end
        } else if i + 1 < lines.count {
            lines.at(i + 1).start
        } else {
            line.start + 8.
        };
        cues[count] = Cue { index: i, end };
        count += 1;
    }
    if any_text { count } else { 0 }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_island_cue_times(lines: Lines, output: *mut Cue) -> usize {
    if lines.count == 0 || output.is_null() || lines.count > isize::MAX as usize / size_of::<Cue>()
    {
        return 0;
    }
    // The caller allocates a separate output vector of exactly lines.count entries.
    let cues = unsafe { std::slice::from_raw_parts_mut(output, lines.count) };
    project(lines, cues)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input(rows: &[Line]) -> Lines {
        extern "C" fn read(ctx: *const c_void, i: usize) -> Line {
            unsafe { *ctx.cast::<Line>().add(i) }
        }
        Lines {
            context: rows.as_ptr().cast(),
            count: rows.len(),
            read,
        }
    }
    fn row(start: f64, blank: bool) -> Line {
        Line {
            start,
            end: start,
            blank,
        }
    }

    #[test]
    fn preserves_long_breaks_and_the_final_stop() {
        let mut out = [Cue::default(); 6];
        let rows = [
            row(0., false),
            row(2., true),
            row(3., false),
            row(5., true),
            row(10., false),
            row(12., true),
        ];
        assert_eq!(project(input(&rows), &mut out), 5);
        assert_eq!(
            out[..5]
                .iter()
                .map(|c| (c.index, c.end))
                .collect::<Vec<_>>(),
            [(0, 3.), (2, 5.), (3, 10.), (4, 12.), (5, 20.)]
        );
        assert_eq!(project(input(&[row(1., true)]), &mut out), 0);
    }
    #[test]
    fn line_boundaries_include_the_grace_interval() {
        let rows = [row(1., false), row(17., false)];
        let at = |t| lens_island_line_at(input(&rows), t);
        assert_eq!(
            [at(0.84), at(0.85), at(12.), at(12.01), at(16.85)],
            [2, 0, 0, 2, 1]
        );
    }
}
