use super::*;

impl Center {
    fn navigate(&mut self, to: Page, q: &Queue, e: &mut Effects) {
        self.page = to;
        self.ui = Interaction::default();
        self.failed = false;
        self.devices = Value::Null;
        self.motion.slide = if to == Page::Main { -6. } else { 6. };
        self.motion.ink = 0.;
        self.motion.lift = 0.;
        e.animate = true;
        e.place = true;
        q.send("view", &json!(to.name()));
        e.bluetooth = true;
    }
    fn change(&mut self, key: &str, value: Value, q: &Queue, e: &mut Effects, now: u64) {
        if let Some(target) = key.strip_prefix("light:") {
            let Some(source) = screens(&self.state).iter().find(|m| id(m) == target) else {
                return;
            };
            for monitor in screens(&self.state) {
                // External linkage is explicit, and cannot include a built-in screen.
                if id(monitor) != target && (!self.link || internal(source) || internal(monitor)) {
                    continue;
                }
                let name = light(monitor);
                if self.value(&name) == &value && !failed(&self.state, monitor) {
                    continue;
                }
                if q.send("brightness", &json!({"id":id(monitor),"level":value})) {
                    self.pending
                        .insert(name, (value.clone(), now.saturating_add(2500)));
                    e.check_ms = 1200;
                }
            }
        } else if q.send(key, &value) {
            if matches!(key, "volume" | "mute") {
                self.pending
                    .insert(key.to_owned(), (value, now.saturating_add(2500)));
            } else if key == "bluetooth" {
                self.devices = Value::Null;
            }
        }
        e.redraw = true;
    }
    fn activate(&mut self, action: Action, q: &Queue, e: &mut Effects, now: u64) {
        e.redraw = true;
        match action {
            Action::Page(to) => self.navigate(to, q, e),
            Action::Link if self.can_link() => {
                self.link = !self.link;
                e.animate = true;
            }
            Action::Rescan => {
                if q.send("brightness-rescan", &json!(self.topology)) {
                    self.full_read = Some(now);
                    self.scanned = self.topology
                }
            }
            Action::Preset(target, n) => {
                self.change(&format!("light:{target}"), json!(n), q, e, now)
            }
            Action::Select(target) => {
                if screens(&self.state).iter().any(|m| id(m) == target)
                    && q.send("display", &json!(target))
                {
                    self.state["brightness"]["display"] = Value::String(target);
                }
            }
            Action::Battery => e.battery = true,
            Action::Password(ssid) => e.password = q.ssid.send(&ssid),
            Action::OutputPicker => {
                self.ui.picker = !self.ui.picker;
                self.ui.scroll = 0;
                self.ui.focus = None;
                self.ui.hover = None;
                self.motion.ink = 0.;
                self.motion.lift = if self.ui.picker { 5. } else { 0. };
                e.animate = self.ui.picker;
            }
            Action::Settings => {
                e.settings = match self.page {
                    Page::Wifi if !self.available("wifi") && self.state["wifiAdapter"] == false => {
                        2
                    }
                    Page::Wifi => 1,
                    Page::Bluetooth => 3,
                    Page::Brightness => 4,
                    _ => 5,
                };
            }
            Action::Send(key, value) => {
                self.change(key, value, q, e, now);
                if key == "output" {
                    self.ui.picker = false;
                    self.ui.focus = None;
                    self.ui.hover = None;
                    self.motion.ink = 0.;
                }
            }
            _ => {}
        }
    }
    pub(super) fn hit(&self, x: f32, y: f32) -> Option<usize> {
        self.ui
            .hits
            .iter()
            .rposition(|h| contains(h.area, x, y - self.motion.slide))
            .filter(|&i| self.ui.hits[i].enabled)
    }
    fn hover(&mut self, index: Option<usize>, e: &mut Effects) {
        if self.ui.hover == index {
            return;
        }
        self.ui.hover = index;
        if let Some(i) = index {
            self.ui.highlight = self.ui.hits[i].area;
            e.track = true;
            self.motion.ink = 0.18;
        }
        e.animate = true;
    }
    fn slide(&mut self, x: f32, q: &Queue, e: &mut Effects, now: u64) {
        if let Some((key, left)) = self.ui.drag.clone() {
            let n = ((x - left) * 100. / (289. - left)).round().clamp(0., 100.) as i32;
            self.change(&key, json!(n), q, e, now)
        }
    }
    fn wheel(
        &mut self,
        x: f32,
        y: f32,
        delta: i32,
        ctrl: bool,
        q: &Queue,
        e: &mut Effects,
        now: u64,
    ) {
        if self.ui.drag.is_some() {
            return;
        }
        if let Some(i) = self.hit(x, y)
            && let Action::Slider(key, _) = self.ui.hits[i].action.clone()
            && key.starts_with("light:")
        {
            if key != self.ui.wheel_id {
                self.ui.wheel_id = key.clone();
                self.ui.remainder = 0;
            }
            self.ui.remainder += delta;
            let n = self.ui.remainder / 120;
            self.ui.remainder %= 120;
            if n != 0 {
                let level = (self.level(&key) + n * if ctrl { 1 } else { 5 }).clamp(0, 100);
                self.change(&key, json!(level), q, e, now);
            }
        } else if self.ui.picker || self.page != Page::Main {
            self.ui.scroll = self
                .ui
                .scroll
                .saturating_add_signed(-(delta / 120) as isize);
            self.ui.focus = None;
            self.ui.pressed = None;
            self.hover(None, e);
            e.redraw = true;
        }
    }
    fn key(&mut self, key: i32, shift: bool, q: &Queue, e: &mut Effects, now: u64) {
        let count = self.ui.hits.len();
        if key == 27 {
            if self.ui.picker {
                self.activate(Action::OutputPicker, q, e, now)
            } else if self.page != Page::Main {
                self.activate(Action::Page(Page::Main), q, e, now)
            } else {
                e.close = true;
            }
        } else if count > 0
            && (key == 9 || ((self.page != Page::Main || self.ui.picker) && matches!(key, 38 | 40)))
        {
            let prev = key == 38 || (key == 9 && shift);
            let start =
                self.ui
                    .focus
                    .filter(|i| *i < count)
                    .unwrap_or(if prev { 0 } else { count - 1 });
            self.ui.focus = (1..=count)
                .map(|n| (start + if prev { count - n } else { n }) % count)
                .find(|i| self.ui.hits[*i].enabled);
            e.redraw = true;
        } else if let Some(hit) = self
            .ui
            .focus
            .and_then(|i| self.ui.hits.get(i))
            .filter(|h| h.enabled)
        {
            if matches!(key, 13 | 32) {
                self.activate(hit.action.clone(), q, e, now);
            } else if let Action::Slider(target, _) = hit.action.clone() {
                let n = match key {
                    36 => 0,
                    35 => 100,
                    39 | 38 => self.level(&target) + 1,
                    37 | 40 => self.level(&target) - 1,
                    _ => return,
                };
                self.change(&target, json!(n.clamp(0, 100)), q, e, now);
            }
        }
    }
    fn display_changed(&mut self, e: &mut Effects) {
        self.reserved = 0;
        if !self.shown {
            return;
        }
        self.disconnect(e);
        self.topology = self.topology.wrapping_add(1);
        self.full_read = None;
        self.pending.retain(|key, _| !key.starts_with("light:"));
        if let Some(b) = self
            .state
            .get_mut("brightness")
            .and_then(Value::as_object_mut)
        {
            if let Some(list) = b.get_mut("displays").and_then(Value::as_array_mut) {
                list.retain(internal)
            }
            b.remove("failed");
        }
        e.place = true;
        e.redraw = true;
        e.check_ms = 550;
    }
}

