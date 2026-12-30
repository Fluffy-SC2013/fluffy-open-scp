//! Port of diagnostics.ts, captureQuality.ts and deltaEnvelope.ts.
//! The native parser only decodes tagged values and complete retail v4 envelopes.
use super::{Locale, Value as V, json, msg};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    io::Write,
    path::Path,
};
pub const SOURCES: &[&str] = &[
    "all",
    "resource",
    "ui",
    "simulation",
    "engine",
    "marker",
    "unknown",
];
pub const CATEGORIES: &[&str] = &[
    "all",
    "resource-consumption",
    "resource-production",
    "resource-flow",
    "rule-execution",
    "condition-check",
    "resource-source",
    "ui-event",
    "ui-call",
    "engine",
    "marker",
    "unknown",
];
pub fn string(v: &V) -> String {
    v.as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| v.to_string())
}
pub fn text<'a>(v: &'a V, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_default()
}
pub fn decode(v: &V, depth: u8) -> V {
    if depth > 20 {
        return json!({"unavailable":"depth"});
    }
    if v["truncated"] == true || v["type"] == "unavailable" {
        return v.clone();
    }
    if let Some(items) = v["items"].as_array() {
        return V::Array(items.iter().map(|v| decode(v, depth + 1)).collect());
    }
    if let Some(items) = v["properties"].as_array() {
        return V::Object(
            items
                .iter()
                .map(|p| (string(&p["name"]), decode(&p["value"], depth + 1)))
                .collect(),
        );
    }
    v.get("value")
        .or_else(|| v.get("text"))
        .unwrap_or(v)
        .clone()
}
fn tgi(v: &V) -> Option<V> {
    let mut parts = Vec::new();
    for k in ["type", "group", "instance"] {
        let part = if let Some(n) = v[k].as_u64() {
            u32::try_from(n).ok()?
        } else {
            let s = v[k].as_str()?;
            let s = s
                .strip_prefix("0x")
                .or_else(|| s.strip_prefix("0X"))
                .unwrap_or(s);
            if s.len() > 8 || !s.bytes().all(|x| x.is_ascii_hexdigit()) {
                return None;
            }
            u32::from_str_radix(s, 16).ok()?
        };
        parts.push(format!("{part:08X}"));
    }
    Some(V::String(parts.join(":")))
}
fn copy(from: &V, fields: &str) -> V {
    V::Object(
        fields
            .split_ascii_whitespace()
            .filter_map(|k| from.get(k).map(|v| (k.to_owned(), v.clone())))
            .collect(),
    )
}
fn put(to: &mut V, key: &str, v: Option<V>) {
    if let Some(v) = v {
        to[key] = v;
    }
}
fn normalize(r: &V) -> (&'static str, String, V) {
    let channel = text(r, "channel");
    let phase = text(r, "phase");
    let mut stage = if !phase.is_empty() {
        phase
    } else if !channel.is_empty() {
        channel
    } else {
        "unknown"
    }
    .to_owned();
    let mut source = "unknown";
    let mut f = json!({});
    let v1 = r["schema"] == 1;
    match channel {
        "resource.provenance" if v1 => {
            source = "resource";
            stage = format!("rule-resource-{phase}");
            f = copy(
                r,
                "requestId provenance success materialize record resource",
            );
            put(&mut f, "abstractResourceTgi", tgi(&r["key"]));
            put(&mut f, "recordTgi", tgi(&r["recordKey"]));
            put(&mut f, "path", r["database"].get("path").cloned());
        }
        _ if matches!(
            phase,
            "directory"
                | "scan"
                | "open"
                | "admission"
                | "register"
                | "find"
                | "findRecord"
                | "record"
        ) =>
        {
            source = "resource";
            if phase == "record" {
                stage = if r["materialize"] == true {
                    "materialize"
                } else {
                    "probe"
                }
                .into();
            }
            f = copy(r, "priority result register manager");
            put(&mut f, "tgi", tgi(&r["key"]));
            put(
                &mut f,
                "path",
                r["database"]
                    .get("path")
                    .filter(|v| !v.is_null())
                    .or_else(|| r.get("path"))
                    .cloned(),
            );
        }
        "simulation.condition" if v1 && phase == "global-eligibility" => {
            source = "simulation";
            f = copy(r, "game simTicks ruleId ruleIndex readErrors");
            f["eligibility"] = copy(
                r,
                "nativeAllowed diagnosis operations control countCapture resourceCount minApply configuredMaxApply finalApplyCount",
            );
        }
        "simulation.effect"
            if v1
                && matches!(
                    phase,
                    "global-resource-update" | "unit-local-resource-update"
                ) =>
        {
            source = "simulation";
            f = copy(
                r,
                "game simTicks ruleId ruleIndex applyCount nativeSuccess unitSlot unitPointer unitStamp resourceOwner readErrors",
            );
            put(&mut f, "resourceEffects", r.get("operations").cloned());
        }
        "simulation.rule"
            if v1 && phase == "log-entry" && matches!(text(r, "scope"), "global" | "unit") =>
        {
            source = "simulation";
            stage = format!("{}-rule-log-entry", text(r, "scope"));
            f = copy(
                r,
                "scope simTicks stateIndex unitSlot unitStamp applyCount maxApply maxPossibleMapApply selectedUnits ruleDefinition readErrors",
            );
            let m = &r["mapping"];
            for key in [
                "ruleIndex",
                "ruleSetIndex",
                "ruleWithinSet",
                "baseRuleWithinSet",
            ] {
                put(&mut f, key, m.get(key).cloned());
            }
            put(&mut f, "ruleId", m.get("ruleIdHex").cloned());
            put(&mut f, "abstractResourceTgi", tgi(&m["resourceKey"]));
        }
        "delta.envelope" if r["format"] == "retail-sldelta-v4" => {
            source = "simulation";
            stage = "delta-envelope".into();
            f = copy(
                r,
                "deltaId simTicks kind offset size payloadBytes idRegressed previousDeltaId",
            );
            f["payloadDecoded"] = json!(false);
        }
        _ if channel.starts_with("engine.") => {
            source = "engine";
            f = copy(r, "sink");
            let h = &r["helper"];
            put(&mut f, "level", h.get("level").cloned());
            put(&mut f, "group", h.get("group").map(|v| decode(v, 0)));
            put(
                &mut f,
                "message",
                r.get("text")
                    .filter(|v| !v.is_null())
                    .or_else(|| r.get("format"))
                    .map(|v| decode(v, 0)),
            );
        }
        "host.marker" => {
            source = "marker";
            f = copy(r, "message");
        }
        "invoke" | "result" | "event" | "console" => {
            source = "ui";
            f = copy(r, "name binding success");
            put(&mut f, "request", r.get("requestName").cloned());
            match channel {
                "invoke" => put(
                    &mut f,
                    "arguments",
                    r.get("arguments").map(|a| {
                        a.as_array()
                            .map(|arr| V::Array(arr.iter().map(|v| decode(v, 0)).collect()))
                            .unwrap_or_else(|| a.clone())
                    }),
                ),
                "result" => put(&mut f, "result", r.get("result").map(|v| decode(v, 0))),
                "console" => put(&mut f, "message", r.get("message").map(|v| decode(v, 0))),
                _ => {
                    put(&mut f, "eventID", r.get("eventID").cloned());
                    let event = r.get("event").map(|v| decode(v, 0));
                    if matches!(r["eventID"].as_u64(), Some(199450092 | 248287250)) {
                        source = "simulation";
                        stage = if r["eventID"] == 199450092 {
                            "unit-ui-event"
                        } else {
                            "global-ui-event"
                        }
                        .into();
                        if let Some(payload) = event.as_ref().and_then(|v| v.get(1)) {
                            for (field, k) in [
                                ("unit", "unitRef"),
                                ("unitEventID", "eventID"),
                                ("position", "eventPosition"),
                            ] {
                                put(&mut f, field, payload.get(k).cloned());
                            }
                        }
                    }
                    put(&mut f, "event", event);
                }
            }
        }
        _ => {}
    }
    (source, stage, f)
}
fn semantic(raw: &V, source: &str) -> &'static str {
    match text(raw, "channel") {
        "simulation.effect" => {
            let has = |k: &str| {
                raw["operations"].as_array().is_some_and(|ops| {
                    ops.iter().any(|op| {
                        op[k]
                            .as_f64()
                            .or_else(|| text(op, k).parse().ok())
                            .is_some_and(|x| x > 0.)
                    })
                })
            };
            match (has("input"), has("output")) {
                (true, false) => "resource-consumption",
                (false, true) => "resource-production",
                _ => "resource-flow",
            }
        }
        "simulation.condition" => "condition-check",
        "simulation.rule" => "rule-execution",
        "resource.provenance" => "resource-source",
        c if c == "engine" || c.starts_with("engine.") => "engine",
        "host.marker" => "marker",
        "event" if source == "simulation" => "rule-execution",
        "event" => "ui-event",
        "invoke" | "result" | "console" => "ui-call",
        _ => "unknown",
    }
}
#[derive(Clone)]
pub struct Evidence {
    pub raw: V,
    pub source: &'static str,
    pub stage: String,
    pub category: &'static str,
    pub fields: V,
    pub pair: Option<usize>,
    pub issue: Option<&'static str>,
    pub changes: Vec<String>,
}
impl Evidence {
    fn new(raw: V) -> Self {
        let (source, stage, fields) = normalize(&raw);
        Self {
            category: semantic(&raw, source),
            source,
            stage,
            raw,
            fields,
            pair: None,
            issue: None,
            changes: vec![],
        }
    }
}
fn changes(a: Option<&V>, b: Option<&V>, path: String, depth: u8, out: &mut Vec<String>) {
    if a == b {
        return;
    }
    if depth < 12
        && let (Some(a), Some(b)) = (a, b)
    {
        if let (Some(x), Some(y)) = (a.as_object(), b.as_object()) {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                changes(x.get(k), y.get(k), format!("{path}.{k}"), depth + 1, out);
            }
            return;
        }
        if let (Some(x), Some(y)) = (a.as_array(), b.as_array()) {
            for k in 0..x.len().max(y.len()) {
                changes(x.get(k), y.get(k), format!("{path}.{k}"), depth + 1, out);
            }
            return;
        }
    }
    out.push(path);
}
fn signature(v: &V, key: &str) -> String {
    json!([v["binding"], v["page"], v["name"], v["requestName"], v[key]]).to_string()
}
pub fn analyze(raw: Vec<V>) -> Vec<Evidence> {
    let mut rows: Vec<_> = raw.into_iter().map(Evidence::new).collect();
    let mut invokes = HashMap::<String, Vec<usize>>::new();
    let mut replies = HashMap::<String, usize>::new();
    for (i, row) in rows.iter_mut().enumerate() {
        let r = &row.raw;
        if r["channel"] == "invoke" && r["sequence"].is_number() {
            invokes.entry(signature(r, "sequence")).or_default().push(i);
            row.issue = Some("unpaired");
        } else if r["channel"] == "result" {
            *replies.entry(signature(r, "callSequence")).or_default() += 1;
        }
    }
    let mut previous = HashMap::<String, usize>::new();
    for i in 0..rows.len() {
        if rows[i].raw["channel"] != "result" {
            continue;
        }
        let key = signature(&rows[i].raw, "callSequence");
        let Some(calls) = invokes.get(&key) else {
            rows[i].issue = Some("unpaired");
            continue;
        };
        if calls.len() != 1 || replies[&key] != 1 {
            rows[i].issue = Some("ambiguous");
            continue;
        }
        let call = calls[0];
        rows[call].issue = None;
        rows[call].pair = Some(i);
        rows[i].pair = Some(call);
        if rows[i].raw["success"] == true {
            let c = &rows[call];
            let r = &c.raw;
            let key =
                json!([r["binding"], r["page"], r["name"], c.fields["arguments"]]).to_string();
            if let Some(prev) = previous.insert(key, i) {
                let mut fields = Vec::new();
                changes(
                    rows[prev].fields.get("result"),
                    rows[i].fields.get("result"),
                    "$".into(),
                    0,
                    &mut fields,
                );
                rows[i].changes = fields;
            }
        }
    }
    rows
}
#[derive(Clone, Default)]
pub struct Session {
    pub name: String,
    pub rows: Vec<Evidence>,
    pub invalid: Vec<usize>,
    pub status: Option<V>,
}
impl Session {
    pub fn parse(input: &str, name: String) -> Self {
        let mut s = Self {
            name,
            ..Default::default()
        };
        let mut rows = vec![];
        let mut header = false;
        for (i, line) in input.trim_start_matches('\u{feff}').lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<V>(line) {
                Ok(mut v) if v["channel"] == "openscp.session" && v["version"] == 1 => {
                    if header || !rows.is_empty() {
                        s.invalid.push(i + 1);
                        continue;
                    }
                    header = true;
                    if v["captureStatus"].is_object() {
                        s.status = Some(v["captureStatus"].take())
                    }
                }
                Ok(v) if v.is_object() => rows.push(v),
                _ => s.invalid.push(i + 1),
            }
        }
        s.rows = analyze(rows);
        s
    }
    pub fn from_file(file: &Path, l: Locale) -> Result<Self, String> {
        let fail = || msg(l, "d.failed").to_owned();
        if file.metadata().map_err(|_| fail())?.len() > 256 * 1024 * 1024 {
            return Err(msg(l, "d.limit").into());
        }
        let name = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let bytes = std::fs::read(file).map_err(|_| fail())?;
        if name.to_lowercase().ends_with(".mfs") {
            return Self::delta(&bytes, name, l);
        }
        Ok(Self::parse(&String::from_utf8_lossy(&bytes), name))
    }
    pub fn delta(bytes: &[u8], name: String, l: Locale) -> Result<Self, String> {
        let invalid =
            |offset: usize| msg(l, "d.deltaInvalid").replace("{offset}", &offset.to_string());
        let u32_at =
            |offset: usize| u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap());
        if bytes.len() < 4 {
            return Err(invalid(0));
        }
        if bytes[0..4] != [4, 0, 0, 0] {
            let header = bytes[..4]
                .iter()
                .map(|v| format!("{v:02x}"))
                .collect::<Vec<_>>()
                .join(" ");
            return Err(msg(l, "d.deltaVersion").replace("{header}", &header));
        }
        let hash = format!("{:x}", Sha256::digest(bytes));
        let mut offset = 4;
        let mut previous: Option<u64> = None;
        let mut rows = Vec::new();
        while offset < bytes.len() {
            if bytes.len() - offset < 24 || u32_at(offset) != 0xff020300 {
                return Err(invalid(offset));
            }
            let size = u32_at(offset + 4) as usize;
            if size < 24 || size > bytes.len() - offset {
                return Err(invalid(offset));
            }
            let id = u64::from_be_bytes(bytes[offset + 8..offset + 16].try_into().unwrap());
            let mut v = json!({"channel":"delta.envelope","format":"retail-sldelta-v4","provenance":{"file":name,"sha256":hash},"offset":offset,"size":size,"deltaId":id.to_string(),"idRegressed":previous.is_some_and(|p|p>id),"simTicks":u32_at(offset+16),"kind":u32_at(offset+20),"payloadBytes":size-24,"payloadDecoded":false});
            if let Some(prev) = previous {
                v["previousDeltaId"] = json!(prev.to_string())
            }
            previous = Some(id);
            offset += size;
            rows.push(Evidence::new(v));
        }
        Ok(Self {
            name,
            rows,
            ..Default::default()
        })
    }
    pub fn filtered(&self, source: usize, category: usize, q: &str) -> Vec<usize> {
        let q = q.trim().to_lowercase();
        let paths: HashSet<_> = self
            .rows
            .iter()
            .filter(|r| r.source == "resource" && text(&r.fields, "tgi").to_lowercase() == q)
            .filter_map(|r| r.fields["path"].as_str())
            .collect();
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                (source == 0 || r.source == SOURCES[source])
                    && (category == 0 || r.category == CATEGORIES[category])
                    && (q.is_empty()
                        || r.fields.to_string().to_lowercase().contains(&q)
                        || (r.source == "resource"
                            && r.fields["tgi"].is_null()
                            && r.fields["path"].as_str().is_some_and(|s| paths.contains(s))))
            })
            .map(|(i, _)| i)
            .collect()
    }
    pub fn mark(&mut self, message: &str) {
        if message.trim().is_empty() {
            return;
        }
        let mut v = json!({"channel":"host.marker","time":chrono::Utc::now().timestamp_millis(),"message":message.trim().chars().take(2048).collect::<String>()});
        put(
            &mut v,
            "afterSequence",
            self.rows
                .last()
                .and_then(|r| r.raw.get("sequence"))
                .cloned(),
        );
        self.rows.push(Evidence::new(v))
    }
    pub fn write(&self, mut w: impl Write) -> std::io::Result<()> {
        if let Some(status) = &self.status {
            writeln!(
                w,
                "{}",
                json!({"channel":"openscp.session","version":1,"captureStatus":status})
            )?;
        }
        for row in &self.rows {
            serde_json::to_writer(&mut w, &row.raw)?;
            w.write_all(b"\n")?;
        }
        w.flush()
    }
}
pub fn status(file: &Path, l: Locale) -> Result<V, String> {
    if file.metadata().is_ok_and(|m| m.len() <= 4 * 1024 * 1024)
        && let Ok(bytes) = std::fs::read(file)
        && let Ok(v) = serde_json::from_slice::<V>(&bytes)
        && v.is_object()
    {
        return Ok(v);
    }
    Err(msg(l, "d.statusFailed").into())
}
pub fn count(v: &V) -> Option<u64> {
    v.as_u64().filter(|x| *x <= 9007199254740991)
}
pub fn counters(status: &V) -> [Option<u64>; 6] {
    let s = &status["summary"];
    [
        count(&status["records"]).or_else(|| count(&s["total"])),
        count(&status["dropped"]).or_else(|| count(&s["dropped"])),
        count(&status["decodeErrors"]),
        count(&s["errors"]).or_else(|| status["agentErrors"].as_array().map(|v| v.len() as u64)),
        status["errors"].as_array().map(|v| v.len() as u64),
        count(&s["incompleteRequests"]),
    ]
}
