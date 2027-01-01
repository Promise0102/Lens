use super::*;

pub(super) struct Frame {
    pub layout: IDWriteTextLayout,
    pub text: Vec<u16>,
    pub rect: RECT,
    pub native_len: u32,
    pub placeholder: bool,
    pub width: f32,
    pub height: f32,
    inserted: u32,
}

fn composed(text: &mut Vec<u16>, start: u32, composition: &[u16]) -> u32 {
    let start = (start as usize).min(text.len());
    // Some services update EDIT eagerly, others supply preedit only in HIMC.
    if text[start..].starts_with(composition) {
        return 0;
    }
    text.splice(start..start, composition.iter().copied());
    composition.len() as u32
}

impl Frame {
    pub fn build(s: &State) -> Option<Self> {
        unsafe {
            if !s.alive.get() {
                return None;
            }
            let mut rect = RECT::default();
            GetClientRect(s.hwnd, &mut rect);
            let style = s.style();
            if s.kind == Kind::Edit {
                let mut edit = RECT::default();
                s.native(EM_GETRECT, 0, addr(&mut edit));
                if edit.right > edit.left && edit.bottom > edit.top {
                    rect.left = edit.left;
                    rect.right = edit.right;
                    // A single-line EDIT's native GDI rectangle is only one
                    // line tall. Keep its margins, center in the client area.
                    if s.multiline {
                        rect.top = edit.top;
                        rect.bottom = edit.bottom;
                    }
                }
            }
            let n = u32::try_from(s.native(WM_GETTEXTLENGTH, 0, 0)).ok()?;
            let mut text = vec![0u16; n as usize + 1];
            let count = s.native(WM_GETTEXT, text.len(), text.as_mut_ptr() as isize);
            text.truncate(count.max(0) as usize);
            let native_len = text.len() as u32;
            let placeholder = s.kind == Kind::Edit
                && text.is_empty()
                && !s.composing.get()
                && !s.cue.borrow().is_empty()
                && (s.cue_focused.get() || GetFocus() != s.hwnd);
            if placeholder {
                text = s.cue.borrow().clone();
            }
            if s.checkbox() {
                rect.left += (rect.bottom - rect.top).min(20) + 4;
            }
            let inserted = if s.composing.get() {
                composed(
                    &mut text,
                    s.composition_start.get(),
                    &s.composition.borrow(),
                )
            } else {
                0
            };
            if s.kind == Kind::Edit && style & ES_PASSWORD != 0 {
                let mask = s.native(EM_GETPASSWORDCHAR, 0, 0) as u16;
                text.fill(if mask == 0 { 0x25cf } else { mask });
            }
            let lf = font(s.native(WM_GETFONT, 0, 0));
            let name = if lf.lfFaceName[0] == 0 {
                w!("Microsoft YaHei UI")
            } else {
                PCWSTR(lf.lfFaceName.as_ptr())
            };
            let weight = if lf.lfWeight == 0 {
                400
            } else {
                lf.lfWeight.clamp(100, 900)
            };
            let size = if lf.lfHeight == 0 {
                13.
            } else {
                lf.lfHeight.unsigned_abs() as f32
            };
            let format = s
                .write
                .CreateTextFormat(
                    name,
                    None,
                    DWRITE_FONT_WEIGHT(weight),
                    if lf.lfItalic != 0 {
                        DWRITE_FONT_STYLE_ITALIC
                    } else {
                        DWRITE_FONT_STYLE_NORMAL
                    },
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!(""),
                )
                .ok()?;
            let wrap = s.multiline && style & ES_AUTOHSCROLL == 0;
            let _ = format.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            let align = match s.kind {
                Kind::Edit if style & ES_CENTER != 0 => DWRITE_TEXT_ALIGNMENT_CENTER,
                Kind::Edit if style & ES_RIGHT != 0 => DWRITE_TEXT_ALIGNMENT_TRAILING,
                Kind::Button if !s.checkbox() => DWRITE_TEXT_ALIGNMENT_CENTER,
                Kind::Label if style as u32 & SS_TYPEMASK == SS_CENTER => {
                    DWRITE_TEXT_ALIGNMENT_CENTER
                }
                Kind::Label if style as u32 & SS_TYPEMASK == SS_RIGHT => {
                    DWRITE_TEXT_ALIGNMENT_TRAILING
                }
                _ => DWRITE_TEXT_ALIGNMENT_LEADING,
            };
            let _ = format.SetTextAlignment(align);
            let _ = format.SetParagraphAlignment(if s.multiline || s.kind == Kind::Label {
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR
            } else {
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER
            });
            let width = (rect.right - rect.left).max(1) as f32;
            let height = (rect.bottom - rect.top).max(1) as f32;
            let layout = s
                .write
                .CreateTextLayout(
                    &text,
                    &format,
                    width,
                    if s.multiline { 10_000_000. } else { height },
                )
                .ok()?;
            if s.composing.get() && !s.composition.borrow().is_empty() {
                let _ = layout.SetUnderline(
                    true,
                    DWRITE_TEXT_RANGE {
                        startPosition: s.composition_start.get().min(text.len() as _),
                        length: s.composition.borrow().len() as _,
                    },
                );
            }
            Some(Self {
                layout,
                text,
                rect,
                native_len,
                placeholder,
                width,
                height,
                inserted,
            })
        }
    }
    pub fn display_position(&self, s: &State, pos: u32) -> u32 {
        if !s.composing.get() || pos < s.composition_start.get() {
            return pos;
        }
        if pos == s.composition_start.get() {
            pos + s
                .composition_cursor
                .get()
                .min(s.composition.borrow().len() as _)
        } else {
            pos + self.inserted
        }
    }
    pub fn native_position(&self, s: &State, pos: u32) -> u32 {
        (pos - self
            .inserted
            .min(pos.saturating_sub(s.composition_start.get())))
        .min(self.native_len)
    }
    pub fn point(&self, pos: u32) -> Option<(f32, f32, DWRITE_HIT_TEST_METRICS)> {
        let (mut x, mut y, mut m) = (0., 0., DWRITE_HIT_TEST_METRICS::default());
        unsafe {
            self.layout
                .HitTestTextPosition(pos.min(self.text.len() as _), false, &mut x, &mut y, &mut m)
                .ok()?;
        }
        Some((x, y, m))
    }
    pub fn cluster(&self, s: &State, x: f32, y: f32) -> (bool, DWRITE_HIT_TEST_METRICS) {
        let mut metrics = DWRITE_HIT_TEST_METRICS::default();
        let (mut trailing, mut inside) = Default::default();
        unsafe {
            let _ = self.layout.HitTestPoint(
                x - self.rect.left as f32 + s.scroll_x.get(),
                y - self.rect.top as f32 + s.scroll_y.get(),
                &mut trailing,
                &mut inside,
                &mut metrics,
            );
        }
        (trailing.as_bool(), metrics)
    }
    pub fn hit(&self, s: &State, x: f32, y: f32) -> u32 {
        let (trailing, m) = self.cluster(s, x, y);
        self.native_position(
            s,
            if trailing {
                m.textPosition + m.length
            } else {
                m.textPosition
            },
        )
    }
}