#[repr(i32)]
#[allow(dead_code)] // Constructed by the native message adapter.
pub enum Input {
    Down,
    Move,
    Leave,
    Up,
    Cancel,
    Wheel,
    Key,
    Display,
    Refresh,
    SettingsFailed,
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_center_input(
    c: &mut Center,
    q: &Queue,
    msg: Input,
    x: f32,
    y: f32,
    code: i32,
    modifier: bool,
    now: u64,
) -> Effects {
    let mut e = Effects::default();
    if matches!(msg, Input::Display) {
        c.display_changed(&mut e);
        return e;
    }
    if !c.shown {
        return e;
    }
    c.expire(now);
    match msg {
        Input::Down => {
            let i = c.hit(x, y);
            c.ui.focus = i;
            c.ui.pressed = i.map(|index| (index, c.ui.hits[index].action.clone()));
            if let Some((_, Action::Slider(key, left))) = &c.ui.pressed {
                c.ui.drag = Some((key.clone(), *left));
                e.capture = true;
                c.slide(x, q, &mut e, now);
            } else if i.is_none() && c.ui.picker {
                c.activate(Action::OutputPicker, q, &mut e, now);
            } else {
                e.redraw = true
            }
        }
        Input::Move if c.ui.drag.is_some() => c.slide(x, q, &mut e, now),
        Input::Move => c.hover(c.hit(x, y), &mut e),
        Input::Leave => c.hover(None, &mut e),
        Input::Up => {
            let pressed = c.ui.pressed.take();
            if c.ui.drag.is_some() {
                c.slide(x, q, &mut e, now);
                c.ui.drag = None;
                e.release = true;
            } else if let Some((i, action)) = pressed {
                // A refreshed row may now represent a different device.
                if c.hit(x, y) == Some(i) && c.ui.hits[i].action == action {
                    c.activate(action, q, &mut e, now)
                }
                e.redraw = true;
            }
        }
        Input::Cancel => {
            c.ui.drag = None;
            c.ui.pressed = None;
        }
        Input::Wheel => c.wheel(x, y, code.clamp(-32768, 32767), modifier, q, &mut e, now),
        Input::Key => c.key(code, modifier, q, &mut e, now),
        Input::Refresh if c.reserved > 0 => {
            c.reserved = 0;
            e.place = c.page == Page::Main;
            e.redraw = e.place;
        }
        Input::SettingsFailed => {
            c.failed = true;
            e.redraw = true;
        }
        _ => {}
    }
    e
}
