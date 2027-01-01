//! Consume the two existing generated datasets in place. GeoNames CC BY 4.0
//! and OpenCC Apache-2.0 attribution remains beside the native sources.
use super::*;
use std::ffi::{CStr, c_char};
use std::sync::OnceLock;
const CITIES: [(&CStr, &CStr, f64, f64); 9] = [
    (c"beijing", c"北京", 39.9042, 116.4074),
    (c"shanghai", c"上海", 31.2304, 121.4737),
    (c"guangzhou", c"广州", 23.1291, 113.2644),
    (c"shenzhen", c"深圳", 22.5431, 114.0579),
    (c"hangzhou", c"杭州", 30.2741, 120.1551),
    (c"chengdu", c"成都", 30.5728, 104.0668),
    (c"wuhan", c"武汉", 30.5928, 114.3055),
    (c"nanjing", c"南京", 32.0603, 118.7969),
    (c"zhengzhou", c"郑州", 34.7599, 113.6459),
];
pub(super) fn city(index: usize) -> Option<&'static str> {
    CITIES.get(index)?.0.to_str().ok()
}
struct City {
    number: u32,
    lat: f64,
    lon: f64,
    name: &'static str,
}
fn entries() -> &'static [City] {
    static DATA: OnceLock<Vec<City>> = OnceLock::new();
    DATA.get_or_init(|| {
        let source = include_str!(
            "../../../../Lumedesktop-1.1.7/native-rebuild/core/weather/china_locations.inc"
        );
        source
            .lines()
            .skip(1)
            .map(|row| {
                let mut parts = row.trim().trim_start_matches('{').splitn(4, ", ");
                City {
                    number: parts.next().unwrap().parse().unwrap(),
                    lat: parts.next().unwrap().parse().unwrap(),
                    lon: parts.next().unwrap().parse().unwrap(),
                    name: parts
                        .next()
                        .unwrap()
                        .strip_prefix("u8\"")
                        .unwrap()
                        .strip_suffix("\"},")
                        .unwrap(),
                }
            })
            .collect()
    })
}
fn index(city: &str) -> Option<usize> {
    let id = city.strip_prefix("geo-")?;
    if id.len() > 10 || id.starts_with('0') || !digits(id) {
        return None;
    }
    entries()
        .binary_search_by_key(&id.parse().ok()?, |v| v.number)
        .ok()
}
pub(super) fn search(index: usize) -> Option<String> {
    Some(format!("geo-{}", entries().get(index)?.number))
}
pub(super) fn valid_city(id: &str) -> bool {
    id == "auto" || CITIES.iter().any(|c| c.0.to_bytes() == id.as_bytes()) || index(id).is_some()
}
pub(super) fn named(id: &str) -> Option<Location> {
    let (latitude, longitude, name) = if let Some(n) = index(id) {
        let c = &entries()[n];
        (c.lat, c.lon, c.name)
    } else {
        let c = CITIES.iter().find(|c| c.0.to_bytes() == id.as_bytes())?;
        (c.2, c.3, c.1.to_str().ok()?)
    };
    Some(Location {
        latitude,
        longitude,
        name: name.into(),
        timezone: CHINA.into(),
    })
}

struct Dictionary {
    pairs: Vec<(&'static str, &'static str)>,
    max: usize,
}
impl Dictionary {
    fn parse(source: &'static str) -> Self {
        // Each generated line packs the key and replacement together. The third
        // field in the corresponding offset row is the UTF-8 length of the key.
        let mut pairs = Vec::new();
        let mut max = 0;
        let rows = source
            .lines()
            .filter_map(|s| s.strip_prefix("u8\""))
            .map(|s| s.trim_end_matches(';').trim_end_matches('"'));
        let sizes = source
            .lines()
            .filter_map(|s| s.strip_prefix('{'))
            .map(|s| s.split(',').nth(2).unwrap().parse::<usize>().unwrap());
        for (row, len) in rows.zip(sizes) {
            max = max.max(len);
            pairs.push(row.split_at(len));
        }
        Self { pairs, max }
    }
    fn convert(&self, mut text: &str) -> String {
        let mut output = String::with_capacity(text.len());
        while let Some(first) = text.chars().next() {
            let found = (first.len_utf8()..=text.len().min(self.max))
                .rev()
                .filter_map(|i| text.get(..i))
                .find_map(|key| self.pairs.binary_search_by_key(&key, |v| v.0).ok());
            if let Some(index) = found {
                let (key, replacement) = self.pairs[index];
                output.push_str(replacement);
                text = &text[key.len()..];
            } else {
                output.push(first);
                text = &text[first.len_utf8()..];
            }
        }
        output
    }
}
fn dictionaries() -> &'static (Dictionary, Dictionary) {
    static DICT: OnceLock<(Dictionary, Dictionary)> = OnceLock::new();
    DICT.get_or_init(|| {
        let raw = include_str!(
            "../../../../Lumedesktop-1.1.7/native-rebuild/core/weather/weather_places_data.inc"
        );
        let (a, b) = raw.split_once("constexpr char SimplifiedText").unwrap();
        (Dictionary::parse(a), Dictionary::parse(b))
    })
}
pub(super) fn simplify(s: &str) -> String {
    if s.is_ascii() {
        return s.into();
    }
    let (a, b) = dictionaries();
    b.convert(&a.convert(s))
}
#[repr(C)]
struct StaticCity {
    id: *const c_char,
    name: *const c_char,
    latitude: f64,
    longitude: f64,
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_cities(out: &mut [StaticCity; 9]) {
    for (item, (id, name, latitude, longitude)) in out.iter_mut().zip(CITIES) {
        *item = StaticCity {
            id: id.as_ptr(),
            name: name.as_ptr(),
            latitude,
            longitude,
        };
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_city_index(id: Str) -> usize {
    id.get().and_then(index).unwrap_or(usize::MAX)
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_city_id(i: usize, out: Sink) -> bool {
    search(i).is_some_and(|s| out.send(&s))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_named(
    id: Str,
    ctx: Ptr,
    put: extern "C" fn(Ptr, &Place) -> bool,
) -> bool {
    id.get()
        .and_then(named)
        .is_some_and(|p| put(ctx, &Place::new(&p)))
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_valid_city(id: Str) -> bool {
    id.get().is_some_and(valid_city)
}
#[unsafe(no_mangle)]
extern "C" fn lens_weather_simplify(s: Str, out: Sink) {
    if let Some(s) = s.get() {
        out.send(&simplify(s));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generated_tables() {
        assert!(!entries().is_empty() && entries().len() <= 8192);
        for (i, c) in entries().iter().enumerate() {
            let id = search(i).unwrap();
            assert_eq!(index(&id), Some(i));
            assert!(named(&id).unwrap().valid());
            if i > 0 {
                assert!(entries()[i - 1].number < c.number);
            }
        }
        let (a, b) = dictionaries();
        for dict in [a, b] {
            assert!(dict.pairs.windows(2).all(|w| w[0].0 < w[1].0));
            for (k, v) in &dict.pairs {
                assert_eq!(dict.convert(k), *v)
            }
        }
        assert_eq!(simplify("蘇州 臺北市 乾縣"), "苏州 台北市 乾县");
    }
}
