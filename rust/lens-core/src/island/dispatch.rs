//! Hit codes come from the Rust renderers. Resolve them here while the UI
//! snapshot is still valid, before handing an effect to a potentially
//! reentrant Win32/COM or application callback.
use super::{
    interaction::RESUME,
    media::{Controls, lens_island_music_enabled},
    navigation::{CLIPBOARD, FILES, HISTORY, HOME, RADAR, REMINDER, Tabs},
    tray::{CLIP, DELETE, FILE},
};

#[repr(C)]
#[derive(Default)]
pub struct Click {
    tabs: Tabs,
    controls: Controls,
    actions: u32,
    clips: u32,
    files: u32,
    reminders: u32,
    link: bool,
    copy: bool,
    focused: bool,
    left_files: bool,
    right_files: bool,
    message: bool,
    transient: bool,
    activate: bool,
    update: bool,
    resume: bool,
}
#[repr(u32)]
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Op {
    Ignore,
    Link,
    ShowClipboard,
    Page,
    ResetHistory,
    History,
    Refresh,
    Interval,
    Source,
    Focus,
    ClearClips,
    ClearFiles,
    CopyFiles,
    RemoveFile,
    OpenFile,
    RemoveClip,
    CopyClip,
    Widget,
    Calendar,
    NewTodo,
    EditTodo,
    ToggleTodo,
    FileMenu,
    Toggle,
    Activate,
    Detail,
    Reminders,
    Exit,
    ClearReminders,
    OpenTask,
    ToggleTask,
    Session,
    Face,
    Font,
    CloseMenu,
}
#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Command {
    op: Op,
    index: u32,
}
impl Op {
    fn with(self, index: u32) -> Command {
        Command { op: self, index }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_click(p: &Click, hit: i32) -> Command {
    use Op::*;
    let page = p.tabs.page;
    let session = |id| Session.with(id);
    let open = |page| Page.with(page);
    if p.link {
        return Link.with(0);
    }
    match hit {
        299 if p.copy && p.tabs.clipboard => ShowClipboard.with(0),
        299 => Ignore.with(0),
        155 => open(RADAR),
        164 if page == RADAR => Refresh.with(0),
        158..=163 if page == RADAR => Interval.with((hit - 158) as u32),
        156..=157 if page == RADAR => Source.with((hit - 156) as u32),
        154 => Focus.with(1),
        150 if p.focused => Focus.with(0),
        150 => open(HOME),
        151 if p.tabs.clipboard => open(CLIPBOARD),
        152 if p.tabs.files => open(FILES),
        153 if p.tabs.history && page == HISTORY => ResetHistory.with(0),
        153 if p.tabs.history => open(HISTORY),
        170.. if page == HISTORY && p.tabs.history => {
            let i = (hit - 170) as u32;
            if i < p.actions {
                History.with(i)
            } else {
                Ignore.with(0)
            }
        }
        202 if page == CLIPBOARD && p.tabs.clipboard => ClearClips.with(0),
        203 if page == FILES && p.tabs.files => ClearFiles.with(0),
        204 if page == FILES && p.tabs.files && p.files > 0 => CopyFiles.with(0),
        3200..=3231 if page == FILES && p.tabs.files && ((hit - 3200) as u32) < p.files => {
            RemoveFile.with((hit - 3200) as u32)
        }
        3100..=3131 if page == FILES && p.tabs.files && ((hit - FILE) as u32) < p.files => {
            OpenFile.with((hit - FILE) as u32)
        }
        12000..=12999
            if page == CLIPBOARD && p.tabs.clipboard && ((hit - DELETE) as u32) < p.clips =>
        {
            RemoveClip.with((hit - DELETE) as u32)
        }
        10000..=10999
            if page == CLIPBOARD && p.tabs.clipboard && ((hit - CLIP) as u32) < p.clips =>
        {
            CopyClip.with((hit - CLIP) as u32)
        }
        1000..=1006 => Widget.with((hit - 1000) as u32),
        901..=950 => Calendar.with(0),
        720 => NewTodo.with(0),
        700 => session(5),
        701 => session(6),
        810..=815 => EditTodo.with(0),
        800..=805 => ToggleTodo.with(0),
        600 if p.left_files => FileMenu.with(0),
        601 if p.right_files => FileMenu.with(0),
        0 | 600 | 601 => Toggle.with(0),
        413 if p.message && p.activate => Activate.with(0),
        400 if p.message || p.transient && !p.activate => Detail.with(0),
        400 if p.transient => Activate.with(0),
        400 => Reminders.with(0),
        410 => Exit.with(0),
        540 if page == REMINDER => ClearReminders.with(0),
        500..=509 if page == REMINDER && ((hit - 500) as u32) < p.reminders => {
            ToggleTask.with((hit - 500) as u32)
        }
        520..=529 if page == REMINDER && ((hit - 520) as u32) < p.reminders => {
            OpenTask.with((hit - 520) as u32)
        }
        1 => session(1),
        2 => session(0),
        RESUME if p.resume && lens_island_music_enabled(p.controls, 2) => session(0),
        3 => session(2),
        5 | 6 if lens_island_music_enabled(p.controls, hit) => session((hit - 2) as u32),
        8 => session(if page == HISTORY { 18 } else { 7 }),
        _ => Ignore.with(0),
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_hand(p: &Click, hit: i32) -> bool {
    matches!(hit,8100..=8103|150..=164|1..=8|RESUME|410|413|414|202..=204|3100..=3231|10000..=10999|12000..=12999|1000..=1006)
        || (hit == 400 && (p.update || p.message))
        || (p.tabs.page == HISTORY && hit >= 170 && ((hit - 170) as u32) < p.actions)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_menu(id: u32, styles: bool) -> Command {
    use Op::*;
    match id {
        1540..=1546 if styles => Face.with(id - 1540),
        1560..=1566 if styles => Font.with(id - 1560),
        7..=9 => Session.with(id + 4),
        1461 => Session.with(17),
        11 => Session.with(7),
        12 => Widget.with(6),
        1 => Session.with(8),
        _ => CloseMenu.with(0),
    }
}
#[repr(C)]
#[derive(Default)]
pub struct Move {
    pressed: i32,
    dx: i32,
    dy: i32,
    threshold_x: i32,
    threshold_y: i32,
    capture: bool,
    down: bool,
    sizing: bool,
    dragging: bool,
    files: bool,
    outside: bool,
}
#[repr(u32)]
#[derive(Debug, PartialEq)]
pub enum Gesture {
    Hover,
    Size,
    Scrub,
    Begin,
    BeginOutside,
    Cancel,
    Drag,
    Outside,
    CancelPress,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_move(p: Move) -> Gesture {
    use Gesture::*;
    if p.capture && p.sizing {
        return Size;
    }
    if p.capture && p.pressed == 7 {
        return Scrub;
    }
    if p.dragging {
        if !p.down {
            return Cancel;
        }
        if p.files && p.outside {
            return Outside;
        }
        return Drag;
    }
    let moved = p.dx.saturating_abs() >= p.threshold_x || p.dy.saturating_abs() >= p.threshold_y;
    if p.capture && p.pressed == RESUME && (!p.down || moved) {
        return CancelPress;
    }
    if p.down && p.capture && matches!(p.pressed,10000..=10999|3100..=3131) && moved {
        return if p.files && p.outside {
            BeginOutside
        } else {
            Begin
        };
    }
    Hover
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dragging_the_resume_button_cancels_the_press() {
        let mut p = Move {
            pressed: RESUME,
            dx: 3,
            threshold_x: 4,
            threshold_y: 4,
            capture: true,
            down: true,
            ..Default::default()
        };
        assert_eq!(lens_island_move(Move { dx: -4, ..p }), Gesture::CancelPress);
        assert_eq!(lens_island_move(Move { dy: 4, ..p }), Gesture::CancelPress);
        assert_eq!(lens_island_move(Move { ..p }), Gesture::Hover);
        p.down = false;
        assert_eq!(lens_island_move(p), Gesture::CancelPress);
        let disabled = Click {
            resume: true,
            ..Default::default()
        };
        assert_eq!(lens_island_click(&disabled, RESUME).op, Op::Ignore);
    }
    #[test]
    fn same_hit_cannot_mutate_a_different_page_or_deleted_row() {
        let mut p = Click {
            clips: 1000,
            files: 32,
            ..Default::default()
        };
        p.tabs.page = CLIPBOARD;
        p.tabs.clipboard = true;
        assert_eq!(lens_island_click(&p, 12999), Op::RemoveClip.with(999));
        assert_eq!(lens_island_click(&p, 10999), Op::CopyClip.with(999));
        p.clips = 5;
        assert_eq!(lens_island_click(&p, 12005).op, Op::Ignore);
        p.tabs.page = HISTORY;
        p.tabs.history = true;
        p.actions = 4;
        assert_eq!(lens_island_click(&p, 12000).op, Op::Ignore);
        assert_eq!(lens_island_click(&p, 170), Op::History.with(0));
        assert_eq!(lens_island_click(&p, 8), Op::Session.with(18));
        p.tabs.page = FILES;
        p.tabs.files = true;
        assert_eq!(lens_island_click(&p, 3231), Op::RemoveFile.with(31));
        p.link = true;
        assert_eq!(lens_island_click(&p, 3231).op, Op::Link);
    }
    #[test]
    fn message_body_does_not_launch_app_and_none_style_remains_selectable() {
        let p = Click {
            message: true,
            transient: true,
            activate: true,
            ..Default::default()
        };
        assert_eq!(lens_island_click(&p, 400).op, Op::Detail);
        assert_eq!(lens_island_click(&p, 413).op, Op::Activate);
        assert_eq!(lens_island_menu(1546, true), Op::Face.with(6));
        assert_eq!(lens_island_menu(1566, true), Op::Font.with(6));
        assert_eq!(lens_island_menu(1567, true).op, Op::CloseMenu);
    }
}
