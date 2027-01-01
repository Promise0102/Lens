//! Province/city/district menu. Command numbers are assigned after zh-CN
//! sorting. A process-wide read-only directory survives the modal popup.
use super::{
    Text,
    model::{Icon, Kind, Node},
};
use crate::widgets::wire::Str;
use std::{cmp::Ordering, collections::HashMap, fs::File, io::Read, sync::OnceLock};

pub(super) type Compare = extern "C" fn(Text, Text) -> i32;
const FIRST: u32 = 30000;
const LIMIT: u64 = 2 * 1024 * 1024;
const ASSET: &str = "ui/assets/weather/locations.json";

#[derive(Default)]
pub(super) struct Directory {
    provinces: Vec<Region>,
    ids: Vec<String>,
}
#[derive(Default)]
struct Region {
    name: String,
    id: String,
    command: u32,
    children: Vec<Region>,
}
impl Region {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..Default::default()
        }
    }
    fn index(&mut self, ids: &mut Vec<String>) {
        if !self.id.is_empty() {
            self.command = FIRST + ids.len() as u32;
            ids.push(std::mem::take(&mut self.id));
        }
        for child in &mut self.children {
            child.index(ids);
        }
    }
}
fn load() -> Option<Vec<u8>> {
    let exe = std::env::current_exe().ok();
    let path = exe
        .as_deref()
        .into_iter()
        .flat_map(|path| path.ancestors().skip(1).take(5))
        .map(|base| base.join(ASSET))
        .find(|p| p.is_file())
        .or_else(|| {
            std::env::current_dir()
                .ok()
                .map(|base| base.join(ASSET))
                .filter(|p| p.is_file())
        })?;
    let file = File::open(path).ok()?;
    if !(1..=LIMIT).contains(&file.metadata().ok()?.len()) {
        return None;
    }
    let mut data = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut data).ok()?;
    Some(data)
}
fn parse(data: &[u8], compare: Compare) -> Option<Directory> {
    if data.len() as u64 > LIMIT {
        return None;
    }
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data)).ok()?;
    if rows.len() > 10000 {
        return None;
    }
    let mut provinces = HashMap::new();
    let mut cities = HashMap::new();
    let mut directory = Directory::default();
    for row in &rows {
        let Some(row) = row.as_array().filter(|r| r.len() == 7) else {
            continue;
        };
        let [id, name, province, city, level] =
            [0, 1, 4, 5, 6].map(|i| row[i].as_str().unwrap_or_default());
        if !id.starts_with("geo-") || name.is_empty() || province.is_empty() {
            continue;
        }
        let idx = *provinces.entry(province).or_insert_with(|| {
            directory.provinces.push(Region::new(province));
            directory.provinces.len() - 1
        });
        let p = &mut directory.provinces[idx];
        if level == "province" {
            p.id = id.to_owned();
            continue;
        }
        if city.is_empty() {
            continue;
        }
        let index = *cities.entry((province, city)).or_insert_with(|| {
            p.children.push(Region::new(city));
            p.children.len() - 1
        });
        let c = &mut p.children[index];
        match level {
            "city" => c.id = id.to_owned(),
            "district" => c.children.push(Region {
                id: id.to_owned(),
                ..Region::new(name)
            }),
            _ => {}
        }
    }
    fn sort(regions: &mut [Region], compare: Compare) {
        let mut a = Vec::new();
        let mut b = Vec::new();
        let wide = |v: &Vec<u16>| Text {
            data: v.as_ptr(),
            len: v.len(),
        };
        regions.sort_by(|l, r| {
            a.clear();
            a.extend(l.name.encode_utf16());
            b.clear();
            b.extend(r.name.encode_utf16());
            match compare(wide(&a), wide(&b)) {
                1 => Ordering::Less,
                2 => Ordering::Equal,
                3 => Ordering::Greater,
                _ => a.cmp(&b),
            }
        });
        for region in regions {
            if !region.children.is_empty() {
                sort(&mut region.children, compare);
            }
        }
    }
    sort(&mut directory.provinces, compare);
    for region in &mut directory.provinces {
        region.index(&mut directory.ids);
    }
    Some(directory)
}

