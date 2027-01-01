//! Popup state and timer policy. The adapter supplies native coordinates and
//! applies returned effects after the borrow ends, including nested dispatch.
pub use super::super::canvas::Bounds;
pub use super::{Menu, Point};
use super::{
    model::{Kind, Node},
    *,
};
use std::ffi::c_void;
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Session {
    view: Menu,
    node: *const Node,
    pub origin: Point,
    pub height: i32,
    pressed: i32,
    pub result: u32,
    pub done: bool,
    pub keep_focus: bool,
    child_open: bool,
    parent_armed: bool,
}

#[unsafe(no_mangle)]
extern "C" fn lens_menu_init(
    node: &Node,
    dpi: u32,
    anchor: Point,
    work: Bounds,
    parent_left: i32,
    keep_focus: bool,
) -> Session {
    let kind = node.kind as i32;
    let (width, row_height) = if node.compact {
        (176, 30)
    } else if node.kind == Kind::Root {
        (250, 42)
    } else if lens_menu_action(kind) {
        (190, 32)
    } else {
        (170, 32)
    };
    let mut view = Menu {
        items: node.rows.as_ptr(),
        len: node.rows.len(),
        kind,
        scale: if dpi == 0 { 1. } else { f64::from(dpi) / 96. },
        width,
        row_height,
        offset: 0,
        visible: 0,
        hover: -1,
        compact: node.compact,
    };
    let layout = lens_menu_layout(&view, work.bottom - work.top, node.percent);
    view.width = layout.width;
    view.visible = layout.visible;
    view.offset = layout.offset;
    // SAFETY: the node and its descriptors are owned by the caller's modal root.
    let height = unsafe { lens_menu_height(&view) };
    let origin = lens_menu_position(&view, anchor, work, parent_left, height);
    Session {
        view,
        node,
        origin,
        height,
        pressed: -1,
        result: 0,
        done: false,
        keep_focus,
        child_open: false,
        parent_armed: false,
    }
}

#[repr(i32)]
#[derive(Clone, Copy, PartialEq)]
pub enum EventKind {
    Move,
    Leave,
    OpenTimer,
    ParentTimer,
    CloseTimer,
    Wheel,
    LeftDown,
    RightDown,
    Release,
    Key,
    Cancel,
    CaptureLost,
    ChildDone,
}
#[repr(C)]
pub struct Event {
    pub kind: EventKind,
    pub param: i32,
    pub point: Point,
    pub parent_point: Point,
    pub client: Bounds,
    pub parent_rect: Bounds,
    parent: *const Menu,
}
#[derive(Default)]
#[repr(C)]
pub struct Effects {
    child: *const Node,
    pub origin: Point,
    // A negative delay cancels the native timer. Zero leaves it untouched.
    pub open_ms: i32,
    pub close_ms: i32,
    pub parent_ms: i32,
    pub repaint: bool,
    pub parent_move: bool,
    pub close_parent: bool,
    pub unhandled: bool,
}
impl Effects {
    pub fn child(&self) -> *const c_void {
        self.child.cast()
    }
}
impl Event {
    pub fn new(kind: EventKind) -> Self {
        Self {
            kind,
            param: 0,
            point: Point::default(),
            parent_point: Point::default(),
            client: Bounds::default(),
            parent_rect: Bounds::default(),
            parent: std::ptr::null(),
        }
    }

    fn changed_parent_row(&self) -> bool {
        if !self
            .parent_rect
            .contains(self.parent_point.x, self.parent_point.y)
        {
            return false;
        }
        // SAFETY: the parent's modal dispatch is suspended until the child returns.
        unsafe {
            self.parent.as_ref().is_some_and(|p| {
                lens_menu_hit(p, self.parent_point.x, self.parent_point.y) != p.hover
            })
        }
    }
    fn near(&self, rect: Bounds) -> bool {
        self.point.x >= rect.left.saturating_sub(48)
            && self.point.x < rect.right.saturating_add(48)
            && self.point.y >= rect.top.saturating_sub(48)
            && self.point.y < rect.bottom.saturating_add(48)
    }
}
impl Session {
    /// # Safety
    /// The menu tree returned by lens_menu_new must outlive this session,
    /// every copy of its view and all nested popup dispatch.
    pub unsafe fn start(
        node: *const c_void,
        dpi: u32,
        anchor: Point,
        work: Bounds,
        parent_left: i32,
        keep_focus: bool,
    ) -> Self {
        lens_menu_init(
            unsafe { &*node.cast::<Node>() },
            dpi,
            anchor,
            work,
            parent_left,
            keep_focus,
        )
    }
    pub fn width(&self) -> i32 {
        self.view.width
    }
    pub fn hover_item(&self) -> i32 {
        self.view.hover
    }
    pub fn scale(&self) -> f64 {
        self.view.scale
    }
    pub fn view(&self) -> &Menu {
        &self.view
    }
    pub fn dispatch(&mut self, mut event: Event, parent: Option<&Self>) -> Effects {
        event.parent = parent.map_or(std::ptr::null(), |s| &s.view);
        lens_menu_event(self, &event)
    }

