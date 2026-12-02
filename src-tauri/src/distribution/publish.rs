use super::*;
use scmod::{ArtifactSource, Limits, Manifest, OperationContext, Sha256Digest};
use std::io::{Read, Write};

struct Source(PathBuf, String);
impl ArtifactSource for Source {
    fn open(&mut self, path: &str) -> scmod::Result<Box<dyn Read + '_>> {
        if path != self.1 {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound).into());
        }
        Ok(Box::new(fs::File::open(&self.0)?))
    }
}

/// Publication is additive: never rename or re-encode the verified native artifact.
pub(crate) fn finalize(
    root: &Path,
    result: &crate::asset_build_m1::M1BuildResult,
) -> Result<Option<Value>, String> {
    publish(root, result).map_err(|e| e.message)
}
fn publish(
    root: &Path,
    result: &crate::asset_build_m1::M1BuildResult,
) -> Result<Option<Value>, CommandError> {
    let (project, _) = read_manifest(root)?;
    if !enabled(&project)? {
        return Ok(None);
    }
    // Existing save exports remain usable; this package-only installer does not
    // reinterpret a save directory as a native package or fail its build.
    if result.path.is_dir() {
        return Ok(None);
    }
    let input = fs::canonicalize(&result.path).map_err(error)?;
    if !input.starts_with(fs::canonicalize(root).map_err(error)?) {
        return Err(error("artifact_outside_project"));
    }
    let bytes = fs::read(&input).map_err(error)?;
    let digest = Sha256Digest::of(&bytes);
    if digest.as_str() != result.sha256 {
        return Err(error("native_hash_mismatch"));
    }
    let id = identity(root, &project, true)?.ok_or_else(|| error("missing_distribution_id"))?;
    let filename = digest.package_name();
    let payload = format!("payload/packages/{filename}");
    let kind = match result.scope {
        "road" => "road",
        scope if scope.starts_with("map") => "map",
        _ => "building",
    };
    let priority = input
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with("000_0_Map"));
    let mut requirements = if result.requires_panel_runtime {
        if crate::asset_build_m1::panel::manifest::RUNTIME_VERSION != "openscp.panel-runtime/1" {
            return Err(error("unknown_panel_runtime"));
        }
        json!([{"id":"org.openscp.panel-runtime","version":">=1.0.0 <2.0.0"}])
    } else {
        json!([])
    };
    let map_cities=map_runtime::cities(&input)?;
    if !map_cities.is_empty() {
        requirements.as_array_mut().unwrap().push(json!({"id":map_runtime::EXTENSION,"version":map_runtime::VERSION}));
    }
    let mut spec = json!({"format":"openscp.distribution","format_version":1,"id":id,
        "version":project.pointer("/distribution/version").or_else(||project.get("version")).and_then(Value::as_str).unwrap_or("0.1.0"),
        "name":{"zh-CN":project["name"].as_str().unwrap_or("OpenSCP"),"en-US":project["name"].as_str().unwrap_or("OpenSCP")},
        "content_kinds":[kind],"runtime":{"game":{"id":"simcity-2013","platforms":["windows-x86"],
            "build_ids":["openscp-local-development"],"required_products":["base"]},"requires":requirements},
        "files":[{"path":payload,"size":bytes.len(),"sha256":digest,"kind":"dbpf-package","role":format!("{kind}-main"),
            "target":"game-data","install_policy":"resource-deploy","naming_policy":if priority {"openscp.map-resource-priority-v1"} else {"content-addressed"}}]});
    spec["extensions"]=json!({});
    if !map_cities.is_empty() {spec["extensions"][map_runtime::EXTENSION]=json!(map_cities);}
    if kind=="map" {
        let package=dbpf::Package::open(&input).map_err(error)?;
        if let Some(cards)=map_ui::publication(&input,&package,root)?{
            spec["extensions"][map_ui::EXTENSION]=cards;
            spec["runtime"]["requires"].as_array_mut().unwrap().push(json!({"id":map_ui::EXTENSION,"version":map_runtime::VERSION}));
        }
    }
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
            &mut Source(input, payload),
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
