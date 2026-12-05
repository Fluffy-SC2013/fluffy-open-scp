use serde::{Deserialize, Serialize};

/// Descriptive metadata only. Installation must never dispatch on this value.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
#[non_exhaustive]
pub enum ContentKind {
    Building,
    Road,
    Map,
    Save,
    Runtime,
    Mixed,
    Other(String),
}
impl ContentKind {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Building => "building",
            Self::Road => "road",
            Self::Map => "map",
            Self::Save => "save",
            Self::Runtime => "runtime",
            Self::Mixed => "mixed",
            Self::Other(value) => value,
        }
    }
}
impl TryFrom<String> for ContentKind {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty()
            || value.len() > 128
            || !value.as_bytes()[0].is_ascii_lowercase()
            || !value
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
        {
            return Err("invalid content classification");
        }
        Ok(match value.as_str() {
            "building" => Self::Building,
            "road" => Self::Road,
            "map" => Self::Map,
            "save" => Self::Save,
            "runtime" => Self::Runtime,
            "mixed" => Self::Mixed,
            _ => Self::Other(value),
        })
    }
}
impl From<ContentKind> for String {
    fn from(value: ContentKind) -> String {
        value.as_str().into()
    }
}
