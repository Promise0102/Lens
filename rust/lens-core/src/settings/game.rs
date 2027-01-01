//! Foreground-only game detection. The process image is queried once per
//! (HWND, PID) and only when the fullscreen flags do not already decide.
use super::{Wide, wire::List};
#[repr(C)]
struct Probe {
    pid: extern "C" fn(usize) -> u32,
    image: extern "C" fn(u32, *mut u16, u32) -> u32,
    same: extern "C" fn(Wide, Wide) -> bool,
}
#[derive(Default)]
struct Game {
    programs: Vec<Vec<u16>>,
    cached: Option<(usize, u32, bool)>,
    enabled: bool,
    idle: bool,
    resume: u64,
    last_fullscreen: usize,
}
impl Game {
    fn configure(&mut self, enabled: bool, paths: Vec<String>) {
        self.programs = paths
            .into_iter()
            .map(|s| s.encode_utf16().collect())
            .collect();
        self.enabled = enabled;
        self.cached = None;
        if !enabled {
            self.idle = false;
            self.resume = 0;
            self.last_fullscreen = 0;
        }
    }
    fn selected(&mut self, probe: &Probe, hwnd: usize) -> bool {
        if self.programs.is_empty() || hwnd == 0 {
            return false;
        }
        let pid = (probe.pid)(hwnd);
        if let Some((w, p, result)) = self.cached {
            if (w, p) == (hwnd, pid) {
                return result;
            }
        }
        let mut buf = vec![0u16; 32768];
        let n = (probe.image)(pid, buf.as_mut_ptr(), buf.len() as u32) as usize;
        let wide = |s: &[u16]| Wide {
            data: s.as_ptr(),
            len: s.len(),
        };
        let result = n != 0
            && n <= buf.len()
            && self
                .programs
                .iter()
                .any(|p| (probe.same)(wide(p), wide(&buf[..n])));
        self.cached = Some((hwnd, pid, result));
        result
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_game_new() -> *mut Game {
    Box::into_raw(Box::new(Game {
        enabled: true,
        ..Game::default()
    }))
}
#[unsafe(no_mangle)]
unsafe extern "C" fn lens_game_drop(game: *mut Game) {
    if !game.is_null() {
        // SAFETY: ownership of the opaque policy is transferred back exactly once.
        unsafe {
            drop(Box::from_raw(game));
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_game_configure(game: &mut Game, enabled: bool, paths: List, front: &mut bool) {
    game.configure(enabled, paths.copy().unwrap_or_default());
    if !enabled {
        *front = false;
    }
}
#[repr(C)]
struct Foreground {
    now: u64,
    window: usize,
    foreign: bool,
    exclusive: bool,
    fullscreen: bool,
    capture: bool,
    desktop: bool,
    windowed: bool,
}
#[unsafe(no_mangle)]
extern "C" fn lens_game_observe(
    game: &mut Game,
    probe: &Probe,
    event: &Foreground,
    front: &mut bool,
) -> bool {
    if !game.enabled || event.capture || event.desktop {
        *front = false;
        game.resume = 0;
        game.idle = false;
        game.last_fullscreen = 0;
        return false;
    }
    *front = event.foreign
        && (event.exclusive || event.fullscreen || game.selected(probe, event.window));
    if *front {
        game.resume = event.now.saturating_add(2000);
        game.last_fullscreen = if event.fullscreen { event.window } else { 0 };
    } else if event.foreign
        && event.windowed
        && event.window != 0
        && event.window == game.last_fullscreen
    {
        // F11 / Alt+Enter leaves the same application focused. Its verified
        // windowed bounds establish that this is not a transient Alt+Tab.
        game.resume = 0;
    }
    game.idle = *front || (game.idle && event.now < game.resume);
    if !game.idle {
        game.last_fullscreen = 0;
    }
    game.idle
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    static CALLS: AtomicU32 = AtomicU32::new(0);
    static PID: AtomicU32 = AtomicU32::new(1);
    extern "C" fn pid(_: usize) -> u32 {
        PID.load(SeqCst)
    }
    extern "C" fn image(pid: u32, out: *mut u16, n: u32) -> u32 {
        CALLS.fetch_add(1, SeqCst);
        if pid != 1 || n < 1 {
            return 0;
        }
        // SAFETY: the fake process port is passed a nonempty writable buffer.
        unsafe { *out = 88 };
        1
    }
    extern "C" fn same(a: Wide, b: Wide) -> bool {
        a.units() == b.units()
    }
    #[test]
    fn exit_to_the_desktop_or_same_window_resumes_without_breaking_switch_grace() {
        let probe = Probe { pid, image, same };
        let mut game = Game {
            enabled: true,
            ..Default::default()
        };
        let mut front = false;
        let mut e = Foreground {
            now: 10,
            window: 5,
            foreign: true,
            exclusive: false,
            fullscreen: true,
            capture: false,
            desktop: false,
            windowed: false,
        };
        assert!(lens_game_observe(&mut game, &probe, &e, &mut front));
        e.fullscreen = false;
        e.now = 20;
        // Missing geometry on an intermediate frame is not an exit.
        assert!(lens_game_observe(&mut game, &probe, &e, &mut front));
        e.windowed = true;
        e.window = 6;
        assert!(lens_game_observe(&mut game, &probe, &e, &mut front));
        e.window = 5;
        assert!(!lens_game_observe(&mut game, &probe, &e, &mut front));
        e.windowed = false;
        e.fullscreen = true;
        assert!(lens_game_observe(&mut game, &probe, &e, &mut front));
        e.desktop = true;
        assert!(!lens_game_observe(&mut game, &probe, &e, &mut front));
        assert!(!front && !game.idle && game.resume == 0);
    }
    #[test]
    fn foreground_cache_grace_and_capture() {
        let probe = Probe { pid, image, same };
        let mut g = Game::default();
        g.configure(true, vec!["X".into()]);
        let mut front = false;
        let mut e = Foreground {
            window: 10,
            now: 100,
            foreign: true,
            exclusive: false,
            fullscreen: true,
            capture: false,
            desktop: false,
            windowed: false,
        };
        assert!(lens_game_observe(&mut g, &probe, &e, &mut front));
        assert_eq!(CALLS.load(SeqCst), 0);
        e.fullscreen = false;
        for _ in 0..2 {
            assert!(lens_game_observe(&mut g, &probe, &e, &mut front));
        }
        assert_eq!(CALLS.load(SeqCst), 1);
        PID.store(2, SeqCst);
        e.now = 2099;
        assert!(lens_game_observe(&mut g, &probe, &e, &mut front) && !front);
        assert_eq!(CALLS.load(SeqCst), 2);
        e.now = 2100;
        assert!(!lens_game_observe(&mut g, &probe, &e, &mut front));
        e.exclusive = true;
        assert!(lens_game_observe(&mut g, &probe, &e, &mut front));
        e.capture = true;
        assert!(!lens_game_observe(&mut g, &probe, &e, &mut front));
        e.capture = false;
        e.foreign = false;
        assert!(!lens_game_observe(&mut g, &probe, &e, &mut front));
    }
}
