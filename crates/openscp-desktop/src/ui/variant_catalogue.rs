//! The same stock menu index used by VanillaVariantMenuBrowser. The one
//! historic assignment in tools.js is data-only and is never evaluated.
use super::*;
use std::sync::OnceLock;

const CATEGORIES: [(&str, &str, &str); 23] = [
    ("AC12C904", "道路", "Roads"),
    ("3193C0BE", "区域", "Region"),
    ("8E8B4E10", "电力", "Power"),
    ("9E3C3DFA", "供水", "Water"),
    ("CD1DDC35", "污水", "Sewage"),
    ("674129FD", "政府", "Government"),
    ("7CB23A4E", "垃圾", "Waste"),
    ("9FAC79C9", "消防", "Fire"),
    ("DB2D51A3", "医疗", "Health"),
    ("1159ECD7", "警察", "Police"),
    ("95A9D6FD", "教育", "Education"),
    ("CBC27856", "公共交通", "Transit"),
    ("899BEA70", "公园", "Parks"),
    ("9B7C811F", "灾难", "Disasters"),
    ("AFA8707D", "采矿", "Mining"),
    ("3A798ED7", "钻探", "Drilling"),
    ("74CD2EB0", "贸易", "Trade"),
    ("BEE1C73E", "电子产品", "Electronics"),
    ("0BFA0784", "博彩", "Gambling"),
    ("94E412ED", "文化", "Culture"),
    ("895E329B", "巨塔", "MegaTowers"),
    ("1D23D2FD", "研究院", "Academy"),
    ("692D1886", "欧米茄", "OmegaCo"),
];
pub(super) const DEVELOPMENT: usize = 14;
pub(super) const FIRE: usize = 7;
#[derive(Clone, Debug, serde::Deserialize)]
pub(super) struct Choice {
    #[serde(default)]
    pub name: String,
    pub unit: String,
    pub lot: String,
    pub matched: bool,
    pub primary: bool,
}
#[derive(Default)]
pub(super) struct Entry {
    pub id: String,
    pub label: String,
    pub desc: String,
    pub icon: Option<u32>,
    pub marquee: Option<u32>,
    pub parent: Option<String>,
    pub variants: Vec<Choice>,
    pub sub: Option<usize>,
}
pub(super) struct Category {
    pub index: usize,
    pub zh: &'static str,
    pub en: &'static str,
    pub tabs: Vec<String>,
    pub entries: Vec<Entry>,
}
pub(super) struct Catalogue {
    pub groups: Vec<Category>,
}
fn instance(value: &Value, suffix: &str) -> Option<u32> {
    let base = value.as_str()?.strip_suffix(suffix)?;
    u32::from_str_radix(base.rsplit('_').next()?, 16).ok()
}
fn parse() -> Result<Catalogue, serde_json::Error> {
    let record = include_str!("../../../../public/game-ui/replica/data/tools.js").trim();
    let tools: Value = serde_json::from_str(
        record
            .strip_prefix("window.HUD_TOOLS = ")
            .unwrap_or(record)
            .trim_end_matches(';'),
    )?;
    let extra: Value = serde_json::from_str(include_str!(
        "../../../../public/game-ui/tools/extra-containers.json"
    ))?;
    let costs: Value =
        serde_json::from_str(include_str!("../../../../public/game-ui/tools/costs.json"))?;
    let bindings: std::collections::HashMap<String, Vec<Choice>> = serde_json::from_str(
        include_str!("../../../../src/lib/game-ui/vanilla-building-bindings.json"),
    )?;
    let mut groups = Vec::new();
    for (index, (category, zh, en)) in CATEGORIES.into_iter().enumerate() {
        let tabs = array(&extra["subtabs"][category]);
        let mut entries = Vec::new();
        let mut add = |data: &Value, parent: Option<String>, sub: Option<usize>| {
            let id = text(&data["instance"]);
            let Some(values) = bindings.get(id) else {
                return;
            };
            let cost = &costs["costs"][id];
            let label = [&data["label"], &data["name"], &cost["name"]]
                .into_iter()
                .find_map(|v| v.as_str().filter(|v| !v.is_empty()))
                .unwrap_or(id);
            let desc = [&data["desc"], &cost["desc"]]
                .into_iter()
                .find_map(|v| v.as_str().filter(|v| !v.is_empty()))
                .unwrap_or_default();
            entries.push(Entry {
                id: id.to_owned(),
                label: label.to_owned(),
                desc: desc.to_owned(),
                parent,
                sub,
                icon: instance(&data["preview"], ".png"),
                marquee: instance(&data["marquee"], ".jpg"),
                variants: values
                    .iter()
                    .cloned()
                    .map(|mut v| {
                        v.name = label.to_owned();
                        v
                    })
                    .collect(),
            })
        };
        let mut items = array(&tools[category]);
        if items.is_empty() {
            items = array(&extra["tools"][category])
        }
        for tool in items {
            let id = text(&tool["instance"]);
            let sub = tabs
                .iter()
                .position(|v| array(&v["instances"]).iter().any(|v| v == id));
            add(tool, None, sub);
            for child in array(&costs["submenus"][id]) {
                add(child, Some(text(&tool["label"]).to_owned()), sub)
            }
        }
        groups.push(Category {
            index,
            zh,
            en,
            tabs: tabs.iter().map(|s| text(&s["label"]).to_owned()).collect(),
            entries,
        });
    }
    Ok(Catalogue { groups })
}
pub(super) fn catalogue() -> &'static Catalogue {
    static DATA: OnceLock<Catalogue> = OnceLock::new();
    DATA.get_or_init(|| parse().unwrap_or_else(|_| Catalogue { groups: vec![] }))
}
pub(super) fn entry_for(unit: &str) -> Option<&'static Entry> {
    catalogue()
        .groups
        .iter()
        .flat_map(|c| c.entries.iter())
        .find(|e| e.variants.iter().any(|v| v.unit.eq_ignore_ascii_case(unit)))
}
#[cfg(test)]
mod tests {
    use super::{DEVELOPMENT, FIRE, entry_for, parse};
    #[test]
    fn stock_categories_inherit_submenus_and_resolvable_appearances() {
        let data = parse().unwrap();
        assert_eq!(data.groups.len(), 23);
        assert!(!data.groups[FIRE].entries.is_empty());
        assert!(
            data.groups[DEVELOPMENT..]
                .iter()
                .any(|v| !v.entries.is_empty())
        );
        assert!(
            data.groups
                .iter()
                .flat_map(|g| &g.entries)
                .any(|e| e.parent.is_some())
        );
        let coal = data.groups[2]
            .entries
            .iter()
            .find(|v| v.id == "1A90129D")
            .unwrap();
        assert!(!coal.label.is_empty());
        assert_eq!(entry_for(&coal.variants[0].unit).unwrap().id, coal.id);
    }
}
