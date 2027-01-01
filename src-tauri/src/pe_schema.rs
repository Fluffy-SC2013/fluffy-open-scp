//! PE schema JSON 引擎（低代码资产管线 v1，docs/design/lowcode-asset-pipeline.md）：
//! 把 Property Editor 的当前状态（session + 前端编辑层覆盖）规范化为
//! `openscp.lot-asset/1` schema JSON。
//!
//! 架构：编辑态由前端持有（transform/字段覆盖、图层可见性），schema 格式由
//! 本模块持有（单一真源）——前端提交当前 session DTO + 编辑覆盖，引擎产出
//! 规范化 JSON（hex TGI、版本字段、字段序即文档序）。未来写回器（.package
//! 打包）消费同一 JSON，解析引擎按 version 分发。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// TGI → 十六进制字符串对象（文档 §3：域内惯例，解析器同时接受十进制）。
fn tgi_hex(tgi: &TgiInput) -> Value {
    json!({
        "typeId": format!("0x{:08X}", tgi.type_id),
        "group": format!("0x{:08X}", tgi.group),
        "instance": format!("0x{:08X}", tgi.instance),
    })
}

fn opt_tgi_hex(tgi: &Option<TgiInput>) -> Value {
    tgi.as_ref().map(tgi_hex).unwrap_or(Value::Null)
}

fn f32_array(values: &[serde_json::Value]) -> Vec<f64> {
    values.iter().filter_map(|v| v.as_f64()).collect()
}

/// 前端 `Tgi`（十进制 u32）镜像。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TgiInput {
    pub type_id: u32,
    pub group: u32,
    pub instance: u32,
}

/// 前端 `LotEditorSession` 的 schema 相关子集（serde 忽略未列字段）。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInput {
    #[serde(default)]
    pub asset_name: Option<String>,
    pub tgi: TgiInput,
    #[serde(default)]
    pub model_lods: Vec<Option<LodRefInput>>,
    #[serde(default)]
    pub lot_size: Option<[f64; 2]>,
    #[serde(default)]
    pub lot_tile_period: Option<[f64; 2]>,
    #[serde(default)]
    pub lot_placement: Option<Vec<f64>>,
    #[serde(default)]
    pub lot_colors: Vec<[f64; 4]>,
    #[serde(default)]
    pub lot_colors_authored: Vec<bool>,
    #[serde(default)]
    pub lot_border_colors: Vec<[f64; 3]>,
    #[serde(default)]
    pub lot_border_widths: Vec<f64>,
    #[serde(default)]
    pub lot_border_pattern_indices: Vec<i64>,
    #[serde(default)]
    pub lot_base_tile: Option<u8>,
    #[serde(default)]
    pub lot_overlay_box_offset: Option<[f64; 2]>,
    #[serde(default)]
    pub lot_model_bbox_center: Option<[f64; 2]>,
    #[serde(default)]
    pub units: Vec<UnitInput>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LodRefInput {
    pub tgi: TgiInput,
}

