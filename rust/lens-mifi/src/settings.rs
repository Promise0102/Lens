use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};
use url::{Host, Url};

pub const DEFAULT: &str = "http://192.168.66.1:6677/";
pub use crate::navigation::{LABELS, PAGES};

#[derive(Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    pub url: String,
    pub page: String,
    pub pinned: bool,
    pub width: f64,
    pub height: f64,
    pub x: Option<f64>,
    pub y: Option<f64>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            url: DEFAULT.into(),
            page: "monitor".into(),
            pinned: false,
            width: 464.,
            height: 680.,
            x: None,
            y: None,
        }
    }
}

pub fn parse(input: &str) -> Option<Url> {
    let s = input.trim();
    if s.is_empty()
        || s.chars()
            .any(|c| c.is_whitespace() || c.is_control() || "\\?#@".contains(c))
    {
        return None;
    }
    let absolute = if s.contains("://") {
        s.to_owned()
    } else {
        format!("http://{s}")
    };
    let raw = absolute.split_once("://")?.1;
    let authority = raw.strip_suffix('/').unwrap_or(raw);
    if authority.is_empty() || authority.contains('/') {
        return None;
    }
    let url = Url::parse(&absolute).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.path() != "/"
        || url.port_or_known_default()? == 0
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let local4 = |ip: std::net::Ipv4Addr| ip.is_loopback() || ip.is_private() || ip.is_link_local();
    let local = match url.host()? {
        Host::Domain(h) => {
            h == "localhost"
                || [".lan", ".local", ".home.arpa"]
                    .iter()
                    .any(|suffix| h.ends_with(suffix))
        }
        Host::Ipv4(ip) => local4(ip),
        Host::Ipv6(ip) => {
            ip.is_loopback()
                || ip.is_unicast_link_local()
                || ip.is_unique_local()
                || ip.to_ipv4_mapped().is_some_and(local4)
        }
    };
    local.then_some(url)
}

impl Settings {
    pub fn load(home: &Path) -> Self {
        let path = home.join("settings.json");
        if !fs::metadata(&path).is_ok_and(|m| m.len() < 16384) {
            return Self::default();
        }
        let Some(mut s) = fs::read(&path).ok().and_then(|b| {
            serde_json::from_slice::<Self>(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&b)).ok()
        }) else {
            return Self::default();
        };
        let Some(url) = parse(&s.url) else {
            return Self::default();
        };
        s.url = url.into();
        if !PAGES.contains(&s.page.as_str()) {
            s.page = "monitor".into();
        }
        if !(380.0..=8000.0).contains(&s.width) {
            s.width = 464.0;
        }
        if !(432.0..=8000.0).contains(&s.height) {
            s.height = 680.0;
        }
        s
    }
    pub fn save(&self, home: &Path) -> io::Result<()> {
        let temp = home.join("settings.json.new");
        fs::write(&temp, serde_json::to_vec(self)?)?;
        fs::rename(temp, home.join("settings.json"))
    }
}

#[test]
fn validate_and_restore() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    assert_eq!(Settings::load(home).url, DEFAULT);
    let dir = home.join("模拟配置");
    fs::create_dir(&dir).unwrap();
    for bom in ["", "\u{feff}"] {
        let legacy = r#"{"Url":"http://10.20.30.1:6677/","Page":"advanced","Pinned":true,"Width":485,"Height":695,"X":null,"Y":null}"#;
        fs::write(dir.join("settings.json"), format!("{bom}{legacy}")).unwrap();
        let saved = Settings::load(&dir);
        assert_eq!(saved.url, "http://10.20.30.1:6677/");
        assert!(saved.pinned && saved.page == "advanced" && saved.x.is_none() && saved.y.is_none());
    }
    fs::write(dir.join("settings.json"), "\u{feff}{").unwrap();
    assert_eq!(Settings::load(&dir).url, DEFAULT);
    for raw in [
        "192.168.66.1:6677",
        "http://192.168.66.1:6677/",
        " http://192.168.66.1:6677 ",
    ] {
        assert_eq!(parse(raw).unwrap().as_str(), DEFAULT);
    }
    for raw in [
        "https://router.lan/",
        "172.16.32.1",
        "10.0.0.1:80",
        "127.0.0.1:17677",
        "http://[fd00::1]/",
    ] {
        assert!(parse(raw).is_some());
    }
    for raw in [
        "",
        "https://example.com/",
        "http://10.1.2.3@evil.test",
        "ftp://192.168.1.1",
        "http://10.0.0.1/api/info",
        "file:///test",
        "192.168.1.1:0",
        "10.0.0.1/?test",
        "192.168.1.1/#anchor",
        "10.0.0.1:90000",
        "172.15.0.1",
        "172.32.0.1",
        "javascript:alert(1)",
        "https://8.8.8.8",
        r"http://192.168.1.1:6677\foo",
    ] {
        assert!(parse(raw).is_none(), "{raw}");
    }
    let mut s = Settings {
        url: "http://10.0.0.1:6677/".into(),
        pinned: true,
        page: "sms".into(),
        x: Some(18.5),
        y: Some(-6.),
        ..Default::default()
    };
    s.save(home).unwrap();
    let read = Settings::load(home);
    assert!(
        read.pinned && read.url == s.url && read.page == s.page && read.x == s.x && read.y == s.y
    );
    s.page = "bad'page".into();
    s.save(home).unwrap();
    assert_eq!(Settings::load(home).page, "monitor");
    fs::write(home.join("settings.json"), "{").unwrap();
    assert_eq!(Settings::load(home).url, DEFAULT);
}
