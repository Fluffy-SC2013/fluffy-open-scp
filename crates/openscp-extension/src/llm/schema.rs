use super::ToolError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The supported JSON Schema subset. Unknown keywords and open objects fail closed.
/// Integer limits are compared exactly, including values beyond f64 precision.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ToolSchema {
    Object {
        properties: BTreeMap<String, ToolSchema>,
        #[serde(default)]
        required: Vec<String>,
        additional_properties: bool,
    },
    Array {
        items: Box<ToolSchema>,
        #[serde(default)]
        min_items: usize,
        max_items: usize,
    },
    String {
        #[serde(default)]
        min_length: usize,
        max_length: usize,
        #[serde(rename = "enum", default, skip_serializing_if = "Option::is_none")]
        choices: Option<Vec<String>>,
    },
    Integer {
        minimum: i64,
        maximum: i64,
    },
    Number {
        minimum: f64,
        maximum: f64,
    },
    Boolean {},
}

impl ToolSchema {
    /// Validate the root and the whole schema once at registration.
    pub fn validate(&self) -> Result<(), ToolError> {
        if matches!(self, Self::Object { .. }) && self.valid(0) {
            Ok(())
        } else {
            Err(ToolError::InvalidSpec)
        }
    }

    fn valid(&self, depth: usize) -> bool {
        if depth > 12 {
            return false;
        }
        match self {
            Self::Object {
                properties,
                required,
                additional_properties,
            } => {
                !additional_properties
                    && properties.len() <= 128
                    && required.iter().collect::<BTreeSet<_>>().len() == required.len()
                    && required.iter().all(|k| properties.contains_key(k))
                    && properties.iter().all(|(k, v)| {
                        !k.is_empty()
                            && k.len() <= 128
                            && k.bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                            && v.valid(depth + 1)
                    })
            }
            Self::Array {
                items,
                min_items,
                max_items,
            } => min_items <= max_items && *max_items <= 65536 && items.valid(depth + 1),
            Self::String {
                min_length,
                max_length,
                choices,
            } => {
                min_length <= max_length
                    && *max_length <= 65536
                    && choices.as_ref().is_none_or(|values| {
                        !values.is_empty()
                            && values.iter().collect::<BTreeSet<_>>().len() == values.len()
                            && values
                                .iter()
                                .all(|s| (*min_length..=*max_length).contains(&s.chars().count()))
                    })
            }
            Self::Integer { minimum, maximum } => minimum <= maximum,
            Self::Number { minimum, maximum } => {
                minimum.is_finite() && maximum.is_finite() && minimum <= maximum
            }
            Self::Boolean {} => true,
        }
    }

    /// Returns the first failing schema path, without copying untrusted values into diagnostics.
    pub fn check(&self, value: &Value) -> Result<(), String> {
        self.visit(value, "$")
    }

    fn visit(&self, value: &Value, path: &str) -> Result<(), String> {
        let ok = match self {
            Self::Object {
                properties,
                required,
                ..
            } => {
                let obj = value.as_object().ok_or_else(|| path.to_owned())?;
                for key in required {
                    if !obj.contains_key(key) {
                        return Err(format!("{path}.{key}"));
                    }
                }
                for (key, val) in obj {
                    let schema = properties.get(key).ok_or_else(|| path.to_owned())?;
                    schema.visit(val, &format!("{path}.{key}"))?;
                }
                true
            }
            Self::Array {
                items,
                min_items,
                max_items,
            } => {
                let array = value.as_array().ok_or_else(|| path.to_owned())?;
                if !(*min_items..=*max_items).contains(&array.len()) {
                    return Err(path.to_owned());
                }
                for (i, item) in array.iter().enumerate() {
                    items.visit(item, &format!("{path}[{i}]"))?;
                }
                true
            }
            Self::String {
                min_length,
                max_length,
                choices,
            } => value.as_str().is_some_and(|s| {
                (*min_length..=*max_length).contains(&s.chars().count())
                    && choices
                        .as_ref()
                        .is_none_or(|values| values.iter().any(|v| v == s))
            }),
            Self::Integer { minimum, maximum } => value
                .as_i64()
                .is_some_and(|v| (*minimum..=*maximum).contains(&v)),
            Self::Number { minimum, maximum } => value
                .as_f64()
                .is_some_and(|v| (*minimum..=*maximum).contains(&v)),
            Self::Boolean {} => value.is_boolean(),
        };
        if ok { Ok(()) } else { Err(path.to_owned()) }
    }
}
