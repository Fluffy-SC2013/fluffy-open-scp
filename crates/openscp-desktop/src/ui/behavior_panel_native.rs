//! Native panel document and state requests. The game and SCRUI declarations
//! are read from the selected installation and are never bundled in the editor.
use super::{Value, array, json};
use std::{collections::HashMap, path::PathBuf, sync::Arc};

#[path = "behavior_panel_bindings.rs"]
mod bindings;
#[cfg(windows)]
#[path = "behavior_panel_webview.rs"]
mod engine;

macro_rules! panel_src {
    ($name:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../src/pages/studio/components/asset/panel-editor/",
            $name
        ))
    };
}
const DOCUMENT: &str = panel_src!("previewDocument.ts");
const MESSAGES: &str = include_str!("../../../../src/lib/panel-messages.json");
const RECIPES: &str = include_str!("../../../../src/lib/panel-native-service-items.json");
const SCRIPT_FILES: [&str; 7] = [
    panel_src!("native/tower-operations.js"),
    panel_src!("native/runtime.js"),
    panel_src!("native/component-queries.js"),
    panel_src!("native/container-shoppers.js"),
    panel_src!("native/container-tourists.js"),
    panel_src!("native/fixture.js"),
    panel_src!("native/preview.js"),
];

// The game may ship just one locale, or put translated tables in a different
// language folder. SCRUI uses the locale both for looking up those tables and
// for choosing custom labels. Keep its locale logical and remap the lookup only.
pub(super) fn localize_resources(lib: &mut Value) {
    let mapping = &lib["nativeLocales"];
    let en = mapping["en-US"].as_str();
    let zh = mapping["zh-CN"].as_str();
    let (Some(english), Some(chinese)) = (en.or(zh), zh.or(en)) else {
        return;
    };
    let lookup = json!({"en-us": english, "zh-cn": chinese});
    lib["singleLocale"] = match (en, zh) {
        (None, Some(_)) => json!("zh-CN"),
        (Some(_), None) => json!("en-US"),
        _ => Value::Null,
    };
    lib["tableLocales"] = lookup;
}

