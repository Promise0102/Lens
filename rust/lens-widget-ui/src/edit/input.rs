use super::*;

fn pack(x: i32, y: i32) -> isize {
    ((x as u16 as u32) | ((y as u16 as u32) << 16)) as i32 as isize
}
fn coords(l: isize) -> POINT {
    POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    }
}
fn pressed(vk: u16) -> bool {
    unsafe { GetKeyState(vk as i32) < 0 }
}

fn is_word(ch: u16) -> bool {
    let (mut kind, mut marks) = (0u16, 0u16);
    unsafe {
        GetStringTypeW(CT_CTYPE1, &ch, 1, &mut kind);
        GetStringTypeW(CT_CTYPE3, &ch, 1, &mut marks);
    }
    // A fallback font can shape a combining mark into its own cluster.
    kind as u32 & (C1_ALPHA | C1_DIGIT) != 0
        || ch == 95
        || marks as u32 & (C3_NONSPACING | C3_DIACRITIC | C3_VOWELMARK) != 0
}

impl Frame {
    fn line_message(&self, s: &State, msg: u32, w: usize, l: isize) -> isize {
        let mut count = 0;
        let lines = unsafe {
            let _ = self.layout.GetLineMetrics(None, &mut count);
            let mut rows = vec![DWRITE_LINE_METRICS::default(); count as usize];
            if count == 0
                || self
                    .layout
                    .GetLineMetrics(Some(&mut rows), &mut count)
                    .is_err()
            {
                return 0;
            }
            rows
        };
        if msg == EM_GETLINECOUNT {
            return count as isize;
        }
        let negative = (w as i32) < 0;
        let pos = if negative {
            s.active.get()
        } else {
            (w as u32).min(self.native_len)
        };
        let mut index = 0;
        let mut offset = 0;
        for line in lines.iter().take(lines.len() - 1) {
            if pos < offset + line.length {
                break;
            }
            index += 1;
            offset += line.length;
        }
        if msg == EM_LINEFROMCHAR {
            return index as isize;
        }
        let visible =
            |line: &DWRITE_LINE_METRICS| line.length.saturating_sub(line.newlineLength as u32);
        if msg == EM_LINELENGTH {
            if !negative {
                return visible(&lines[index]) as isize;
            }
            let (start, end) = s.range();
            let mut length = 0;
            offset = 0;
            for line in &lines {
                if offset <= end && offset + line.length > start {
                    let tail = offset + visible(line);
                    length += visible(line) - tail.min(end).saturating_sub(offset.max(start));
                }
                offset += line.length;
            }
            return length as isize;
        }
        let requested = if negative { index } else { w };
        if requested >= lines.len() {
            return if msg == EM_LINEINDEX { -1 } else { 0 };
        }
        let start = lines[..requested]
            .iter()
            .map(|line| line.length as usize)
            .sum::<usize>();
        if msg == EM_LINEINDEX {
            return start as isize;
        }
        if l == 0 {
            return 0;
        }
        // EM_GETLINE's first WORD is the caller's capacity, without a trailing NUL.
        unsafe {
            let dst = l as *mut u16;
            let len = usize::from(*dst).min(visible(&lines[requested]) as usize);
            let Some(segment) = self.text.get(start..start + len) else {
                return 0;
            };
            std::ptr::copy_nonoverlapping(segment.as_ptr(), dst, len);
            len as isize
        }
    }
    fn char_message(&self, s: &State, msg: u32, w: usize, l: isize) -> isize {
        if msg == EM_POSFROMCHAR {
            if w > self.native_len as usize {
                return -1;
            }
            let Some((x, y, _)) = self.point(self.display_position(s, w as u32)) else {
                return -1;
            };
            return pack(
                (self.rect.left as f32 + x - s.scroll_x.get()).round() as _,
                (self.rect.top as f32 + y - s.scroll_y.get()).round() as _,
            );
        }
        let p = coords(l);
        let index = self.hit(s, p.x as f32, p.y as f32);
        let line = self
            .point(index)
            .map_or(0, |(_, y, m)| (y / m.height.max(1.)) as i32);
        pack(index as i32, line)
    }
    fn word(&self, s: &State, x: f32, y: f32) -> (u32, u32) {
        let (_, cluster) = self.cluster(s, x, y);
        let length = self.text.len() as u32;
        let mut a = cluster.textPosition.min(length);
        let mut b = a + cluster.length.min(length - a);
        if a < length && is_word(self.text[a as usize]) {
            while a > 0
                && let Some((_, _, adj)) = self.point(a - 1)
            {
                if adj.textPosition >= a || !is_word(self.text[adj.textPosition as usize]) {
                    break;
                }
                a = adj.textPosition;
            }
            while b < length
                && let Some((_, _, adj)) = self.point(b)
            {
                let next = adj.textPosition + adj.length;
                if next <= b
                    || adj.textPosition >= length
                    || !is_word(self.text[adj.textPosition as usize])
                {
                    break;
                }
                b = next.min(length);
            }
        }
        (self.native_position(s, a), self.native_position(s, b))
    }
}

