//! Optional local tool bindings. Only registered and explicitly granted operations are callable.
//! Existing CLI supervision remains available under its original path.
use crate::extensions::{Text, ToolCall, ToolEffect, ToolError, ToolOutput, ToolSchema, ToolSpec};
use ToolSchema::*;
pub use openscp_extension_host::*;
use serde_json::json;

#[cfg(feature = "llm-offline")]
#[path = "tools/offline/mod.rs"]
mod offline;
#[cfg(feature = "llm-offline")]
pub use offline::{
    BuildBindings, CoastalSources, OfflineInputs, sdk_tools_for, sdk_tools_with_builds,
};

fn object<const N: usize>(fields: [(&str, ToolSchema); N]) -> ToolSchema {
    Object {
        required: fields.iter().map(|(k, _)| k.to_string()).collect(),
        properties: fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        additional_properties: false,
    }
}

fn read(
    id: &str,
    zh: &str,
    en: &str,
    input_schema: ToolSchema,
    output_schema: ToolSchema,
) -> ToolSpec {
    tool_spec(id, ToolEffect::Read, zh, en, input_schema, output_schema)
}

fn tool_spec(
    id: &str,
    effect: ToolEffect,
    zh: &str,
    en: &str,
    input_schema: ToolSchema,
    output_schema: ToolSchema,
) -> ToolSpec {
    ToolSpec {
        id: id.into(),
        major: 1,
        effect,
        description: Text::Localized(
            [("zh-CN".into(), zh.into()), ("en-US".into(), en.into())].into(),
        ),
        input_schema,
        output_schema,
    }
}

#[cfg(any(feature = "package", feature = "map"))]
fn word() -> ToolSchema {
    Integer {
        minimum: 0,
        maximum: u32::MAX.into(),
    }
}

fn string(max_length: usize) -> ToolSchema {
    String {
        min_length: 0,
        max_length,
        choices: None,
    }
}

/// Construct a fresh, ungranted registry. No workspace, filesystem or network access.
pub fn sdk_tools() -> Result<ToolRegistry, ToolError> {
    let mut tools = ToolRegistry::default();
    tools.register(
        read(
            "openscp.format.probe",
            "识别文件头格式，不校验完整文件。",
            "Identify a signature from prefix bytes without validating the whole file.",
            object([(
                "prefix",
                Array {
                    items: Box::new(Integer {
                        minimum: 0,
                        maximum: 255,
                    }),
                    min_items: 1,
                    max_items: 64,
                },
            )]),
            object([("format", string(32))]),
        ),
        |_: &ToolContext<'_>, call: &ToolCall| {
            let prefix: Vec<u8> = serde_json::from_value(call.arguments["prefix"].clone())
                .map_err(|_| ToolError::InvalidInput {
                    path: "$.prefix".into(),
                })?;
            let format = crate::format::probe(&prefix).map_err(|_| ToolError::Failed {
                reason: "format.invalid_input".into(),
            })?;
            Ok(ToolOutput::new(json!({"format": format!("{format:?}")})))
        },
    )?;
    #[cfg(feature = "package")]
    tools.register(
        read(
            "openscp.resource.identity",
            "校验资源的类型、组和实例编号，返回十六进制 TGI。",
            "Validate resource identifiers and return the hexadecimal TGI.",
            object([("type", word()), ("group", word()), ("instance", word())]),
            object([("tgi", string(26))]),
        ),
        |_: &ToolContext<'_>, call: &ToolCall| {
            let [t, g, i] = ["type", "group", "instance"]
                .map(|k| call.arguments[k].as_u64().expect("validated unsigned word"));
            let id = crate::resource::checked_id(t as u32, g as u32, i).map_err(|e| {
                ToolError::Failed {
                    reason: e.code().into(),
                }
            })?;
            Ok(ToolOutput::new(
                json!({"tgi":format!("{:08X}:{:08X}:{:08X}", id.type_id, id.group, id.instance)}),
            ))
        },
    )?;
    #[cfg(feature = "map")]
    register_routes(&mut tools)?;
    #[cfg(feature = "llm-offline")]
    offline::register(&mut tools)?;
    Ok(tools)
}

