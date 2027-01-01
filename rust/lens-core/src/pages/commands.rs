//! Exact v1 allowlist. The numbers are the stable PageCommand ABI in
//! core/ui/page_bridge.h. Keep wire keys and destination sessions together:
//! one declaration selects the command for both managers and its recipient.
use super::{Input, Text, decode_layout, valid_radial_shortcut};

const CITY_FIRST: i32 = 5_897_964;
const CITY_LAST: i32 = CITY_FIRST + 8191;
const MAX_MESSAGE: usize = "v1|dynamicIsland|calendarStyle|chinese-almanac".len();

macro_rules! commands {
    ($($session:ident {
        $($wire:literal => $id:literal,)*
        numbers { $($prefix:literal => $min:literal..=$max:literal, $first:literal..=$last:literal;)* }
    })*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[repr(i32)]
        pub enum Route { $($session,)* }

        fn fixed(key: &str) -> Option<i32> {
            match key {
                $($($wire => Some($id),)*)*
                _ => None,
            }
        }
        fn range(key: &str) -> Option<(u32, u32, i32)> {
            match key {
                $($($prefix => Some(($min, $max, $first)),)*)*
                _ => None,
            }
        }
        #[unsafe(no_mangle)]
        pub extern "C" fn lens_page_route(command: i32) -> Route {
            match command {
                $($($id)|+ $(| $first..=$last)* => Route::$session,)*
                CITY_FIRST..=CITY_LAST => Route::Weather,
                _ => Route::Window,
            }
        }
        $( $(const _: () = assert!($last-$first == $max-$min);)* )*
    }
}

