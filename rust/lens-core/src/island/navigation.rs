//! Page order, gesture targets, and tab drawing share the same enabled set.
//! Notification icon adapted from the existing BrimDeck-inspired notice columns.
use super::paint::*;
pub(super) const HOME: u32 = 0;
pub(super) const REMINDER: u32 = 1;
pub(super) const CLIPBOARD: u32 = 2;
pub(super) const FILES: u32 = 3;
pub(super) const HISTORY: u32 = 4;
pub(super) const RADAR: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Tabs {
    pub(super) page: u32,
    pub(super) clipboard: bool,
    pub(super) files: bool,
    pub(super) history: bool,
    reminders: bool,
}
impl Tabs {
    fn pages(self) -> impl Iterator<Item = u32> {
        [HOME, CLIPBOARD, FILES, HISTORY, RADAR, REMINDER]
            .into_iter()
            .filter(move |&id| match id {
                CLIPBOARD => self.clipboard,
                FILES => self.files,
                HISTORY => self.history,
                REMINDER => self.reminders,
                _ => true,
            })
    }
    fn index(self, page: u32) -> usize {
        self.pages().position(|id| id == page).unwrap_or(6)
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_page(tabs: Tabs, step: i32) -> u32 {
    let index = tabs.index(tabs.page);
    let len = tabs.pages().count() as i32;
    let index = if index == 6 { 0 } else { index as i32 };
    let next = (index + step.signum()).rem_euclid(len);
    tabs.pages().nth(next as usize).unwrap_or(HOME)
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_direction(tabs: Tabs, next: u32) -> i32 {
    if tabs.index(next) >= tabs.index(tabs.page) {
        1
    } else {
        -1
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_tab_hit(tabs: Tabs, x: f32, y: f32) -> i32 {
    let bottom = if tabs.page == HISTORY { 32. } else { 29. };
    if !(2.0..bottom).contains(&y) || x < 12. {
        return -1;
    }
    let slot = ((x - 12.) / 28.).floor() as usize;
    match tabs.pages().nth(slot) {
        Some(HOME) => 150,
        Some(CLIPBOARD) => 151,
        Some(FILES) => 152,
        Some(HISTORY) => 153,
        Some(RADAR) => 155,
        _ => -1,
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_dots(c: Canvas, tabs: Tabs, w: f32, h: f32, a: f32) {
    if !tabs.reminders || a <= 0.01 {
        return;
    }
    let mut x = w / 2. - (tabs.pages().count() as f32 * 10. + 6.) / 2.;
    for page in tabs.pages() {
        let current = page == tabs.page;
        let dot = if current { 14. } else { 5. };
        c.round(
            rect(x, h - 9., dot, 5.),
            2.5,
            WHITE,
            a * if current { 0.85 } else { 0.3 },
        );
        x += dot + 5.;
    }
}
fn bell(c: &Canvas, x: f32, a: f32, unread: bool) {
    let y = 14.;
    c.arc(x, y - 1., 4.4, 5.7, 270., 180., WHITE, a);
    for s in [-1., 1.] {
        c.line(x + s * 5., y - 1., x + s * 5., y + 2., WHITE, a, 1.3);
        c.line(x + s * 5., y + 2., x + s * 6.45, y + 4.1, WHITE, a, 1.3);
    }
    c.line(x - 6.4, y + 4.1, x + 6.4, y + 4.1, WHITE, a, 1.3);
    c.line(x, y - 7.3, x, y - 6.7, WHITE, a, 1.4);
    c.arc(x, y + 5.3, 1.1, 2.35, 90., 180., WHITE, a);
    if unread {
        c.ellipse(rect(x + 3.5, y - 8.6, 5.4, 5.4), 0x339dff, 1.);
    }
}
fn radar(c: &Canvas, x: f32, a: f32, selected: bool) {
    let y = 14.;
    c.arc(x, y, 6.8, 8., 0., 360., WHITE, a);
    c.arc(x, y, 3.65, 4.8, 61., 291., WHITE, a * 0.85);
    c.arc(
        x,
        y,
        0.,
        6.9,
        0.,
        44.,
        WHITE,
        if selected { 0.24 * a } else { 0.15 * a },
    );
    c.line(x, y, x + 5.35, y - 5.35, WHITE, a, 1.35);
    c.ellipse(rect(x - 1.24, y - 1.24, 2.48, 2.48), WHITE, a);
    c.ellipse(
        rect(x - 5.3, y - 3.1, 2.7, 2.7),
        if selected { 0x67f2c9 } else { WHITE },
        a,
    );
}

#[repr(C)]
pub struct Navigation {
    tabs: Tabs,
    hot: [f32; 6],
    from: f32,
    fade: f32,
    alpha: f32,
    unread: bool,
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_navigation(c: Canvas, n: Navigation) -> f32 {
    let tabs = n.tabs;
    let a = n.alpha;
    let history = tabs.page == HISTORY;
    if history {
        let span = 92. + (u8::from(tabs.clipboard) + u8::from(tabs.files)) as f32 * 28.;
        c.round(rect(12., 4., span, 28.), 8., WHITE, 0.065 * a);
    }
    c.offset(0., if history { 4. } else { 0. });
    let mut active = 26.;
    for (i, page) in tabs.pages().enumerate() {
        if page == REMINDER {
            break;
        }
        let x = 26. + i as f32 * 28.;
        let selected = tabs.page == page;
        let hot = n.hot[page as usize];
        if selected {
            active = x;
        }
        if matches!(page, HOME | CLIPBOARD | FILES) && hot > 0. {
            c.round(rect(x - 12., 2., 24., 23.), 7., WHITE, 0.1 * a * hot);
        }
        let icon = rect(x - 8., 6., 16., 16.);
        match page {
            HOME => c.resource(6209, icon),
            CLIPBOARD => c.resource(if selected { 6210 } else { 6211 }, icon),
            FILES => c.resource(if selected { 6212 } else { 6213 }, icon),
            HISTORY => {
                if selected {
                    c.round(rect(x - 13., 2., 26., 24.), 6., WHITE, 0.14 * a);
                }
                bell(
                    &c,
                    x,
                    if selected { a } else { (0.48 + 0.52 * hot) * a },
                    n.unread,
                );
            }
            RADAR => radar(
                &c,
                x,
                if selected { a } else { (0.55 + 0.45 * hot) * a },
                selected,
            ),
            _ => {}
        }
    }
    let pos = active + (n.from - active) * (1. - n.fade.clamp(0., 1.));
    if !history {
        c.round(rect(pos - 3., 26., 6., 1.), 0.5, WHITE, 0.65 * a);
    }
    c.offset(0., 0.);
    pos
}

#[unsafe(no_mangle)]
pub extern "C" fn lens_island_surface(
    c: Canvas,
    w: f32,
    h: f32,
    radius: f32,
    attached: bool,
    translucent: bool,
) -> f32 {
    let r = if attached { 0. } else { radius };
    if attached || translucent {
        // A minimal fill keeps blank glass hit-testable. The material worker
        // paints the actual backdrop, before the final outline is applied.
        c.round(
            rect(0., 0., w, h),
            r,
            0,
            if translucent { 1. / 255. } else { 1. },
        );
    } else {
        c.round(rect(0., 0., w, h), r, 0x2a2a2e, 1.);
        c.round(rect(0.75, 0.75, w - 1.5, h - 1.5), r - 0.75, 0, 1.);
    }
    r
}
#[unsafe(no_mangle)]
pub extern "C" fn lens_island_copy(c: Canvas, w: f32, h: f32, feedback: f32, english: bool) {
    let a = (1. - (h - 34.).abs() / 30.).clamp(0., 1.) * feedback;
    let y = h / 2.;
    c.line(21., y, 25., y + 4., 0x30d158, a, 1.8);
    c.line(25., y + 4., 32., y - 5., 0x30d158, a, 1.8);
    c.label(
        &wide(if english { "Copied" } else { "已拷贝" }),
        rect(w - 98., y - 10., 77., 20.),
        12.,
        WHITE,
        a,
        MEDIUM,
        RIGHT,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_enabled_combination_has_matching_tabs_and_bidirectional_wheel() {
        for flags in 0..16 {
            let tabs = Tabs {
                page: 0,
                clipboard: flags & 1 != 0,
                files: flags & 2 != 0,
                history: flags & 4 != 0,
                reminders: flags & 8 != 0,
            };
            let pages = tabs.pages().collect::<Vec<_>>();
            for (i, &id) in pages.iter().enumerate() {
                let t = Tabs { page: id, ..tabs };
                assert_eq!(lens_island_page(t, 0), id);
                assert_eq!(lens_island_page(t, 1), pages[(i + 1) % pages.len()]);
                assert_eq!(
                    lens_island_page(t, -1),
                    pages[(i + pages.len() - 1) % pages.len()]
                );
                assert_eq!(
                    lens_island_tab_hit(t, 26. + i as f32 * 28., 14.),
                    [150, -1, 151, 152, 153, 155][id as usize]
                );
            }
        }
    }
}
