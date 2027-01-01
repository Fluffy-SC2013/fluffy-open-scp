use super::*;
use crate::{
    argscript, display, extensions,
    protocol::websocket::{Direction, Message},
    replay,
};
use std::{collections::HashSet, time::Duration};

pub(super) fn register(t: &mut ToolRegistry) -> Registry {
    add(
        t,
        "visual.building40-slot",
        "查询已确认 Building40 材质六个槽位的用途。",
        "Look up the role of a slot in a verified Building40 material.",
        object([("slot", int(0, 5))]),
        object([("role", string(48))]),
        |_, a| Ok(json!({"role":format!("{:?}",crate::visual::building40(uint(a,"slot") as u8))})),
    )?;
    add(
        t,
        "properties.semantic",
        "根据资源组号推断 PROP 分类，实际属性可能覆盖此分类。",
        "Classify a PROP group without inferring file-specific semantic overrides.",
        object([("group", word())]),
        object([("en", string(128)), ("zh", string(128))]),
        |_, a| {
            let kind = crate::properties::property_semantic_by_group(uint(a, "group"));
            Ok(json!({"en":kind.label_en(),"zh":kind.label_zh()}))
        },
    )?;
    add(
        t,
        "resource.instance-lod",
        "按平方距离和原生策略判断实例细节级别，255 表示隐藏。",
        "Classify instances by native squared distance thresholds. 255 means hidden.",
        object([
            ("eye", array(num(), 3, 3)),
            ("cullSq", num()),
            ("lodSq", num()),
            ("cutsSq", list(num(), 4)),
            ("levels", int(1, 4)),
            ("positions", array(array(num(), 3, 3), 1, 256)),
        ]),
        object([("levels", list(word(), 256))]),
        |_, a| {
            let cuts = a["cutsSq"].as_array().unwrap();
            let policy = crate::resource::instance_lod::Policy {
                eye: point(&a["eye"]),
                cull_sq: a["cullSq"].as_f64().unwrap() as f32,
                lod_sq: a["lodSq"].as_f64().unwrap() as f32,
                cuts_sq: std::array::from_fn(|i| {
                    cuts.get(i).and_then(Value::as_f64).unwrap_or(0.) as f32
                }),
                splits: cuts.len() as u32,
                levels: uint(a, "levels"),
            };
            let points = a["positions"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| {
                    let [x, y, z] = point(v);
                    [x, y, z, 1.]
                })
                .collect::<Vec<_>>();
            let mut levels = vec![0; points.len()];
            if !policy.classify(&points, &mut levels) {
                return Err(fail("resource.invalid_lod"));
            }
            Ok(json!({"levels":levels}))
        },
    )?;
    add(
        t,
        "argscript.symbol",
        "计算 ArgScript 符号的原生标识符。",
        "Compute the native ArgScript symbol ID.",
        object([("name", string(512))]),
        object([("id", word()), ("hex", string(8))]),
        |_, a| {
            let id = argscript::er2::symbol_id(str_at(a, "name"));
            Ok(json!({"id":id,"hex":format!("{id:08X}")}))
        },
    )?;
    add(
        t,
        "argscript.split",
        "按原生语法拆分参数，返回 UTF-8 字节位置。",
        "Split ArgScript arguments with UTF-8 byte spans.",
        object([("line", string(4096))]),
        list_schema(),
        |_, a| {
            let tokens = argscript::split_arguments(str_at(a, "line"))
                .map_err(|_| fail("argscript.invalid_arguments"))?;
            if tokens.len() > 256 {
                return Err(ToolError::LimitExceeded);
            }
            Ok(
                json!({"tokens":tokens.iter().map(|arg|json!({"kind":format!("{:?}",arg.kind),"value":arg.value,
                "start":arg.span.start,"end":arg.span.end})).collect::<Vec<_>>() }),
            )
        },
    )?;
    add(
        t,
        "argscript.analyze",
        "分析独立 ER2 规则、未解析引用与诊断。禁止外部包含。",
        "Analyze standalone ER2 rules and unresolved references without loading includes.",
        object([("source", string(16384))]),
        object([
            ("valid", boolean()),
            ("errorLine", size()),
            ("processedLines", size()),
            ("ruleCount", size()),
            ("rules", list(string(128), 128)),
            ("unresolvedRules", list(string(128), 128)),
            ("unresolvedVariables", list(string(128), 128)),
            ("suppressed", size()),
        ]),
        |_, a| {
            let source = str_at(a, "source");
            let result = argscript::Parser::default().analyze(
                std::path::Path::new("input.er2"),
                source,
                &|_| Err(std::io::ErrorKind::PermissionDenied.into()),
            );
            let (program, report) = match result {
                Ok(v) => v,
                Err(e) => {
                    return Ok(
                        json!({"valid":false,"errorLine":e.site.line,"processedLines":0,"ruleCount":0,
                    "rules":[],"unresolvedRules":[],"unresolvedVariables":[],"suppressed":0}),
                    );
                }
            };
            let missing = program.unresolved_rules(&HashSet::new());
            Ok(
                json!({"valid":true,"errorLine":0,"processedLines":report.processed_lines,"ruleCount":program.rules.len(),
               "rules":program.rules.iter().take(128).map(|r|limited(&r.name.name,128)).collect::<Vec<_>>(),
               "unresolvedRules":missing.iter().take(128).map(|(_,s)|limited(&s.name,128)).collect::<Vec<_>>(),
               "unresolvedVariables":program.unresolved_variables().iter().take(128).map(|s|limited(s,128)).collect::<Vec<_>>(),
               "suppressed":report.suppressed.len()}),
            )
        },
    )?;
    add(
        t,
        "extensions.inspect-manifest",
        "验证扩展清单并列出命令，不执行扩展。",
        "Validate an extension manifest and list commands without executing them.",
        page([("manifest", string(65536))]),
        object([
            ("id", string(255)),
            ("version", string(512)),
            ("commands", paged(string(64))),
        ]),
        |_, a| {
            let m = extensions::Manifest::parse(str_at(a, "manifest").as_bytes())
                .map_err(|e| fail(e.code()))?;
            Ok(
                json!({"id":m.id,"version":m.version.to_string(),"commands":paginate(a,m.commands.len(),m.commands.iter().map(|c|json!(c.id)))}),
            )
        },
    )?;
    add(
        t,
        "extensions.validate-tool",
        "验证 LLM 工具描述和参数，不注册或调用。",
        "Validate an LLM tool specification and arguments without registration or execution.",
        object([("spec", string(65536)), ("arguments", string(65536))]),
        object([("name", string(64)), ("effect", string(16))]),
        |_, a| {
            let spec = extensions::ToolSpec::parse(str_at(a, "spec").as_bytes())?;
            ToolCall::from_arguments(
                &spec,
                "check",
                "validation",
                None,
                str_at(a, "arguments").as_bytes(),
            )?;
            Ok(json!({"name":spec.wire_name(),"effect":spec.effect}))
        },
    )?;
    add(
        t,
        "extensions.inspect-result",
        "检查扩展任务回执结构，只统计产物与诊断。",
        "Validate an extension task receipt and count declared artifacts and diagnostics.",
        object([("result", string(65536))]),
        object([("artifacts", size()), ("diagnostics", size())]),
        |_, a| {
            let receipt = extensions::TaskResult::parse(str_at(a, "result").as_bytes())
                .map_err(|e| fail(e.code()))?;
            Ok(json!({"artifacts":receipt.artifacts.len(),"diagnostics":receipt.diagnostics.len()}))
        },
    )?;
    add(
        t,
        "display.analyze",
        "分析给定显示器的刷新率和多显卡组合。",
        "Inspect supplied monitor refresh fractions and adapter topology.",
        object([(
            "outputs",
            array(
                object([
                    ("adapter", word()),
                    ("numerator", int(1, u32::MAX.into())),
                    ("denominator", int(1, u32::MAX.into())),
                ]),
                1,
                32,
            ),
        )]),
        object([
            ("multipleAdapters", boolean()),
            ("mixedRefresh", boolean()),
            ("hz", list(num(), 32)),
        ]),
        |_, a| {
            let outputs = a["outputs"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(i, v)| display::Output {
                    source: format!("out-{i}"),
                    adapter: uint(v, "adapter").into(),
                    target: i as u32,
                    desktop: None,
                    signal: None,
                    refresh: Some([uint(v, "numerator"), uint(v, "denominator")]),
                })
                .collect();
            let state = display::Snapshot::new(outputs, None, true, false);
            Ok(
                json!({"multipleAdapters":state.multiple_adapters(),"mixedRefresh":state.mixed_refresh(),
                "hz":state.outputs().iter().map(|o|o.hz()).collect::<Vec<_>>()}),
            )
        },
    )?;
    let frame = || {
        object([
            ("direction", choice(&["client", "server"])),
            ("bytes", array(int(0, 255), 2, 16384)),
        ])
    };
    let message = || {
        object([
            ("id", int(0, 65535)),
            ("kind", string(32)),
            ("length", size()),
        ])
    };
    add(
        t,
        "protocol.inspect-frame",
        "离线解码给定 WebSocket 帧的类型，不返回消息正文。",
        "Classify a supplied offline WebSocket frame without exposing its payload.",
        frame(),
        message(),
        |_, a| {
            let bytes = decode_bytes(a)?;
            let m = crate::protocol::websocket::decode(&bytes, direction(a), 16384)
                .map_err(|e| fail(e.code()))?;
            Ok(summary(m, bytes.len()))
        },
    )?;
    add(
        t,
        "replay.inspect",
        "离线检查 WebSocket 消息时序和帧格式。",
        "Validate the order and format of an offline WebSocket transcript.",
        object([(
            "records",
            array(object([("millis", word()), ("frame", frame())]), 1, 128),
        )]),
        object([("messages", list(message(), 128))]),
        |_, a| {
            let records = a["records"].as_array().unwrap();
            let buffers = records
                .iter()
                .map(|r| decode_bytes(&r["frame"]))
                .collect::<Result<Vec<_>, _>>()?;
            let stream = records
                .iter()
                .zip(&buffers)
                .map(|(r, bytes)| replay::Record {
                    at: Duration::from_millis(uint(r, "millis").into()),
                    from: direction(&r["frame"]),
                    bytes,
                });
            let mut messages = Vec::new();
            replay::play(
                stream,
                replay::Limits {
                    messages: 128,
                    total_bytes: 131072,
                    message_bytes: 16384,
                },
                |_, r, m| messages.push(summary(m, r.bytes.len())),
            )
            .map_err(|e| fail(e.code()))?;
            Ok(json!({"messages":messages}))
        },
    )
}
fn list_schema() -> ToolSchema {
    object([(
        "tokens",
        list(
            object([
                ("kind", string(32)),
                ("value", string(4096)),
                ("start", size()),
                ("end", size()),
            ]),
            256,
        ),
    )])
}
fn decode_bytes(frame: &Value) -> Result<Vec<u8>, ToolError> {
    serde_json::from_value(frame["bytes"].clone()).map_err(|_| fail("protocol.invalid_bytes"))
}
fn direction(v: &Value) -> Direction {
    if v["direction"] == "client" {
        Direction::ClientToServer
    } else {
        Direction::ServerToClient
    }
}
fn summary(m: Message<'_>, len: usize) -> Value {
    let kind = match m {
        Message::Subscribe { .. } => "subscribe",
        Message::Unsubscribe { .. } => "unsubscribe",
        Message::SubscribeReply { .. } => "subscribeReply",
        Message::UnsubscribeReply { .. } => "unsubscribeReply",
        Message::ServerDelta { .. } => "serverDelta",
        Message::BoxUpdate { .. } => "boxUpdate",
        Message::UiSend(_) => "uiSend",
        Message::UiReceive(_) => "uiReceive",
        Message::Unknown { .. } => "unknown",
    };
    json!({"id":m.id(),"kind":kind,"length":len})
}