/// 前端 `LotUnitDto` 镜像：公共字段 + kind 特有字段整体保留（tagged 展开
/// 在 unit_json 里按 kind 映射，未升格字段原样透传）。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitInput {
    pub kind: String,
    #[serde(default)]
    pub index: i64,
    #[serde(default)]
    pub bin: Option<i64>,
    #[serde(default)]
    pub category: Option<i64>,
    #[serde(default)]
    pub transform: Option<TransformInput>,
    /// kind 特有字段整包（light/color/outerRadius/…按 kind 取用）。
    #[serde(flatten)]
    pub extra: Map<String, Value>,
    /// 属性行（hash+typeName+value 字符串）——schema 的 fields 透传源。
    #[serde(default)]
    pub fields: Vec<FieldInput>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransformInput {
    /// WPF Matrix3D 行主序 12 floats。
    #[serde(default)]
    pub matrix: Vec<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldInput {
    pub hash: u32,
    #[serde(default)]
    pub type_name: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
}

/// 前端编辑层覆盖（unitEditLayer）。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitEditInput {
    pub id: String,
    /// 行主序 12 floats（transform 整体替换）。
    #[serde(default)]
    pub matrix: Option<Vec<f64>>,
    /// 属性字段 patch（hash hex 字符串键 → 值），并入 fields。
    #[serde(default)]
    pub fields: Option<BTreeMap<String, Value>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildPeSchemaRequest {
    pub session: SessionInput,
    /// 编辑层：unitId → 覆盖。
    #[serde(default)]
    pub overrides: Vec<UnitEditInput>,
    /// 隐藏的 unit id（编辑器可见性，入 editor 节）。
    #[serde(default)]
    pub hidden_unit_ids: Vec<String>,
    /// 图层可见性（编辑器视图状态）。
    #[serde(default)]
    pub groups: BTreeMap<String, bool>,
    /// 拖拽放置新增的单元（schema units 增量）。
    #[serde(default)]
    pub added_units: Vec<UnitInput>,
    /// 已删除单元的 id（session units 过滤）。
    #[serde(default)]
    pub deleted_unit_ids: Vec<String>,
}

fn unit_id(kind: &str, bin: Option<i64>, category: Option<i64>, index: i64) -> String {
    match kind {
        "prop" => format!("prop:{}:{}", bin.unwrap_or(0), index),
        "decal" => format!("decal:{}:{}", category.unwrap_or(0), index),
        _ => format!("{}:{}", kind, index),
    }
}

/// 生成器名字 id 规范化：只保留 instance，type/group 恒 0（引擎残缺 TGI 约定）。
/// 非对象或 instance 非法时返回 `None`（该锚点视为未命名）。
fn normalize_spawner_key(value: &Value) -> Option<Value> {
    let instance = value
        .get("instance")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .filter(|v| *v != 0)?;
    Some(json!({"typeId": 0, "group": 0, "instance": instance}))
}

/// kind → schema 单元对象（文档 §7 字段映射；fields 透传位含属性行）。
fn unit_json(
    unit: &UnitInput,
    id: &str,
    override_edit: Option<&UnitEditInput>,
    hidden: bool,
) -> Value {
    let mut object = Map::new();
    object.insert("id".into(), json!(id));
    object.insert("kind".into(), json!(unit.kind));
    object.insert("visible".into(), json!(!hidden));
    // 变换：覆盖矩阵优先（行主序 12 floats）
    let matrix = override_edit
        .and_then(|edit| edit.matrix.as_ref())
        .or_else(|| unit.transform.as_ref().map(|t| &t.matrix));
    if let Some(matrix) = matrix {
        object.insert("transform".into(), json!({"matrix": matrix, "flags": 15}));
    }
    // kind 特有字段（tauri.ts LotUnitDto 逐字映射）
    let extra = &unit.extra;
    match unit.kind.as_str() {
        "light" => {
            for key in [
                "lightType",
                "color",
                "outerRadius",
                "innerRadius",
                "diffuse",
                "specular",
                "falloffStart",
                "length",
                "cullDistance",
                "isVolumetric",
                "debugName",
            ] {
                if let Some(value) = extra.get(key) {
                    object.insert(key.to_string(), value.clone());
                }
            }
        }
        "effect" => {
            for key in ["effectId", "externalId"] {
                if let Some(value) = extra.get(key) {
                    object.insert(key.into(), value.clone());
                }
            }
            if let Some(value) = extra.get("enabled") {
                object.insert("enabled".into(), value.clone());
            }
        }
        "decal" => {
            for key in ["category", "scale", "depth", "materialData"] {
                if let Some(value) = extra.get(key) {
                    object.insert(key.to_string(), value.clone());
                }
            }
        }
        "prop" => {
            // modelTgi/modelPackageId = 直挂 RW4 模型的放置单元（schema 扩展位：
            // 既有 resourceId 语义走脚本资源表，直挂模型经构建管线转正）
            // UnitInput consumes bin before serde flattens the remaining fields.
            // The scene compiler reads this property independently of the id.
            if let Some(bin) = unit.bin {
                object.insert("bin".into(), json!(bin));
            }
            for key in [
                "slot",
                "resourceId",
                "scale",
                "modelTgi",
                "modelPackageId",
            ] {
                if let Some(value) = extra.get(key) {
                    object.insert(key.to_string(), value.clone());
                }
            }
        }
        "pathPoint" => {
            for key in ["point", "tangent", "pointIndex"] {
                if let Some(value) = extra.get(key) {
                    object.insert(key.to_string(), value.clone());
                }
            }
        }
        "spawner" => {
            // 生成器锚点 = UnitLocation 命名锚点：只有「名字 id + 局部变换」两个
            // 真实字段（docs/re/spawner-render-and-assembly-20261101.md §1）。
            // 名字 id 在引擎里是「残缺 TGI」——type/group 恒 0，这里规范化输出，
            // 避免写回时把非零 type/group 带进 lot 属性。
            for key in ["id", "count", "countRandom", "agent"] {
                if let Some(value) = extra.get(key) {
                    let target = if key == "id" { "spawnerId" } else { key };
                    let value = if key == "id" {
                        normalize_spawner_key(value)
                    } else {
                        Some(value.clone())
                    };
                    if let Some(value) = value {
                        object.insert(target.to_string(), value);
                    }
                }
            }
        }
        _ => {}
    }
    // fields 透传位：属性行（hash hex → value 字符串原样；写回器按
    // typeName 反编码）+ 编辑层字段 patch 并入（patch 优先）。
    let mut fields = Map::new();
    for field in &unit.fields {
        fields.insert(
            format!("0x{:08X}", field.hash),
            json!(field.value.clone().unwrap_or_default()),
        );
    }
    if let Some(edit) = override_edit {
        if let Some(patch) = &edit.fields {
            for (key, value) in patch {
                fields.insert(key.clone(), value.clone());
            }
        }
    }
    if !fields.is_empty() {
        object.insert("fields".into(), Value::Object(fields));
    }
    Value::Object(object)
}

/// 组装 `openscp.lot-asset/1` schema（docs/design/lowcode-asset-pipeline.md §4）。
pub fn build_schema(request: &BuildPeSchemaRequest) -> String {
    let session = &request.session;
    let mut overrides: BTreeMap<String, &UnitEditInput> = BTreeMap::new();
    for edit in &request.overrides {
        overrides.insert(edit.id.clone(), edit);
    }
    let hidden: std::collections::HashSet<&String> = request.hidden_unit_ids.iter().collect();

    let deleted: std::collections::HashSet<&String> = request.deleted_unit_ids.iter().collect();
    let mut units: Vec<Value> = session
        .units
        .iter()
        .filter(|unit| {
            let id = unit_id(&unit.kind, unit.bin, unit.category, unit.index);
            !deleted.contains(&id)
        })
        .map(|unit| {
            let id = unit_id(&unit.kind, unit.bin, unit.category, unit.index);
            let hidden = hidden.contains(&id);
            unit_json(unit, &id, overrides.get(&id).copied(), hidden)
        })
        .collect();
    for added in &request.added_units {
        let id = unit_id(&added.kind, added.bin, added.category, added.index);
        let hidden = hidden.contains(&id);
        units.push(unit_json(added, &id, overrides.get(&id).copied(), hidden));
    }

    let lods: Vec<Value> = session
        .model_lods
        .iter()
        .enumerate()
        .map(|(index, lod)| {
            json!({
                "lod": index + 1,
                "ref": lod.as_ref().map(|l| json!({
                    "kind": "tgi",
                    "tgi": tgi_hex(&l.tgi),
                })).unwrap_or(Value::Null),
            })
        })
        .collect();

    let mut schema = Map::new();
    schema.insert("$schema".into(), json!("openscp.lot-asset/1"));
    schema.insert("version".into(), json!(1));
    schema.insert(
        "meta".into(),
        json!({
            "name": session.asset_name,
            "source": {"tgi": tgi_hex(&session.tgi)},
        }),
    );
    schema.insert(
        "lot".into(),
        json!({
            "size": session.lot_size,
            "tilePeriod": session.lot_tile_period,
            "placement": session.lot_placement,
            "baseTile": session.lot_base_tile,
            "colors": session.lot_colors.iter().enumerate().map(|(i, rgba)| json!({
                "rgba": rgba,
                "authored": session.lot_colors_authored.get(i).copied().unwrap_or(false),
            })).collect::<Vec<_>>(),
            "borderColors": session.lot_border_colors,
            "borderWidths": session.lot_border_widths,
            "borderPatterns": session.lot_border_pattern_indices,
            "overlayBoxOffset": session.lot_overlay_box_offset,
            "modelBBoxCenter": session.lot_model_bbox_center,
            "mask": {"kind": "source"},
        }),
    );
    schema.insert("model".into(), json!({ "lods": lods }));
    schema.insert("units".into(), json!(units));
    schema.insert(
        "editor".into(),
        json!({
            "groups": request.groups,
            "unitVisibility": request.hidden_unit_ids.iter().map(|id| (id.clone(), json!(false)))
                .collect::<BTreeMap<_, _>>(),
        }),
    );
    // 键序 = 文档序（serde_json 默认 BTreeMap 有序；Map 按插入序保留 feature）
    let value = Value::Object(schema);
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into())
}