    fn open(&mut self, index: i32, out: &mut Effects) {
        if self.child_open {
            return;
        }
        // SAFETY: modal host keeps the complete tree alive across recursive calls.
        let node = unsafe { &*self.node };
        let Some(child) = node.child(index) else {
            return;
        };
        self.child_open = true;
        out.child = child;
        out.origin = Point {
            x: self.view.width - self.view.px(10),
            y: unsafe { lens_menu_item(&self.view, index) }.top,
        };
    }
    fn finish(&mut self, command: u32) {
        if command != 0 {
            self.result = command;
        }
        self.done = true;
    }
    fn hover(&mut self, index: i32, out: &mut Effects) {
        self.view.hover = index;
        out.repaint = true;
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_menu_event(s: &mut Session, e: &Event) -> Effects {
    use EventKind::*;
    let mut out = Effects::default();
    let action = lens_menu_action(s.view.kind);
    let inside = e.client.contains(e.point.x, e.point.y);
    // SAFETY: lens_menu_init references the immutable rows of a live root.
    let hit = |view: &Menu| unsafe { lens_menu_hit(view, e.point.x, e.point.y) };
    match e.kind {
        Move => {
            let row = hit(&s.view);
            if action {
                out.close_ms = -1;
                let leaving = row < 0 && e.changed_parent_row();
                // Repeated moves must not postpone the 90 ms handoff.
                if leaving != s.parent_armed {
                    out.parent_ms = if leaving { 90 } else { -1 };
                    s.parent_armed = leaving;
                }
            }
            if row != s.view.hover {
                s.hover(row, &mut out);
                out.open_ms = if s
                    .view
                    .items()
                    .get(row as usize)
                    .is_some_and(|item| item.command == 0 && lens_menu_action(item.submenu))
                {
                    180
                } else {
                    -1
                };
            }
        }
        Leave if s.child_open => {}
        Leave if action => out.close_ms = 3000,
        Leave => {
            out.open_ms = -1;
            s.hover(-1, &mut out);
        }
        OpenTimer => {
            out.open_ms = -1;
            s.open(s.view.hover, &mut out);
        }
        ParentTimer => {
            out.parent_ms = -1;
            s.parent_armed = false;
            if !inside && e.changed_parent_row() {
                s.finish(0);
                out.parent_move = true;
            }
        }
        CloseTimer => {
            out.close_ms = -1;
            if !e.near(e.client) && !e.near(e.parent_rect) {
                s.finish(0);
            }
        }
        Wheel => {
            let next = lens_menu_scroll(&s.view, e.param);
            if next >= 0 {
                s.view.offset = next;
                s.hover(-1, &mut out);
            }
        }
        LeftDown | RightDown => {
            if !inside {
                s.finish(0);
                out.close_parent =
                    action && !e.parent_rect.contains(e.parent_point.x, e.parent_point.y);
            } else if e.kind == LeftDown {
                s.pressed = hit(&s.view);
            }
        }
        Release | Key => {
            let mouse = e.kind == Release;
            let (key, index) = if mouse {
                (0, hit(&s.view))
            } else {
                (e.param as u32, -1)
            };
            let input = unsafe { lens_menu_input(&s.view, key, s.pressed, index) };
            if mouse {
                s.pressed = -1;
            }
            match input.kind {
                0 => out.unhandled = !mouse,
                2 => s.finish(input.command),
                3 => {
                    s.hover(input.index, &mut out);
                    s.view.offset = input.offset;
                }
                4 => s.open(input.index, &mut out),
                _ => {}
            }
        }
        Cancel => s.finish(0),
        CaptureLost => {
            if s.keep_focus {
                s.finish(0);
            }
        }
        ChildDone => {
            s.child_open = false;
            if e.param != 0 {
                s.finish(e.param as u32);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{EventKind::*, *};
    const SCREEN: Bounds = Bounds {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    fn event(kind: EventKind) -> Event {
        Event {
            kind,
            param: 0,
            point: Point { x: 40, y: 25 },
            parent_point: Point::default(),
            client: SCREEN,
            parent_rect: SCREEN,
            parent: std::ptr::null(),
        }
    }
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn event_abi_matches_windows_host() {
        assert_eq!(size_of::<Session>(), 88);
        assert_eq!(size_of::<Event>(), 64);
        assert_eq!(size_of::<Effects>(), 32);
        assert_eq!(size_of::<Motion>(), 40);
    }
    #[test]
    fn click_needs_matching_press_and_propagates_outside_the_parent() {
        let mut node = Node::new(Kind::Material);
        node.choice("A", 8, false);
        node.choice("B", 9, true);
        let mut s = lens_menu_init(&node, 96, Point::default(), SCREEN, 0, false);
        lens_menu_event(&mut s, &event(LeftDown));
        let mut e = event(Release);
        e.point.y = 60;
        lens_menu_event(&mut s, &e);
        assert!(!s.done && s.pressed == -1);
        e.kind = RightDown;
        e.point.x = -1;
        e.parent_point.x = -10;
        assert!(lens_menu_event(&mut s, &e).close_parent && s.done);
        let mut s = lens_menu_init(&node, 96, Point::default(), SCREEN, 0, false);
        lens_menu_event(&mut s, &event(LeftDown));
        lens_menu_event(&mut s, &event(Release));
        assert!(s.done && s.result == 8);
    }
    #[test]
    fn timer_handoff_does_not_rearm_or_steal_parent_selection() {
        let mut root = Node::new(Kind::Root);
        let mut child = Node::new(Kind::Material);
        child.choice("材质", 7, true);
        root.sub("材质", model::Icon::Material, child);
        root.action("关闭", 1, model::Icon::Close);
        let mut parent = lens_menu_init(&root, 96, Point::default(), SCREEN, 0, false);
        assert_eq!(lens_menu_event(&mut parent, &event(Move)).open_ms, 180);
        let output = lens_menu_event(&mut parent, &event(OpenTimer));
        assert_eq!(output.origin, Point { x: 240, y: 8 });
        assert!(
            lens_menu_event(&mut parent, &event(OpenTimer))
                .child
                .is_null()
        );
        let mut s = lens_menu_init(root.child(0).unwrap(), 96, output.origin, SCREEN, 0, false);
        let mut e = event(Move);
        e.point.x = -4;
        e.parent_point = Point { x: 200, y: 60 };
        e.parent = &parent.view;
        assert_eq!(lens_menu_event(&mut s, &e).parent_ms, 90);
        assert_eq!(lens_menu_event(&mut s, &e).parent_ms, 0);
        e.kind = ParentTimer;
        assert!(lens_menu_event(&mut s, &e).parent_move && s.done);
        assert!(!parent.done);
        lens_menu_event(&mut parent, &event(ChildDone));
        assert!(!parent.done && !parent.child_open);
    }
    #[test]
    fn child_selection_and_capture_loss() {
        let mut root = Node::new(Kind::Root);
        root.action("关闭", 1, model::Icon::Close);
        let mut s = lens_menu_init(&root, 144, Point::default(), SCREEN, 0, false);
        assert_eq!((s.view.width, s.height), (375, 87));
        lens_menu_event(&mut s, &event(CaptureLost));
        assert!(!s.done);
        let mut e = event(ChildDone);
        e.param = 1461;
        lens_menu_event(&mut s, &e);
        lens_menu_event(&mut s, &event(Cancel));
        assert!(s.done && s.result == 1461);
        let mut s = lens_menu_init(&root, 120, Point::default(), SCREEN, 0, true);
        lens_menu_event(&mut s, &event(CaptureLost));
        assert!(s.done);
    }
    #[test]
    fn submenu_close_padding_is_in_physical_pixels() {
        let n = Node::new(Kind::WeatherCity);
        let mut s = lens_menu_init(&n, 192, Point::default(), SCREEN, 0, false);
        assert_eq!(lens_menu_event(&mut s, &event(Leave)).close_ms, 3000);
        let mut e = event(CloseTimer);
        e.point.x = -48;
        lens_menu_event(&mut s, &e);
        assert!(!s.done);
        e.point.x = -49;
        lens_menu_event(&mut s, &e);
        assert!(s.done);
    }
}