static DIRECTORY: OnceLock<Directory> = OnceLock::new();
pub(super) fn directory(compare: Compare) -> &'static Directory {
    DIRECTORY.get_or_init(|| {
        load()
            .and_then(|data| parse(&data, compare))
            .unwrap_or_default()
    })
}
impl Directory {
    fn lookup(&self, command: u32) -> Option<&str> {
        self.ids
            .get(command.checked_sub(FIRST)? as usize)
            .map(String::as_str)
    }
}
#[unsafe(no_mangle)]
extern "C" fn lens_menu_weather_id(command: u32) -> Str {
    DIRECTORY
        .get()
        .and_then(|d| d.lookup(command))
        .map(Str::new)
        .unwrap_or_default()
}

fn selected(city: &str) -> &str {
    match city {
        "beijing" => "geo-1816670",
        "shanghai" => "geo-1796236",
        "guangzhou" => "geo-1809858",
        "shenzhen" => "geo-1795565",
        "hangzhou" => "geo-1808926",
        "chengdu" => "geo-1815286",
        "wuhan" => "geo-1791247",
        "nanjing" => "geo-1799962",
        "zhengzhou" => "geo-1784658",
        id => id,
    }
}

pub(super) fn locations(directory: Option<&Directory>, city: &str) -> Node {
    let mut root = Node::new(Kind::WeatherProvince);
    if let Some(d) = directory {
        let selected = selected(city);
        let choice = |node: &mut Node, label: &str, r: &Region| {
            if let Some(id) = d.lookup(r.command) {
                node.action(label, r.command, Icon::Plain).checked = id == selected;
            }
        };
        for province in &d.provinces {
            let mut cities = Node::new(Kind::WeatherCity);
            choice(&mut cities, "全省", province);
            for city in &province.children {
                if city.children.is_empty() {
                    choice(&mut cities, &city.name, city);
                } else {
                    let mut districts = Node::new(Kind::WeatherDistrict);
                    choice(&mut districts, "全市", city);
                    for district in &city.children {
                        choice(&mut districts, &district.name, district);
                    }
                    cities.sub(&city.name, Icon::Plain, districts);
                }
            }
            if !cities.rows.is_empty() {
                root.sub(&province.name, Icon::Plain, cities);
            }
        }
    }
    if root.rows.is_empty() {
        root.action("地区列表不可用，打开设置", 11, Icon::Plain);
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    extern "C" fn ordinal(_: Text, _: Text) -> i32 {
        0
    }
    #[test]
    fn menu_is_sorted_before_ids_are_issued_and_selection_is_local() {
        let d = parse(
            br#"[["geo-9","D",0,0,"B","C","district"],["geo-1816670","B",0,0,"B","C","city"],
          ["geo-3","Z",0,0,"A","Z","city"],["geo-10","B",0,0,"B",null,"province"],[1],false]"#,
            ordinal,
        )
        .unwrap();
        assert_eq!(d.ids, ["geo-3", "geo-10", "geo-1816670", "geo-9"]);
        assert_eq!(d.lookup(FIRST - 1), None);
        assert_eq!(d.lookup(FIRST + 4), None);
        let r = locations(Some(&d), "beijing");
        let cities = r.child(1).unwrap();
        assert_eq!(cities.rows[0].command, FIRST + 1);
        let districts = cities.child(1).unwrap();
        assert!(districts.rows[0].checked);
        assert_eq!(districts.rows[1].command, FIRST + 3);
        assert!(
            !locations(Some(&d), "auto")
                .child(1)
                .unwrap()
                .child(1)
                .unwrap()
                .rows[0]
                .checked
        );
    }
    #[test]
    fn invalid_directory_uses_settings() {
        assert!(parse(b"{}", ordinal).is_none());
        assert!(parse(&vec![b' '; LIMIT as usize + 1], ordinal).is_none());
        assert!(parse(format!("[{}0]", "0,".repeat(10000)).as_bytes(), ordinal).is_none());
        assert_eq!(locations(None, "auto").rows[0].command, 11);
    }
}
