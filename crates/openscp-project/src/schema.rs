#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub schema: String,
    pub kind: String,
    pub position: [f64; 2],
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Schema {
    pub schema_version: u32,
    pub id: String,
    pub kind: String,
    pub config: Value,
}
