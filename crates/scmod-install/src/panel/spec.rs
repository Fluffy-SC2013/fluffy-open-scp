use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Component {
    pub id: String,
    pub native: String,
    pub group: String,
    #[serde(default)]
    pub feedback: bool,
    #[serde(default)]
    pub counter: bool,
    #[serde(
        default,
        rename = "singleUnit",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub single_unit: bool,
    #[serde(
        default,
        rename = "reasonList",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub reason_list: bool,
    #[serde(
        default,
        rename = "towerOperations",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub tower_operations: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metric: Option<Metric>,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Metric {
    pub current: String,
    pub previous: String,
}
pub fn components() -> Vec<Component> {
    serde_json::from_str(include_str!("../../resources/panel/panel-components.json"))
        .expect("panel component contract")
}
