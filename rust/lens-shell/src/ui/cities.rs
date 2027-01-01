//! Same bundled GeoNames directory and geo-* keys as the desktop weather provider.
//! Build the search list when the picker opens, release it on navigation.
use super::{canvas::*, *};
const DIRECTORY: &str =
    include_str!("../../../../Lumedesktop-1.1.7/native-rebuild/ui/assets/weather/locations.json");

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Region {
    #[default]
    Search,
    Provinces,
    Cities(usize),
    Districts(usize),
}
pub(super) struct Cities {
    region: Region,
    rows: Vec<Vec<String>>,
    matches: Vec<usize>,
    pub query: String,
}
fn normalized(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '·' | ',' | '，' | '/'))
        .map(|c| match c {
            'ā' | 'á' | 'ǎ' | 'à' => 'a',
            'ē' | 'é' | 'ě' | 'è' => 'e',
            'ī' | 'í' | 'ǐ' | 'ì' => 'i',
            'ō' | 'ó' | 'ǒ' | 'ò' => 'o',
            'ū' | 'ú' | 'ǔ' | 'ù' | 'ü' | 'ǖ' | 'ǘ' | 'ǚ' | 'ǜ' => 'u',
            c => c,
        })
        .collect()
}
impl Cities {
    pub fn load() -> Self {
        let mut rows: Vec<Vec<String>> = serde_json::from_str(DIRECTORY).unwrap_or_default();
        rows.retain(|row| {
            matches!(row.len(), 4 | 7)
                && !row[1].is_empty()
                && row[0].strip_prefix("geo-").is_some_and(|s| {
                    (1..=10).contains(&s.len())
                        && !s.starts_with('0')
                        && s.bytes().all(|b| b.is_ascii_digit())
                })
        });
        let matches = (0..rows.len()).collect();
        Self {
            region: Region::Search,
            rows,
            matches,
            query: String::new(),
        }
    }
    pub fn browse(&mut self, region: Region) {
        let (province, city) = match region {
            Region::Search => {
                self.search("");
                return;
            }
            Region::Provinces => (None, None),
            Region::Cities(i) | Region::Districts(i) => {
                let Some(row) = self.rows.get(i).filter(|row| row.len() == 7) else {
                    return;
                };
                (
                    Some(&row[4]),
                    matches!(region, Region::Districts(_)).then_some(&row[5]),
                )
            }
        };
        self.query.clear();
        self.region = region;
        let mut seen = std::collections::BTreeMap::new();
        let mut districts = Vec::new();
        for (i, row) in self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.len() == 7)
        {
            if province.is_some_and(|p| *p != row[4]) || city.is_some_and(|c| *c != row[5]) {
                continue;
            }
            if city.is_some() {
                districts.push(i);
            } else {
                seen.entry(&row[if province.is_some() { 5 } else { 4 }])
                    .or_insert(i);
            }
        }
        self.matches = if city.is_some() {
            districts.sort_by_key(|&i| (self.rows[i][6] != "city", &self.rows[i][1]));
            districts
        } else {
            seen.into_values().collect()
        };
    }
    pub fn search(&mut self, text: &str) {
        self.region = Region::Search;
        self.query = text.to_owned();
        let words: Vec<_> = text
            .split_whitespace()
            .map(normalized)
            .filter(|word| !word.is_empty())
            .collect();
        let query = normalized(text);
        let mut groups = [vec![], vec![], vec![]];
        for (i, row) in self.rows.iter().enumerate() {
            let city = normalized(&row[1]);
            let latin = normalized(&row[3]);
            let region = normalized(&row[2]);
            let full = format!("{region}{city}");
            let province_city = format!(
                "{}{city}",
                normalized(row.get(4).map_or("", String::as_str))
            );
            if !words
                .iter()
                .all(|w| full.contains(w) || latin.contains(w) || province_city.contains(w))
            {
                continue;
            }
            let rank = if city == query || latin == query || full == query {
                0
            } else if city.starts_with(&query)
                || latin.starts_with(&query)
                || words
                    .iter()
                    .any(|w| city.starts_with(w) || latin.starts_with(w))
            {
                1
            } else {
                2
            };
            groups[rank].push(i);
        }
        self.matches = groups.into_iter().flatten().collect();
    }
    fn selected(&self, id: &str) -> Option<&[String]> {
        let geo = match id {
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
        };
        self.rows
            .iter()
            .find(|row| row[0] == geo)
            .map(Vec::as_slice)
    }
}
impl Scene<'_> {
    pub fn city_list(&mut self) {
        let Some(cities) = &self.ui.cities else {
            return;
        };
        if cities.rows.is_empty() {
            self.note(self.t("无法读取城市目录", "City list unavailable"), DIM);
            return;
        }
        let id = self.ui.state("weather")["city"].as_str().unwrap_or("");
        let current = cities.selected(id);
        let label = if id == "auto" {
            self.t("自动定位", "Automatic")
        } else {
            current.map_or("—", |r| self.t(&r[1], &r[3]))
        };
        let b = self.row(56., "");
        self.label(
            rect(b.x + 16., b.y, b.w - 166., b.h),
            &format!("{}   ·   {label}", self.t("当前城市", "Current city")),
            15.,
            TEXT,
            true,
            0,
        );
        self.button(
            rect(b.right() - 144., b.mid() - 17., 128., 34.),
            "cities/auto",
            self.t("自动定位", "Automatic"),
            Control::Set("weather", "city", json!("auto")),
            id == "auto",
            !self.ui.busy("weather"),
        );
        let b = self.row(56., "");
        let query = if cities.query.is_empty() {
            self.t("输入地名或拼音", "City name or pinyin")
        } else {
            &cities.query
        };
        self.font(
            rect(b.x + 16., b.y, b.w - 305., b.h),
            query,
            15.,
            DIM,
            false,
            0,
            "",
        );
        self.button(
            rect(b.right() - 280., b.mid() - 17., 128., 34.),
            "cities/browse",
            if cities.region == Region::Search {
                self.t("按地区浏览", "Browse regions")
            } else {
                self.t("全部地区", "All locations")
            },
            Control::Region(if cities.region == Region::Search {
                Region::Provinces
            } else {
                Region::Search
            }),
            cities.region != Region::Search,
            !self.ui.busy("weather"),
        );
        self.button(
            rect(b.right() - 144., b.mid() - 17., 128., 34.),
            "cities/search",
            self.t("查找城市", "Find city"),
            Control::Edit("weather", "query"),
            true,
            !self.ui.busy("weather"),
        );
        if cities.region != Region::Search {
            let mut crumbs = vec![(self.t("省级地区", "Regions"), Region::Provinces)];
            if let Region::Cities(i) | Region::Districts(i) = cities.region {
                let row = &cities.rows[i];
                crumbs.push((&row[4], Region::Cities(i)));
                if matches!(cities.region, Region::Districts(_)) {
                    crumbs.push((&row[5], Region::Districts(i)));
                }
            }
            let width = ((b.w + 6.) / 3.).min(200.);
            for (n, (title, dest)) in crumbs.into_iter().enumerate() {
                self.button(
                    rect(b.x + n as f32 * width, self.y, width - 6., 32.),
                    &format!("cities/crumb/{n}"),
                    title,
                    Control::Region(dest),
                    cities.region == dest,
                    true,
                );
            }
            self.y += 41.;
            if !matches!(cities.region, Region::Districts(_)) {
                let column = if cities.region == Region::Provinces {
                    4
                } else {
                    5
                };
                let cols = if self.small { 4 } else { 5 };
                let width = (b.w + 6.) / cols as f32;
                for (n, &index) in cities.matches.iter().enumerate() {
                    let to = if column == 4 {
                        Region::Cities(index)
                    } else {
                        Region::Districts(index)
                    };
                    self.button(
                        rect(
                            b.x + (n % cols) as f32 * width,
                            self.y + (n / cols) as f32 * 44.,
                            width - 6.,
                            38.,
                        ),
                        &format!("cities/region/{n}"),
                        &cities.rows[index][column],
                        Control::Region(to),
                        false,
                        true,
                    );
                }
                self.y += cities.matches.len().div_ceil(cols) as f32 * 44.;
                self.note("GeoNames  ·  CC BY 4.0", DIM);
                return;
            }
        }
        if cities.matches.is_empty() {
            self.note(
                self.t(
                    "未找到匹配地区，请换个关键词。",
                    "No matches. Try a different name.",
                ),
                DIM,
            );
        }
        let start = self.pages(cities.matches.len(), 12);
        for (n, &i) in cities.matches.iter().skip(start).take(12).enumerate() {
            let row = &cities.rows[i];
            let selected = current.is_some_and(|r| r[0] == row[0]);
            let b = self.row(62., "");
            self.label(
                rect(b.x + 16., b.y + 5., b.w - 145., 26.),
                self.t(&row[1], &row[3]),
                15.,
                TEXT,
                true,
                0,
            );
            self.label(
                rect(b.x + 16., b.y + 29., b.w - 145., 27.),
                &format!("{}   ·   {}", row[2], self.t(&row[3], &row[1])),
                13.,
                DIM,
                false,
                0,
            );
            self.button(
                rect(b.right() - 110., b.mid() - 17., 94., 34.),
                &format!("cities/{n}"),
                if selected {
                    self.t("已选择", "Selected")
                } else {
                    self.t("选择", "Select")
                },
                Control::Set("weather", "city", json!(row[0])),
                selected,
                !selected && !self.ui.busy("weather"),
            );
        }
        self.note("GeoNames  ·  CC BY 4.0", DIM);
    }
}
#[cfg(test)]
#[test]
fn bundled_geo_directory() {
    let mut data = Cities::load();
    assert_eq!(data.rows.len(), 3823);
    assert_eq!(data.selected("beijing").unwrap()[0], "geo-1816670");
    for query in ["黑龙江 哈尔滨", "HĀRBĪN", "哈尔滨市"] {
        data.search(query);
        assert_eq!(data.rows[data.matches[0]][0], "geo-2037013");
    }
}
