//! All references passed across a modal prompt are copies. Resolve IDs against
//! the live tab after the dialog returns, as the message pump can reorder it.
use super::{
    ffi::{Text, View, bytes},
    view::NONE,
};
use std::ffi::c_void;

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq)]
enum ItemOp {
    Start,
    CloseSearch,
    Ask,
    Remove,
    Failure,
}
type Open = extern "C" fn(*mut c_void, ItemOp, Text, Text) -> bool;
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_open(
    ctx: *mut c_void,
    run: Open,
    exists: bool,
    search: bool,
    name: Text,
) {
    use ItemOp::*;
    let call = |op, msg: &str, title: &str| run(ctx, op, bytes(msg), bytes(title));
    if exists {
        let opened = call(Start, "", "");
        if search {
            call(CloseSearch, "", "");
        }
        if !opened {
            call(Failure, "open", "");
        }
        return;
    }
    let prompt = format!(
        "“{}”已不存在，可能已被删除或移动。\n是否从收纳中移除？",
        name.text().unwrap_or_default()
    );
    call(CloseSearch, "", "");
    if call(Ask, &prompt, "桌面收纳") {
        call(Remove, "", "");
    } else {
        call(Failure, "target", "");
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_organizer_lookup(items: View<Text>, id: Text, restore: bool) -> usize {
    let items = items.slice();
    let same = |s: &Text| s.slice() == id.slice();
    if restore {
        if id.slice().is_empty() {
            return NONE;
        }
        items.iter().rposition(same)
    } else {
        items.iter().position(same)
    }
    .unwrap_or(NONE)
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_keep_focus(selected: usize, deleted: usize, count: usize) -> bool {
    selected < count && deleted != selected
}

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq)]
enum Recycle {
    Allowed,
    Confirm,
    Live,
    Perform,
    Release,
    Commit,
    Report,
    EditFailure,
}
type Operation = extern "C" fn(*mut c_void, Recycle, Text, Text) -> usize;
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_recycle(
    ctx: *mut c_void,
    run: Operation,
    applying: bool,
    stopped: bool,
    paths: View<Text>,
) {
    use Recycle::*;
    let paths = paths.slice();
    if applying || stopped || paths.is_empty() {
        return;
    }
    let call = |op| run(ctx, op, bytes(""), bytes(""));
    if call(Allowed) == 0 {
        return;
    }
    let count = paths.len();
    let subject = if count == 1 {
        let Some(path) = paths[0].text() else {
            return;
        };
        let Some(name) = path.rsplit(['\\', '/']).next().filter(|s| !s.is_empty()) else {
            return;
        };
        format!("桌面上的“{name}”")
    } else {
        format!("选中的 {count} 个桌面项目")
    };
    let prompt = format!("要将{subject}移入回收站吗？\n\n移入回收站后，可以从回收站恢复。");
    // Hold the session lock for both nested message loops, then release it
    // before applying the reference edit. Never report success after rollback.
    if run(ctx, Confirm, bytes(&prompt), bytes("移入回收站")) == 0 || call(Live) == 0 {
        call(Release);
        return;
    }
    let removed = call(Perform);
    call(Release);
    if call(Live) == 0 {
        return;
    }
    if removed != 0 && call(Commit) == 0 {
        call(EditFailure);
        return;
    }
    let error = if removed != count { "recycle" } else { "" };
    run(ctx, Report, bytes(error), bytes(""));
}

#[repr(C)]
struct Context {
    index: usize,
    item: bool,
    category: bool,
    select: bool,
    paint: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_context(
    keys: View<Text>,
    selected: View<Text>,
    focus: usize,
    tabs: usize,
    keyboard: bool,
    title: bool,
    kind: i32,
    hit: usize,
) -> Context {
    let ids = keys.slice();
    let selected = selected.slice();
    let item = if keyboard {
        focus != NONE || !selected.is_empty()
    } else {
        kind == 1 && hit < ids.len()
    };
    let category = tabs > 1 && if keyboard { title } else { kind == 4 };
    let index = if !keyboard {
        hit
    } else if focus < ids.len() {
        focus
    } else {
        selected
            .last()
            .map_or(NONE, |id| lens_organizer_lookup(keys, *id, false))
    };
    let paint = item && !keyboard;
    let select = paint && !selected.iter().any(|id| id.slice() == ids[index].slice());
    Context {
        index,
        item,
        category,
        select,
        paint,
    }
}

#[repr(u32)]
#[derive(PartialEq, Debug)]
enum ItemMenu {
    System,
    SystemOne,
    Shell,
    ShellOne,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_item_menu(
    count: usize,
    system: bool,
    shared_parent: bool,
    managed: bool,
) -> ItemMenu {
    if system {
        if count == 1 {
            ItemMenu::System
        } else {
            ItemMenu::SystemOne
        }
    } else if count > 1 && (!shared_parent || managed) {
        ItemMenu::ShellOne
    } else {
        ItemMenu::Shell
    }
}

#[repr(u32)]
#[derive(PartialEq, Debug)]
enum MenuResult {
    Ignore,
    Remove,
    Open,
    Retry,
    Activate,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_menu_result(
    kind: u32,
    command: u32,
    count: usize,
    busy: bool,
    same: bool,
) -> MenuResult {
    match (kind, command) {
        // Shell couldn't group the paths. Fall back to the focused item.
        (1, 0) if count > 1 => MenuResult::Retry,
        _ if busy || !same => MenuResult::Ignore,
        (0, 13) => MenuResult::Remove,
        (0, 40) => MenuResult::Open,
        (2, n) if n != 0 && n as usize <= count => MenuResult::Activate,
        _ => MenuResult::Ignore,
    }
}
#[repr(C)]
struct Label {
    prefix: Text,
    command: u32,
    enabled: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_organizer_category(i: usize, active: usize) -> Label {
    Label {
        prefix: bytes(if i == active { "✓  " } else { "    " }),
        command: (i as u32).saturating_add(1),
        enabled: i != active,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn item_menu_keeps_keyboard_focus_and_rejects_stale_system_choices() {
        let keys = [bytes("a"), bytes("b")];
        let ctx = lens_organizer_context(
            View::new(&keys),
            View::new(&[keys[1]]),
            NONE,
            2,
            true,
            false,
            0,
            0,
        );
        assert!(ctx.item && !ctx.select && ctx.index == 1);
        assert_eq!(
            lens_organizer_item_menu(2, true, false, true),
            ItemMenu::SystemOne
        );
        assert_eq!(
            lens_organizer_item_menu(2, false, false, false),
            ItemMenu::ShellOne
        );
        assert_eq!(
            lens_organizer_menu_result(0, 13, 1, false, false),
            MenuResult::Ignore
        );
        assert_eq!(
            lens_organizer_menu_result(1, 0, 2, false, true),
            MenuResult::Retry
        );
        assert_eq!(
            lens_organizer_menu_result(2, 3, 2, false, true),
            MenuResult::Ignore
        );
        assert_eq!(lens_organizer_category(1, 1).prefix.text(), Some("✓  "));
    }
    #[derive(Default)]
    struct Trace {
        calls: Vec<Recycle>,
        opens: Vec<ItemOp>,
        question: String,
        error: String,
        removed: usize,
        stop: Option<Recycle>,
        live: usize,
    }
    impl Trace {
        fn addr(&mut self) -> *mut c_void {
            (self as *mut Self).cast()
        }
    }
    extern "C" fn run(ctx: *mut c_void, op: Recycle, text: Text, _: Text) -> usize {
        // SAFETY: each local trace is lent exclusively to this synchronous callback.
        let t = unsafe { &mut *ctx.cast::<Trace>() };
        t.calls.push(op);
        if t.stop == Some(op) {
            return 0;
        }
        match op {
            Recycle::Confirm => t.question = text.text().unwrap_or_default().into(),
            Recycle::Live => {
                t.live = t.live.saturating_sub(1);
                return t.live;
            }
            Recycle::Report => t.error = text.text().unwrap_or_default().into(),
            Recycle::EditFailure => t.error = "edit".into(),
            Recycle::Perform => return t.removed,
            _ => {}
        }
        1
    }
    #[test]
    fn recycle_keeps_guard_across_both_loops_and_preserves_edit_error() {
        use Recycle::*;
        let rows = [bytes(r"D:\isolated\甲.txt"), bytes(r"D:\isolated\b")];
        for (removed, stop, err) in [
            (0, None, "recycle"),
            (1, None, "recycle"),
            (2, None, ""),
            (1, Some(Commit), "edit"),
        ] {
            let mut t = Trace {
                removed,
                stop,
                live: 3,
                ..Trace::default()
            };
            lens_organizer_recycle(t.addr(), run, false, false, View::new(&rows));
            assert!(t.question.contains("选中的 2 个桌面项目"));
            assert_eq!(
                &t.calls[..6],
                [Allowed, Confirm, Live, Perform, Release, Live]
            );
            assert_eq!(t.calls.contains(&Commit), removed != 0);
            assert_eq!(
                t.calls.last(),
                Some(if stop.is_some() {
                    &EditFailure
                } else {
                    &Report
                })
            );
            assert_eq!(t.error, err);
        }
        let mut t = Trace {
            removed: 1,
            live: 2,
            ..Trace::default()
        };
        lens_organizer_recycle(t.addr(), run, false, false, View::new(&rows[..1]));
        assert!(t.question.contains("桌面上的“甲.txt”"));
        assert_eq!(t.calls, [Allowed, Confirm, Live, Perform, Release, Live]);
        t.calls.clear();
        t.stop = Some(Confirm);
        lens_organizer_recycle(t.addr(), run, false, false, View::new(&rows));
        assert_eq!(t.calls, [Allowed, Confirm, Release]);
        t.calls.clear();
        lens_organizer_recycle(t.addr(), run, true, false, View::new(&rows));
        lens_organizer_recycle(t.addr(), run, false, true, View::new(&rows));
        lens_organizer_recycle(t.addr(), run, false, false, View::new(&[]));
        assert!(t.calls.is_empty());
    }
    #[test]
    fn stale_prompt_re_resolves_id_and_launch_precedes_search_redraw() {
        use ItemOp::*;
        extern "C" fn op(ctx: *mut c_void, op: ItemOp, text: Text, _: Text) -> bool {
            // SAFETY: local trace outlives this synchronous callback.
            let t = unsafe { &mut *ctx.cast::<Trace>() };
            t.opens.push(op);
            match op {
                ItemOp::Ask => {
                    t.question = text.text().unwrap_or_default().into();
                    t.live != 0
                }
                ItemOp::Start => false,
                ItemOp::Failure => {
                    t.error = text.text().unwrap_or_default().into();
                    true
                }
                _ => true,
            }
        }
        let mut t = Trace::default();
        lens_organizer_open(t.addr(), op, true, true, bytes("app"));
        assert_eq!(t.opens, [Start, CloseSearch, Failure]);
        assert_eq!(t.error, "open");
        t.opens.clear();
        lens_organizer_open(t.addr(), op, false, false, bytes("已移走"));
        assert!(t.question.contains("“已移走”已不存在"));
        assert_eq!(t.opens, [CloseSearch, Ask, Failure]);
        assert_eq!(t.error, "target");
        t.live = 1;
        t.opens.clear();
        lens_organizer_open(t.addr(), op, false, true, bytes("gone"));
        assert_eq!(t.opens, [CloseSearch, Ask, Remove]);
        let keys = [bytes("other"), bytes("gone"), bytes("gone")];
        assert_eq!(
            lens_organizer_lookup(View::new(&keys), bytes("gone"), false),
            1
        );
        assert_eq!(
            lens_organizer_lookup(View::new(&keys), bytes("gone"), true),
            2
        );
        assert_eq!(
            lens_organizer_lookup(View::new(&keys), bytes("miss"), true),
            NONE
        );
        assert!(!lens_organizer_keep_focus(1, 1, 3));
        assert!(lens_organizer_keep_focus(2, 1, 3));
    }
}