impl State {
    pub(super) fn sync(&self, reveal: bool) {
        if !self.alive.get() || self.kind != Kind::Edit || self.syncing.replace(true) {
            return;
        }
        if let Some(frame) = Frame::build(self)
            && let Some((x, y, m)) = frame.point(frame.display_position(self, self.active.get()))
        {
            self.line_height.set(m.height.max(1.));
            let (mut sx, mut sy) = (self.scroll_x.get(), self.scroll_y.get());
            if reveal {
                if x < sx {
                    sx = x
                } else if x - sx >= frame.width - 1. {
                    sx = x - frame.width + 2.
                }
                if self.multiline {
                    if y < sy {
                        sy = y
                    } else if y + m.height - sy > frame.height {
                        sy = y + m.height - frame.height
                    }
                }
            }
            let mut text = DWRITE_TEXT_METRICS::default();
            unsafe {
                let _ = frame.layout.GetMetrics(&mut text);
                // Center/right alignment can put the first glyph left of zero.
                sx = sx.clamp(
                    text.left.min(0.),
                    (text.left + text.widthIncludingTrailingWhitespace - frame.width + 2.).max(0.),
                );
                sy = sy.clamp(0., (text.height - frame.height).max(0.));
                self.scroll_x.set(sx);
                self.scroll_y.set(sy);
                let style = self.style() as u32;
                for (flag, axis, size, page, pos) in [
                    (WS_VSCROLL, SB_VERT, text.height, frame.height, sy),
                    (
                        WS_HSCROLL,
                        SB_HORZ,
                        text.widthIncludingTrailingWhitespace,
                        frame.width,
                        sx,
                    ),
                ] {
                    if style & flag != 0 && self.alive.get() {
                        let info = SCROLLINFO {
                            cbSize: size_of::<SCROLLINFO>() as _,
                            fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                            nMax: size.ceil() as i32,
                            nPage: page as _,
                            nPos: pos as _,
                            ..Default::default()
                        };
                        SetScrollInfo(self.hwnd, axis, &info, 1);
                    }
                }
                if self.alive.get() && GetFocus() == self.hwnd {
                    let height = (m.height.ceil() as i32).max(1);
                    if self.caret_height.replace(height) != height {
                        DestroyCaret();
                        CreateCaret(self.hwnd, null_mut(), 1, height);
                        ShowCaret(self.hwnd);
                    }
                    let caret = POINT {
                        x: (frame.rect.left as f32 + x - sx).round() as _,
                        y: (frame.rect.top as f32 + y - sy).round() as _,
                    };
                    SetCaretPos(caret.x, caret.y);
                    let context = ImmGetContext(self.hwnd);
                    if !context.is_null() {
                        let composition = COMPOSITIONFORM {
                            dwStyle: CFS_POINT,
                            ptCurrentPos: caret,
                            ..Default::default()
                        };
                        ImmSetCompositionWindow(context, &composition);
                        let candidate = CANDIDATEFORM {
                            dwStyle: CFS_EXCLUDE,
                            ptCurrentPos: caret,
                            rcArea: RECT {
                                left: caret.x,
                                top: caret.y,
                                right: caret.x + 1,
                                bottom: caret.y + height,
                            },
                            ..Default::default()
                        };
                        ImmSetCandidateWindow(context, &candidate);
                        ImmReleaseContext(self.hwnd, context);
                    }
                }
            }
        }
        self.syncing.set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preedit_matches_native_or_inserts_once() {
        let mut text = "前后".encode_utf16().collect::<Vec<_>>();
        let ime = "组合🐱".encode_utf16().collect::<Vec<_>>();
        assert_eq!(composed(&mut text, 1, &ime), 4);
        assert_eq!(composed(&mut text, 1, &ime), 0);
        assert_eq!(String::from_utf16(&text).unwrap(), "前组合🐱后");
    }
}
