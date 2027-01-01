//! Each instance has a distinct material. The host resolves the current
//! instance. Only the final slider value is sent and stored by the session.
use super::{canvas::*, *};
pub(super) const SCOPE: Id = "glass-settings";
const CORNERS: &[Id] = &[
    "dock",
    "calendar",
    "weather",
    "almanac",
    "performance",
    "todayTodo",
    "clock",
    "pomodoro",
    "countdown",
    "moments",
    "mifi",
    "controlCenter",
];
// Slider integers are multiples of the smallest allowed step. Convert to
// wire units only at the protocol boundary, including negative offsets.
type Param = (Id, Id, Id, i32, i32, i32);
const LIQUID: &[Param] = &[
    ("refThickness", "折射厚度", "Thickness", 100, 8000, 100),
    ("refDistance", "背景距离", "Backdrop gap", 0, 200, 1000),
    ("refFactor", "折射系数", "Refractive index", 100, 400, 100),
    ("refDispersion", "色散增益", "Dispersion", 0, 5000, 100),
    ("tintRed", "色调 · 红", "Tint · red", 0, 255, 1),
    ("tintGreen", "色调 · 绿", "Tint · green", 0, 255, 1),
    ("tintBlue", "色调 · 蓝", "Tint · blue", 0, 255, 1),
    ("tintAlpha", "色调浓度", "Tint strength", 0, 100, 100),
    ("blurRadius", "模糊半径", "Blur radius", 1, 200, 1),
];
const LIGHT: &[Param] = &[
    ("glareAngle", "光照角度", "Light angle", -18000, 18000, 100),
    (
        "glareFactor",
        "高光强度",
        "Highlight intensity",
        0,
        12000,
        100,
    ),
    ("glareRange", "高光范围", "Highlight range", 0, 10000, 100),
    ("glareHardness", "高光硬度", "Hardness", 0, 10000, 100),
    (
        "glareConvergence",
        "高光聚拢度",
        "Convergence",
        0,
        10000,
        100,
    ),
    (
        "glareOppositeFactor",
        "对侧高光强度",
        "Opposite highlight",
        0,
        10000,
        100,
    ),
];
const REFLECTION: &[Param] = &[
    (
        "fresnelFactor",
        "菲涅尔强度",
        "Fresnel intensity",
        0,
        10000,
        100,
    ),
    ("fresnelRange", "菲涅尔范围", "Fresnel range", 0, 10000, 100),
    (
        "fresnelHardness",
        "菲涅尔硬度",
        "Fresnel hardness",
        0,
        10000,
        100,
    ),
];
const EDGE_PARAMS: &[Param] = &[
    ("darkEdgeFactor", "强度 (%)", "Intensity (%)", 0, 100, 1),
    ("darkEdgeWidth", "宽度 (px)", "Width (px)", 0, 100, 10),
    ("darkEdgeRange", "截止范围 (%)", "Coverage (%)", 0, 100, 1),
    ("darkEdgeFade", "渐隐比例 (%)", "Fade (%)", 0, 100, 1),
    (
        "darkEdgeSoftness",
        "边宽柔化 (px)",
        "Softness (px)",
        0,
        50,
        10,
    ),
    (
        "darkEdgeLighting",
        "受光权重 (%)",
        "Light mix (%)",
        0,
        100,
        1,
    ),
];
const SHADOW: &[Param] = &[
    (
        "shadowFactor",
        "阴影强度",
        "Shadow intensity",
        0,
        10000,
        100,
    ),
    ("shadowExpand", "阴影扩散", "Shadow spread", 200, 10000, 100),
    ("shadowX", "阴影位置 X", "Shadow X", -200, 200, 10),
    ("shadowY", "阴影位置 Y", "Shadow Y", -200, 200, 10),
];
const FROST: &[Param] = &[
    ("frostTint", "取色强度", "Tint strength", 0, 100, 1),
    ("frostBlur", "模糊", "Blur", 0, 100, 1),
    ("frostBrightness", "亮度", "Brightness", 0, 100, 1),
];
const ACRYLIC: &[Param] = &[
    ("acrylicRed", "色调 · 红", "Tint · red", 0, 255, 1),
    ("acrylicGreen", "色调 · 绿", "Tint · green", 0, 255, 1),
    ("acrylicBlue", "色调 · 蓝", "Tint · blue", 0, 255, 1),
    (
        "acrylicOpacity",
        "色调浓度 (%)",
        "Tint strength (%)",
        0,
        100,
        1,
    ),
    ("acrylicBlur", "壁纸模糊 (%)", "Blur (%)", 0, 100, 1),
    ("acrylicGrain", "颗粒强度 (%)", "Grain (%)", 0, 100, 1),
];
const CORNER: Param = ("cornerRadius", "圆角半径", "Corner radius", 0, 48, 1);
const GROUPS: &[(Id, Id, &[Param])] = &[
    ("材质", "Material", LIQUID),
    ("光照", "Lighting", LIGHT),
    ("反射", "Reflection", REFLECTION),
    ("暗边", "Dark edge", EDGE_PARAMS),
    ("阴影", "Shadow", SHADOW),
];
fn params(material: &str, group: usize) -> &'static [Param] {
    match material {
        "liquid-glass" => GROUPS.get(group).map_or(LIQUID, |v| v.2),
        "frosted-glass" => FROST,
        "acrylic" => ACRYLIC,
        _ => &[],
    }
}
fn shift(k: Id) -> Option<u32> {
    match k {
        "acrylicRed" => Some(16),
        "acrylicGreen" => Some(8),
        "acrylicBlue" => Some(0),
        _ => None,
    }
}
// The general reset command also clears unrelated groups and the shape.
// Match glass-settings-protocol.js defaults when changing only one group.
fn defaults() -> Value {
    json!({
        "refThickness":20,"refFactor":1.4,"refDistance":0.05,"refDispersion":7,
        "tintRed":255,"tintGreen":255,"tintBlue":255,"tintAlpha":0,"blurRadius":1,"blurEdge":true,
        "glareAngle":0,"glareFactor":90,"glareRange":30,"glareHardness":20,"glareConvergence":50,"glareOppositeFactor":80,
        "fresnelFactor":20,"fresnelRange":30,"fresnelHardness":20,
        "darkEdgeFactor":30,"darkEdgeWidth":1,"darkEdgeRange":75,"darkEdgeFade":67,"darkEdgeSoftness":0,"darkEdgeLighting":25,
        "shadowFactor":15,"shadowExpand":25,"shadowX":0,"shadowY":-10,
        "frostTint":70,"frostBlur":60,"frostBrightness":50,
        "acrylicOpacity":66,"acrylicBlur":60,"acrylicGrain":12,"acrylicColor":0x203942,"cornerRadius":22
    })
}
impl Ui {
    pub(super) fn group_changes(&self, corner: bool) -> Option<Vec<Value>> {
        let component = self.point.page;
        let group = self.point.glass?;
        if !matches!(component, "mifi" | "controlCenter") || self.busy(SCOPE) {
            return None;
        }
        let material = self.material_name();
        let mut keys = if corner {
            vec!["cornerRadius"]
        } else {
            params(material, group)
                .iter()
                .filter_map(|p| match p.0 {
                    "acrylicRed" => Some("acrylicColor"),
                    "acrylicGreen" | "acrylicBlue" => None,
                    k => Some(k),
                })
                .collect::<Vec<_>>()
        };
        if !corner && material == "liquid-glass" && group == 0 {
            keys.push("blurEdge");
        }
        let values = self.glass_values();
        let defaults = defaults();
        let mut commands = vec![];
        for key in keys {
            let v = defaults.get(key)?;
            let current = values.get(key)?;
            if current == v
                || current
                    .as_f64()
                    .zip(v.as_f64())
                    .is_some_and(|(a, b)| (a - b).abs() < 0.000001)
            {
                continue;
            }
            commands.push(json!({"version":1,"scope":SCOPE,"component":component,"action":"set","key":key,"value":v,"final":false}));
        }
        commands.last_mut()?["final"] = json!(true);
        Some(commands)
    }
    fn glass_values(&self) -> &Value {
        &self.state(SCOPE)["components"][self.point.page]
    }
    fn material_name(&self) -> &str {
        self.state(self.point.page)["material"]
            .as_str()
            .unwrap_or("")
    }
    pub(super) fn glass_param(&self, k: Id) -> Option<Param> {
        if k == CORNER.0 && CORNERS.contains(&self.point.page) {
            return Some(CORNER);
        }
        params(self.material_name(), self.point.glass?)
            .iter()
            .copied()
            .find(|p| p.0 == k)
    }
    pub(super) fn slider_value(&self, scope: Id, k: Id) -> Option<i32> {
        if scope == paste::SCOPE
            && let Some(bits) = paste::shift(k)
        {
            return Some(((self.state(scope)["accent"].as_u64()? >> bits) & 255) as i32);
        }
        if scope != SCOPE {
            return i32::try_from(self.state(scope)[k].as_i64()?).ok();
        }
        let (_, _, _, lo, hi, scale) = self.glass_param(k)?;
        let data = self.glass_values();
        let ticks = if let Some(bits) = shift(k) {
            ((data["acrylicColor"].as_u64()? >> bits) & 255) as i32
        } else {
            (data[k].as_f64()? * scale as f64).round() as i32
        };
        (lo..=hi).contains(&ticks).then_some(ticks)
    }
    pub(super) fn slider_label(&self, p: Id, k: Id, ticks: i32, unit: &str) -> String {
        if p == SCOPE
            && let Some((_, _, _, _, _, scale)) = self.glass_param(k)
        {
            return format!("{}{unit}", ticks as f64 / scale as f64);
        }
        format!("{ticks}{unit}")
    }
    pub(super) fn glass_wire(&self, k: Id, value: Value) -> Option<Value> {
        let p = self.point.page;
        let data = self.glass_values();
        if !data.is_object() || self.point.glass.is_none() || self.busy(p) {
            return None;
        }
        let (key, v) = match k {
            "reset" if !matches!(p, "mifi" | "controlCenter") => {
                let target = match self.material_name() {
                    "liquid-glass" | "frosted-glass" => "glass",
                    "acrylic" => "acrylic",
                    _ => return None,
                };
                return Some(
                    json!({"version":1,"scope":SCOPE,"action":"reset","component":p,"target":target}),
                );
            }
            "blurEdge"
                if self.material_name() == "liquid-glass"
                    && value.is_boolean()
                    && data[k].is_boolean() =>
            {
                (k, value)
            }
            _ => {
                let (_, _, _, lo, hi, scale) = self.glass_param(k)?;
                let ticks = i32::try_from(value.as_i64()?).ok()?;
                if !(lo..=hi).contains(&ticks) {
                    return None;
                }
                self.slider_value(SCOPE, k)?;
                if let Some(bits) = shift(k) {
                    let rgb = data["acrylicColor"].as_u64().filter(|n| *n <= 0xffffff)?;
                    (
                        "acrylicColor",
                        json!((rgb & !(255 << bits)) | ((ticks as u64) << bits)),
                    )
                } else if scale == 1 {
                    (k, value)
                } else {
                    (k, json!(ticks as f64 / scale as f64))
                }
            }
        };
        Some(
            json!({"version":1,"scope":SCOPE,"action":"set","component":p,"key":key,"value":v,"final":true}),
        )
    }
}
impl Scene<'_> {
    pub fn surface_controls(&mut self, p: Id) {
        if self.ui.point.page != p || !self.ui.glass_values().is_object() {
            return;
        }
        let shape = CORNERS.contains(&p);
        let material = self.ui.material_name();
        let group = self.ui.point.glass.unwrap_or(0);
        let fields = params(material, group);
        if !shape && fields.is_empty() {
            return;
        }
        self.surface_header(p, 58.);
        self.surface_details(p);
    }
    pub(super) fn surface_header(&mut self, p: Id, height: f32) {
        let ready = !self.ui.busy(p) && !self.ui.busy(SCOPE);
        let b = self.row(height, self.t("材质细调", "Fine tuning"));
        let expanded = self.ui.point.glass.is_some();
        self.button(
            rect(b.right() - 157., b.mid() - 17., 137., 34.),
            "glass/expand",
            if expanded {
                self.t("收起", "Collapse")
            } else {
                self.t("展开", "Expand")
            },
            Control::Glass(if expanded { None } else { Some(0) }),
            expanded,
            ready,
        );
    }
    pub(super) fn surface_details(&mut self, p: Id) {
        let Some(group) = self.ui.point.glass else {
            return;
        };
        let shape = CORNERS.contains(&p);
        let material = self.ui.material_name();
        let fields = params(material, group);
        let ready = !self.ui.busy(p) && !self.ui.busy(SCOPE);
        if self.ui.state(SCOPE)["saved"] == false {
            self.note(
                self.t(
                    "材质修改未保存，请重试。",
                    "Could not save material changes.",
                ),
                0xffeca29d,
            );
        }
        if shape {
            self.range(SCOPE, CORNER.0, self.t(CORNER.1, CORNER.2), 0, 48, " DIP");
            if matches!(p, "mifi" | "controlCenter") {
                self.action(
                    SCOPE,
                    "resetCorner",
                    self.t("仅恢复圆角", "Corner radius"),
                    self.t("恢复默认", "Reset"),
                );
            }
        }
        if fields.is_empty() {
            return;
        }
        if material == "liquid-glass" {
            let b = self.row(58., "");
            let w = (b.w - 26.) / 5.;
            for (i, (cn, en, _)) in GROUPS.iter().enumerate() {
                self.button(
                    rect(b.x + 16. + i as f32 * w, b.mid() - 17., w - 6., 34.),
                    &format!("glass/tab/{i}"),
                    self.t(cn, en),
                    Control::Glass(Some(i)),
                    group == i,
                    ready,
                );
            }
        }
        for &(key, cn, en, lo, hi, _) in fields {
            self.range(SCOPE, key, self.t(cn, en), lo, hi, "");
        }
        if material == "liquid-glass"
            && group == 0
            && self.ui.glass_values()["blurEdge"].is_boolean()
        {
            self.toggle(SCOPE, "blurEdge", self.t("模糊边缘", "Blur edges"));
        }
        if !matches!(p, "mifi" | "controlCenter") {
            let text = if material == "acrylic" {
                self.t("重置亚克力", "Reset acrylic")
            } else if shape {
                self.t("重置玻璃和圆角", "Reset glass and corners")
            } else {
                self.t("重置玻璃", "Reset glass")
            };
            self.action(SCOPE, "reset", text, self.t("恢复默认", "Reset"));
        } else {
            self.action(
                SCOPE,
                "resetGroup",
                self.t("仅恢复当前分组", "Current group"),
                self.t("重置本组", "Reset group"),
            );
        }
    }
}