// Numeric entries pair the accepted wire interval with the matching
// inclusive command interval. Compact face/font "none" were appended later.
commands! {
    Window {
        "ready" => 1,
        "window|minimize" => 2,
        "window|maximize" => 3,
        "window|close" => 4,
        "window|drag" => 5,
        "window|dropzone-local" => 6,
        "window|dropzone-music" => 7,
        "window|dropzone-none" => 8,
        "wallpaper|dropFiles" => 9,
        "music|dropFiles" => 10,
        "manager-home" => 5908212,
        numbers {}
    }
    Island {
        "dynamicIsland|enabled|true" => 16279,
        "dynamicIsland|enabled|false" => 16280,
        "dynamicIsland|locked|true" => 16281,
        "dynamicIsland|locked|false" => 16282,
        "dynamicIsland|reset" => 16283,
        "dynamicIsland|expand" => 16284,
        "dynamicIsland|collapse" => 16285,
        "dynamicIsland|focus" => 16286,
        "dynamicIsland|stopFocus" => 16287,
        "dynamicIsland|hideFullscreen|true" => 16288,
        "dynamicIsland|hideFullscreen|false" => 16289,
        "dynamicIsland|topmost|true" => 16290,
        "dynamicIsland|topmost|false" => 16291,
        "dynamicIsland|hover|true" => 16292,
        "dynamicIsland|hover|false" => 16293,
        "dynamicIsland|autoHide|true" => 16294,
        "dynamicIsland|autoHide|false" => 16295,
        "dynamicIsland|size|small" => 16296,
        "dynamicIsland|size|standard" => 16297,
        "dynamicIsland|size|large" => 16298,
        "dynamicIsland|material|none" => 16299,
        "dynamicIsland|material|liquid-glass" => 16300,
        "dynamicIsland|material|frosted-glass" => 16301,
        "dynamicIsland|material|acrylic" => 16302,
        "dynamicIsland|shape|standard" => 16303,
        "dynamicIsland|shape|capsule" => 16304,
        "dynamicIsland|resetAppearance" => 16305,
        "dynamicIsland|clockStyle|simple" => 16306,
        "dynamicIsland|clockStyle|progress" => 16307,
        "dynamicIsland|clockStyle|digital" => 16308,
        "dynamicIsland|clockStyle|date" => 16309,
        "dynamicIsland|clockStyle|flip" => 16310,
        "dynamicIsland|clockStyle|pixel" => 16311,
        "dynamicIsland|animationSpeed|slow" => 16312,
        "dynamicIsland|animationSpeed|normal" => 16313,
        "dynamicIsland|animationSpeed|fast" => 16314,
        "dynamicIsland|bounce|subtle" => 16315,
        "dynamicIsland|bounce|normal" => 16316,
        "dynamicIsland|bounce|bouncy" => 16317,
        "dynamicIsland|preview|compact" => 16318,
        "dynamicIsland|preview|expanded" => 16319,
        "dynamicIsland|preview|stop" => 16320,
        "dynamicIsland|calendarStyle|default" => 28749,
        "dynamicIsland|calendarStyle|chinese-almanac" => 28750,
        "dynamicIsland|countdownStyle|standard" => 2963609,
        "dynamicIsland|countdownStyle|violet" => 2963610,
        "dynamicIsland|autoPopupEnabled|true" => 2963611,
        "dynamicIsland|autoPopupEnabled|false" => 2963612,
        "dynamicIsland|compactFace|6" => 5908208,
        "dynamicIsland|compactTimeFont|6" => 5908209,
        "dynamicIsland|compactTimeEnabled|true" => 5908210,
        "dynamicIsland|compactTimeEnabled|false" => 5908211,
        numbers {
            "dynamicIsland|leftWidget" => 0..=30, 16321..=16351;
            "dynamicIsland|rightWidget" => 0..=30, 16352..=16382;
            "dynamicIsland|screen" => 0..=64, 16383..=16447;
            "dynamicIsland|hoverDelayMs" => 100..=1000, 16448..=17348;
            "dynamicIsland|expandedLayout" => 0..=11032, 17349..=28381;
            "dynamicIsland|countdownDate" => 0..=2932896, 30712..=2963608;
            "dynamicIsland|compactFace" => 0..=5, 5908196..=5908201;
            "dynamicIsland|compactTimeFont" => 0..=5, 5908202..=5908207;
        }
    }
    Clock {
        "clock|enabled|true" => 11,
        "clock|enabled|false" => 12,
        "clock|style|welfare" => 13,
        "clock|style|mond" => 14,
        "clock|style|insideDream" => 15,
        "clock|style|simple" => 16,
        "clock|style|largeDate" => 17,
        "clock|style|analogClassic" => 18,
        "clock|style|digitalCard" => 19,
        "clock|style|analogMinimal" => 20,
        "clock|style|analogSquare" => 21,
        "clock|material|none" => 22,
        "clock|material|liquid-glass" => 23,
        "clock|material|frosted-glass" => 24,
        "clock|material|acrylic" => 25,
        "clock|reset" => 26,
        "clock|color" => 2963613,
        "clock|position" => 2963614,
        "clock|center" => 2963615,
        "clock|centerHorizontal" => 2963616,
        "clock|style|cityCard" => 2963984,
        numbers {
            "clock|scale" => 40..=300, 2963617..=2963877;
            "clock|instance" => 1..=16, 2963947..=2963962;
        }
    }
    Pomodoro {
        "pomodoro|enabled|true" => 2964051,
        "pomodoro|enabled|false" => 2964052,
        "pomodoro|material|liquid-glass" => 2964053,
        "pomodoro|material|frosted-glass" => 2964054,
        "pomodoro|material|acrylic" => 2964055,
        "pomodoro|reset" => 2964056,
        "pomodoro|autoStart|true" => 2964306,
        "pomodoro|autoStart|false" => 2964307,
        "pomodoro|sound|true" => 2964308,
        "pomodoro|sound|false" => 2964309,
        "pomodoro|toggle" => 2964310,
        "pomodoro|skip" => 2964311,
        "pomodoro|restart" => 2964312,
        "pomodoro|color" => 2964313,
        "pomodoro|material|none" => 5897961,
        numbers {
            "pomodoro|style" => 1..=2, 2964057..=2964058;
            "pomodoro|focus" => 1..=120, 2964059..=2964178;
            "pomodoro|shortBreak" => 1..=60, 2964179..=2964238;
            "pomodoro|longBreak" => 1..=60, 2964239..=2964298;
            "pomodoro|rounds" => 2..=8, 2964299..=2964305;
            "pomodoro|instance" => 1..=16, 2964314..=2964329;
            "pomodoro|scale" => 50..=300, 5907694..=5907944;
        }
    }
    Countdown {
        "countdown|enabled|true" => 2964330,
        "countdown|enabled|false" => 2964331,
        "countdown|material|liquid-glass" => 2964332,
        "countdown|material|frosted-glass" => 2964333,
        "countdown|material|acrylic" => 2964334,
        "countdown|reset" => 2964335,
        "countdown|preset|custom" => 2964339,
        "countdown|preset|newYear" => 2964340,
        "countdown|preset|springFestival" => 2964341,
        "countdown|preset|labourDay" => 2964342,
        "countdown|preset|dragonBoat" => 2964343,
        "countdown|preset|midAutumn" => 2964344,
        "countdown|preset|nationalDay" => 2964345,
        "countdown|preset|christmas" => 2964346,
        "countdown|yearly|true" => 2964347,
        "countdown|yearly|false" => 2964348,
        "countdown|mode|up" => 2964349,
        "countdown|mode|down" => 2964350,
        "countdown|edit" => 2964351,
        "countdown|color" => 2964352,
        "countdown|accent" => 2964353,
        "countdown|material|none" => 5897962,
        numbers {
            "countdown|style" => 1..=3, 2964336..=2964338;
            "countdown|instance" => 1..=16, 2964354..=2964369;
            "countdown|date" => 0..=2932896, 2964370..=5897266;
            "countdown|scale" => 50..=300, 5907945..=5908195;
        }
    }
    Moments {
        "moments|enabled|true" => 5897267,
        "moments|enabled|false" => 5897268,
        "moments|material|liquid-glass" => 5897269,
        "moments|material|frosted-glass" => 5897270,
        "moments|material|acrylic" => 5897271,
        "moments|reset" => 5897272,
        "moments|shuffle|true" => 5897873,
        "moments|shuffle|false" => 5897874,
        "moments|add" => 5897875,
        "moments|clear" => 5897876,
        "moments|material|none" => 5897963,
        numbers {
            "moments|style" => 1..=2, 5897273..=5897274;
            "moments|interval" => 3..=600, 5897275..=5897872;
            "moments|remove" => 1..=60, 5897877..=5897936;
            "moments|instance" => 1..=16, 5897937..=5897952;
            "moments|scale" => 50..=300, 5907443..=5907693;
        }
    }
    Calendar {
        "calendar|enabled|true" => 27,
        "calendar|enabled|false" => 28,
        "calendar|theme|spacious" => 29,
        "calendar|theme|split" => 30,
        "calendar|theme|todo" => 31,
        "calendar|theme|island" => 32,
        "calendar|material|liquid-glass" => 33,
        "calendar|material|frosted-glass" => 34,
        "calendar|material|acrylic" => 35,
        "calendar|material|solid" => 36,
        "calendar|textColor" => 37,
        "calendar|highlightColor" => 38,
        "calendar|panelColor" => 39,
        "calendar|reset" => 40,
        "calendar|theme|tile" => 2963980,
        "calendar|theme|grid" => 2963981,
        "calendar|theme|countdown" => 2963982,
        "calendar|theme|remaining" => 2963983,
        "calendar|material|none" => 5897954,
        numbers {
            "calendar|instance" => 1..=16, 2963931..=2963946;
            "calendar|scale" => 50..=300, 5907192..=5907442;
        }
    }
    Performance {
        "performance|enabled|true" => 41,
        "performance|enabled|false" => 42,
        "performance|material|liquid-glass" => 43,
        "performance|material|frosted-glass" => 44,
        "performance|material|acrylic" => 45,
        "performance|reset" => 46,
        "performance|resource-snapshot" => 47,
        "performance|style|1" => 2963878,
        "performance|style|2" => 2963879,
        "performance|color" => 2963880,
        "performance|style|3" => 2963979,
        "performance|material|none" => 5897955,
        numbers {
            "performance|instance" => 1..=16, 2963899..=2963914;
            "performance|scale" => 50..=300, 5906690..=5906940;
        }
    }
    Spectrum {
        "spectrum|enabled|true" => 28382,
        "spectrum|enabled|false" => 28383,
        "spectrum|reset" => 28384,
        "spectrum|style|pulse" => 28385,
        "spectrum|style|blocks" => 28386,
        "spectrum|style|waves" => 28387,
        "spectrum|color" => 2963881,
        numbers {
            "spectrum|size" => 50..=300, 28388..=28638;
            "spectrum|pulse|barWidth" => 2..=24, 28639..=28661;
            "spectrum|pulse|barGap" => 0..=12, 28662..=28674;
            "spectrum|blocks|barWidth" => 2..=24, 28675..=28697;
            "spectrum|blocks|barGap" => 0..=12, 28698..=28710;
            "spectrum|waves|barWidth" => 2..=24, 28711..=28733;
            "spectrum|waves|barGap" => 0..=12, 28734..=28746;
            "spectrum|instance" => 1..=16, 2963963..=2963978;
        }
    }
    TodayTodo {
        "todayTodo|enabled|true" => 16272,
        "todayTodo|enabled|false" => 16273,
        "todayTodo|material|liquid-glass" => 16274,
        "todayTodo|material|frosted-glass" => 16275,
        "todayTodo|material|acrylic" => 16276,
        "todayTodo|material|solid" => 16277,
        "todayTodo|reset" => 16278,
        "todayTodo|color" => 2963882,
        "todayTodo|material|none" => 5897960,
        numbers {
            "todayTodo|instance" => 1..=32, 5906156..=5906187;
            "todayTodo|scale" => 50..=300, 5906941..=5907191;
        }
    }
    Almanac {
        "almanac|enabled|true" => 48,
        "almanac|enabled|false" => 49,
        "almanac|material|liquid-glass" => 50,
        "almanac|material|frosted-glass" => 51,
        "almanac|material|acrylic" => 52,
        "almanac|reset" => 53,
        "almanac|material|none" => 5897956,
        numbers {
            "almanac|instance" => 1..=16, 2963915..=2963930;
            "almanac|scale" => 50..=300, 5906439..=5906689;
        }
    }
    Weather {
        "weather|enabled|true" => 54,
        "weather|enabled|false" => 55,
        "weather|material|liquid-glass" => 56,
        "weather|material|frosted-glass" => 57,
        "weather|material|acrylic" => 58,
        "weather|reset" => 59,
        "weather|refresh" => 60,
        "weather|location-settings" => 61,
        "weather|city|auto" => 62,
        "weather|city|beijing" => 63,
        "weather|city|shanghai" => 64,
        "weather|city|guangzhou" => 65,
        "weather|city|shenzhen" => 66,
        "weather|city|hangzhou" => 67,
        "weather|city|chengdu" => 68,
        "weather|city|wuhan" => 69,
        "weather|city|nanjing" => 70,
        "weather|city|zhengzhou" => 71,
        "weather|style|1" => 72,
        "weather|style|2" => 73,
        "weather|style|3" => 74,
        "weather|style|4" => 75,
        "weather|material|none" => 5897957,
        numbers {
            "weather|instance" => 1..=16, 2963883..=2963898;
            "weather|scale" => 50..=300, 5906188..=5906438;
        }
    }
    Organizer {
        "organizer|enabled|true" => 76,
        "organizer|enabled|false" => 77,
        "organizer|material|liquid-glass" => 78,
        "organizer|material|frosted-glass" => 79,
        "organizer|material|acrylic" => 80,
        "organizer|reset" => 81,
        "organizer|showNames|true" => 178,
        "organizer|showNames|false" => 179,
        "organizer|collectNew|true" => 2964049,
        "organizer|collectNew|false" => 2964050,
        "organizer|rename" => 5897953,
        "organizer|material|none" => 5897958,
        numbers {
            "organizer|iconScale" => 50..=120, 82..=152;
            "organizer|iconSpacing" => 0..=24, 153..=177;
            "organizer|instance" => 1..=64, 2963985..=2964048;
        }
    }
    Radial {
        "radial|enabled|true" => 7219,
        "radial|enabled|false" => 7220,
        "radial|material|liquid-glass" => 7221,
        "radial|material|frosted-glass" => 7222,
        "radial|material|acrylic" => 7223,
        "radial|reset" => 7224,
        "radial|capture|true" => 7225,
        "radial|capture|false" => 7226,
        "radial|material|none" => 5897959,
        numbers {
            "radial|shortcut" => 1..=4095, 7227..=11321;
        }
    }
    Dock {
        "dock|enabled|true" => 11322,
        "dock|enabled|false" => 11323,
        "dock|material|liquid-glass" => 11324,
        "dock|material|frosted-glass" => 11325,
        "dock|material|acrylic" => 11326,
        "dock|reset" => 11327,
        "dock|material|none" => 11328,
        "dock|reflection|true" => 11329,
        "dock|reflection|false" => 11330,
        "dock|systemTray|true" => 11331,
        "dock|systemTray|false" => 11332,
        "dock|showNotificationArea|true" => 11333,
        "dock|showNotificationArea|false" => 11334,
        "dock|summonEnabled|true" => 11335,
        "dock|summonEnabled|false" => 11336,
        "dock|summonCapture|true" => 11337,
        "dock|summonCapture|false" => 11338,
        "dock|summonMode|shortcut" => 11339,
        "dock|summonMode|edge" => 11340,
        "dock|positionMode|center" => 15674,
        "dock|positionMode|left" => 15675,
        "dock|positionMode|right" => 15676,
        "dock|edge|bottom" => 15677,
        "dock|edge|top" => 15678,
        "dock|edge|left" => 15679,
        "dock|edge|right" => 15680,
        "dock|showStartMenu|true" => 15681,
        "dock|showStartMenu|false" => 15682,
        "dock|launchpadEnabled|true" => 15683,
        "dock|launchpadEnabled|false" => 15684,
        "dock|showRunning|true" => 28747,
        "dock|showRunning|false" => 28748,
        "dock|runningPreview|false" => 28751,
        "dock|runningPreview|true" => 28752,
        "dock|animation|true" => 28753,
        "dock|animation|false" => 28754,
        "dock|animateRestore|true" => 28755,
        "dock|animateRestore|false" => 28756,
        "dock|animateLaunch|true" => 28757,
        "dock|animateLaunch|false" => 28758,
        "dock|animateClose|true" => 28759,
        "dock|animateClose|false" => 28760,
        numbers {
            "dock|summonShortcut" => 0..=4095, 11341..=15436;
            "dock|screen" => 0..=64, 15437..=15501;
            "dock|iconScale" => 50..=120, 15502..=15572;
            "dock|position" => 0..=100, 15573..=15673;
            "dock|positionOffset" => 0..=50, 15685..=15735;
            "dock|bottomOffset" => 0..=160, 15736..=15896;
            "dock|iconSpacing" => 4..=24, 15897..=15917;
            "dock|launchpadScale" => 60..=140, 15918..=15998;
            "dock|launchpadIconScale" => 50..=120, 15999..=16069;
            "dock|reflectionRatio" => 0..=100, 16070..=16170;
            "dock|reflectionTransparency" => 0..=100, 16171..=16271;
            "dock|animationDuration" => 50..=2000, 28761..=30711;
        }
    }
    Icons {
        "icons|enabled|true" => 180,
        "icons|enabled|false" => 181,
        "icons|autoHide|true" => 182,
        "icons|autoHide|false" => 183,
        "icons|restoreOnInput|true" => 184,
        "icons|restoreOnInput|false" => 185,
        "icons|reset" => 186,
        numbers {
            "icons|delay" => 3..=60, 187..=244;
        }
    }
    Taskbar {
        "taskbar|enabled|true" => 245,
        "taskbar|enabled|false" => 246,
        "taskbar|transparent|true" => 247,
        "taskbar|transparent|false" => 248,
        "taskbar|autoHide|true" => 249,
        "taskbar|autoHide|false" => 250,
        "taskbar|hideBehavior|fully-hidden" => 251,
        "taskbar|hideBehavior|auto-hide" => 252,
        "taskbar|reset" => 253,
        numbers {}
    }
    Minimize {
        "minimize|enabled|true" => 254,
        "minimize|enabled|false" => 255,
        "minimize|restore|true" => 256,
        "minimize|restore|false" => 257,
        "minimize|launch|true" => 258,
        "minimize|launch|false" => 259,
        "minimize|multiMonitor|true" => 260,
        "minimize|multiMonitor|false" => 261,
        "minimize|unhideTaskbar|true" => 262,
        "minimize|unhideTaskbar|false" => 263,
        "minimize|engine|modern" => 264,
        "minimize|engine|classic" => 265,
        "minimize|reset" => 266,
        numbers {
            "minimize|durationMs" => 50..=2000, 267..=2217;
            "minimize|unhideDurationMs" => 0..=5000, 2218..=7218;
        }
    }
}

