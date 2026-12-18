//! Compile installation dependencies alongside the native asset, before archiving.
use super::*;
use std::collections::BTreeMap;
pub(super) fn append(
    root: &Path,
    game: Option<&Path>,
    spec: &mut Value,
    sources: &mut BTreeMap<String, PathBuf>,
) -> Result<(), CommandError> {
    let needed = spec["runtime"]["requires"].as_array().is_some_and(|r| {
        r.iter().any(|v| {
            matches!(
                v["id"].as_str(),
                Some(
                    "org.openscp.native-8k" | "org.openscp.map-runtime" | "org.openscp.panel-runtime" | "org.openscp.map-ui"
                )
            )
        })
    });
    if !needed {
        return Ok(());
    }
    let game = game.ok_or_else(|| error("game_directory_required_to_build_runtime"))?;
    let staging = crate::mod_flow::safe_path(root, ".build/runtime").map_err(error)?;
    fs::create_dir_all(&staging).map_err(error)?;
    let native: Vec<Value> = sources
        .iter()
        .filter(|(p, _)| p.starts_with("payload/packages/"))
        .map(|(_, p)| json!({"source":p}))
        .collect();
    // Native map packaging only needs data/UI compilation. Never inspect the host EXE.
    let mut ui = openscp_sdk::distribution::install::map_ui::prepare(
        &native, spec["extensions"].get(super::map_ui::EXTENSION), game, &staging,
    ).map_err(error)?;
    openscp_sdk::distribution::install::panel::prepare(&native, game, &staging, &mut ui).map_err(error)?;
    if spec["runtime"]["requires"].as_array().is_some_and(|items| items.iter().any(|r| r["id"] == "org.openscp.panel-runtime")) {
        annex_popup::prepare(&native, game, &staging, &mut ui).map_err(error)?;
    }
    let mut bundle = json!({"version":1,"runtime":null,"ui":ui});
    for (id, name) in [
        (
            "org.openscp.panel-runtime",
            "openscp-panel-runtime-v1.package",
        ),
        ("org.openscp.map-ui", "000_LauncherTweak.package"),
        ("org.openscp.map-ui", "openscp-panel-runtime-v1.package"),
    ] {
        let required = spec["runtime"]["requires"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == id);
        if required
            && !bundle["ui"]
                .as_array()
                .is_some_and(|rows| rows.iter().any(|r| r["name"] == name))
        {
            let source = game.join(name);
            let bytes = fs::read(&source).map_err(error)?;
            let candidate = staging.join(name);
            fs::write(&candidate, &bytes).map_err(error)?;
            if bundle["ui"].is_null() {
                bundle["ui"] = json!([]);
            }
            bundle["ui"].as_array_mut().unwrap().push(
                json!({"name":name,"candidate":candidate,"sha256":crate::mod_flow::digest(&bytes)}),
            );
        }
    }
    // Convert local build paths to verified archive members; never publish author paths.
    let mut entries = vec![];
    if !bundle["runtime"].is_null() {
        for key in ["candidate", "baselineCandidate"] {
            let source = PathBuf::from(
                bundle["runtime"][key]
                    .as_str()
                    .ok_or_else(|| error("runtime_candidate_missing"))?,
            );
            let path = format!(
                "payload/runtime/{}",
                source.file_name().unwrap().to_string_lossy()
            );
            entries.push((path.clone(), source));
            bundle["runtime"][key] = json!(path);
        }
        for key in [
            "executable",
            "baseline",
            "sourceSha256",
            "seedSource",
            "changed",
        ] {
            bundle["runtime"].as_object_mut().unwrap().remove(key);
        }
    }
    for row in bundle["ui"].as_array_mut().into_iter().flatten() {
        let source = PathBuf::from(
            row["candidate"]
                .as_str()
                .ok_or_else(|| error("runtime_candidate_missing"))?,
        );
        let path = format!("payload/runtime/{}", row["name"].as_str().unwrap());
        entries.push((path.clone(), source));
        row["candidate"] = json!(path);
        row["baseSha256"] = row["previousSha256"].clone();
        for key in ["directory", "previousSha256"] {
            row.as_object_mut().unwrap().remove(key);
        }
    }
    for (path, source) in entries {
        let bytes = fs::read(&source).map_err(error)?;
        spec["files"].as_array_mut().unwrap().push(json!({"path":path,"sha256":scmod::Sha256Digest::of(&bytes),"size":bytes.len(),"kind":"opaque","role":"bundled-runtime","target":"none"}));
        sources.insert(path, source);
    }
    spec["runtime"]["requires"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"org.openscp.bundled-runtime","version":">=1.1.0 <2.0.0"}));
    spec["extensions"]["org.openscp.bundled-runtime"] = bundle;
    Ok(())
}

#[path = "annex_popup.rs"]
mod annex_popup;