pub(super) struct Document {
    pub html: String,
    pub assets: Vec<PathBuf>,
}
fn append_script(out: &mut String, script: &str) {
    out.push_str("<script>");
    out.push_str(
        &script
            .replace("</script", "<\\/script")
            .replace("</SCRIPT", "<\\/SCRIPT"),
    );
    out.push_str("</script>");
}
fn template(start: &str) -> Result<String, String> {
    let body = DOCUMENT
        .split_once(start)
        .and_then(|(_, v)| v.split_once("\x60;"))
        .ok_or("PANEL_NATIVE_DOCUMENT_SHAPE")?
        .0;
    Ok(body.replace("\\\\", "\\"))
}
fn script_json(data: &Value) -> String {
    data.to_string().replace('<', "\\u003c")
}
impl Document {
    pub fn from_library(lib: &Value) -> Result<Self, String> {
        let mut rows = vec![];
        let mut assets = vec![];
        for (i, row) in array(&lib["resources"]).iter().enumerate() {
            let mut entry = row.clone();
            let path = entry
                .as_object_mut()
                .and_then(|o| o.remove("path"))
                .ok_or("PANEL_ASSET_PATH")?;
            assets.push(PathBuf::from(path.as_str().ok_or("PANEL_ASSET_PATH")?));
            entry["url"] = json!(format!("/res/{i}"));
            rows.push(entry);
        }
        // Register the same local table under both lookup codes when it is the
        // only translation installed. Neither game files nor dependency paths change.
        if let Some(lookup) = lib["tableLocales"].as_object() {
            rows = rows
                .into_iter()
                .flat_map(|row| {
                    if row["locale"].as_str().is_none_or(str::is_empty) {
                        return vec![row];
                    }
                    lookup
                        .iter()
                        .filter(|(_, physical)| **physical == row["locale"])
                        .map(|(code, _)| {
                            let mut entry = row.clone();
                            entry["locale"] = json!(code);
                            entry
                        })
                        .collect()
                })
                .collect();
        }
        let transport = template("const transport=\x60")?.replace(
            "\x24{JSON.stringify(rows).replaceAll('<','\\u003c')}",
            &script_json(&Value::Array(rows)),
        );
        if transport.contains("\x24{JSON.") {
            return Err("PANEL_NATIVE_DOCUMENT_SHAPE".into());
        }
        let mut html = String::from(
            r#"<!doctype html><html><head><meta charset="utf-8"><style id="game-css"></style><style>:root{color-scheme:dark}html,body{margin:0;background:transparent;overflow:hidden}#host{position:absolute;left:24px;top:24px;width:600px;height:1800px}#caption,#notes{display:none}#host img[data-panel-original-source$="/rlvr-Zot_Header.png"]{display:none}</style></head><body><div id="caption"></div><div id="host"></div><pre id="notes"></pre>"#,
        );
        append_script(&mut html, &transport);
        // CSS uses the last resource of the same stem, irrespective of group.
        let mut css = String::from("document.getElementById('game-css').textContent=");
        css.push_str(&script_json(&lib["css"]));
        css.push_str(
            r#".replace(/url\((['"]?)([^)'"\s]+)\1\)/g,(_,quote,url)=>{
            const stem=String(url).split('/').at(-1).replace(/\.[^.]*$/,'');let h=2166136261;
            for(const c of stem.toLowerCase())h=(Math.imul(h,16777619)^c.charCodeAt(0))>>>0;
            const match=panelResources.findLast(r=>r.instance===h);
            return match?'url("'+match.url+'")':'url('+quote+url+quote+')';
        });"#,
        );
        append_script(&mut html, &css);
        append_script(&mut html, lib["scruiScript"].as_str().ok_or("PANEL_SCRUI")?);
        append_script(
            &mut html,
            &bindings::game(lib["gameScript"].as_str().ok_or("PANEL_GAME_SCRIPT")?)?,
        );
        if let (Some(js), Some(constants)) = (
            lib["serviceScript"].as_str(),
            lib["serviceConstants"].as_str(),
        ) {
            append_script(&mut html, &bindings::services(js, constants)?);
        }
        append_script(
            &mut html,
            &format!(
                "window.OpenSCPPanelComponents={};window.OpenSCPPanelMessages={MESSAGES};",
                script_json(&lib["components"])
            ),
        );
        for js in SCRIPT_FILES {
            append_script(&mut html, js);
        }
        append_script(&mut html, "scrui.PostGameCommand=function(){};");
        append_script(&mut html, &template("const receive=\x60")?);
        html.push_str("</body></html>");
        Ok(Self { html, assets })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Request {
    pub schema: Value,
    pub hover: bool,
    pub title: String,
    pub locale: &'static str,
    pub closed: bool,
    pub stage: usize,
    pub annexes: bool,
    pub controlnet: bool,
}
fn hash(s: &str) -> u32 {
    s.to_ascii_lowercase().bytes().fold(2166136261u32, |h, b| {
        h.wrapping_mul(16777619) ^ u32::from(b)
    })
}
impl Request {
    pub fn resolve(&self, lib: &Value) -> Result<(Value, HashMap<u32, String>), String> {
        let recipes: Value = serde_json::from_str(RECIPES).map_err(|e| e.to_string())?;
        let catalog = array(&lib["components"]);
        let mut names = json!({});
        let mut slots = HashMap::new();
        let mut native = json!({});
        let mut fusion = false;
        let mut groups = Vec::new();
        for (k, mode) in [("hover", "base"), ("click", "extended")] {
            let active = (k == "hover") == self.hover;
            let mut items = vec![];
            for value in array(&self.schema[k]) {
                let key = value.as_str().unwrap_or_default();
                let entry = catalog
                    .iter()
                    .find(|c| c["id"] == key)
                    .ok_or_else(|| format!("PANEL_COMPONENT_UNKNOWN:{key}"))?;
                groups.push(entry["group"].as_str().unwrap_or(""));
                fusion |= active && key.starts_with("fusion-");
                if key == "fusion-controlnet" && !self.controlnet {
                    continue;
                }
                items.push((key, entry["feedback"] == true));
            }
            let reactor = items.iter().find(|(k, _)| k.starts_with("fusion-"));
            let academy = items.iter().find(|(k, _)| k.starts_with("controlnet-"));
            let mut ids = vec![];
            let mut add = |key: &str, name: &str| {
                let id = hash(name);
                names[id.to_string()] = json!(name);
                ids.push(id);
                if active && !key.is_empty() {
                    slots.insert(id, key.to_string());
                }
            };
            if let Some((key, _)) = reactor.or(academy) {
                let owner = if items.iter().any(|(key, _)| *key == "feedback") {
                    "feedback"
                } else {
                    *key
                };
                add(
                    owner,
                    if reactor.is_some() {
                        "kFusionReactorFeedback"
                    } else {
                        "kARFTextFeedback"
                    },
                );
            }
            for &(key, feedback) in &items {
                if key == "feedback" && (reactor.is_some() || academy.is_some()) {
                    continue;
                }
                if key == "maintenance" && reactor.is_some() {
                    add(key, "kMaintenance_Unconnected")
                } else if let Some(list) = recipes[key].as_array() {
                    for name in list.iter().filter_map(|v| v.as_str()) {
                        add(key, name)
                    }
                } else {
                    let suffix = if !feedback {
                        ""
                    } else if self.schema["missingFeedback"] == "hide" {
                        "_hide"
                    } else {
                        "_native"
                    };
                    add(key, &format!("OpenSCPPanel_{key}{suffix}"));
                }
            }
            if items.is_empty() {
                add("", "OpenSCPPanel_empty");
            }
            native[mode] = json!(ids);
        }
        names[hash("OpenSCPPanel_empty").to_string()] = json!("OpenSCPPanel_empty");
        let context = ["residence", "education", "park", "tourism"]
            .into_iter()
            .find(|k| groups.contains(k))
            .unwrap_or("park");
        let mut popup = vec![];
        if self.schema["power"] == true {
            popup.push(hash("kOnOffToggle"))
        }
        if self.annexes {
            popup.push(hash("kEditBuilding"))
        }
        let shell = self.schema["shell"]
            .as_str()
            .unwrap_or_default()
            .split(':')
            .filter_map(|v| u32::from_str_radix(v, 16).ok())
            .collect::<Vec<_>>();
        let [t, g, i] = shell.as_slice() else {
            return Err("PANEL_SHELL_INVALID".into());
        };
        let state = if self.closed {
            "closed"
        } else if fusion {
            ["fusion-ready", "fusion-charging", "fusion-running"][self.stage.min(2)]
        } else {
            "normal"
        };
        let logical = if self.locale == "en-US" {
            "en-us"
        } else {
            "zh-cn"
        };
        let locale = if lib["tableLocales"].is_object() {
            logical
        } else {
            lib["nativeLocales"][self.locale]
                .as_str()
                .unwrap_or(logical)
        };
        let mut panel = json!({"layout":{"type_id":t,"group":g,"instance":i},"key":"panel-preview","names":[self.title],
            "base":native["base"],"extended":native["extended"],"popup":popup,
            "flat":lib["contexts"].get(context).filter(|v|v.is_object()).cloned().unwrap_or_else(||json!({}))});
        if let Some(icon) = lib["contexts"]["park"].get("212579023") {
            panel["icon"] = icon.clone()
        }
        Ok((
            json!({"type":"panel-render","revision":1,"mode":if self.hover{"base"}else{"extended"},
             "options":{"__compose":true,"__panel":panel,"__names":names,"__state":state,"__nativeLocale":locale}}),
            slots,
        ))
    }
}
pub(super) struct Frame {
    pub report: Value,
    pub pixels: Vec<u8>,
    pub slots: HashMap<u32, String>,
}
type Job = (Request, std::sync::mpsc::Sender<Result<Frame, String>>);
#[derive(Clone)]
pub(super) struct Session(std::sync::mpsc::Sender<Job>);
impl Session {
    pub fn start(library: Arc<Value>, root: PathBuf) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        std::thread::spawn(move || {
            #[cfg(windows)]
            let result = Document::from_library(&library)
                .and_then(|doc| engine::serve(&library, doc, &root, &rx));
            #[cfg(not(windows))]
            let result = Err::<(), _>("PANEL_REQUIRES_WEBVIEW2".to_string());
            if let Err(e) = result {
                for (_, done) in rx {
                    let _ = done.send(Err(e.clone()));
                }
            }
        });
        Self(tx)
    }
    pub fn render(&self, req: Request) -> Result<Frame, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.0.send((req, tx)).map_err(|_| "PANEL_ENGINE_STOPPED")?;
        rx.recv_timeout(std::time::Duration::from_secs(60))
            .map_err(|_| "PANEL_ENGINE_TIMEOUT")?
    }
}

