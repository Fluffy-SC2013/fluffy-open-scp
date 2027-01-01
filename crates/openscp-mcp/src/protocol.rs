//! JSON-RPC translation only. Tool identities, schemas, grants and execution live in the SDK.
use crate::config::Host;
use openscp_sdk::{
    extension_host::ToolContext,
    extensions::{ToolEffect, ToolError, ToolOutput},
};
use serde_json::{Value, json};

const MODERN: &str = "2026-07-28";
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT: &str = "io.modelcontextprotocol/clientCapabilities";
const INFO: &str = "io.modelcontextprotocol/serverInfo";

#[derive(Clone, Copy)]
pub enum Mode {
    Text,
    Structured,
    Modern,
}

#[derive(Default)]
pub struct Session {
    // Only pre-2026 clients use a connection handshake.
    negotiated: Option<Mode>,
    initialized: bool,
}

pub enum Action {
    Ignore,
    Cancel(Value),
    Reply(Value),
    Call {
        id: Value,
        mode: Mode,
        name: String,
        arguments: Value,
    },
}

pub fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn invalid(id: &Value) -> Action {
    Action::Reply(error(id, -32602, "Invalid params"))
}

fn info() -> Value {
    json!({"name":"openscp-mcp","version":env!("CARGO_PKG_VERSION")})
}

fn capabilities() -> Value {
    json!({"tools":{"listChanged":false}})
}

fn result(id: &Value, mode: Mode, mut value: Value) -> Value {
    if matches!(mode, Mode::Modern) {
        value["resultType"] = json!("complete");
        value["_meta"][INFO] = info();
    }
    json!({"jsonrpc":"2.0","id":id,"result":value})
}

fn supported() -> Value {
    json!(std::iter::once(MODERN).chain(LEGACY).collect::<Vec<_>>())
}

fn valid_id(id: &Value) -> bool {
    id.is_i64() || id.is_u64() || id.is_string()
}

impl Session {
    fn initialize(&mut self, id: &Value, params: &Value) -> Action {
        if self.negotiated.is_some() {
            return Action::Reply(error(id, -32600, "Already initialized"));
        }
        let Some(version) = params["protocolVersion"].as_str() else {
            return invalid(id);
        };
        if !params["capabilities"].is_object()
            || !params["clientInfo"]["name"].is_string()
            || !params["clientInfo"]["version"].is_string()
        {
            return invalid(id);
        }
        let version = if LEGACY.contains(&version) {
            version
        } else {
            LEGACY[0]
        };
        let mode = if LEGACY[..2].contains(&version) {
            Mode::Structured
        } else {
            Mode::Text
        };
        self.negotiated = Some(mode);
        Action::Reply(result(
            id,
            mode,
            json!({
                "protocolVersion":version, "capabilities":capabilities(), "serverInfo":info()
            }),
        ))
    }

