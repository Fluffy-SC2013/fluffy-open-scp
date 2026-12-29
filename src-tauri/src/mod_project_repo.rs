//! 项目详情页（GitHub-repo 形态）只读摘要：Releases / Languages / package.json 元数据。
//!
//! 与 `code_tree` 解耦：语言统计跳过 `.build` 等产物目录，避免构建产物淹没占比；
//! Releases 读取构建目录中的资产包及同次构建的 Panel 运行库。

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use crate::host::State;

use crate::activity::{AppState, CommandError};
use crate::workspace::{code_root, CodeProjectRequest};

const LANG_SCAN_MAX_FILES: usize = 20_000;
const LANG_SCAN_MAX_DEPTH: usize = 16;

/// 语言统计跳过的目录名（小写比较）。
const SKIP_DIRS: &[&str] = &[".build", ".git", "node_modules", "target", "dist"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModProjectRelease {
    pub format: &'static str,
    pub name: String,
    pub relative_path: String,
    pub build_hash: String,
    pub size: u64,
    pub modified_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel_runtime: Option<ModProjectReleaseDependency>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModProjectReleaseDependency {
    pub name: String,
    pub relative_path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModProjectLanguageStat {
    pub extension: String,
    pub file_count: usize,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModProjectRepoSummary {
    pub author: String,
    pub version: String,
    pub mod_type: String,
    pub description: String,
    pub releases: Vec<ModProjectRelease>,
    pub languages: Vec<ModProjectLanguageStat>,
    pub language_truncated: bool,
    pub total_source_bytes: u64,
}

#[derive(Debug, Deserialize)]
struct PackageManifestLite {
    #[serde(default)]
    author: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    mod_type: Option<String>,
    #[serde(default)]
    #[serde(rename = "modType")]
    mod_type_camel: Option<String>,
}

fn modified_ms(path: &Path) -> u64 {
    fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn extension_of(name: &str) -> String {
    let Some(dot) = name.rfind('.') else {
        return String::new();
    };
    if dot == 0 || dot + 1 >= name.len() {
        return String::new();
    }
    name[dot + 1..].to_ascii_lowercase()
}

fn should_skip_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SKIP_DIRS.iter().any(|skip| *skip == lower.as_str())
}

fn scan_languages(
    root: &Path,
    current: &Path,
    relative: &str,
    depth: usize,
    budget: &mut usize,
    truncated: &mut bool,
    buckets: &mut BTreeMap<String, (usize, u64)>,
) {
    if *budget == 0 || depth > LANG_SCAN_MAX_DEPTH {
        *truncated = true;
        return;
    }
    let Ok(entries) = fs::read_dir(current) else {
        return;
    };
    for entry in entries.flatten() {
        if *budget == 0 {
            *truncated = true;
            break;
        }
        let path = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.file_type().is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if metadata.is_dir() {
            if should_skip_dir(&name) {
                continue;
            }
            let child_relative = if relative.is_empty() {
                name.clone()
            } else {
                format!("{relative}/{name}")
            };
            scan_languages(
                root,
                &path,
                &child_relative,
                depth + 1,
                budget,
                truncated,
                buckets,
            );
        } else if metadata.is_file() {
            *budget = budget.saturating_sub(1);
            let ext = extension_of(&name);
            let key = if ext.is_empty() {
                "(none)".to_string()
            } else {
                ext
            };
            let size = metadata.len();
            let slot = buckets.entry(key).or_insert((0, 0));
            slot.0 += 1;
            slot.1 += size;
        }
    }
}

fn panel_runtime(build_dir: &Path, build_hash: &str) -> Option<ModProjectReleaseDependency> {
    let relative = Path::new(crate::asset_build_m1::panel::RUNTIME_OUTPUT);
    let name = relative.file_name()?.to_string_lossy().into_owned();
    let dir = fs::symlink_metadata(build_dir.join(relative.parent()?)).ok()?;
    if !dir.is_dir() {
        return None;
    }
    let package = fs::symlink_metadata(build_dir.join(relative)).ok()?;
    package.is_file().then(|| ModProjectReleaseDependency {
        name,
        relative_path: format!(".build/{build_hash}/{}", relative.display()),
        size: package.len(),
    })
}

fn scan_releases(root: &Path) -> Vec<ModProjectRelease> {
    let build_root = root.join(".build");
    if !fs::symlink_metadata(&build_root).is_ok_and(|meta| meta.is_dir()) {
        return Vec::new();
    }
    let Ok(hashes) = fs::read_dir(&build_root) else {
        return Vec::new();
    };
    let mut releases = scan_scmod_releases(root);
    if let Ok(runtime)=crate::mod_flow::safe_path(root,".build/runtime") {
        if let Ok(entries)=fs::read_dir(runtime) {
            for entry in entries.flatten() {
                let path=entry.path();let name=entry.file_name().to_string_lossy().into_owned();
                let format=match extension_of(&name).as_str(){"exe"=>"exe","package"=>"package",_=>continue};
                if let Ok(meta)=fs::symlink_metadata(&path) {
                    if meta.is_file() && !meta.file_type().is_symlink() {releases.push(ModProjectRelease{format,name:name.clone(),relative_path:format!(".build/runtime/{name}"),build_hash:"runtime".into(),size:meta.len(),modified_ms:modified_ms(&path),panel_runtime:None});}
                }
            }
        }
    }

    for hash_entry in hashes.flatten() {
        let Ok(meta) = fs::symlink_metadata(hash_entry.path()) else {
            continue;
        };
        if !meta.is_dir() || meta.file_type().is_symlink() {
            continue;
        }
        let build_hash = hash_entry.file_name().to_string_lossy().into_owned();
        // 跳过非构建哈希目录（queue / ledger / 配置文件旁路）
        if matches!(
            build_hash.as_str(),
            "queue" | "ledger" | "runtime" | "pool-last.json" | "material-baseline.json"
        ) || build_hash.ends_with(".json")
        {
            continue;
        }
        let build_dir = hash_entry.path();
        let panel_runtime = panel_runtime(&build_dir, &build_hash);
        let packages_dir = build_dir.join("packages");
        for (dir, prefix) in [
            (build_dir, format!(".build/{build_hash}")),
            (packages_dir, format!(".build/{build_hash}/packages")),
        ] {
            if !fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir()) {
                continue;
            }
            let Ok(packages) = fs::read_dir(dir) else {
                continue;
            };
            for package_entry in packages.flatten() {
                let path = package_entry.path();
                let name = package_entry.file_name().to_string_lossy().into_owned();
                if name == "region-save" && path.join("misc/MetaData").is_file() {
                    if let Some(size) = save_release_size(&path, 0, &mut 2048) {
                        releases.push(ModProjectRelease { format: "save", relative_path: format!("{prefix}/{name}"), name,
                            build_hash: build_hash.clone(), size, modified_ms: modified_ms(&path), panel_runtime: None });
                    }
                    continue;
                }
                let format = match extension_of(&name).as_str() { "package" => "package", "egb" => "egb", _ => continue };
                let Ok(package_meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if !package_meta.is_file() {
                    continue;
                }
                releases.push(ModProjectRelease {
                    format,
                    relative_path: format!("{prefix}/{name}"),
                    name,
                    build_hash: build_hash.clone(),
                    size: package_meta.len(),
                    modified_ms: modified_ms(&path),
                    panel_runtime: if format == "package" { panel_runtime.clone() } else { None },
                });
            }
        }
    }
    releases.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms).then(a.name.cmp(&b.name)));
    releases.truncate(1);
    releases
}

fn save_release_size(path: &Path, depth: usize, budget: &mut usize) -> Option<u64> {
    if depth > 8 || *budget == 0 { return None; }
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() { return None; }
    #[cfg(windows)] { use std::os::windows::fs::MetadataExt; if meta.file_attributes() & 0x400 != 0 { return None; } }
    *budget -= 1;
    if meta.is_file() { return Some(meta.len()); }
    fs::read_dir(path).ok()?.try_fold(0u64, |size, entry| size.checked_add(save_release_size(&entry.ok()?.path(), depth + 1, budget)?))
}

fn scan_scmod_releases(root:&Path)->Vec<ModProjectRelease>{
    let Ok(folder)=crate::mod_flow::safe_path(root,".build/releases") else{return vec![]};
    let Ok(entries)=fs::read_dir(folder) else{return vec![]};
    entries.take(1000).flatten().filter_map(|entry|{
        let path=entry.path();let name=entry.file_name().to_string_lossy().into_owned();
        if extension_of(&name)!="scmod" {return None;}
        let metadata=fs::symlink_metadata(&path).ok()?;
        if !metadata.is_file() || metadata.file_type().is_symlink(){return None;}
        #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if metadata.file_attributes()&0x400!=0{return None;}}
        // Metadata preview only: listing releases must not hash every large payload.
        scmod::read_manifest(fs::File::open(&path).ok()?,&scmod::Limits::default()).ok()?;
        let build_hash=name.strip_prefix("OpenSCP_").unwrap_or(&name).trim_end_matches(".scmod").to_owned();
        Some(ModProjectRelease{format:"scmod",name:name.clone(),relative_path:format!(".build/releases/{name}"),build_hash,
            size:metadata.len(),modified_ms:modified_ms(&path),panel_runtime:None})
    }).collect()
}

fn read_manifest(root: &Path) -> PackageManifestLite {
    let path = root.join("package.json");
    let Ok(bytes) = fs::read(&path) else {
        return PackageManifestLite {
            author: String::new(),
            version: String::new(),
            description: String::new(),
            mod_type: None,
            mod_type_camel: None,
        };
    };
    serde_json::from_slice(&bytes).unwrap_or(PackageManifestLite {
        author: String::new(),
        version: String::new(),
        description: String::new(),
        mod_type: None,
        mod_type_camel: None,
    })
}

fn summarize_project(root: &Path) -> ModProjectRepoSummary {
    let manifest = read_manifest(root);
    let mut buckets = BTreeMap::new();
    let mut budget = LANG_SCAN_MAX_FILES;
    let mut truncated = false;
    scan_languages(root, root, "", 0, &mut budget, &mut truncated, &mut buckets);

    let mut languages: Vec<ModProjectLanguageStat> = buckets
        .into_iter()
        .map(|(extension, (file_count, bytes))| ModProjectLanguageStat {
            extension,
            file_count,
            bytes,
        })
        .collect();
    languages.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.extension.cmp(&b.extension)));
    let total_source_bytes = languages.iter().map(|entry| entry.bytes).sum();

    ModProjectRepoSummary {
        author: manifest.author,
        version: manifest.version,
        mod_type: manifest
            .mod_type
            .or(manifest.mod_type_camel)
            .unwrap_or_default(),
        description: manifest.description,
        releases: scan_releases(root),
        languages,
        language_truncated: truncated,
        total_source_bytes,
    }
}

