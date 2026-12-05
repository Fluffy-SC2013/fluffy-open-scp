//! Classify verified native outputs before distribution; save files never become DBPF.
use super::*;
use std::{collections::BTreeMap, io::Read};
pub(super) struct Artifacts {
    pub sources: BTreeMap<String, PathBuf>,
    pub files: Vec<Value>,
    pub families: Vec<Value>,
    pub kind: &'static str,
    pub package: Option<PathBuf>,
}
fn bounded(path: &Path, budget: &mut usize) -> Result<Vec<u8>, CommandError> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(error)?
        .take(*budget as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(error)?;
    *budget = budget
        .checked_sub(bytes.len())
        .ok_or_else(|| error("artifact_size_limit"))?;
    Ok(bytes)
}
fn folder(
    root: &Path,
    path: &Path,
    files: &mut BTreeMap<PathBuf, Vec<u8>>,
    budget: &mut usize,
    depth: usize,
) -> Result<(), CommandError> {
    if depth > 8 {
        return Err(error("save_directory_depth"));
    }
    for entry in fs::read_dir(path).map_err(error)? {
        let entry = entry.map_err(error)?;
        let p = entry.path();
        let relative = p
            .strip_prefix(root)
            .map_err(error)?
            .to_string_lossy()
            .replace('\\', "/");
        let checked = crate::mod_flow::safe_path(root, &relative).map_err(error)?;
        let meta = fs::symlink_metadata(&checked).map_err(error)?;
        if meta.is_dir() {
            folder(root, &checked, files, budget, depth + 1)?;
        } else if meta.is_file() && files.len() < 2048 {
            files.insert(
                p.strip_prefix(root).map_err(error)?.to_owned(),
                bounded(&checked, budget)?,
            );
        } else {
            return Err(error("unsupported_save_entry"));
        }
    }
    Ok(())
}
pub(super) fn collect(
    root: &Path,
    project: &Value,
    result: &crate::asset_build_m1::M1BuildResult,
) -> Result<Artifacts, CommandError> {
    let canonical = fs::canonicalize(root).map_err(error)?;
    let relative = result
        .path
        .strip_prefix(root)
        .or_else(|_| result.path.strip_prefix(&canonical))
        .map_err(|_| error("artifact_outside_project"))?
        .to_string_lossy()
        .replace('\\', "/");
    let input = crate::mod_flow::safe_path(root, &relative).map_err(error)?;
    let mut budget = 256 * 1024 * 1024;
    let mut native = BTreeMap::new();
    let is_directory = input.is_dir();
    if is_directory {
        folder(&input, &input, &mut native, &mut budget, 0)?;
        if !native.contains_key(Path::new("misc/MetaData")) {
            return Err(error("region_metadata_missing"));
        }
        let hashes: Vec<_> = native
            .iter()
            .map(|(path, bytes)| (path, crate::mod_flow::digest(bytes)))
            .collect();
        if crate::mod_flow::digest(&serde_json::to_vec(&hashes).map_err(error)?) != result.sha256 {
            return Err(error("native_hash_mismatch"));
        }
    } else {
        let bytes = bounded(&input, &mut budget)?;
        if crate::mod_flow::digest(&bytes) != result.sha256 {
            return Err(error("native_hash_mismatch"));
        }
        native.insert(
            PathBuf::from(input.file_name().ok_or_else(|| error("artifact_name"))?),
            bytes,
        );
    }
    let egb = input
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("egb"));
    let save = is_directory || egb;
    if !save
        && !input
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("package"))
    {
        return Err(error("unsupported_native_artifact"));
    }
    let kind = if save {
        "save"
    } else {
        match result.scope {
            "road" => "road",
            // Camera tuning uses the existing generic distribution kind.
            "camera" | "picture_filter" => "mixed",
            s if s.starts_with("map") => "map",
            _ => match project["mod_type"].as_str() {
                Some("code") => "runtime",
                Some("gameplay") => "mixed",
                _ => "building",
            },
        }
    };
    let mut out = Artifacts {
        sources: BTreeMap::new(),
        files: vec![],
        families: vec![],
        kind,
        package: (!save).then_some(input.clone()),
    };
    let mut members = vec![];
    for (relative, bytes) in native {
        let digest = scmod::Sha256Digest::of(&bytes);
        let path = if save {
            format!(
                "payload/saves/export/{}",
                relative.to_string_lossy().replace('\\', "/")
            )
        } else {
            format!("payload/packages/{}", digest.package_name())
        };
        let source = if is_directory {
            input.join(&relative)
        } else {
            input.clone()
        };
        if save {
            let file_kind = if relative
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("egb"))
            {
                openscp_sdk::save::Save::parse(&bytes, Default::default()).map_err(error)?;
                "egb"
            } else if relative.file_name().is_some_and(|s| s == "MetaData") {
                "save-metadata"
            } else {
                "opaque"
            };
            out.files.push(json!({"path":path,"size":bytes.len(),"sha256":digest,"kind":file_kind,"role":"save-member","target":"save-family","family_id":"export"}));
            members.push(path.clone());
        } else {
            let priority = input
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("000_0_Map"));
            let filter_priority = input.file_name().is_some_and(|n| n.to_string_lossy().starts_with("000_0_PictureFilters"));
            out.files.push(json!({"path":path,"size":bytes.len(),"sha256":digest,"kind":"dbpf-package","role":format!("{kind}-main"),"target":"game-data","install_policy":"resource-deploy","naming_policy":if filter_priority{"openscp.picture-filter-priority-v1"}else if priority{"openscp.map-resource-priority-v1"}else{"content-addressed"}}));
        }
        out.sources.insert(path, source);
    }
    if save {
        out.families.push(
            json!({"family_id":"export","members":members,"install_policy":"new-save-import"}),
        );
    }
    Ok(out)
}