    pub fn handle(&mut self, host: &Host, request: Value) -> Action {
        let id = &request["id"];
        let method = request["method"].as_str();
        let has_id = request.get("id").is_some();
        if request["jsonrpc"] != "2.0"
            || method.is_none()
            || (has_id && !valid_id(id))
            || request.get("result").is_some()
            || request.get("error").is_some()
        {
            return Action::Reply(error(
                if valid_id(id) { id } else { &Value::Null },
                -32600,
                "Invalid Request",
            ));
        }
        let method = method.unwrap();
        let empty = json!({});
        let params = request.get("params").unwrap_or(&empty);
        if !has_id {
            return match method {
                "notifications/initialized" if self.negotiated.is_some() && params.is_object() => {
                    self.initialized = true;
                    Action::Ignore
                }
                "notifications/cancelled" if valid_id(&params["requestId"]) => {
                    Action::Cancel(params["requestId"].clone())
                }
                _ => Action::Ignore,
            };
        }
        if !params.is_object() || params.get("_meta").is_some_and(|v| !v.is_object()) {
            return invalid(id);
        }
        if method == "initialize" {
            return self.initialize(id, params);
        }
        let meta = &params["_meta"];
        let mode = if meta.get(VERSION).is_some()
            || method == "server/discover"
            || meta.get(CLIENT).is_some()
        {
            let Some(version) = meta[VERSION].as_str() else {
                return invalid(id);
            };
            if version != MODERN {
                let mut err = error(id, -32022, "Unsupported protocol version");
                err["error"]["data"] = json!({"requested":version,"supported":supported()});
                return Action::Reply(err);
            }
            if !meta[CLIENT].is_object() {
                return invalid(id);
            }
            Mode::Modern
        } else if method == "ping" {
            Mode::Structured
        } else if let Some(mode) = self.negotiated.filter(|_| self.initialized) {
            mode
        } else {
            return invalid(id);
        };
        let value = match method {
            "ping" => json!({}),
            "server/discover" => {
                json!({"supportedVersions":supported(),"capabilities":capabilities()})
            }
            "tools/list" => {
                if params.get("cursor").is_some() {
                    return invalid(id);
                }
                let Ok(ctx) = host.context() else {
                    return Action::Reply(error(id, -32603, "Tool context unavailable"));
                };
                let tools: Vec<_> = ctx
                    .list()
                    .map(|spec| {
                        let mut tool = spec.descriptor(&host.locale);
                        if matches!(mode, Mode::Text) {
                            tool.as_object_mut().unwrap().remove("outputSchema");
                        } else {
                            tool["annotations"] = json!({
                                "readOnlyHint":spec.effect==ToolEffect::Read,
                                "openWorldHint":false
                            });
                            if spec.effect != ToolEffect::Read {
                                tool["annotations"]["destructiveHint"] = json!(false);
                                tool["_meta"]["openscp.dev/effect"] = json!(spec.effect);
                            }
                        }
                        tool
                    })
                    .collect();
                json!({"tools":tools})
            }
            "tools/call" => {
                let Some(name) = params["name"].as_str() else {
                    return invalid(id);
                };
                let arguments = params.get("arguments").unwrap_or(&empty);
                if !arguments.is_object() || name.is_empty() || params.get("task").is_some() {
                    return invalid(id);
                }
                return Action::Call {
                    id: id.clone(),
                    mode,
                    name: name.into(),
                    arguments: arguments.clone(),
                };
            }
            _ => return Action::Reply(error(id, -32601, "Method not found")),
        };
        Action::Reply(result(id, mode, value))
    }
}

/// A transport ID is opaque and may not be a valid SDK token. The host assigns a separate call ID.
pub fn invoke(
    ctx: &ToolContext<'_>,
    mode: Mode,
    id: &Value,
    serial: u64,
    name: &str,
    arguments: &Value,
) -> Value {
    let bound = ctx.bind(
        name,
        &format!("mcp-{serial}"),
        arguments.to_string().as_bytes(),
    );
    let outcome = match bound {
        Err(ToolError::Unauthorized | ToolError::UnknownTool) => {
            return error(id, -32602, "Unknown tool");
        }
        Err(err) => Err(err),
        Ok(call) => ctx.execute(&call).outcome,
    };
    let body = match outcome {
        Ok(ToolOutput {
            data,
            warnings,
            artifacts,
        }) => {
            let content = if let Some(png) = data["pngBase64"].as_str() {
                json!([{"type":"image","data":png,"mimeType":"image/png"}])
            } else {
                json!([{"type":"text","text":data.to_string()}])
            };
            let mut value = json!({"content":content,"isError":false});
            if !matches!(mode, Mode::Text) {
                value["structuredContent"] = data;
            }
            if !warnings.is_empty() || !artifacts.is_empty() {
                value["_meta"]["openscp.dev/diagnostics"] =
                    json!({"warnings":warnings,"artifacts":artifacts});
            }
            value
        }
        Err(err) => {
            json!({"content":[{"type":"text","text":json!(err).to_string()}],"isError":true})
        }
    };
    result(id, mode, body)
}