#[cfg_attr(tauri_host, tauri::command)]
pub async fn mod_project_repo_summary(
    state: State<'_, AppState>,
    request: CodeProjectRequest,
) -> Result<ModProjectRepoSummary, CommandError> {
    let store = Arc::clone(&state.store);
    crate::host::spawn_blocking(move || {
        let root = code_root(&store, &request.project).map_err(CommandError::from)?;
        Ok(summarize_project(&root))
    })
    .await
    .map_err(|error| CommandError::internal(error.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, SystemTime};

    #[test]
    fn releases_include_valid_scmod_archives_and_preserve_native_packages(){
        use std::io::{Cursor,Read};
        struct Source;
        impl scmod::ArtifactSource for Source{
            fn open(&mut self,_:&str)->scmod::Result<Box<dyn Read+'_>>{Ok(Box::new(Cursor::new(b"synthetic package")))}
        }
        let root=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("tmp/scmod-library-20261203")
            .join(format!("releases-{}-{}",std::process::id(),crate::asset_build_m1::events::now_ms()));
        fs::create_dir_all(root.join(".build/releases")).unwrap();
        fs::create_dir_all(root.join(".build/native/packages")).unwrap();
        fs::write(root.join(".build/native/packages/legacy.package"),b"native").unwrap();
        let hash=scmod::Sha256Digest::of(b"synthetic package");
        let manifest:scmod::Manifest=serde_json::from_value(serde_json::json!({
            "format":"openscp.distribution","format_version":1,"id":"org.example.release","version":"1.0.0",
            "name":{"en-US":"Release"},"content_kinds":["building"],"runtime":{"game":{"id":"simcity-2013","platforms":["windows-x86"],"build_ids":["fixture"],"required_products":["base"]}},
            "files":[{"path":format!("payload/packages/{}",hash.package_name()),"sha256":hash,"size":17,"kind":"dbpf-package","role":"building-main","target":"game-data","install_policy":"resource-deploy","naming_policy":"content-addressed"}]
        })).unwrap();
        let (archive,report)=scmod::write(Cursor::new(Vec::new()),&manifest,&mut Source,&scmod::Limits::default(),&scmod::OperationContext::default()).unwrap();
        let name=report.archive_sha256.archive_name();
        fs::write(root.join(".build/releases").join(&name),archive.into_inner()).unwrap();
        fs::write(root.join(".build/releases/broken.scmod"),b"bad zip").unwrap();
        let releases=scan_releases(&root);
        assert_eq!(releases.len(),1);
        assert!(releases.iter().any(|r|r.format=="scmod"&&r.relative_path==format!(".build/releases/{name}")));
        assert!(root.join(".build/native/packages/legacy.package").is_file());
    }

    fn write_file(path: &Path, body: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, body).unwrap();
    }

    #[test]
    fn releases_list_native_city_and_region_saves_alongside_packages() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("tmp/mod-distribution-20261203")
            .join(format!("release-list-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        write_file(&root.join(".build/abc/city.egb"), b"city");
        write_file(&root.join(".build/abc/native.package"), b"package");
        write_file(&root.join(".build/def/region-save/misc/MetaData"), b"metadata");
        write_file(&root.join(".build/def/region-save/1036/state.egb"), b"city");
        fs::File::options().write(true).open(root.join(".build/abc/city.egb")).unwrap().set_times(fs::FileTimes::new().set_modified(UNIX_EPOCH)).unwrap();
        fs::File::options().write(true).open(root.join(".build/abc/native.package")).unwrap().set_times(fs::FileTimes::new().set_modified(UNIX_EPOCH)).unwrap();
        let releases = scan_releases(&root);
        assert_eq!(releases.len(),1);
        assert!(releases.iter().any(|r|r.format=="save"&&r.size==12&&r.relative_path==".build/def/region-save"));
    }

    #[test]
    fn summary_skips_build_for_languages_and_lists_releases() {
        let root = std::env::temp_dir().join(format!(
            "openscp-repo-summary-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or(Duration::ZERO)
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        write_file(
            &root.join("package.json"),
            br#"{"author":"Ada","version":"1.2.3","description":"demo","mod_type":"assets"}"#,
        );
        write_file(&root.join("src/main.ts"), b" console.log(1)");
        write_file(&root.join("src/view.vue"), b"<template></template>");
        write_file(
            &root.join(".build/abc123/packages/demo.package"),
            b"pkg",
        );
        write_file(&root.join(".build/abc123/packages/demo.package"), b"pkg!!");
        write_file(&root.join(".build/def456/road.package"), b"road");
        let panel_output = crate::asset_build_m1::panel::RUNTIME_OUTPUT;
        write_file(&root.join(".build/abc123").join(panel_output), b"panel-runtime");
        write_file(&root.join(".build/orphan").join(panel_output), b"orphaned");
        write_file(&root.join(".build/queue/ignored.package"), b"queue");
        // 产物不应进入语言统计
        write_file(&root.join(".build/noise.bin"), b"xxxxxxxx");

        fs::File::options().write(true).open(root.join(".build/def456/road.package")).unwrap().set_times(fs::FileTimes::new().set_modified(UNIX_EPOCH)).unwrap();
        let summary = summarize_project(&root);
        assert_eq!(summary.author, "Ada");
        assert_eq!(summary.version, "1.2.3");
        assert_eq!(summary.mod_type, "assets");
        assert_eq!(summary.releases.len(), 1);
        let asset = summary.releases.iter()
            .find(|r| r.relative_path == ".build/abc123/packages/demo.package").unwrap();
        assert_eq!(asset.size, 5);
        let panel = asset.panel_runtime.as_ref().unwrap();
        assert_eq!(panel.name, "openscp-panel-runtime-v1.package");
        assert_eq!(panel.relative_path, format!(".build/abc123/{panel_output}"));
        assert_eq!(panel.size, 13);
        assert!(root.join(".build/def456/road.package").is_file());
        assert!(summary
            .languages
            .iter()
            .any(|entry| entry.extension == "ts"));
        assert!(summary
            .languages
            .iter()
            .any(|entry| entry.extension == "vue"));
        assert!(!summary
            .languages
            .iter()
            .any(|entry| entry.extension == "bin" || entry.extension == "package"));

        let _ = fs::remove_dir_all(&root);
    }
}