impl State {
    fn menu(&self, mut pos: POINT) {
        unsafe {
            let (start, end) = self.range();
            let editable = IsWindowEnabled(self.hwnd) != 0 && self.style() & ES_READONLY == 0;
            let selected = start != end;
            let password = self.style() & ES_PASSWORD != 0;
            if pos.x == -1 && pos.y == -1 {
                GetCaretPos(&mut pos);
                ClientToScreen(self.hwnd, &mut pos);
            }
            let items = [
                (
                    w!("撤销"),
                    editable && self.native(EM_CANUNDO, 0, 0) != 0,
                    WM_UNDO,
                ),
                (w!("剪切"), editable && selected && !password, WM_CUT),
                (w!("复制"), selected && !password, WM_COPY),
                (
                    w!("粘贴"),
                    editable && IsClipboardFormatAvailable(CF_UNICODETEXT as u32) != 0,
                    WM_PASTE,
                ),
                (w!("删除"), editable && selected, WM_CLEAR),
                (
                    w!("全选"),
                    self.native(WM_GETTEXTLENGTH, 0, 0) > 0,
                    EM_SETSEL,
                ),
            ];
            let actions: [Action; 6] = std::array::from_fn(|i| Action {
                label: items[i].0.0,
                command: i as u32 + 1,
                enabled: items[i].1,
            });
            let command = (self.menu)(self.hwnd, pos, actions.as_ptr(), actions.len());
            if self.alive.get()
                && command != 0
                && let Some(&(_, true, msg)) = items.get(command as usize - 1)
            {
                SendMessageW(self.hwnd, msg, 0, if msg == EM_SETSEL { -1 } else { 0 });
            }
        }
    }
    fn scroll(&self, msg: u32, w: usize, l: isize) -> isize {
        let Some(frame) = Frame::build(self) else {
            return 0;
        };
        let line = self.line_height.get();
        if msg == EM_LINESCROLL {
            self.scroll_x
                .set(self.scroll_x.get() + w as i32 as f32 * line * 0.5);
            self.scroll_y
                .set(self.scroll_y.get() + l as i32 as f32 * line);
        } else if msg == WM_MOUSEWHEEL {
            self.scroll_y.set(
                self.scroll_y.get() - (w >> 16) as i16 as f32 / WHEEL_DELTA as f32 * 3. * line,
            );
        } else {
            let (offset, page) = if msg == WM_HSCROLL {
                (&self.scroll_x, frame.width)
            } else {
                (&self.scroll_y, frame.height)
            };
            let pos = offset.get();
            offset.set(match w as u16 as i32 {
                SB_LINEUP => pos - line,
                SB_LINEDOWN => pos + line,
                SB_PAGEUP => pos - page,
                SB_PAGEDOWN => pos + page,
                SB_TOP => 0.,
                SB_BOTTOM => 10_000_000.,
                SB_THUMBTRACK | SB_THUMBPOSITION => (w >> 16) as u16 as f32,
                _ => pos,
            });
        }
        self.sync(false);
        self.invalidate();
        if msg == EM_SCROLL { pack(0, 1) } else { 1 }
    }
    fn select_mouse(&self, msg: u32, p: POINT) {
        if msg != WM_MOUSEMOVE {
            unsafe {
                SetFocus(self.hwnd);
            }
            if !self.alive.get() {
                return;
            }
            unsafe {
                SetCapture(self.hwnd);
            }
            self.dragging.set(true);
            self.selection();
        }
        let Some(frame) = Frame::build(self) else {
            return;
        };
        let (x, y) = (p.x as f32, p.y as f32);
        let (anchor, active) = if msg == WM_LBUTTONDBLCLK {
            frame.word(self, x, y)
        } else {
            let index = frame.hit(self, x, y);
            (
                if msg == WM_MOUSEMOVE || pressed(VK_SHIFT) {
                    self.anchor.get()
                } else {
                    index
                },
                index,
            )
        };
        self.set_selection(anchor, active);
        self.sync(true);
        self.invalidate();
    }
    fn select_key(&self, vk: u16) {
        let Some(frame) = Frame::build(self) else {
            return;
        };
        self.selection();
        if let Some((mut x, mut y, m)) = frame.point(self.active.get()) {
            match vk {
                VK_UP => y -= m.height,
                VK_DOWN => y += m.height,
                VK_PRIOR => y -= frame.height,
                VK_NEXT => y += frame.height,
                VK_HOME => x = -10_000_000.,
                VK_END => x = 10_000_000.,
                _ => return,
            }
            let index = frame.hit(
                self,
                frame.rect.left as f32 + x - self.scroll_x.get(),
                frame.rect.top as f32 + y + m.height * 0.5 - self.scroll_y.get(),
            );
            self.set_selection(
                if pressed(VK_SHIFT) {
                    self.anchor.get()
                } else {
                    index
                },
                index,
            );
            self.sync(true);
            self.invalidate();
        }
    }
    pub(super) fn input(&self, msg: u32, w: usize, l: isize) -> Option<isize> {
        match msg {
            EM_GETLINECOUNT | EM_LINEINDEX | EM_LINEFROMCHAR | EM_LINELENGTH | EM_GETLINE => {
                return Some(Frame::build(self).map_or(0, |f| f.line_message(self, msg, w, l)));
            }
            EM_SETCUEBANNER => {
                let text = if l == 0 {
                    Vec::new()
                } else {
                    unsafe { PCWSTR(l as _).as_wide().to_owned() }
                };
                self.cue.replace(text);
                self.cue_focused.set(w != 0);
                self.invalidate();
            }
            WM_CONTEXTMENU => {
                self.menu(coords(l));
                return Some(0);
            }
            EM_POSFROMCHAR | EM_CHARFROMPOS => {
                return Some(Frame::build(self).map_or(-1, |f| f.char_message(self, msg, w, l)));
            }
            EM_GETFIRSTVISIBLELINE => {
                if self.multiline {
                    return Some((self.scroll_y.get() / self.line_height.get().max(1.)) as isize);
                }
                return Some(Frame::build(self).map_or(0, |f| {
                    f.hit(self, f.rect.left as f32, f.rect.top as f32) as isize
                }));
            }
            EM_SCROLLCARET => {
                self.selection();
                self.sync(true);
                self.invalidate();
                return Some(0);
            }
            EM_LINESCROLL | WM_MOUSEWHEEL | WM_VSCROLL | WM_HSCROLL | EM_SCROLL => {
                return Some(self.scroll(msg, w, l));
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MOUSEMOVE
                if msg != WM_MOUSEMOVE || self.dragging.get() =>
            {
                self.select_mouse(msg, coords(l));
                return Some(0);
            }
            WM_LBUTTONUP if self.dragging.replace(false) => {
                unsafe {
                    if GetCapture() == self.hwnd {
                        ReleaseCapture();
                    }
                }
                return Some(0);
            }
            WM_CAPTURECHANGED => self.dragging.set(false),
            WM_KEYDOWN if w == b'A' as usize && pressed(VK_CONTROL) => {
                self.set_selection(0, self.native(WM_GETTEXTLENGTH, 0, 0) as u32);
                self.sync(true);
                self.invalidate();
                return Some(0);
            }
            WM_KEYDOWN
                if !self.composing.get()
                    && self.multiline
                    && matches!(
                        w as u16,
                        VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT | VK_HOME | VK_END
                    )
                    && !pressed(VK_CONTROL) =>
            {
                self.select_key(w as u16);
                return Some(0);
            }
            WM_IME_STARTCOMPOSITION => {
                self.selection();
                self.composing.set(true);
                self.composition_start
                    .set(self.anchor.get().min(self.active.get()));
            }
            WM_IME_COMPOSITION => {
                if l as u32 & GCS_RESULTSTR != 0 {
                    self.composition.borrow_mut().clear();
                    self.composition_cursor.set(0);
                } else if l as u32 & GCS_COMPSTR != 0 {
                    self.read_composition()
                }
            }
            WM_IME_ENDCOMPOSITION => {
                self.composing.set(false);
                self.composition.borrow_mut().clear();
            }
            _ => {}
        }
        None
    }
}