fn parse(text: &str, lookup: impl FnOnce(&str) -> Option<i32>) -> Option<i32> {
    let key = text.strip_prefix("v1|")?;
    if let Some(id) = fixed(key) {
        return Some(id);
    }
    let (prefix, value) = key.rsplit_once('|')?;
    if prefix == "weather|city" {
        let digits = value.strip_prefix("geo-")?;
        if digits.len() > 10 || digits.starts_with('0') || !decimal(digits) {
            return None;
        }
        return lookup(value)
            .filter(|index| (0..=CITY_LAST - CITY_FIRST).contains(index))
            .map(|index| CITY_FIRST + index);
    }
    let (min, max, first) = range(prefix)?;
    if value.len() > 7 || (value.len() > 1 && value.starts_with('0')) || !decimal(value) {
        return None;
    }
    let n = value.parse::<u32>().ok()?;
    if !(min..=max).contains(&n) {
        return None;
    }
    match prefix {
        "dynamicIsland|expandedLayout" => {
            decode_layout(n)?;
        }
        "radial|shortcut" if !valid_radial_shortcut(n) => return None,
        "dock|summonShortcut" if !crate::dock::lens_dock_shortcut(n) => return None,
        _ => {}
    }
    Some(first + (n - min) as i32)
}

pub(super) fn decimal(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|c| c.is_ascii_digit())
}

