use super::*;
use scmod::{ArtifactSource, Limits, Manifest, OperationContext, Sha256Digest};
use std::io::{Read, Write};

struct Source(std::collections::BTreeMap<String, PathBuf>);
impl ArtifactSource for Source {
    fn open(&mut self, path: &str) -> scmod::Result<Box<dyn Read + '_>> {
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
    let mut requirements = if result.requires_panel_runtime {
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
    if !map_cities.is_empty() {
        requirements
            .as_array_mut()
            .unwrap()
            .push(json!({"id":map_runtime::EXTENSION,"version":map_runtime::VERSION}));
    }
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
        spec["extensions"][map_runtime::EXTENSION] = json!(map_cities);
    }
    if kind == "map" {
        let input = artifacts
            .package
            .as_ref()
            .ok_or_else(|| error("missing_map_package"))?;
        let package = dbpf::Package::open(&input).map_err(error)?;
        if let Some(cards) = map_ui::publication(&input, &package, root)? {
            spec["extensions"][map_ui::EXTENSION] = cards;
            spec["runtime"]["requires"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":map_ui::EXTENSION,"version":map_runtime::VERSION}));
        }
    }
    super::bundled::append(root, game_data, &mut spec, &mut artifacts.sources)?;
    presentation::append(root, &project, &mut spec, &mut artifacts.sources)?;
    // Local developer exports are not a claim of verified retail build compatibility.
    let manifest: Manifest = serde_json::from_value(spec).map_err(error)?;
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
            &mut Source(artifacts.sources),
            &Limits::default(),
            &OperationContext::default(),
        )
        .map_err(error)?;
        target.flush().map_err(error)?;
        target.sync_all().map_err(error)?;
        drop(target);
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
