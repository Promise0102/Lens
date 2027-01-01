//! Match complete host names, package families or application-ID segments.
//! A song mentioning a brand or a foreign URL with a matching query is not
//! evidence that the current browser tab belongs to that service.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Kind {
    #[default]
    Unknown,
    Music,
    Video,
    Image,
}

pub(super) fn trim(s: &str) -> &str {
    s.trim_matches([' ', '\t', '\r', '\n', '\u{3000}'])
}
fn fold(s: &str) -> String {
    trim(s).to_ascii_lowercase()
}
fn site(value: &str) -> bool {
    let s = trim(value);
    let url = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .or_else(|| s.strip_prefix("//"))
        .unwrap_or(s);
    let host = url.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.strip_suffix(":443").unwrap_or(host);
    let host = host.strip_suffix(":80").unwrap_or(host);
    let host = host.strip_suffix('.').unwrap_or(host);
    !host.starts_with('.')
        && !host.contains("..")
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        && (matches!(host, "douyin.com" | "iesdouyin.com")
            || host.ends_with(".douyin.com")
            || host.ends_with(".iesdouyin.com"))
}
fn leaf(s: &str) -> &str {
    let id = s.rsplit(['\\', '/']).next().unwrap_or_default();
    trim(id.strip_suffix(".exe").unwrap_or(id))
}
fn segment(id: &str, names: &[&str]) -> bool {
    id.split(['.', '_', '!']).any(|part| names.contains(&part))
}
fn douyin(app: &str) -> bool {
    let id = leaf(app);
    site(app)
        || segment(
            id,
            &[
                "douyin",
                "douyinpc",
                "douyindesktop",
                "抖音",
                "抖音电脑版",
                "抖音桌面版",
                "抖音客户端",
                "抖音极速版",
            ],
        )
        || matches!(
            id.split(['_', '!']).next(),
            Some(
                "com.ss.android.ugc.aweme"
                    | "com.ss.iphone.ugc.aweme"
                    | "com.bytedance.aweme"
                    | "com.bytedance.douyinpc"
            )
        )
}
fn browser(app: &str) -> bool {
    segment(
        leaf(app),
        &[
            "chrome",
            "chromium",
            "msedge",
            "microsoftedge",
            "microsoftedgecp",
            "firefox",
            "opera",
            "brave",
            "vivaldi",
            "browser",
            "qqbrowser",
            "360chrome",
            "360se",
            "quark",
            "sogouexplorer",
            "msedgewebview2",
            "arc",
        ],
    )
}
fn player(app: &str) -> bool {
    segment(
        leaf(app),
        &[
            "cloudmusic",
            "neteasecloudmusic",
            "网易云音乐",
            "qqmusic",
            "spotify",
            "spotifymusic",
            "applemusic",
            "kugou",
            "kuwomusic",
            "foobar2000",
            "musicbee",
            "yesplaymusic",
            "zunemusic",
            "qq音乐",
            "kugoumusic",
            "酷狗音乐",
            "sodamusic",
            "汽水音乐",
        ],
    )
}
pub(super) fn lyric_player(app: &str) -> bool {
    let app = fold(app);
    !browser(&app) && !douyin(&app) && player(&app)
}
pub(super) fn netease(app: &str) -> bool {
    if app.is_empty() || app.encode_utf16().count() > 512 {
        return false;
    }
    let id = app
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    ["cloudmusic", "neteasecloudmusic", "网易云音乐"]
        .iter()
        .any(|&name| {
            let Some((left, right)) = id.split_once(name) else {
                return false;
            };
            !left
                .as_bytes()
                .last()
                .is_some_and(u8::is_ascii_alphanumeric)
                && !right
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
        })
}
fn marker(text: &str, branding: bool) -> bool {
    let label = |s: &str| {
        site(s)
            || branding
                && matches!(
                    s,
                    "抖音"
                        | "抖音直播"
                        | "douyin"
                        | "抖音 - 记录美好生活"
                        | "抖音，记录美好生活"
                        | "抖音 - 让每个人看见并连接更大的世界"
                )
    };
    label(text)
        || [" - ", " | ", " · ", " – ", " — "].iter().any(|sep| {
            text.rsplit_once(sep)
                .is_some_and(|(_, tail)| label(trim(tail)))
        })
}
pub(super) fn reject_source(app: &str) -> bool {
    app.is_empty() || app.encode_utf16().count() > 1024 || douyin(&fold(app))
}
pub(super) fn filtered(app: &str, title: &str, fields: [&str; 4], kind: Kind) -> bool {
    if reject_source(app) {
        return true;
    }
    let browsing = browser(&fold(app));
    if fields
        .iter()
        .any(|f| !f.is_empty() && marker(&fold(f), browsing))
    {
        return true;
    }
    if !browsing {
        return false;
    }
    let line = fold(title);
    marker(&line, false)
        || (kind != Kind::Music
            && !matches!(line.as_str(), "抖音" | "douyin")
            && marker(&line, true))
}
pub(super) fn rank(app: &str, kind: Kind, playing: bool, current: bool, held: bool) -> i32 {
    if kind == Kind::Image {
        return -1;
    }
    let content = if player(&fold(app)) {
        40
    } else if kind == Kind::Music {
        32
    } else if kind == Kind::Video {
        0
    } else {
        16
    };
    100 * i32::from(playing) + content + 2 * i32::from(current) + i32::from(held)
}

// Preserve MSVC x64's std::hash<wstring> identifiers byte-for-byte, including
// UTF-16 surrogate pairs. These are ephemeral UI keys, never credentials.
pub(super) fn track_hash(units: impl IntoIterator<Item = u16>) -> u64 {
    units
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .fold(14695981039346656037, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(1099511628211)
        })
}
