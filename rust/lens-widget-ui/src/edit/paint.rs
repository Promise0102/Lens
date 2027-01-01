use super::*;
use ::windows::Win32::{Foundation::RECT as WinRect, Graphics::Gdi::HDC as WinDC};

struct SavedDc(HDC, i32);
impl Drop for SavedDc {
    fn drop(&mut self) {
        unsafe {
            RestoreDC(self.0, self.1);
        }
    }
}

impl State {
    unsafe fn button(&self, dc: HDC, mut glyph: RECT) {
        unsafe {
            let flags = self.native(BM_GETSTATE, 0, 0) as u32;
            let enabled = IsWindowEnabled(self.hwnd) != 0;
            let checkbox = self.checkbox();
            let checked = checkbox && self.native(BM_GETCHECK, 0, 0) as u32 == BST_CHECKED;
            if checkbox {
                let side = (glyph.bottom - glyph.top).min(20);
                glyph.right = glyph.left + side;
                glyph.top += (glyph.bottom - glyph.top - side) / 2;
                glyph.bottom = glyph.top + side;
            }
            let theme = OpenThemeData(self.hwnd, w!("BUTTON").0);
            if theme != 0 {
                let state = if checkbox {
                    let normal = if !enabled {
                        CBS_UNCHECKEDDISABLED
                    } else if flags & BST_PUSHED != 0 {
                        CBS_UNCHECKEDPRESSED
                    } else if flags & BST_HOT != 0 {
                        CBS_UNCHECKEDHOT
                    } else {
                        CBS_UNCHECKEDNORMAL
                    };
                    normal
                        + if checked {
                            CBS_CHECKEDNORMAL - CBS_UNCHECKEDNORMAL
                        } else {
                            0
                        }
                } else if !enabled {
                    PBS_DISABLED
                } else if flags & BST_PUSHED != 0 {
                    PBS_PRESSED
                } else if flags & BST_HOT != 0 {
                    PBS_HOT
                } else if self.style() & BS_TYPEMASK == BS_DEFPUSHBUTTON {
                    PBS_DEFAULTED
                } else {
                    PBS_NORMAL
                };
                DrawThemeBackground(
                    theme,
                    dc,
                    if checkbox { BP_CHECKBOX } else { BP_PUSHBUTTON },
                    state,
                    &glyph,
                    null(),
                );
                CloseThemeData(theme);
            } else {
                let mut state = if checkbox {
                    DFCS_BUTTONCHECK
                } else {
                    DFCS_BUTTONPUSH
                };
                if !enabled {
                    state |= DFCS_INACTIVE
                }
                if checked {
                    state |= DFCS_CHECKED
                }
                if flags & BST_PUSHED != 0 {
                    state |= DFCS_PUSHED
                }
                DrawFrameControl(dc, &mut glyph, DFC_BUTTON, state);
            }
        }
    }

    unsafe fn highlight(&self, frame: &Frame, origin: Vector2, start: u32, end: u32) {
        unsafe {
            if start >= end || (GetFocus() != self.hwnd && self.style() & ES_NOHIDESEL == 0) {
                return;
            }
            let brush = |id| {
                self.target
                    .CreateSolidColorBrush(&color(GetSysColor(id), 255), None)
            };
            let (Ok(selection), Ok(ink)) = (brush(COLOR_HIGHLIGHT), brush(COLOR_HIGHLIGHTTEXT))
            else {
                return;
            };
            let mut count = 0;
            let _ = frame.layout.HitTestTextRange(
                start,
                end - start,
                origin.X,
                origin.Y,
                None,
                &mut count,
            );
            if count > 0 {
                let mut ranges = vec![DWRITE_HIT_TEST_METRICS::default(); count as usize];
                if frame
                    .layout
                    .HitTestTextRange(
                        start,
                        end - start,
                        origin.X,
                        origin.Y,
                        Some(&mut ranges),
                        &mut count,
                    )
                    .is_ok()
                {
                    for r in ranges.iter().take(count as usize) {
                        self.target.FillRectangle(
                            &D2D_RECT_F {
                                left: r.left,
                                top: r.top,
                                right: r.left + r.width,
                                bottom: r.top + r.height,
                            },
                            &selection,
                        );
                    }
                }
            }
            let _ = frame.layout.SetDrawingEffect(
                &ink,
                DWRITE_TEXT_RANGE {
                    startPosition: start,
                    length: end - start,
                },
            );
        }
    }