/// # Safety
/// Input must be readable UTF-16. The host's city catalog callback may
/// borrow its ASCII argument only until it returns a zero-based index or -1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lens_page_command(
    input: Input,
    json: bool,
    city: extern "C" fn(*const u8, usize) -> i32,
) -> i32 {
    let Some(text) = (unsafe { input.read(MAX_MESSAGE + if json { 2 } else { 0 }) }) else {
        return 0;
    };
    let key = if json {
        text.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
    } else {
        Some(text.as_str())
    };
    key.and_then(|s| parse(s, |id| Some(city(id.as_ptr(), id.len()))))
        .unwrap_or(0)
}

#[repr(C)]
pub struct Rename {
    id: Text<36>,
    title: Text<320>,
}

fn rename(json: &str) -> Option<Rename> {
    let payload = json
        .strip_prefix("\"v1|organizer|rename|")?
        .strip_suffix('"')?;
    let (id, hex) = payload.split_once('|')?;
    if id != "default"
        && !(id.len() == 36
            && id.bytes().enumerate().all(|(i, c)| match i {
                8 | 13 | 18 | 23 => c == b'-',
                _ => c.is_ascii_hexdigit(),
            }))
    {
        return None;
    }
    if hex.is_empty() || hex.len() > 640 || hex.len() % 2 != 0 {
        return None;
    }
    let digit = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    // Preserve the raw title. The session reports invalid UTF-8/names to
    // the editor instead of silently dropping an otherwise valid command.
    let mut title = Text::default();
    for pair in hex.as_bytes().chunks_exact(2) {
        title.bytes[title.len as usize] = digit(pair[0])? * 16 + digit(pair[1])?;
        title.len += 1;
    }
    Some(Rename {
        id: Text::new(id)?,
        title,
    })
}

