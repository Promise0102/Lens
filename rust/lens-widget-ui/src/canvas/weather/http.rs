//! WinHTTP session scoped to one weather fetch. The callback owns no UI
//! references and only signals the worker waiting for the current operation.
use super::*;
use std::time::{Duration, Instant};
use windows_sys::Win32::Networking::WinHttp::*;
mod operation;
use operation::{Handle, Operation};

#[repr(C)]
struct Header {
    key: Bytes,
    value: Bytes,
}
#[repr(C)]
struct Request {
    url: Bytes,
    headers: *const Header,
    count: usize,
    max_bytes: usize,
    timeout: u32,
    direct: bool,
}
#[repr(C)]
struct Response {
    status: i32,
    body: Bytes,
    retry: Bytes,
    expires: Bytes,
    modified: Bytes,
}
#[repr(C)]
struct Client {
    agent: Bytes,
    cancel: *const c_void,
    cancelled: extern "C" fn(*const c_void) -> bool,
    output: *mut c_void,
    save: extern "C" fn(*mut c_void, &Response) -> bool,
    loopback: bool,
}
impl Client {
    fn stopped(&self) -> bool {
        (self.cancelled)(self.cancel)
    }
}
fn clean(value: &str) -> bool {
    value.len() <= 4096 && value.bytes().all(|b| b >= 32 && b != 127)
}
fn field(s: &Bytes) -> Option<&str> {
    if s.len > 4096 {
        return None;
    }
    std::str::from_utf8(s.bytes()?).ok().filter(|s| clean(s))
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn permitted(host: &str, path: &str) -> bool {
    match host {
        "api.met.no" => path.starts_with("/weatherapi/locationforecast/"),
        "www.qweather.com" => {
            path == "/v2/search"
                || path
                    .strip_prefix("/weather/")
                    .and_then(|s| s.strip_suffix(".html"))
                    .is_some_and(|slug| {
                        !slug.is_empty()
                            && slug
                                .bytes()
                                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    })
        }
        "api.ip.sb" => path == "/geoip",
        "ipinfo.io" => path == "/json",
        "api-bdc.io" => path == "/data/reverse-geocode-client",
        "nominatim.openstreetmap.org" => path == "/reverse",
        _ => false,
    }
}
struct Url {
    host: Vec<u16>,
    path: Vec<u16>,
    port: u16,
    met: bool,
    local: bool,
}
impl Url {
    fn parse(input: &str, loopback: bool) -> Option<Self> {
        if input.is_empty() || !clean(input) || input.contains(['#', '\\']) {
            return None;
        }
        let text = wide(input);
        let mut parts = URL_COMPONENTS {
            dwStructSize: size_of::<URL_COMPONENTS>() as _,
            dwHostNameLength: u32::MAX,
            dwUrlPathLength: u32::MAX,
            dwExtraInfoLength: u32::MAX,
            dwUserNameLength: u32::MAX,
            dwPasswordLength: u32::MAX,
            ..Default::default()
        };
        if unsafe { WinHttpCrackUrl(text.as_ptr(), (text.len() - 1) as _, 0, &mut parts) } == 0
            || parts.dwUserNameLength != 0
            || parts.dwPasswordLength != 0
            || parts.dwHostNameLength == 0
        {
            return None;
        }
        // With null destination buffers, components are spans within the input.
        let extract = |ptr: *mut u16, len: u32| {
            if len == 0 {
                return Some(String::new());
            }
            let offset = (ptr as usize).checked_sub(text.as_ptr() as usize)? / 2;
            String::from_utf16(text.get(offset..offset.checked_add(len as usize)?)?).ok()
        };
        let host = extract(parts.lpszHostName, parts.dwHostNameLength)?;
        let mut path = extract(parts.lpszUrlPath, parts.dwUrlPathLength)?;
        let local =
            loopback && parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTP && host == "127.0.0.1";
        if !local
            && (parts.nScheme != WINHTTP_INTERNET_SCHEME_HTTPS
                || parts.nPort != 443
                || !permitted(&host, &path))
        {
            return None;
        }
        path.push_str(&extract(parts.lpszExtraInfo, parts.dwExtraInfoLength)?);
        Some(Self {
            host: wide(&host),
            path: wide(&path),
            port: parts.nPort,
            met: host == "api.met.no",
            local,
        })
    }
    fn redirect(location: String) -> Option<Self> {
        let location = if location.starts_with('/') && !location.starts_with("//") {
            format!("https://api.met.no{location}")
        } else {
            location
        };
        Self::parse(&location, false).filter(|url| url.met)
    }
}
fn value(data: &[u8]) -> Bytes {
    Bytes {
        data: data.as_ptr(),
        len: data.len(),
    }
}
impl Request {
    fn headers(&self) -> Option<Vec<u16>> {
        if self.count == 0 {
            return Some(vec![0]);
        }
        if self.count > 16 || self.headers.is_null() {
            return None;
        }
        let mut output = String::new();
        for pair in unsafe { std::slice::from_raw_parts(self.headers, self.count) } {
            let key = field(&pair.key)?;
            if !(1..=64).contains(&key.len())
                || !key.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')
            {
                return None;
            }
            output.push_str(key);
            output.push_str(": ");
            output.push_str(field(&pair.value)?);
            output.push_str("\r\n");
        }
        Some(wide(&output))
    }
    fn fetch(&self, client: &Client) -> Option<bool> {
        if client.stopped()
            || !(1..=60_000).contains(&self.timeout)
            || !(1..=512 * 1024).contains(&self.max_bytes)
        {
            return None;
        }
        let mut url = Url::parse(field(&self.url)?, client.loopback)?;
        let headers = self.headers()?;
        let deadline = Instant::now() + Duration::from_millis(self.timeout.into());
        let agent = wide(field(&client.agent)?);
        let flags = if url.local || self.direct {
            WINHTTP_ACCESS_TYPE_NO_PROXY
        } else {
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
        };
        let session = Handle::new(unsafe {
            WinHttpOpen(agent.as_ptr(), flags, null(), null(), WINHTTP_FLAG_ASYNC)
        })?;
        let timeout = self.timeout as i32;
        unsafe {
            WinHttpSetTimeouts(session.0, timeout, timeout, timeout, timeout);
        }
        for hops in 0..=2 {
            if client.stopped() || Instant::now() >= deadline {
                return None;
            }
            let connection =
                Handle::new(unsafe { WinHttpConnect(session.0, url.host.as_ptr(), url.port, 0) })?;
            let operation = Operation::open(&connection, &url)?;
            let status = operation.send(&headers, client, deadline)?;
            if url.met && matches!(status, 301 | 302 | 307 | 308) {
                if hops == 2 {
                    return None;
                }
                url = Url::redirect(operation.header(WINHTTP_QUERY_LOCATION))?;
                continue;
            }
            let expires = operation.header(WINHTTP_QUERY_EXPIRES);
            let modified = operation.header(WINHTTP_QUERY_LAST_MODIFIED);
            let retry = operation.header(WINHTTP_QUERY_RETRY_AFTER);
            let body = if matches!(status, 200 | 203) {
                operation.read(self.max_bytes, client, deadline)?
            } else {
                Vec::new()
            };
            return Some((client.save)(
                client.output,
                &Response {
                    status: status as i32,
                    body: value(&body),
                    retry: value(retry.as_bytes()),
                    expires: value(expires.as_bytes()),
                    modified: value(modified.as_bytes()),
                },
            ));
        }
        None
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_http(request: &Request, client: &Client) -> bool {
    request.fetch(client).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_redirects_stay_on_the_same_https_origin() {
        assert!(Url::redirect("/weatherapi/locationforecast/2.0/compact?lat=0".into()).is_some());
        for s in [
            "//api.met.no/weatherapi/locationforecast/x",
            "https://www.qweather.com/v2/search",
            "https://api.met.no/weatherapi/locationforecast/x#x",
            "http://127.0.0.1:9000/",
            "https://api.met.no:444/weatherapi/locationforecast/x",
            "/other",
        ] {
            assert!(Url::redirect(s.into()).is_none(), "{s}");
        }
        assert!(Url::parse("https://www.qweather.com/weather/test-1.html", false).is_some());
        assert!(Url::parse("https://www.qweather.com/weather/../test-1.html", false).is_none());
        assert!(Url::parse("http://127.0.0.1:8000/weather", false).is_none());
        assert!(Url::parse("http://127.0.0.1:8000/weather", true).is_some());
    }
}