    pub(super) fn render(&self, dc: HDC) -> Option<()> {
        let frame = Frame::build(self)?;
        unsafe {
            let mut client = RECT::default();
            GetClientRect(self.hwnd, &mut client);
            if client.right <= 0 || client.bottom <= 0 {
                return Some(());
            }
            let _saved = SavedDc(dc, SaveDC(dc));
            let enabled = IsWindowEnabled(self.hwnd) != 0;
            let bg = if self.kind == Kind::Edit {
                COLOR_WINDOW
            } else {
                COLOR_BTNFACE
            };
            SetTextColor(
                dc,
                GetSysColor(if enabled {
                    COLOR_WINDOWTEXT
                } else {
                    COLOR_GRAYTEXT
                }),
            );
            SetBkColor(dc, GetSysColor(bg));
            let msg = match self.kind {
                Kind::Edit if enabled && self.style() & ES_READONLY == 0 => WM_CTLCOLOREDIT,
                Kind::Button => WM_CTLCOLORBTN,
                _ => WM_CTLCOLORSTATIC,
            };
            let owner = GetParent(self.hwnd);
            let brush = if !owner.is_null() {
                SendMessageW(owner, msg, dc as _, self.hwnd as _) as HBRUSH
            } else {
                null_mut()
            };
            if !self.alive.get() {
                return None;
            }
            FillRect(
                dc,
                &client,
                if brush.is_null() {
                    GetSysColorBrush(bg)
                } else {
                    brush
                },
            );
            if self.kind == Kind::Button {
                self.button(dc, client);
            }
            let mut clip = RECT::default();
            if GetClipBox(dc, &mut clip) == NULLREGION {
                return Some(());
            }
            let client = WinRect {
                left: client.left,
                top: client.top,
                right: client.right,
                bottom: client.bottom,
            };
            self.target.BindDC(WinDC(dc), &client).ok()?;
            let foreground = if frame.placeholder {
                GetSysColor(COLOR_GRAYTEXT)
            } else {
                GetTextColor(dc)
            };
            let ink = self
                .target
                .CreateSolidColorBrush(&color(foreground, 255), None)
                .ok()?;
            let region = D2D_RECT_F {
                left: clip.left.max(frame.rect.left) as f32,
                top: clip.top.max(frame.rect.top) as f32,
                right: clip.right.min(frame.rect.right) as f32,
                bottom: clip.bottom.min(frame.rect.bottom) as f32,
            };
            let origin = Vector2 {
                X: frame.rect.left as f32 - self.scroll_x.get(),
                Y: frame.rect.top as f32 - self.scroll_y.get(),
            };
            let (start, end) = if self.kind == Kind::Edit {
                self.range()
            } else {
                (0, 0)
            };
            self.target
                .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            self.target.BeginDraw();
            self.target
                .PushAxisAlignedClip(&region, D2D1_ANTIALIAS_MODE_ALIASED);
            self.highlight(&frame, origin, start, end);
            self.target
                .DrawTextLayout(origin, &frame.layout, &ink, D2D1_DRAW_TEXT_OPTIONS_NONE);
            self.target.PopAxisAlignedClip();
            let result = self.target.EndDraw(None, None).ok();
            if self.kind == Kind::Button
                && self.native(BM_GETSTATE, 0, 0) as u32 & BST_FOCUS != 0
                && self.native(WM_QUERYUISTATE, 0, 0) as u32 & UISF_HIDEFOCUS == 0
            {
                let mut focus = RECT {
                    left: client.left,
                    top: client.top,
                    right: client.right,
                    bottom: client.bottom,
                };
                InflateRect(&mut focus, -4, -4);
                DrawFocusRect(dc, &focus);
            }
            result
        }
    }
}