const MAX_RENAME: usize = "\"v1|organizer|rename|".len() + 36 + 1 + 640 + 1;
decoder!(lens_page_rename, Rename, MAX_RENAME, rename);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_v1_and_city_limits() {
        let parse = |s: &str| {
            parse(s, |id| match id {
                "geo-1279433" => Some(0),
                "geo-1" => Some(8191),
                "geo-2" => Some(8192),
                _ => None,
            })
        };
        assert_eq!(parse("v1|weather|city|geo-1279433"), Some(CITY_FIRST));
        assert_eq!(parse("v1|weather|city|geo-1"), Some(CITY_LAST));
        assert_eq!(parse("v1|weather|city|geo-2"), None);
        for command in [
            "v1|clock|scale|+40",
            "v1|dock|position|01",
            "v1|ready\0",
            "v1|dock|summonShortcut|371",
            "v1|weather|city|geo-01279433",
            "v1|radial|shortcut|2100x",
            "v1|calendar|scale|301",
        ] {
            assert!(parse(command).is_none(), "{command}");
        }
        for (command, session) in [
            ("v1|dynamicIsland|expandedLayout|3706", Route::Island),
            ("v1|dynamicIsland|compactFace|6", Route::Island),
            (
                "v1|dynamicIsland|calendarStyle|chinese-almanac",
                Route::Island,
            ),
            ("v1|moments|remove|2", Route::Moments),
            ("v1|radial|shortcut|1618", Route::Radial),
            ("v1|dock|summonShortcut|594", Route::Dock),
            ("v1|performance|resource-snapshot", Route::Performance),
            ("v1|weather|city|geo-1", Route::Weather),
        ] {
            assert_eq!(lens_page_route(parse(command).unwrap()), session);
        }
    }

    #[test]
    fn full_length_rename_and_lowercase_hex() {
        let prefix = "\"v1|organizer|rename|01234567-89ab-cdef-0123-456789abcdef|";
        let title = "f09f8eb5".repeat(80);
        let json = format!("{prefix}{title}\"");
        let units: Vec<u16> = json.encode_utf16().collect();
        assert_eq!(units.len(), MAX_RENAME);
        let mut value = std::mem::MaybeUninit::uninit();
        let ok = unsafe {
            lens_page_rename(
                Input {
                    data: units.as_ptr(),
                    len: units.len(),
                },
                value.as_mut_ptr(),
            )
        };
        assert!(ok);
        let title = unsafe { value.assume_init() }.title;
        assert_eq!(&title.bytes, "🎵".repeat(80).as_bytes());
        for bad in ["", "0", "AB", "00|11", "0x", "11\""] {
            assert!(rename(&format!("{prefix}{bad}\"")).is_none());
        }
    }
}