#[cfg(feature = "map")]
fn route_input() -> ToolSchema {
    let xyz = Array {
        items: Box::new(Number {
            minimum: -1e6,
            maximum: 1e6,
        }),
        min_items: 3,
        max_items: 3,
    };
    let route = object([
        ("entryId", word()),
        (
            "vertices",
            Array {
                items: Box::new(xyz),
                min_items: 2,
                max_items: 65536,
            },
        ),
    ]);
    object([
        (
            "routes",
            Array {
                items: Box::new(route),
                min_items: 1,
                max_items: 4096,
            },
        ),
        ("smooth", Boolean {}),
    ])
}

#[cfg(feature = "map")]
fn route_bytes(
    ctx: &ToolContext<'_>,
    arguments: &serde_json::Value,
) -> Result<(usize, Vec<u8>), ToolError> {
    use crate::map::transport::{Route, Tangents, decode_paths, encode};
    let routes: Vec<Route> = serde_json::from_value(arguments["routes"].clone()).map_err(|_| {
        ToolError::InvalidInput {
            path: "$.routes".into(),
        }
    })?;
    let mode = if arguments["smooth"] == true {
        Tangents::Smooth
    } else {
        Tangents::Chord
    };
    let bytes = encode(&routes, mode).map_err(|e| ToolError::Failed {
        reason: e.to_string(),
    })?;
    ctx.checkpoint()?;
    if decode_paths(&bytes).ok().as_ref() != Some(&routes) {
        return Err(ToolError::Failed {
            reason: "map.routes.readback".into(),
        });
    }
    Ok((routes.len(), bytes))
}

#[cfg(feature = "map")]
fn register_routes(tools: &mut ToolRegistry) -> Result<(), ToolError> {
    tools.register(
        read(
            "openscp.map.validate-routes",
            "离线校验地图交通路径的编码和回读。每个顶点按 X、Y、Z 排列，单位为米。",
            "Check offline transport encoding and readback. Supply XYZ vertices in metres.",
            route_input(),
            object([("routeCount", word()), ("encodedBytes", word())]),
        ),
        |ctx: &ToolContext<'_>, call: &ToolCall| {
            let (count, bytes) = route_bytes(ctx, &call.arguments)?;
            Ok(ToolOutput::new(
                json!({"routeCount":count, "encodedBytes":bytes.len()}),
            ))
        },
    )
}

/// Supply previously opened packages by authorized scope and revision. Never interpret a model string as a path.
#[cfg(all(feature = "map", feature = "properties"))]
pub fn register_region_reader(
    tools: &mut ToolRegistry,
    resolve: impl Fn(&str, Option<&str>) -> Option<std::sync::Arc<crate::map::native::Package>>
    + Send
    + Sync
    + 'static,
) -> Result<(), ToolError> {
    let region = object([
        ("group", word()),
        ("numericId", string(64)),
        ("plotCount", word()),
    ]);
    tools.register(
        read(
            "openscp.map.list-regions",
            "列出已授权地图包的地区和城市地块数量。",
            "List regions and city plot counts in the authorized map package.",
            object([]),
            object([(
                "regions",
                Array {
                    items: Box::new(region),
                    min_items: 0,
                    max_items: 1024,
                },
            )]),
        ),
        move |ctx: &ToolContext<'_>, _: &ToolCall| {
            let package = resolve(ctx.scope(), ctx.revision()).ok_or(ToolError::Unauthorized)?;
            let mut regions = crate::map::native::list_regions(&package);
            if regions.len() > 1024 {
                return Err(ToolError::LimitExceeded);
            }
            regions.sort_by_key(|r| r.group);
            let rows: Vec<_> = regions
                .into_iter()
                .map(|r| {
                    json!({
                        "group": r.group, "numericId": r.numeric_id, "plotCount": r.plot_count
                    })
                })
                .collect();
            Ok(ToolOutput::new(json!({"regions": rows})))
        },
    )
}
