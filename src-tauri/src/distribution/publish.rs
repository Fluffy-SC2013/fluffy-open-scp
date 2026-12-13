use openscp_sdk::distribution::install::native_8k as binding;
use super::*;
use scmod::{ArtifactSource, Limits, Manifest, OperationContext, Sha256Digest};
use std::io::{Read, Write};

struct Source(std::collections::BTreeMap<String, PathBuf>, std::collections::BTreeMap<String, Vec<u8>>);
impl ArtifactSource for Source {
    fn open(&mut self, path: &str) -> scmod::Result<Box<dyn Read + '_>> {
        if let Some(bytes) = self.1.get(path) { return Ok(Box::new(std::io::Cursor::new(bytes))); }
        let input = self
            .0
            .get(path)
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
        Ok(Box::new(fs::File::open(input)?))
    }
}

/// Publication is additive: never rename or re-encode the verified native artifact.
pub(crate) fn finalize(
    root: &Path,
    result: &crate::asset_build_m1::M1BuildResult,
) -> Result<Option<Value>, String> {
    publish(root, result, None).map_err(|e| e.message)
}
pub(crate) fn finalize_for_installation(root: &Path, result: &crate::asset_build_m1::M1BuildResult, game_data: Option<&Path>) -> Result<Option<Value>, String> {
    publish(root, result, game_data).map_err(|e| e.message)
}
fn publish(
    root: &Path,
    result: &crate::asset_build_m1::M1BuildResult,
    game_data: Option<&Path>,
) -> Result<Option<Value>, CommandError> {
    super::cleanup::releases(root)?;
    let (project, _) = read_manifest(root)?;
    if !enabled(&project)? {
        return Ok(None);
    }
    let mut artifacts = artifacts::collect(root, &project, result)?;
    let id = identity(root, &project, true)?.ok_or_else(|| error("missing_distribution_id"))?;
    let kind = artifacts.kind;
    let requirements = if result.requires_panel_runtime {
        if crate::asset_build_m1::panel::manifest::RUNTIME_VERSION != "openscp.panel-runtime/1" {
            return Err(error("unknown_panel_runtime"));
        }
        json!([{"id":"org.openscp.panel-runtime","version":">=1.0.0 <2.0.0"}])
    } else {
        json!([])
    };
    let map_cities = if let Some(input) = &artifacts.package {
        map_runtime::cities(input)?
    } else {
        vec![]
    };
    let mut spec = json!({"format":"openscp.distribution","format_version":1,"id":id,
        "version":publication_version(&project)?,
        "name":{"zh-CN":project["name"].as_str().unwrap_or("OpenSCP"),"en-US":project["name"].as_str().unwrap_or("OpenSCP")},
        "content_kinds":[kind],"runtime":{"game":{"id":"simcity-2013","platforms":["windows-x86"],
            "build_ids":["openscp-local-development"],"required_products":["base"]},"requires":requirements},
        "files":artifacts.files,"save_families":artifacts.families});
    spec["extensions"] = json!({});
    if result.scope == "picture_filter" {
        spec["extensions"]["org.openscp.picture-filters"] = crate::picture_filter::publication(root).map_err(error)?;
    }
    if !map_cities.is_empty() {
        // Dimensions describe package data; they do not prove an executable patch is required.
        spec["extensions"]["org.openscp.map-dimensions"] = json!(map_cities);
    }
    let mut embedded = std::collections::BTreeMap::new();
    if kind == "map" {
        if let Some(ini) = sc_map::native_8k::descriptor(&map_cities).map_err(error)? {
            let input = artifacts.package.as_ref().ok_or_else(|| error("missing_map_package"))?;
            let ledger = result.path.with_file_name("build.json");
            let record: Value = serde_json::from_slice(&fs::read(ledger).map_err(error)?).map_err(error)?;
            let receipt = &record["native8k"];
            if receipt["releaseChecks"] != sc_map::native_8k::release::CONTRACT
                || receipt["mapSha256"] != result.sha256
                || receipt["runtimeSha256"] != sc_map::native_8k::ACCEPTED_RUNTIME_SHA256
                || receipt["contourVariants"] != 16
            {
                return Err(error("mapEditor.invalidExpandedOutput"));
            }
            sc_map::native_8k::release::verify(&fs::read(input).map_err(error)?, map_cities[0].environment).map_err(error)?;
            if !artifacts.files.iter().any(|f| f["target"]=="game-data" && f["naming_policy"]=="content-addressed" && f["sha256"]==result.sha256) {
                return Err(error("mapEditor.runtimeContractInvalid"));
            }
            let dll = binding::DLL;
            let config = binding::CONFIG;
            for (path, bytes) in [(dll, sc_map::native_8k::RUNTIME), (config, ini.as_bytes())] {
                spec["files"].as_array_mut().unwrap().push(json!({
                    "path":path, "sha256":Sha256Digest::of(bytes), "size":bytes.len(),
                    "kind":"opaque", "role":"bundled-runtime", "target":"none"
                }));
                embedded.insert(path.to_owned(), bytes.to_vec());
            }
            spec["extensions"][binding::EXTENSION] =
                binding::declaration(sc_map::native_8k::CONTRACT, map_cities[0].environment);
            // R11 changes the DLL, not the installer ABI. Dawn 1.0 capability
            // checks this range before offering review of the exact new pin.
            spec["runtime"]["requires"].as_array_mut().unwrap()
                .push(json!({"id":binding::EXTENSION,"version":">=1.0.0 <2.0.0"}));
        }
        let input = artifacts
            .package
            .as_ref()
            .ok_or_else(|| error("missing_map_package"))?;
        let package = dbpf::Package::open(&input).map_err(error)?;
        if let Some(cards) = map_ui::publication(&input, &package, root)? {
            if spec["extensions"].get(binding::EXTENSION).is_some() {
                let ratings = sc_map::native_8k::ratings::ratings(&package).map_err(error)?;
                let body = cards["cards"][0]["body"].as_str().ok_or_else(|| error("mapEditor.runtimeUiInvalid"))?;
                if cards["cards"].as_array().map(Vec::len)!=Some(1) || sc_map::native_8k::ratings::rated_card(body,ratings).map_err(error)? != body {
                    return Err(error("mapEditor.runtimeUiInvalid"));
                }
            }
            spec["extensions"][map_ui::EXTENSION] = cards;
            spec["runtime"]["requires"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":map_ui::EXTENSION,"version":map_runtime::VERSION}));
        }
    }
    if spec["extensions"].get(binding::EXTENSION).is_some() && spec["extensions"].get(map_ui::EXTENSION).is_none() {
        return Err(error("mapEditor.runtimeUiRequired"));
    }
    let expanded_checks = spec["extensions"].get(binding::EXTENSION)
        .map(|_| sc_map::native_8k::release::CONTRACT.to_owned());
    let map_host = if kind == "map" {
        game_data.map(crate::game_paths::simcity_data).transpose().map_err(error)?
            .or_else(crate::mod_flow::map_sources::installation)
    } else { None };
    super::bundled::append(root, map_host.as_deref().or(game_data), &mut spec, &mut artifacts.sources)?;
    presentation::append(root, &project, &mut spec, &mut artifacts.sources)?;
    // Local developer exports are not a claim of verified retail build compatibility.
    let manifest: Manifest = serde_json::from_value(spec).map_err(error)?;
    if manifest.extensions.contains_key(binding::EXTENSION) {
        let cities = openscp_sdk::distribution::install::map_runtime::cities(
            artifacts.package.as_deref().ok_or_else(|| error("missing_map_package"))?
        ).map_err(error)?;
        binding::validate(&manifest, &cities).map_err(error)?;
    }
    let folder = crate::mod_flow::safe_path(root, ".build/releases").map_err(error)?;
    fs::create_dir_all(&folder).map_err(error)?;
    let staging = folder.join(format!(".publish-{}.tmp", std::process::id()));
    let target = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&staging)
        .map_err(error)?;
    let outcome = (|| {
        let (mut target, report) = scmod::write(
            target,
            &manifest,
            &mut Source(artifacts.sources, embedded),
            &Limits::default(),
            &OperationContext::default(),
        )
        .map_err(error)?;
        target.flush().map_err(error)?;
        target.sync_all().map_err(error)?;
        drop(target);
        // A correct native DBPF can still ship with an obsolete shared DLL.
        // Check the actual release before replacing latest.json.
        if manifest.extensions.contains_key(binding::EXTENSION) {
            let mut archive = scmod::verify(
                fs::File::open(&staging).map_err(error)?,
                &Limits::default(),
                &OperationContext::default(),
            ).map_err(error)?;
            let mut dll = Vec::new();
            archive.copy_file(binding::DLL, &mut dll, &OperationContext::default()).map_err(error)?;
            if dll != sc_map::native_8k::RUNTIME
                || crate::mod_flow::digest(&dll) != binding::R11_DLL_SHA256
            {
                return Err(error("mapEditor.runtimeContractInvalid"));
            }
        }
        let name = report.archive_sha256.archive_name();
        let path = folder.join(&name);
        if path.exists() {
            if Sha256Digest::of(&fs::read(&path).map_err(error)?) != report.archive_sha256 {
                return Err(error("release_hash_mismatch"));
            }
            fs::remove_file(&staging).map_err(error)?;
        } else {
            fs::rename(&staging, &path).map_err(error)?;
        }
        let release = Release {
            path: format!(".build/releases/{name}"),
            sha256: report.archive_sha256.to_string(),
            native_sha256: result.sha256.clone(),
            expanded_checks,
            project_id: id,
        };
        crate::atomic_fs::write_atomic(
            &folder.join("latest.json"),
            &serde_json::to_vec(&release).map_err(error)?,
            true,
        )
        .map_err(error)?;
        Ok(Some(serde_json::to_value(release).map_err(error)?))
    })();
    if outcome.is_err() {
        let _ = fs::remove_file(staging);
    }
    outcome
}
