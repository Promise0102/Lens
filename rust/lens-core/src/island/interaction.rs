//! Resolve overlay precedence and gesture routing from the same surfaces
//! used for painting. Page-specific controls are looked up only after these
//! gates pass, so an entering page cannot accidentally activate its contents.
use super::motion::lens_island_radius;
use super::navigation::{
    CLIPBOARD, FILES, HISTORY, HOME, REMINDER, Tabs, lens_island_page, lens_island_tab_hit,
};
use super::paint::Rect;
use super::shape::lens_island_distance;

const BLANK: i32 = 299;
const LINK: i32 = -2;
const PAGE: i32 = -3;
pub(super) const RESUME: i32 = 9;

#[repr(C)]
#[derive(Default)]
pub struct Pointer {
    tabs: Tabs,
    w: f32,
    h: f32,
    shape: f32,
    expansion: f32,
    fade: f32,
    reserve: f32,
    link: bool,
    copy: bool,
    notice: bool,
    expanded: bool,
    message: bool,
    activate: bool,
    media: bool,
    left: bool,
    right: bool,
    detail: bool,
    resume: Rect,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_pointer(p: &Pointer, x: f32, y: f32) -> i32 {
    let w = p.w;
    if !(0.0..w).contains(&x)
        || !(0.0..p.h).contains(&y)
        || lens_island_distance(x, y, w, p.h, lens_island_radius(p.h), p.shape) > 0.
    {
        return -1;
    }
    if p.link {
        return if p.expansion < 0.94 || p.fade < 0.92 {
            BLANK
        } else {
            LINK
        };
    }
    if p.copy {
        return BLANK;
    }
    if p.notice && !p.expanded {
        if p.message {
            if x >= w - 43. && y <= 38. {
                return 410;
            }
            if x < 59. && p.activate {
                return 413;
            }
        }
        return 400;
    }
    if !p.expanded && p.reserve > 0. {
        if p.left && x < 120. {
            return 600;
        }
        if p.right && x > w - 120. {
            return 601;
        }
    }
    if p.detail {
        if p.expansion < 0.9 {
            return 412;
        }
        if p.message && p.activate && y < 53. && x >= 14. && x < w - 60. {
            return 413;
        }
        if (18.0..44.).contains(&y) && x >= w - 42. && x < w - 16. {
            return 410;
        }
        return 412;
    }
    if !p.expanded {
        return if p.resume.contains(x, y) { RESUME } else { 0 };
    }
    let resizing = p.expansion < 0.9;
    if resizing && p.fade >= 0.99 {
        return 0;
    }
    let tab = lens_island_tab_hit(p.tabs, x, y);
    if tab >= 0 {
        return tab;
    }
    if resizing {
        return BLANK;
    }
    if p.tabs.page == HISTORY && w >= 454. && x >= w - 42. && y < 32. {
        return 8;
    }
    if p.tabs.page == REMINDER && (54.0..78.).contains(&y) && x >= w - 76. {
        return 540;
    }
    PAGE
}

#[repr(C)]
#[derive(Default)]
pub struct Expansion {
    tabs: Tabs,
    window: bool,
    expanded: bool,
    open: bool,
    hover: bool,
    detail: bool,
    transient: bool,
    activate: bool,
    message: bool,
    copy: bool,
    home: bool,
}
#[repr(u32)]
#[derive(PartialEq, Debug)]
pub enum Action {
    Ignore,
    Dismiss,
    Detail,
    Apply,
}
#[repr(C)]
pub struct Change {
    action: Action,
    page: u32,
    home: bool,
    hovered: bool,
    clear: bool,
    clipboard: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_change(mut p: Expansion) -> Change {
    let action = if !p.open && p.detail {
        Action::Dismiss
    } else if p.open && p.transient && (!p.activate || p.message) && !p.detail {
        Action::Detail
    } else if !p.window || p.open == p.expanded {
        Action::Ignore
    } else {
        Action::Apply
    };
    let clipboard = p.open && p.copy && p.tabs.clipboard;
    if clipboard {
        p.tabs.page = CLIPBOARD;
    }
    Change {
        action,
        page: if p.open {
            lens_island_page(p.tabs, 0)
        } else {
            0
        },
        home: p.open && !clipboard && p.home,
        hovered: p.open && p.hover,
        clear: p.open && p.transient && !p.detail,
        clipboard,
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Hover {
    delay: u32,
    enabled: bool,
    inside: bool,
    expanded: bool,
    by_hover: bool,
    suppressed: bool,
    menu: bool,
    transient: bool,
    link: bool,
    search: bool,
}
#[repr(C)]
pub struct Delays {
    open: u32,
    close: u32,
    may_open: bool,
    may_close: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_hover(p: Hover) -> Delays {
    let may_open = p.enabled && p.inside && !p.suppressed && !p.menu && !p.transient;
    let may_close = !p.inside && !p.link && !p.search;
    let open = if may_open && !p.expanded { p.delay } else { 0 };
    let close = if p.inside || !p.expanded {
        0
    } else if p.by_hover {
        450
    } else {
        3500
    };
    Delays {
        open,
        close,
        may_open,
        may_close,
    }
}
#[repr(C)]
#[derive(Default)]
pub struct Wheel {
    tabs: Tabs,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    hover: i32,
    delta: i32,
    link: bool,
    horizontal: bool,
    expanded: bool,
    detail: bool,
    transient: bool,
    activate: bool,
    message: bool,
    dragging: bool,
    workspace: bool,
    todos: bool,
    overflow: bool,
}
#[repr(u32)]
#[derive(PartialEq, Debug)]
pub enum Scroll {
    Ignore,
    Detail,
    OpenDetail,
    History,
    Tools,
    Todos,
    Calendar,
    Expand,
    Page,
}
#[repr(C)]
pub struct Route {
    action: Scroll,
    page: u32,
    step: i32,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_wheel(p: &Wheel) -> Route {
    let vertical = p.expanded && !p.horizontal;
    let over_list = p.x >= 14. && p.x < p.w - 14. && p.y >= 35. && p.y < p.h - 30.;
    let action = if p.link || p.delta == 0 {
        Scroll::Ignore
    } else if p.detail {
        Scroll::Detail
    } else if p.transient && (!p.activate || p.message) {
        Scroll::OpenDetail
    } else if vertical && p.tabs.page == HISTORY && p.y >= 30. {
        Scroll::History
    } else if vertical
        && matches!(p.tabs.page, CLIPBOARD | FILES)
        && (p.dragging || (over_list && p.overflow))
    {
        Scroll::Tools
    } else if vertical && p.tabs.page == HOME && p.workspace && p.todos {
        Scroll::Todos
    } else if vertical && p.workspace && p.y >= 30. && (901..=950).contains(&p.hover) {
        Scroll::Calendar
    } else if !p.expanded {
        Scroll::Expand
    } else {
        Scroll::Page
    };
    let step = if p.delta < 0 { 1 } else { -1 };
    Route {
        action,
        page: lens_island_page(p.tabs, step),
        step,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resume_uses_the_rendered_compact_cover_only() {
        let mut p = Pointer {
            w: 304.,
            h: 64.,
            resume: super::super::paint::rect(12., 10., 44., 44.),
            ..Default::default()
        };
        assert_eq!(lens_island_pointer(&p, 34., 32.), RESUME);
        assert_eq!(lens_island_pointer(&p, 56., 32.), 0);
        p.notice = true;
        assert_eq!(lens_island_pointer(&p, 34., 32.), 400);
        p.copy = true;
        assert_eq!(lens_island_pointer(&p, 34., 32.), BLANK);
        p.copy = false;
        p.notice = false;
        p.expanded = true;
        assert_ne!(lens_island_pointer(&p, 34., 32.), RESUME);
        p.expanded = false;
        p.resume = Rect::default();
        assert_eq!(lens_island_pointer(&p, 34., 32.), 0);
    }
    #[test]
    fn changing_page_keeps_tabs_clickable_and_blocks_hidden_controls() {
        assert_eq!(std::mem::size_of::<Pointer>(), 60);
        let mut p = Pointer {
            w: 480.,
            h: 160.,
            fade: 0.5,
            expansion: 0.7,
            expanded: true,
            ..Default::default()
        };
        assert_eq!(lens_island_pointer(&p, 28., 18.), 150);
        assert_eq!(lens_island_pointer(&p, 160., 70.), BLANK);
        p.expansion = 1.;
        assert_eq!(lens_island_pointer(&p, 160., 70.), PAGE);
        p.detail = true;
        p.message = true;
        p.activate = true;
        assert_eq!(lens_island_pointer(&p, 30., 25.), 413);
        assert_eq!(lens_island_pointer(&p, 450., 25.), 410);
        assert_eq!(lens_island_pointer(&p, 0., 0.), -1);
        p.link = true;
        assert_eq!(lens_island_pointer(&p, 30., 25.), BLANK);
    }
    #[test]
    fn hover_delays_and_popup_take_precedence() {
        assert_eq!(std::mem::size_of::<Expansion>(), 20);
        let mut p = Expansion {
            window: true,
            open: true,
            transient: true,
            ..Default::default()
        };
        assert_eq!(lens_island_change(p).action, Action::Detail);
        p = Expansion {
            window: true,
            open: true,
            copy: true,
            ..Default::default()
        };
        p.tabs.clipboard = true;
        assert_eq!(lens_island_change(p).page, 2);
        let h = Hover {
            expanded: true,
            by_hover: true,
            search: true,
            ..Default::default()
        };
        let delays = lens_island_hover(h);
        assert_eq!(delays.close, 450);
        assert!(!delays.may_close);
    }
    #[test]
    fn wheel_prioritizes_local_vertical_scroll_over_navigation() {
        assert_eq!(std::mem::size_of::<Wheel>(), 44);
        let mut p = Wheel {
            expanded: true,
            workspace: true,
            y: 60.,
            delta: -120,
            hover: 910,
            ..Default::default()
        };
        assert_eq!(lens_island_wheel(&p).action, Scroll::Calendar);
        p.todos = true;
        assert_eq!(lens_island_wheel(&p).action, Scroll::Todos);
        p.horizontal = true;
        assert_eq!(lens_island_wheel(&p).action, Scroll::Page);
        p.detail = true;
        assert_eq!(lens_island_wheel(&p).action, Scroll::Detail);
        p.link = true;
        assert_eq!(lens_island_wheel(&p).action, Scroll::Ignore);
    }
}
