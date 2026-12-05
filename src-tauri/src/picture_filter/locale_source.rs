use super::*;
use std::path::PathBuf;

// Editor defaults in the original 21-slot order; installed locale entries take precedence.
const DEFAULT_NAMES: [(&str, &str); ORIGINAL_COUNT] = [
    ("关闭", "Off"),
    ("自然", "Natural"),
    ("柔和", "Soft"),
    ("漂白", "Bleached"),
    ("复古", "Vintage"),
    ("艳彩", "Vibrant"),
    ("暖调", "Warm"),
    ("褪影色", "Faded"),
    ("冷调", "Cool"),
    ("怀旧", "Nostalgic"),
    ("黑白电影", "Black and white"),
    ("黑与红", "Black and red"),
    ("橘与灰", "Orange and gray"),
    ("甜美", "Sweet"),
    ("蓝绿与橘", "Teal and orange"),
    ("褪色", "Desaturated"),
    ("绿色调", "Green tint"),
    ("白金", "Platinum"),
    ("色盲优化 1", "Colorblind mode 1"),
    ("色盲优化 2", "Colorblind mode 2"),
    ("色盲优化 3", "Colorblind mode 3"),
];

pub fn fallback(slot: usize) -> Names {
    let (zh, en) = DEFAULT_NAMES[slot];
    Names {
        zh: zh.into(),
        en: en.into(),
    }
}

pub fn discover(app: &Path, chinese: bool) -> String {
    let data = app.parent().unwrap_or(Path::new(""));
    let installation = data.parent().unwrap_or(Path::new(""));
    let codes: &[&str] = if chinese {
        &["zh-cn", "zh-tw"]
    } else {
        &["en-us"]
    };
    codes
        .iter()
        .flat_map(|code| {
            [
                installation.join(format!("SimCity/Locale/{code}/Data.package")),
                installation.join(format!("Locale/{code}/Data.package")),
                data.join(format!("Locale/{code}/Data.package")),
            ]
        })
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into())
        .unwrap_or_default()
}

pub fn resolve(app: &Path, payload: &Json, key: &str, chinese: bool) -> Option<PathBuf> {
    let path = payload[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| discover(app, chinese));
    if path.is_empty() {
        None
    } else {
        Some(PathBuf::from(path))
    }
}
