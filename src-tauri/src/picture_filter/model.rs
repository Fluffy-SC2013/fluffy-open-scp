use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Names {
    pub zh: String,
    pub en: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Source {
    pub bundle: String,
    pub revision: String,
    pub names: Vec<Names>,
    pub keys: Vec<u32>,
    pub textures: Vec<u32>,
    pub menu_source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paths: Option<SourcePaths>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourcePaths {
    pub app_path: String,
    pub menu_path: String,
    pub en_path: String,
    pub zh_path: String,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Parameters {
    pub exposure: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub temperature: f64,
    pub tint: f64,
    pub gamma: f64,
    pub strength: f64,
}
impl Default for Parameters {
    fn default() -> Self {
        Self {
            exposure: 0.,
            contrast: 1.,
            saturation: 1.,
            temperature: 0.,
            tint: 0.,
            gamma: 1.,
            strength: 1.,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub base: usize,
    pub names: Names,
    pub parameters: Parameters,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Document {
    #[serde(rename = "$schema")]
    pub format: String,
    pub version: u32,
    pub id: String,
    pub source: Source,
    pub original_names: Vec<Names>,
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub preview: Option<String>,
}
pub const FORMAT: &str = "openscp.picture-filters";
pub fn validate(document: &Document) -> Result<(), String> {
    if document.format != FORMAT
        || document.version != 1
        || document.id.is_empty()
        || document.id.len() > 64
        || !document
            .id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
        || document.original_names.len() != 21
        || document.source.names.len() != 21
        || document.source.keys.len() != 21
        || document.source.textures.len() != 21
        || document.entries.len() > 64
    {
        return Err("filter_schema_invalid".into());
    }
    let mut ids = std::collections::BTreeSet::new();
    for entry in &document.entries {
        if entry.id.is_empty()
            || entry.id.len() > 64
            || !entry
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
            || !ids.insert(&entry.id)
            || entry.base >= 18
        {
            return Err("filter_entry_invalid".into());
        }
        let p = entry.parameters;
        for (v, min, max) in [
            (p.exposure, -2., 2.),
            (p.contrast, 0., 2.),
            (p.saturation, 0., 2.),
            (p.temperature, -1., 1.),
            (p.tint, -1., 1.),
            (p.gamma, 0.5, 2.),
            (p.strength, 0., 1.),
        ] {
            if !v.is_finite() || v < min || v > max {
                return Err("filter_parameters_invalid".into());
            }
        }
    }
    for name in document
        .original_names
        .iter()
        .chain(document.entries.iter().map(|e| &e.names))
    {
        for text in [&name.zh, &name.en] {
            if text.trim().is_empty()
                || text.chars().count() > 80
                || text
                    .chars()
                    .any(|c| c.is_control() || "<>&~^[]".contains(c))
            {
                return Err("filter_name_invalid".into());
            }
        }
    }
    Ok(())
}