#[cfg(all(test, windows))]
#[test]
#[ignore = "generate side-by-side inputs using behavior_panel_reference.cjs and studio_panel_native_sources"]
fn studio_panel_vue_script_and_image_parity() {
    use std::fs;
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/studio-panel-parity-20261230");
    let lib = Arc::new(
        serde_json::from_slice::<Value>(&fs::read(dir.join("library.json")).unwrap()).unwrap(),
    );
    let cases =
        serde_json::from_slice::<Vec<Value>>(&fs::read(dir.join("cases.json")).unwrap()).unwrap();
    let game = bindings::game(lib["gameScript"].as_str().unwrap()).unwrap();
    let services = bindings::services(
        lib["serviceScript"].as_str().unwrap(),
        lib["serviceConstants"].as_str().unwrap(),
    )
    .unwrap();
    for (name, actual) in [("game", game), ("service", services)] {
        fs::write(dir.join(format!("native-{name}.js")), &actual).unwrap();
        let expected = fs::read_to_string(dir.join(format!("original-{name}.js"))).unwrap();
        assert!(
            actual == expected,
            "{name} script AST output differs ({} vs {})",
            actual.len(),
            expected.len()
        );
    }
    let original = Document {
        html: fs::read_to_string(dir.join("original.html")).unwrap(),
        assets: array(&lib["resources"])
            .iter()
            .map(|v| PathBuf::from(v["path"].as_str().unwrap()))
            .collect(),
    };
    let (tx, rx) = std::sync::mpsc::channel::<Job>();
    let source = lib.clone();
    let profile = dir.join("original-profile");
    std::thread::spawn(move || engine::serve(&source, original, &profile, &rx).unwrap());
    let oracle = Session(tx);
    let gpui = Session::start(lib.clone(), dir.join("private-profile"));
    let mut mismatch = vec![];
    for (i, case) in cases.iter().enumerate() {
        let req = Request {
            schema: case["schema"].clone(),
            title: case["title"].as_str().unwrap().into(),
            hover: case["mode"] == "hover",
            locale: if case["locale"] == "zh-CN" {
                "zh-CN"
            } else {
                "en-US"
            },
            closed: case["closed"] == true,
            annexes: case["hasAnnexes"] == true,
            controlnet: case["requiresControlNet"] == true,
            stage: match case["stage"].as_str() {
                Some("charging") => 1,
                Some("running") => 2,
                _ => 0,
            },
        };
        let (payload, _) = req.resolve(&lib).unwrap();
        fn as_js_number(v: &mut Value) {
            // JavaScript Number has no JSON integer/decimal distinction.
            match v {
                Value::Number(n) => *v = serde_json::json!(n.as_f64().unwrap()),
                Value::Array(a) => a.iter_mut().for_each(as_js_number),
                Value::Object(o) => o.values_mut().for_each(as_js_number),
                _ => {}
            }
        }
        let (mut actual, mut expected) = (payload.clone(), case["oracle"].clone());
        as_js_number(&mut actual);
        as_js_number(&mut expected);
        if actual != expected {
            fs::write(dir.join("request-native.json"), payload.to_string()).unwrap();
            fs::write(dir.join("request-vue.json"), case["oracle"].to_string()).unwrap();
            panic!("request differs at {i}")
        }
        let (a, b) = std::thread::scope(|scope| {
            let before = scope.spawn(|| oracle.render(req.clone()));
            let after = gpui.render(req.clone());
            (before.join().unwrap().unwrap(), after.unwrap())
        });
        for (name, frame) in [("vue", &a), ("gpui", &b)] {
            fs::write(
                dir.join(format!("{name}-{i}.json")),
                frame.report.to_string(),
            )
            .unwrap();
            fs::write(dir.join(format!("{name}-{i}.png")), &frame.pixels).unwrap();
        }
        let exact = a.report == b.report && a.pixels == b.pixels;
        eprintln!(
            "panel {i}: report={} pixels={} {:?}",
            a.report == b.report,
            a.pixels == b.pixels,
            b.report["dimensions"]
        );
        if !exact {
            mismatch.push(i);
        }
    }
    assert!(mismatch.is_empty(), "mismatches: {mismatch:?}");
}
