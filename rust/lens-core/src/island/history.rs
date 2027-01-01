//! Grouping and search follow the existing BrimDeck-inspired inbox. Borrowed
//! UTF-16 fields expire at return. Only IDs and numeric layout state persist.
use super::super::{notice::chat_body, notifications::content::missing_body};
use super::*;
use std::collections::BTreeMap;

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Entry {
    id: u64,
    displayed: i64,
    source: Text,
    title: Text,
    body: Text,
    time: Text,
    app: Text,
    conversation: Text,
    channel: u32,
    read: bool,
}
#[repr(C)]
struct Feed {
    ctx: *mut c_void,
    count: usize,
    previous: usize,
    query: Text,
    read: unsafe extern "C" fn(*mut c_void, usize, bool) -> Entry,
    find: unsafe extern "C" fn(Text, Text) -> i32,
    apply: unsafe extern "C" fn(*mut c_void, Change, u64),
}
#[repr(u32)]
#[derive(PartialEq, Debug, Clone, Copy)]
enum Change {
    Clear,
    Mark,
    Unmark,
    Copy,
}
#[repr(u32)]
#[derive(PartialEq, Debug, Clone, Copy)]
enum Op {
    Update,
    Select,
    Pick,
    Toggle,
    Choose,
    Copy,
    Unread,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct State {
    latest: u64,
    selected: u64,
    limits: [i32; 3],
    filter: u32,
    share: f32,
    unread: bool,
    menu: bool,
    folded: bool,
}
#[repr(C)]
struct Frame {
    controls: Controls,
    ctx: *mut c_void,
    icon: unsafe extern "C" fn(*mut c_void, usize, Rect, f32),
    glow: unsafe extern "C" fn(u32) -> *const c_void,
    now: i64,
    midnight: i64,
    copied: i32,
    w: f32,
    h: f32,
    allow_open: bool,
    allow_delete: bool,
}
const _: () = assert!(
    size_of::<Entry>() == 120
        && size_of::<Feed>() == 64
        && size_of::<State>() == 40
        && size_of::<Frame>() == 128
);
fn text(s: &[u16]) -> Text {
    Text {
        ptr: s.as_ptr(),
        size: s.len(),
    }
}
fn equals(s: Text, expected: &str) -> bool {
    s.size <= expected.len() && s.view().iter().copied().eq(expected.encode_utf16())
}
fn previous(body: Text) -> bool {
    equals(body, "上次会话的正文未保留")
        || equals(
            body,
            "Message text was not retained from the previous session.",
        )
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_has_text(message: bool, title: Text, body: Text) -> bool {
    body.size != 0
        && !previous(body)
        && (!message
            || !missing_body(title.view(), body.view())
                && !equals(body, "已关闭消息预览")
                && !equals(body, "Message preview is off"))
}
type Key<'a> = (u32, &'a [u16], &'a [u16]);
impl Entry {
    fn message(&self) -> bool {
        self.channel != 0
    }
    fn unread(&self) -> bool {
        self.id != 0 && self.message() && !self.read && !previous(self.body)
    }
    fn has_text(&self) -> bool {
        lens_island_has_text(self.message(), self.title, self.body)
    }
    fn key(&self) -> Option<Key<'_>> {
        if !self.message() || !self.has_text() {
            return None;
        }
        let label = if self.conversation.size > 0 {
            self.conversation.view()
        } else {
            if self.title.size == 0
                || self.title.view() == self.source.view()
                || self.title.view() == self.body.view()
                || [
                    "微信",
                    "微信通知",
                    "微信提醒",
                    "QQ",
                    "腾讯QQ",
                    "QQ 通知",
                    "QQ 通知提醒",
                    "收到一条新消息",
                    "收到新消息",
                    "新消息",
                    "New message",
                    "WeChat",
                    "Weixin",
                    "QQ notification",
                    "WeChat alert",
                    "You have a new message",
                ]
                .iter()
                .any(|value| equals(self.title, value))
            {
                return None;
            }
            self.title.view()
        };
        Some((self.channel, self.app.view(), label))
    }
    fn age(&self, now: i64, en: bool) -> Vec<u16> {
        let t = self.time.view();
        if self.displayed > 0 {
            let elapsed = now.saturating_sub(self.displayed);
            if elapsed < 60 {
                return wide(if en { "Now" } else { "刚刚" });
            }
            for (n, limit, zh, english) in [
                (60, 3600, " 分钟前", "m ago"),
                (3600, 86400, " 小时前", "h ago"),
                (86400, 604800, " 天前", "d ago"),
            ] {
                if elapsed < limit {
                    return wide(&format!("{}{}", elapsed / n, if en { english } else { zh }));
                }
            }
            if t.len() == 16 {
                return t[5..10].to_vec();
            }
        }
        if t.len() == 16 && t[10] == 32 && t[13] == 58 {
            t[11..].to_vec()
        } else {
            t.to_vec()
        }
    }
    fn preview(&self, feed: &Feed, terms: &[Text], en: bool) -> Vec<u16> {
        let display = chat_body(self.channel, self.title, self.body, en);
        let body = display.view();
        if body.is_empty() {
            if !self.message() {
                return self.source.view().to_vec();
            }
            return wide(if en {
                "No preview available"
            } else {
                "未提供消息正文"
            });
        }
        let mut start = terms
            .iter()
            .filter_map(|&t| feed.locate(display, t))
            .min()
            .filter(|n| *n > 9 && *n < body.len())
            .map_or(0, |n| n - 6);
        if start > 0 && (0xdc00..=0xdfff).contains(&body[start]) {
            start -= 1;
        }
        let mut end = (start + 160).min(body.len());
        if (0xd800..=0xdbff).contains(&body[end - 1]) {
            end -= 1;
        }
        let mut line = Vec::with_capacity(end - start + 1);
        if start != 0 {
            line.push(0x2026)
        }
        line.extend(body[start..end].iter().map(|&ch| match ch {
            0..=31 | 0x2028 | 0x2029 => 32,
            _ => ch,
        }));
        line
    }
}
impl Feed {
    fn entry(&self, i: usize, old: bool) -> Entry {
        unsafe { (self.read)(self.ctx, i, old) }
    }
    fn apply(&self, change: Change, id: u64) {
        unsafe { (self.apply)(self.ctx, change, id) }
    }
    fn locate(&self, field: Text, word: Text) -> Option<usize> {
        if field.size == 0 {
            return None;
        }
        // The host uses invariant FindNLSStringEx, preserving the Windows
        // normalization rules and UTF-16 result offsets.
        usize::try_from(unsafe { (self.find)(field, word) }).ok()
    }
    fn terms(&self) -> Vec<Text> {
        self.query
            .view()
            .split(|v| char::from_u32(*v as u32).is_some_and(char::is_whitespace))
            .filter(|s| !s.is_empty())
            .map(text)
            .collect()
    }
    fn matches(&self, e: &Entry, terms: &[Text]) -> bool {
        terms.iter().all(|&word| {
            [e.title, e.body, e.source, e.app]
                .into_iter()
                .any(|field| self.locate(field, word).is_some())
        })
    }
    fn rows(&self) -> Vec<Entry> {
        (0..self.count).map(|i| self.entry(i, false)).collect()
    }
    fn groups(&self, s: &State, rows: &[Entry], terms: &[Text]) -> Vec<Vec<usize>> {
        let cap = match s.filter {
            0 => rows.len(),
            1..=3 => s.limits[s.filter as usize - 1].clamp(1, DETAIL_ROWS as i32) as usize,
            _ => return Vec::new(),
        };
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut by_key = BTreeMap::new();
        // Apply the per-app raw message cap before search, grouping or unread filtering.
        for (i, e) in rows
            .iter()
            .enumerate()
            .filter(|(_, e)| s.filter == 0 || s.filter == e.channel)
            .take(cap)
        {
            if !self.matches(e, terms) {
                continue;
            }
            let at = e
                .key()
                .map_or(groups.len(), |k| *by_key.entry(k).or_insert(groups.len()));
            if at == groups.len() {
                groups.push(Vec::new());
            }
            groups[at].push(i);
        }
        if s.unread {
            groups.retain(|g| {
                g.iter()
                    .any(|&i| rows[i].unread() || s.selected != 0 && rows[i].id == s.selected)
            });
        }
        groups
    }
    fn mark(&self, rows: &mut [Entry], i: usize, value: bool) {
        let r = &mut rows[i];
        if r.read != value {
            self.apply(if value { Change::Mark } else { Change::Unmark }, r.id);
            r.read = value;
        }
    }
}
impl State {
    fn reset(&mut self, m: &mut Metrics) {
        self.selected = 0;
        self.menu = false;
        m.detail_scroll = 0.;
        m.detail_limit = 0.;
    }
    fn update(&mut self, feed: &Feed, rows: &[Entry], terms: &[Text], m: &mut Metrics) {
        m.measured_ids.fill(0);
        m.measured_width = 0.;
        // Drop markers for evicted rows while retaining the shared marker set.
        feed.apply(Change::Clear, 0);
        for r in rows.iter().filter(|r| r.read) {
            feed.apply(Change::Mark, r.id);
        }
        let head = rows
            .iter()
            .find(|e| (self.filter == 0 || self.filter == e.channel) && feed.matches(e, terms));
        let newest = head.map_or(0, |e| e.id);
        let present = |id| rows.iter().any(|r| r.id == id);
        let changed = newest != 0
            && (newest > self.latest
                || newest != self.latest && present(self.latest)
                || newest == self.latest
                    && (0..feed.previous)
                        .map(|i| feed.entry(i, true))
                        .find(|e| e.id == newest)
                        .zip(head)
                        .is_some_and(|(a, b)| {
                            a.title.view() != b.title.view() || a.body.view() != b.body.view()
                        }));
        if changed {
            // Keep an open single-pane reader in place when the source
            // replaces a shell alert with the actual text under the same ID.
            let reading = self.selected == newest && self.latest == newest;
            self.reset(m);
            if reading {
                self.selected = newest;
            }
            m.list_scroll = 0.;
        } else if self.selected != 0 && !present(self.selected) {
            self.reset(m);
        }
        self.latest = newest;
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_island_history_view(
    s: &mut State,
    m: &mut Metrics,
    action: u32,
    x: f32,
    value: f32,
) {
    match action {
        0 | 1 => {
            s.reset(m);
            if action == 1 {
                m.list_scroll = 0.;
            }
        }
        2 if value > 34. => s.share = ((value - 14. - x) / (value - 34.)).clamp(0.28, 0.6),
        3 if x < m.divider => {
            m.detail_scroll = (m.detail_scroll + value).clamp(0., m.detail_limit.max(0.))
        }
        3 => m.list_scroll = (m.list_scroll + value).clamp(0., m.list_limit.max(0.)),
        _ => {}
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_history(
    feed: &Feed,
    s: &mut State,
    m: &mut Metrics,
    op: u32,
    id: u64,
) -> bool {
    let Some(&op) = [
        Op::Update,
        Op::Select,
        Op::Pick,
        Op::Toggle,
        Op::Choose,
        Op::Copy,
        Op::Unread,
    ]
    .get(op as usize) else {
        return false;
    };
    if op == Op::Unread {
        return (0..feed.count).any(|i| feed.entry(i, false).unread());
    }
    let mut rows = feed.rows();
    let terms = feed.terms();
    if op == Op::Update {
        s.update(feed, &rows, &terms, m);
        return true;
    }
    if op == Op::Choose {
        s.reset(m);
        m.list_scroll = 0.;
        match id {
            0..=3 => {
                s.filter = id as u32;
                s.unread = false;
            }
            4 => s.unread = !s.unread,
            5 => {
                for i in feed.groups(s, &rows, &terms).into_iter().flatten() {
                    if rows[i].message() {
                        feed.mark(&mut rows, i, true);
                    }
                }
                s.unread = false;
            }
            _ => return false,
        }
        s.latest = feed
            .groups(s, &rows, &terms)
            .first()
            .map_or(0, |g| rows[g[0]].id);
        return true;
    }
    let Some(head) = rows.iter().find(|r| r.id == id).copied() else {
        return false;
    };
    if op == Op::Toggle {
        let key = head.key();
        let same = |r: &Entry| r.id == id || key.is_some() && r.key() == key;
        let mark = rows.iter().any(|r| same(r) && r.unread());
        for i in 0..rows.len() {
            if same(&rows[i]) {
                feed.mark(&mut rows, i, mark);
            }
        }
        if s.unread && mark {
            s.reset(m);
        }
        return true;
    }
    if matches!(op, Op::Select | Op::Pick) {
        s.selected = id;
        s.menu = false;
        if op == Op::Select {
            m.detail_scroll = 0.;
        }
        if !head.message() {
            return true;
        }
    }
    let groups = feed.groups(s, &rows, &terms);
    if let Some(group) = groups.iter().find(|g| g.iter().any(|&i| rows[i].id == id)) {
        if op == Op::Copy {
            for &i in group.iter().rev().filter(|&&i| rows[i].has_text()) {
                feed.apply(Change::Copy, i as u64);
            }
        } else {
            for &i in group {
                feed.mark(&mut rows, i, true);
            }
        }
    }
    true
}

struct Source<'a> {
    frame: &'a Frame,
    feed: &'a Feed,
    groups: Vec<Vec<usize>>,
    rows: Vec<Entry>,
    terms: Vec<Text>,
    age: Vec<u16>,
    preview: Vec<u16>,
}
unsafe extern "C" fn row(ctx: *mut c_void, index: usize) -> Row {
    let s = unsafe { &mut *ctx.cast::<Source<'_>>() };
    let g = &s.groups[index];
    let e = &s.rows[g[0]];
    s.age = e.age(s.frame.now, s.frame.controls.en);
    s.preview = e.preview(s.feed, &s.terms, s.frame.controls.en);
    Row {
        id: e.id,
        count: g.len(),
        title: e.title,
        age: text(&s.age),
        preview: text(&s.preview),
        unread: g.iter().any(|&i| s.rows[i].unread()),
    }
}
unsafe extern "C" fn icon(ctx: *mut c_void, index: usize, r: Rect, alpha: f32) {
    let s = unsafe { &*ctx.cast::<Source<'_>>() };
    unsafe {
        (s.frame.icon)(s.frame.ctx, s.groups[index][0], r, alpha);
    }
}

#[unsafe(no_mangle)]
extern "C" fn lens_island_history_draw(
    c: Canvas,
    feed: &Feed,
    s: &mut State,
    m: &mut Metrics,
    p: &Frame,
) {
    if p.controls.alpha < 0.01 || p.w < 265. || p.h < 160. {
        return;
    }
    let mut rows = feed.rows();
    let terms = feed.terms();
    let groups = feed.groups(s, &rows, &terms);
    let mut current = groups
        .iter()
        .position(|g| s.selected != 0 && g.iter().any(|&i| rows[i].id == s.selected))
        .unwrap_or(groups.len());
    if current == groups.len() && p.w >= 540. && !groups.is_empty() {
        current = 0;
        s.selected = rows[groups[0][0]].id;
        for &i in &groups[0] {
            if rows[i].message() {
                feed.mark(&mut rows, i, true);
            }
        }
    }
    let mut data = Inbox {
        controls: p.controls,
        ctx: std::ptr::null_mut(),
        row,
        icon,
        glow: std::ptr::null(),
        groups: groups.len(),
        current,
        count: groups.iter().map(Vec::len).sum(),
        today: groups
            .iter()
            .flatten()
            .filter(|&&i| rows[i].displayed >= p.midnight)
            .count(),
        selected: s.selected,
        identity: Text::default(),
        items: [Detail::default(); DETAIL_ROWS],
        copied: p.copied,
        w: p.w,
        h: p.h,
        share: s.share,
        rail: s.folded,
        unread: s.unread,
        menu: s.menu,
        allow_open: p.allow_open,
        allow_delete: p.allow_delete,
        previous: false,
        terms: !terms.is_empty(),
    };
    if let Some(group) = groups.get(current) {
        let head = &rows[group[0]];
        data.identity = if head.app.size == 0 {
            head.source
        } else {
            head.app
        };
        data.previous = previous(head.body);
        if p.w >= 540. && head.message() {
            data.glow = unsafe { (p.glow)(head.channel) };
        }
        for (out, &i) in
            data.items
                .iter_mut()
                .zip(group)
                .take(if head.channel == 3 { 1 } else { DETAIL_ROWS })
        {
            let e = &rows[i];
            let body = chat_body(e.channel, e.title, e.body, p.controls.en);
            *out = Detail {
                id: e.id,
                body: if body.size == 0 { e.title } else { body },
                time: e.time,
                message: e.message(),
                has_text: e.has_text(),
                ai: e.channel == 3,
            };
        }
    }
    let mut src = Source {
        frame: p,
        feed,
        groups,
        rows,
        terms,
        age: Vec::new(),
        preview: Vec::new(),
    };
    data.ctx = (&mut src as *mut Source<'_>).cast();
    lens_island_columns(c, &data, m);
}

// EndHistorySearch can synchronously dispatch window messages. Decide whether
// to swap the source first, then sample the page and window after the swap.
#[repr(u32)]
#[derive(PartialEq, Debug)]
enum SourceChange {
    Unchanged,
    Replace,
    Detach,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_history_change(
    same: bool,
    available: bool,
    old_limits: &[i32; 3],
    limits: &[i32; 3],
    old_delete: bool,
    delete: bool,
) -> SourceChange {
    if same && old_limits == limits && old_delete == delete {
        SourceChange::Unchanged
    } else if available {
        SourceChange::Replace
    } else {
        SourceChange::Detach
    }
}
#[repr(u32)]
#[derive(Clone, Copy)]
enum FeedKind {
    History,
    Weather,
    Todos,
}
// FeedKind comes from the C++ bridge. Check the wire values at build time.
const _: () = assert!(
    FeedKind::History as u32 == 0 && FeedKind::Weather as u32 == 1 && FeedKind::Todos as u32 == 2
);
#[repr(C)]
#[derive(Default, Debug, PartialEq)]
struct FeedUpdate {
    reset: bool,
    music: bool,
    place: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_island_feed_update(
    kind: FeedKind,
    selected: bool,
    available: bool,
    window: bool,
    visible: bool,
    expanded: bool,
    animating: bool,
) -> FeedUpdate {
    let reset = matches!(kind, FeedKind::History) && selected;
    let music = reset && !available;
    let refresh = match kind {
        FeedKind::History => expanded && !music,
        FeedKind::Weather => true,
        FeedKind::Todos => expanded && selected,
    };
    FeedUpdate {
        reset,
        music,
        place: window && visible && !animating && refresh,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replaced_and_detached_sources_recheck_the_live_page() {
        let limits = [3, 5, 1];
        let change = |same, avail, next, delete| {
            lens_island_history_change(same, avail, &limits, &next, true, delete)
        };
        assert_eq!(change(true, true, limits, true), SourceChange::Unchanged);
        assert_eq!(change(true, true, limits, false), SourceChange::Replace);
        assert_eq!(change(true, true, [5, 3, 1], true), SourceChange::Replace);
        assert_eq!(change(false, false, limits, true), SourceChange::Detach);
        for mask in 0..64 {
            let on = |bit: i32| mask & (1 << bit) != 0;
            let update =
                |kind| lens_island_feed_update(kind, on(0), on(1), on(2), on(3), on(4), on(5));
            let live = on(2) && on(3) && !on(5);
            let music = on(0) && !on(1);
            assert_eq!(
                update(FeedKind::History),
                FeedUpdate {
                    reset: on(0),
                    music,
                    place: live && on(4) && !music
                }
            );
            assert_eq!(
                update(FeedKind::Weather),
                FeedUpdate {
                    place: live,
                    ..Default::default()
                }
            );
            assert_eq!(
                update(FeedKind::Todos),
                FeedUpdate {
                    place: live && on(0) && on(4),
                    ..Default::default()
                }
            );
        }
    }
    unsafe extern "C" fn find(field: Text, term: Text) -> i32 {
        field
            .view()
            .windows(term.size)
            .position(|v| v == term.view())
            .map_or(-1, |n| n as i32)
    }
    unsafe extern "C" fn read(_: *mut c_void, _: usize, _: bool) -> Entry {
        Entry::default()
    }
    unsafe extern "C" fn apply(_: *mut c_void, _: Change, _: u64) {}
    fn feed(query: &[u16]) -> Feed {
        Feed {
            ctx: std::ptr::null_mut(),
            count: 0,
            previous: 0,
            query: text(query),
            read,
            find,
            apply,
        }
    }
    #[test]
    fn terms_cross_fields_and_channel_limit_precedes_search_and_grouping() {
        let title = wide("group");
        let app = wide("test");
        let body = wide("sample");
        let words = wide("test  sample");
        let query = feed(&words);
        let mut e = Entry {
            title: text(&title),
            body: text(&body),
            app: text(&app),
            channel: 1,
            id: 1,
            ..Default::default()
        };
        let mut rows = vec![Entry {
            body: Text::default(),
            ..e
        }];
        for id in 2..5 {
            e.id = id;
            rows.push(e);
        }
        rows.push(Entry {
            id: 5,
            channel: 2,
            ..e
        });
        let state = State {
            filter: 1,
            limits: [3; 3],
            ..Default::default()
        };
        assert_eq!(query.groups(&state, &rows, &query.terms()), [vec![1, 2]]);
        assert_eq!(
            query.groups(&State::default(), &rows, &query.terms()),
            [vec![1, 2, 3], vec![4]]
        );
    }
    #[test]
    fn same_id_body_upgrade_keeps_the_open_reader_and_remeasures_the_message() {
        unsafe extern "C" fn old(ctx: *mut c_void, _: usize, _: bool) -> Entry {
            unsafe { *ctx.cast::<Entry>() }
        }
        let shell = wide("收到一条新消息");
        let full = wide("合成测试内容\n最后一句🙂");
        let mut initial = Entry {
            id: 9,
            channel: 1,
            body: text(&shell),
            ..Default::default()
        };
        let mut src = feed(&[]);
        src.read = old;
        src.previous = 1;
        src.ctx = (&mut initial as *mut Entry).cast();
        let mut state = State {
            latest: 9,
            selected: 9,
            ..Default::default()
        };
        let mut metrics = Metrics {
            detail_scroll: 20.,
            detail_limit: 40.,
            measured_width: 300.,
            ..Default::default()
        };
        let updated = Entry {
            body: text(&full),
            ..initial
        };
        state.update(&src, &[updated], &[], &mut metrics);
        assert_eq!(state.selected, 9);
        assert_eq!(
            (
                metrics.detail_scroll,
                metrics.detail_limit,
                metrics.measured_width
            ),
            (0., 0., 0.)
        );
        assert_eq!(
            updated.preview(&src, &[], false),
            wide("合成测试内容 最后一句🙂")
        );
        assert!(updated.has_text());
    }
    #[test]
    fn chat_reader_reaches_the_last_retained_multiline_row_in_both_layouts() {
        unsafe extern "C" fn entry(ctx: *mut c_void, i: usize, _: bool) -> Entry {
            unsafe { *ctx.cast::<Entry>().add(i) }
        }
        unsafe extern "C" fn add(_: *mut c_void, _: Rect, _: Kind, _: u64) -> i32 {
            0
        }
        unsafe extern "C" fn icon(_: *mut c_void, _: usize, _: Rect, _: f32) {}
        unsafe extern "C" fn glow(_: u32) -> *const c_void {
            std::ptr::null()
        }

        let title = wide(&"合成测试群名".repeat(12));
        let short = wide("短消息");
        let long = wide(&format!("{}\r\n尾行🙂", "最后一条中文".repeat(160)));
        for channel in [1, 2] {
            let mut entries: [Entry; DETAIL_ROWS] = std::array::from_fn(|i| Entry {
                id: (DETAIL_ROWS - i) as u64,
                channel,
                title: text(&title),
                body: text(if i == DETAIL_ROWS - 1 { &long } else { &short }),
                ..Default::default()
            });
            let mut src = feed(&[]);
            src.count = entries.len();
            src.ctx = entries.as_mut_ptr().cast();
            src.read = entry;
            let mut state = State {
                selected: DETAIL_ROWS as u64,
                filter: channel,
                limits: [DETAIL_ROWS as i32; 3],
                share: 0.405,
                ..Default::default()
            };
            for w in [440., 760.] {
                let frame = Frame {
                    controls: Controls {
                        ctx: std::ptr::null_mut(),
                        add,
                        query: Text::default(),
                        hover: Hover::default(),
                        filter: channel,
                        slide: 0.,
                        alpha: 1.,
                        en: false,
                        searching: false,
                    },
                    ctx: std::ptr::null_mut(),
                    icon,
                    glow,
                    now: 0,
                    midnight: 0,
                    copied: -1,
                    w,
                    h: 330.,
                    allow_open: true,
                    allow_delete: true,
                };
                let mut metrics = Metrics::default();
                let mut probe = probe::Probe::default();
                lens_island_history_draw(probe.canvas(), &src, &mut state, &mut metrics, &frame);
                assert_eq!(probe.wrapped[0].0, String::from_utf16(&title).unwrap());
                assert!(metrics.detail_limit > 500.);
                lens_island_history_view(&mut state, &mut metrics, 3, 20., f32::MAX);
                probe.wrapped.clear();
                lens_island_history_draw(probe.canvas(), &src, &mut state, &mut metrics, &frame);
                assert_eq!(probe.depth, 0);
                assert_eq!(metrics.detail_scroll, metrics.detail_limit);
                let (rendered, rect) = probe.wrapped.last().unwrap();
                assert_eq!(rendered, &String::from_utf16(&long).unwrap());
                let bottom = rect.y + rect.h;
                assert!((frame.h - 73. ..=frame.h - 57.).contains(&bottom));
            }
        }
    }
    #[test]
    fn hidden_bodies_are_neither_groupable_nor_copyable() {
        let conversation = wide("same");
        let stub = wide("收到一条消息");
        let generic = wide("微信提醒");
        let sender = wide("模拟联系人");
        assert!(!lens_island_has_text(true, text(&generic), text(&stub)));
        assert!(lens_island_has_text(true, text(&sender), text(&stub)));
        for label in [
            "",
            "Message preview is off",
            "已关闭消息预览",
            "上次会话的正文未保留",
            "收到一条新消息",
        ] {
            let body = wide(label);
            let e = Entry {
                id: 1,
                body: text(&body),
                conversation: text(&conversation),
                channel: 2,
                ..Default::default()
            };
            assert!(!e.has_text());
            assert!(e.key().is_none());
            if previous(e.body) {
                assert!(!e.unread());
            }
        }
    }
    #[test]
    fn excerpts_keep_surrogate_pairs_and_strip_line_breaks() {
        let body = wide("123456789🙂12345match\nmore");
        let term = wide("match");
        let q = feed(&term);
        let e = Entry {
            body: text(&body),
            ..Default::default()
        };
        let s = String::from_utf16(&e.preview(&q, &q.terms(), true)).unwrap();
        assert_eq!(s, "…🙂12345match more");
        let tail = wide(&format!("{}🙂", "0".repeat(159)));
        let e = Entry {
            body: text(&tail),
            ..Default::default()
        };
        assert_eq!(e.preview(&q, &[], false).len(), 159);
    }
}
