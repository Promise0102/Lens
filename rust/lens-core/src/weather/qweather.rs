//! Historical QWeather cache only. Parse a bounded set of DOM fields and
//! the literal hour24 JSON array without executing markup or scripts.
use super::*;

fn entities(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut tail = text;
    while let Some((left, after)) = tail.split_once('&') {
        out.push_str(left);
        tail = after;
        let Some(n) = tail.bytes().take(12).position(|b| b == b';') else {
            out.push('&');
            continue;
        };
        let ch = match &tail[..n] {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" => ' ',
            "deg" => '°',
            token if token.starts_with('#') && token.len() > 1 => {
                let raw = &token[1..];
                let (raw, radix) = if raw.starts_with(['x', 'X']) {
                    (&raw[1..], 16)
                } else {
                    (raw, 10)
                };
                if raw.len() > 8 || raw.starts_with('+') {
                    return None;
                }
                char::from_u32(u32::from_str_radix(raw, radix).ok()?).filter(|&v| v != '\0')?
            }
            _ => {
                out.push('&');
                continue;
            }
        };
        out.push(ch);
        tail = &tail[n + 1..];
    }
    out.push_str(tail);
    Some(out.trim_ascii().to_owned())
}

#[derive(Default)]
struct Node<'a> {
    tag: String,
    classes: String,
    src: String,
    href: String,
    end: usize,
    start_text: usize,
    end_text: usize,
    raw: &'a str,
}
struct Page<'a> {
    nodes: Vec<Node<'a>>,
    text: String,
}
impl<'a> Page<'a> {
    fn parse(mut s: &'a str) -> Option<Self> {
        let mut nodes = vec![Node::default()];
        let mut stack = vec![0usize];
        let mut text = String::new();
        while !s.is_empty() {
            let Some(tail) = s.strip_prefix('<') else {
                let len = s.find('<').unwrap_or(s.len());
                text.push_str(&s[..len]);
                s = &s[len..];
                continue;
            };
            s = tail;
            if let Some(rest) = s.strip_prefix("!--") {
                s = rest.split_once("-->")?.1;
                continue;
            }
            if s.starts_with(['!', '?']) {
                s = s.split_once('>')?.1;
                continue;
            }
            let close = s.starts_with('/');
            if close {
                s = &s[1..]
            }
            let len = s
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || matches!(*b, b'-' | b':'))
                .count();
            if len == 0 {
                return None;
            }
            let tag = s[..len].to_ascii_lowercase();
            s = &s[len..];
            let mut item = Node {
                start_text: text.len(),
                ..Node::default()
            };
            let mut single = false;
            loop {
                s = s.trim_ascii_start();
                if let Some(t) = s.strip_prefix('>') {
                    s = t;
                    break;
                }
                if let Some(t) = s.strip_prefix("/>") {
                    s = t;
                    single = true;
                    break;
                }
                let end =
                    s.find(|c: char| c.is_ascii_whitespace() || matches!(c, '=' | '>' | '/'))?;
                if end == 0 {
                    return None;
                }
                let key = &s[..end];
                s = s[end..].trim_ascii_start();
                let Some(rest) = s.strip_prefix('=') else {
                    continue;
                };
                s = rest.trim_ascii_start();
                let value;
                if s.starts_with(['\'', '"']) {
                    let quote = s.as_bytes()[0] as char;
                    (value, s) = s[1..].split_once(quote)?;
                } else {
                    let last = s.find(|c: char| c.is_ascii_whitespace() || c == '>')?;
                    value = &s[..last];
                    s = &s[last..];
                }
                match key.to_ascii_lowercase().as_str() {
                    "class" if item.classes.is_empty() => item.classes = entities(value)?,
                    "src" if item.src.is_empty() => item.src = entities(value)?,
                    "href" if item.href.is_empty() => item.href = entities(value)?,
                    _ => {}
                }
            }
            if close {
                if let Some(i) = stack.iter().rposition(|&i| i != 0 && nodes[i].tag == tag) {
                    for k in stack.drain(i..) {
                        nodes[k].end = nodes.len();
                        nodes[k].end_text = text.len();
                    }
                }
                continue;
            }
            if nodes.len() >= 16384 || stack.len() >= 128 {
                return None;
            }
            if matches!(tag.as_str(), "script" | "style" | "textarea" | "title") {
                let close = format!("</{tag}");
                let at = s.match_indices('<').find_map(|(i, _)| {
                    let p = &s[i..];
                    (p.get(..close.len())?.eq_ignore_ascii_case(&close)
                        && p.as_bytes()
                            .get(close.len())
                            .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>'))
                    .then_some(i)
                })?;
                item.raw = &s[..at];
                s = s[at..].split_once('>')?.1;
                single = true
            }
            if single
                || matches!(
                    tag.as_str(),
                    "area"
                        | "base"
                        | "br"
                        | "col"
                        | "embed"
                        | "hr"
                        | "img"
                        | "input"
                        | "link"
                        | "meta"
                        | "param"
                        | "source"
                        | "track"
                        | "wbr"
                )
            {
                item.end = nodes.len() + 1;
                item.end_text = text.len()
            } else {
                stack.push(nodes.len())
            }
            item.tag = tag;
            nodes.push(item)
        }
        for i in stack {
            nodes[i].end = nodes.len();
            nodes[i].end_text = text.len();
        }
        Some(Self { nodes, text })
    }
    fn all<'b>(&'b self, parent: usize, key: &'b str) -> impl Iterator<Item = usize> + 'b {
        (parent + 1..self.nodes[parent].end).filter(move |&i| {
            let node = &self.nodes[i];
            match key.strip_prefix('.') {
                Some(class) => node.classes.split_ascii_whitespace().any(|s| s == class),
                None => node.tag == key,
            }
        })
    }
    fn one(&self, parent: usize, key: &str) -> Option<usize> {
        self.all(parent, key).next()
    }
    fn value(&self, i: usize) -> Option<String> {
        let n = &self.nodes[i];
        entities(self.text.get(n.start_text..n.end_text)?)
    }
    fn parent(&self, slug: &str, district: &str) -> Option<String> {
        let id = slug.rsplit_once('-')?.1;
        if id.len() != 9 || !id.starts_with("101") || !digits(id) {
            return None;
        }
        let city = if matches!(&id[3..5], "01" | "02" | "03" | "04") {
            self.value(self.one(0, ".c-submenu__location-adm")?)?
                .split(" - ")
                .next()?
                .trim()
                .to_owned()
        } else {
            if id.ends_with("01") {
                return None;
            }
            let suffix = format!("-{}01.html", &id[..7]);
            let anchor = self.all(0, "a").find(|&i| {
                self.nodes[i].href.ends_with(&suffix) && self.nodes[i].href.len() > suffix.len()
            })?;
            self.value(self.one(anchor, "p")?)?
        };
        let city = city.strip_suffix('市').unwrap_or(&city);
        (!city.is_empty() && city.len() <= 30 && !district.starts_with(city))
            .then(|| city.to_owned())
    }
    fn icon(&self, index: usize) -> Option<i32> {
        let file = self.nodes[index]
            .src
            .split('?')
            .next()?
            .rsplit_once('/')?
            .1
            .strip_suffix(".png")?;
        if file.len() != 3 || !digits(file) {
            return None;
        }
        file.parse().ok().filter(|v| *v >= 100)
    }
    fn hours(&self) -> Option<Value> {
        for i in self.all(0, "script") {
            for line in self.nodes[i].raw.lines() {
                let Some(rhs) = line
                    .trim_ascii()
                    .strip_prefix("window.hour24")
                    .and_then(|s| s.trim_ascii_start().strip_prefix('='))
                else {
                    continue;
                };
                let rhs = rhs.trim_ascii_start();
                let Some((_, tail)) = rhs.rsplit_once(']') else {
                    continue;
                };
                if !rhs.starts_with('[') || !tail.trim_ascii_start().starts_with(';') {
                    continue;
                }
                return codec::parse(&rhs[..rhs.len() - tail.len()], MAX_BODY, 8);
            }
        }
        None
    }
}
fn condition(code: i32, hour: i32) -> (i32, String, bool) {
    let (wmo, description) = match code {
        100 => (0, "晴"),
        101 => (2, "多云"),
        102 => (1, "少云"),
        103 => (2, "晴间多云"),
        104 => (3, "阴"),
        150 => (0, "晴"),
        151 => (2, "多云"),
        152 => (1, "少云"),
        153 => (2, "晴间多云"),
        300 => (80, "阵雨"),
        301 => (82, "强阵雨"),
        302 => (95, "雷阵雨"),
        303 => (95, "强雷阵雨"),
        304 => (99, "雷阵雨伴有冰雹"),
        305 => (61, "小雨"),
        306 => (63, "中雨"),
        307 => (65, "大雨"),
        308 => (65, "极端降雨"),
        309 => (51, "毛毛雨"),
        310 => (65, "暴雨"),
        311 => (65, "大暴雨"),
        312 => (65, "特大暴雨"),
        313 => (67, "冻雨"),
        314 => (63, "小到中雨"),
        315 => (65, "中到大雨"),
        316 => (65, "大到暴雨"),
        317 => (65, "暴雨到大暴雨"),
        318 => (65, "大暴雨到特大暴雨"),
        350 => (80, "阵雨"),
        351 => (82, "强阵雨"),
        399 => (61, "雨"),
        400 => (71, "小雪"),
        401 => (73, "中雪"),
        402 => (75, "大雪"),
        403 => (75, "暴雪"),
        404 => (73, "雨夹雪"),
        405 => (73, "雨雪天气"),
        406 => (85, "阵雨夹雪"),
        407 => (85, "阵雪"),
        408 => (73, "小到中雪"),
        409 => (75, "中到大雪"),
        410 => (75, "大到暴雪"),
        456 => (85, "阵雨夹雪"),
        457 => (85, "阵雪"),
        499 => (71, "雪"),
        500 => (45, "薄雾"),
        501 => (45, "雾"),
        502 => (999, "霾"),
        503 => (999, "扬沙"),
        504 => (999, "浮尘"),
        507 => (999, "沙尘暴"),
        508 => (999, "强沙尘暴"),
        509 => (45, "浓雾"),
        510 => (45, "强浓雾"),
        511 => (999, "中度霾"),
        512 => (999, "重度霾"),
        513 => (999, "严重霾"),
        514 => (45, "大雾"),
        515 => (45, "特强浓雾"),
        900 => (999, "热"),
        901 => (999, "冷"),
        _ => (999, label(999)),
    };
    (
        wmo,
        description.into(),
        (6..18).contains(&hour) && !matches!(code, 150..=153 | 350 | 351 | 456 | 457),
    )
}
fn number(s: &str, lo: f64, hi: f64) -> Option<f64> {
    let text = s.trim_ascii();
    let input = text.strip_suffix(['°', '%', '℃']).unwrap_or(text);
    if input.len() > 32 {
        return None;
    }
    decimal(input).filter(|n| (lo..=hi).contains(n))
}
fn observation(
    html: &str,
    mut location: Location,
    city: &str,
    now: i64,
    fetched: i64,
    slug: &str,
) -> Option<Snapshot> {
    if html.len() > MAX_BODY
        || !location.valid()
        || !valid_city(city)
        || !instant(now)
        || !(0..=now).contains(&fetched)
    {
        return None;
    }
    let page = Page::parse(html)?;
    let current = page.one(0, ".c-city-weather-current")?;
    let stamp = page.value(page.one(current, ".current-time")?)?;
    if stamp.get(10..11)? != " " {
        return None;
    }
    let observed = minute(&stamp.replacen(' ', "T", 1), 480)?;
    if !(now - 2 * HOUR..=now + 10 * MIN).contains(&observed) {
        return None;
    }
    let mut city_name = page.value(page.one(0, ".c-submenu__location")?)?;
    if let Some(parent) = page.parent(slug, &city_name) {
        city_name = format!("{parent} · {city_name}")
    }
    location.name = city_name.clone();
    location.timezone = CHINA.into();
    let mut fields = page.all(page.all(current, ".current-live__item").nth(1)?, "p");
    let temperature = number(&page.value(fields.next()?)?, -100., 70.)?;
    let description = page.value(fields.next()?)?;
    let icon = page.icon(page.one(page.one(current, ".current-live")?, "img")?)?;
    let (weather_code, _, is_day) = condition(icon, stamp[11..13].parse().ok()?);
    let mut s = Snapshot {
        city_id: city.into(),
        city_name,
        location,
        source: Source::Observation,
        timezone: CHINA.into(),
        updated_at: fetched,
        source_updated_at: observed,
        valid_at: observed,
        temperature,
        weather_code,
        condition: description,
        is_day,
        ..Snapshot::default()
    };
    let mut humidity = None;
    for i in page.all(current, ".current-basic___item") {
        let mut fields = page.all(i, "p");
        let (Some(val), Some(key)) = (fields.next(), fields.next()) else {
            continue;
        };
        let text = page.value(val)?;
        match page.value(key)?.as_str() {
            "相对湿度" => humidity = Some(number(&text, 0., 100.)?),
            "体感温度" => s.apparent_temperature = Some(number(&text, -120., 100.)?),
            "气压" => s.pressure = number(&text, 300., 1200.),
            "能见度" => s.visibility = number(&text, 0., 200.),
            "紫外线" | "紫外线指数" => s.uv = number(&text, 0., 30.),
            "降水概率" => s.precipitation = number(&text, 0., 100.),
            "风速" => {
                s.wind_speed = text
                    .strip_suffix("km/h")
                    .and_then(|v| number(v, 0., 540.))
                    .or_else(|| {
                        text.strip_suffix("m/s")
                            .and_then(|v| number(v, 0., 150.))
                            .map(|n| n * 3.6)
                    })
            }
            "风向" => {
                s.wind_direction = [
                    "北风",
                    "东北风",
                    "东风",
                    "东南风",
                    "南风",
                    "西南风",
                    "西风",
                    "西北风",
                ]
                .iter()
                .position(|&v| v == text)
                .map(|n| n as f64 * 45.)
            }
            "日出" if clock(&text) => s.sunrise = text,
            "日落" if clock(&text) => s.sunset = text,
            _ => {}
        }
    }
    s.humidity = humidity?;
    let raw = page.hours()?;
    let hours = raw.as_array()?;
    if !(12..=48).contains(&hours.len()) {
        return None;
    }
    let mut first = 0;
    for (i, input) in hours.iter().enumerate() {
        let label = input["time"].as_str()?;
        if !(3..=4).contains(&label.len()) || !label.is_ascii() {
            return None;
        }
        let (n, suffix) = label.split_at(label.len() - 2);
        if !matches!(suffix, "am" | "pm") || !digits(n) || (n.len() == 2 && !n.starts_with('1')) {
            return None;
        }
        let n = n.parse::<i64>().ok().filter(|&n| n <= 12)?;
        let matches = |t: i64| {
            let h = (t.div_euclid(HOUR) + 8).rem_euclid(24);
            if n == 12 {
                h % 12 == 0
            } else {
                h == n + if suffix == "pm" { 12 } else { 0 }
            }
        };
        if i == 0 {
            first = (-6..4)
                .map(|j| (observed / HOUR + j) * HOUR)
                .find(|&t| matches(t))?;
        }
        let t = first + i as i64 * HOUR;
        if !matches(t) {
            return None;
        }
        let temperature = number(input["tmp"].as_str()?, -100., 70.)?;
        let code = number(input["code"].as_str()?, 100., 999.)?;
        if code.fract() != 0. {
            return None;
        }
        let time = formatted(t, 480)?;
        let (weather_code, condition, is_day) = condition(code as i32, time[11..13].parse().ok()?);
        if t >= now / HOUR * HOUR && s.hourly.len() < 6 {
            s.hourly.push(ForecastHour {
                time,
                temperature,
                weather_code,
                condition,
                is_day: Some(is_day),
            })
        }
    }
    if s.hourly.len() != 6 {
        return None;
    }
    let mut rows = page.all(
        page.one(0, ".c-city-weather-forecast")?,
        ".city-forecast-tabs__row",
    );
    for i in 0..3 {
        let row = rows.next()?;
        let date = formatted(now + i * DAY, 480)?[..10].to_owned();
        let stamp = page.all(page.one(row, ".date")?, "p").nth(1)?;
        if page.value(stamp)? != format!("{}月{}日", &date[5..7], &date[8..]) {
            return None;
        }
        let mut temps = page.all(row, ".temp");
        let high = number(&page.value(temps.next()?)?, -100., 70.)?;
        let low = number(&page.value(temps.next()?)?, -100., high)?;
        let (weather_code, condition, _) = condition(page.icon(page.one(row, ".icon")?)?, 12);
        s.forecast.push(ForecastDay {
            date,
            high,
            low,
            weather_code,
            condition,
        });
    }
    s.valid().then_some(s)
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_observation(
    html: Str,
    p: &Place,
    id: Str,
    now: i64,
    fetched: i64,
    slug: Str,
    out: Output,
) {
    let value = (|| observation(html.get()?, p.read()?, id.get()?, now, fetched, slug.get()?))();
    out.send(value.as_ref());
}
