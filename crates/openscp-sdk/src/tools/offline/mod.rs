//! Provider-neutral SDK bindings. All public identities are independent of MCP.
use super::{
    ToolCall, ToolContext, ToolError, ToolOutput, ToolRegistry, ToolSchema, object, read,
    register_region_reader, sdk_tools, string, word,
};
use crate::{ResourceId, package::Package, save::Save};
use ToolSchema::{Array, Boolean, Integer, Number};
use serde_json::{Value, json};
use std::sync::Arc;
mod analysis;
mod archives;
mod builds;
pub use builds::{BuildBindings, CoastalSources};
mod maps;
mod resources;
mod saves;

type Answer = Result<Value, ToolError>;
type Registry = Result<(), ToolError>;

/// Trusted, immutable inputs supplied by the host. No path resolution occurs in a tool.
/// A package supplies the map and the TGI namespace. Additional packages are only
/// used as ordered model sources for offline city reconstruction.
#[derive(Default)]
pub struct OfflineInputs {
    pub package: Option<Arc<Package>>,
    pub sources: Vec<Package>,
    pub asset: Option<Vec<u8>>,
    pub save: Option<Save>,
    pub scmod: Option<Vec<u8>>,
    pub hdpack: Option<Vec<u8>>,
}

/// Register stateless tools plus the readers supported by a single host scope.
/// This grants no authority. Callers still grant individual read tools per request.
pub fn sdk_tools_for(scope: &str, inputs: OfflineInputs) -> Result<ToolRegistry, ToolError> {
    registry(scope, inputs, None)
}

/// Register the optional artifact pipeline alongside the same offline readers.
/// Building and publishing require separate grants for this exact scope and revision.
pub fn sdk_tools_with_builds(
    scope: &str,
    inputs: OfflineInputs,
    builds: BuildBindings,
) -> Result<ToolRegistry, ToolError> {
    registry(scope, inputs, Some(builds))
}

fn registry(
    scope: &str,
    inputs: OfflineInputs,
    builds: Option<BuildBindings>,
) -> Result<ToolRegistry, ToolError> {
    if !ToolCall::valid_context(scope, None) {
        return Err(ToolError::InvalidMessage);
    }
    let mut tools = sdk_tools()?;
    if let Some(package) = inputs.package.clone() {
        let owner = scope.to_owned();
        register_region_reader(&mut tools, move |scope, _| {
            (scope == owner).then(|| package.clone())
        })?;
    }
    let bound = Bound {
        owner: scope.into(),
        inputs: Arc::new(inputs),
    };
    resources::register(&mut tools, &bound)?;
    maps::bind(&mut tools, &bound)?;
    saves::bind(&mut tools, &bound)?;
    archives::bind(&mut tools, &bound)?;
    if let Some(config) = builds {
        builds::bind(&mut tools, bound, config)?;
    }
    Ok(tools)
}

pub(super) fn register(registry: &mut ToolRegistry) -> Registry {
    analysis::register(registry)?;
    maps::register(registry)?;
    saves::register(registry)?;
    archives::register(registry)
}

fn add(
    t: &mut ToolRegistry,
    id: &str,
    zh: &str,
    en: &str,
    input: ToolSchema,
    output: ToolSchema,
    run: impl Fn(&ToolContext<'_>, &Value) -> Answer + Send + Sync + 'static,
) -> Registry {
    let spec = read(&format!("openscp.{id}"), zh, en, input, output);
    t.register(spec, move |ctx: &ToolContext<'_>, call: &ToolCall| {
        run(ctx, &call.arguments).map(ToolOutput::new)
    })
}

#[derive(Clone)]
struct Bound {
    owner: String,
    inputs: Arc<OfflineInputs>,
}
impl Bound {
    #[allow(clippy::too_many_arguments)]
    fn add(
        &self,
        t: &mut ToolRegistry,
        id: &str,
        zh: &str,
        en: &str,
        input: ToolSchema,
        output: ToolSchema,
        run: impl Fn(&ToolContext<'_>, &OfflineInputs, &Value) -> Answer + Send + Sync + 'static,
    ) -> Registry {
        let bound = self.clone();
        add(t, id, zh, en, input, output, move |ctx, args| {
            if ctx.scope() != bound.owner {
                return Err(ToolError::Unauthorized);
            }
            run(ctx, &bound.inputs, args)
        })
    }
}

fn fail(reason: &str) -> ToolError {
    ToolError::Failed {
        reason: reason.to_owned(),
    }
}
fn int(minimum: i64, maximum: i64) -> ToolSchema {
    Integer { minimum, maximum }
}
fn size() -> ToolSchema {
    int(0, i64::MAX)
}
fn num() -> ToolSchema {
    Number {
        minimum: -1e15,
        maximum: 1e15,
    }
}
fn boolean() -> ToolSchema {
    Boolean {}
}
fn array(items: ToolSchema, min_items: usize, max_items: usize) -> ToolSchema {
    Array {
        items: Box::new(items),
        min_items,
        max_items,
    }
}
fn list(items: ToolSchema, max: usize) -> ToolSchema {
    array(items, 0, max)
}
fn choice(values: &[&str]) -> ToolSchema {
    ToolSchema::String {
        min_length: 1,
        max_length: 64,
        choices: Some(values.iter().map(|v| v.to_string()).collect()),
    }
}
fn optional(mut s: ToolSchema, keys: &[&str]) -> ToolSchema {
    if let ToolSchema::Object {
        ref mut required, ..
    } = s
    {
        required.retain(|k| !keys.contains(&k.as_str()));
    }
    s
}
fn str_at<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().expect("validated string")
}
fn uint(v: &Value, k: &str) -> u32 {
    v[k].as_u64().expect("validated unsigned word") as u32
}
fn point<const N: usize>(v: &Value) -> [f32; N] {
    std::array::from_fn(|i| v[i].as_f64().expect("validated coordinate") as f32)
}
fn hex(id: ResourceId) -> String {
    format!("{:08X}:{:08X}:{:08X}", id.type_id, id.group, id.instance)
}
fn tgi(text: &str) -> Result<ResourceId, ToolError> {
    let bad = || fail("resource.invalid_tgi");
    let mut words = text.split(':').map(|s| {
        if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        u32::from_str_radix(s, 16).map_err(|_| bad())
    });
    let id = ResourceId {
        type_id: words.next().ok_or_else(bad)??,
        group: words.next().ok_or_else(bad)??,
        instance: words.next().ok_or_else(bad)??,
    };
    if words.next().is_some() {
        return Err(bad());
    }
    Ok(id)
}

const PAGE: usize = 64;
fn page<const N: usize>(fields: [(&str, ToolSchema); N]) -> ToolSchema {
    let mut s = object(fields);
    if let ToolSchema::Object {
        ref mut properties, ..
    } = s
    {
        properties.insert("offset".into(), word());
    }
    s
}
fn paged(row: ToolSchema) -> ToolSchema {
    object([
        ("total", size()),
        ("offset", word()),
        ("rows", list(row, PAGE)),
    ])
}
fn paginate(args: &Value, count: usize, rows: impl Iterator<Item = Value>) -> Value {
    let offset = args["offset"].as_u64().unwrap_or(0) as usize;
    json!({"total":count,"offset":offset,"rows":rows.skip(offset).take(PAGE).collect::<Vec<_>>()})
}
fn limited(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}