/// 引擎命令：前端提交当前 session + 编辑层覆盖，返回规范化 schema JSON。
/// 无状态纯函数（格式引擎）；导出/持久化由前端与未来构建管线负责。
#[cfg_attr(tauri_host, tauri::command)]
pub fn build_pe_schema(
    request: BuildPeSchemaRequest,
) -> Result<PeSchemaResponse, crate::activity::CommandError> {
    use crate::activity::CommandError;
    let schema_json = build_schema(&request);
    Ok(PeSchemaResponse { schema_json })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PeSchemaResponse {
    pub schema_json: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 合成 session → schema 引擎输出结构验证（文档 §4 顶层序 + 单元映射）。
    #[test]
    fn builds_v1_schema_from_session_and_edits() {
        let request: BuildPeSchemaRequest = serde_json::from_value(json!({
            "session": {
                "assetName": "消防局",
                "tgi": {"typeId": 0x00B1B104u32, "group": 1089206272, "instance": 31478123},
                "modelLods": [
                    {"tgi": {"typeId": 792537883, "group": 0, "instance": 0xECEB3C46u64}},
                    null
                ],
                "lotSize": [48, 96],
                "lotTilePeriod": [8, 8],
                "lotColors": [[0.28, 0.2, 0.2, 7]],
                "lotColorsAuthored": [true],
                "lotBorderColors": [],
                "lotBorderWidths": [],
                "lotBorderPatternIndices": [],
                "lotBaseTile": 8,
                "units": [
                    {
                        "kind": "light", "index": 0,
                        "transform": {"matrix": [1,0,0, 0,1,0, 0,0,1, 24,10,48]},
                        "lightType": "Spot",
                        "color": [1, 0.95, 0.85],
                        "outerRadius": 22,
                        "fields": [
                            {"hash": 3716578309u32, "typeName": "Text", "value": "front"}
                        ]
                    },
                    {
                        "kind": "prop", "index": 3, "bin": 1,
                        "slot": 2, "scale": 0.35
                    },
                    {"kind":"spawner", "index":4, "id":{"typeId":1,"group":2,"instance":3}}
                ]
            },
            "overrides": [
                {"id": "light:0", "matrix": [1,0,0, 0,1,0, 0,0,1, 30,12,50],
                 "fields": {"0x0DA76A05": 1.4}}
            ],
            "hiddenUnitIds": ["prop:1:3"],
            "groups": {"decals": false}
        }))
        .expect("request deserialized");

        let schema = build_schema(&request);
        let value: Value = serde_json::from_str(&schema).expect("schema 是合法 JSON");

        assert_eq!(value["$schema"], "openscp.lot-asset/1");
        assert_eq!(value["version"], 1);
        assert_eq!(value["meta"]["name"], "消防局");
        assert_eq!(value["meta"]["source"]["tgi"]["typeId"], "0x00B1B104");
        assert_eq!(value["lot"]["size"], json!([48.0, 96.0]));
        assert_eq!(value["lot"]["colors"][0]["authored"], true);
        // LOD 引用 hex 化 + 缺失级 = null
        assert_eq!(
            value["model"]["lods"][0]["ref"]["tgi"]["instance"],
            "0xECEB3C46"
        );
        assert_eq!(value["model"]["lods"][1]["ref"], Value::Null);
        let units = value["units"].as_array().expect("units");
        assert_eq!(units.len(), 3);
        assert_eq!(units[2]["id"], "spawner:4");
        assert_eq!(units[2]["spawnerId"]["instance"], 3);
        // 覆盖矩阵生效 + 字段 patch 并入 fields
        assert_eq!(units[0]["id"], "light:0");
        assert_eq!(units[0]["transform"]["matrix"][9], 30.0);
        assert_eq!(units[0]["fields"]["0x0DA76A05"], json!(1.4));
        // prop id 规则（bin:index）+ 隐藏态入 visible
        assert_eq!(units[1]["id"], "prop:1:3");
        assert_eq!(units[1]["bin"], 1);
        assert_eq!(units[1]["visible"], false);
        // editor 视图状态
        assert_eq!(value["editor"]["groups"]["decals"], false);
    }

    /// 生成器名字 id 规范化：只保留 instance，type/group 恒 0；instance=0 视为未命名。
    #[test]
    fn normalizes_spawner_name_key_to_instance_only() {
        assert_eq!(
            normalize_spawner_key(&json!({"typeId": 5, "group": 7, "instance": 0x141EED53u32})),
            Some(json!({"typeId": 0, "group": 0, "instance": 0x141EED53u32}))
        );
        assert_eq!(
            normalize_spawner_key(&json!({"typeId": 0, "group": 0, "instance": 0})),
            None
        );
        assert_eq!(normalize_spawner_key(&json!(null)), None);
        assert_eq!(normalize_spawner_key(&json!({"group": 1})), None);
    }

    /// 生成器单元进 schema 时名字 id 已规范化（写回端再做一次防御）。
    #[test]
    fn spawner_unit_json_forces_zero_type_and_group() {
        let request: BuildPeSchemaRequest = serde_json::from_value(json!({
            "session": {
                "assetName": "大学",
                "tgi": {"typeId": 0x00B1B104u32, "group": 1, "instance": 2},
                "modelLods": [],
                "lotColors": [],
                "lotColorsAuthored": [],
                "lotBorderColors": [],
                "lotBorderWidths": [],
                "lotBorderPatternIndices": [],
                "units": [{
                    "kind": "spawner", "index": 0,
                    "transform": {"matrix": [1,0,0, 0,1,0, 0,0,1, 1,2,3]},
                    "id": {"typeId": 9, "group": 9, "instance": 0x141EED53u32}
                }]
            }
        }))
        .expect("request");
        let value: Value = serde_json::from_str(&build_schema(&request)).expect("json");
        assert_eq!(
            value["units"][0]["spawnerId"],
            json!({"typeId": 0, "group": 0, "instance": 0x141EED53u32})
        );
    }
}
