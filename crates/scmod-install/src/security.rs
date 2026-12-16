//! Default installation policy, applied equally to roots and dependencies.
//! Integrity is not publisher authentication or a sandbox for game-loaded code.
use crate::{check_file, error};
use scmod::{Manifest, manifest::Target};
use serde::Serialize;
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

pub const POLICY: &str = "openscp.install-security/1";
#[derive(Clone, Debug, Serialize)]
pub struct SecurityReport {
    pub policy: &'static str,
    pub archive_sha256: String,
    pub install_hooks: bool,
    pub downloads: bool,
    pub game_content_sandboxed: bool,
    pub native_capabilities: Vec<String>,
}

pub fn inspect(manifest: &Manifest, hash: &str) -> Result<SecurityReport, String> {
    if crate::capability_version(&manifest.id).is_some() {
        return Err("security_reserved_identity".into());
    }
    for file in &manifest.files {
        if file.target == Target::SaveFamily {
            safe_save_name(&file.path)?;
        }
    }
    Ok(SecurityReport {
        policy: POLICY,
        archive_sha256: hash.into(),
        install_hooks: false,
        downloads: false,
        game_content_sandboxed: false,
        native_capabilities: manifest
            .runtime
            .requires
            .iter()
            .map(|d| &d.id)
            .chain(manifest.extensions.keys())
            .filter(|id| crate::capability_version(id).is_some())
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
    })
}

pub(crate) fn safe_save_name(path: &str) -> Result<(), String> {
    let path = path.to_ascii_lowercase();
    for part in path.split('/') {
        let extension = part.rsplit('.').next().unwrap_or("");
        if matches!(
            extension,
            "exe"
                | "dll"
                | "com"
                | "scr"
                | "cpl"
                | "msi"
                | "msp"
                | "bat"
                | "cmd"
                | "ps1"
                | "psm1"
                | "vbs"
                | "vbe"
                | "js"
                | "jse"
                | "wsf"
                | "wsh"
                | "hta"
                | "lnk"
                | "url"
                | "reg"
                | "sh"
                | "bash"
                | "py"
                | "pyw"
                | "so"
                | "dylib"
                | "app"
                | "desktop"
                | "jar"
        ) || matches!(
            part,
            ".git" | ".github" | ".vscode" | ".ssh" | "autorun.inf"
        ) {
            return Err("security_active_save_member".into());
        }
    }
    Ok(())
}

pub(crate) fn save_bytes(path: &Path) -> Result<(), String> {
    use std::io::Read;
    let mut header = [0u8; 4];
    let count = fs::File::open(path)
        .map_err(error)?
        .read(&mut header)
        .map_err(error)?;
    if header[..count].starts_with(b"MZ")
        || header == *b"\x7fELF"
        || header[..count].starts_with(b"#!")
        || matches!(
            header,
            [0xfe, 0xed, 0xfa, 0xce]
                | [0xce, 0xfa, 0xed, 0xfe]
                | [0xfe, 0xed, 0xfa, 0xcf]
                | [0xcf, 0xfa, 0xed, 0xfe]
                | [0xca, 0xfe, 0xba, 0xbe]
        )
    {
        return Err("security_executable_save_member".into());
    }
    Ok(())
}

pub(crate) fn no_links(path: &Path) -> Result<(), String> {
    for ancestor in path.ancestors() {
        check_file(ancestor)?;
    }
    Ok(())
}

pub(crate) fn destination(root: &Path, path: &Path) -> Result<(), String> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| "security_destination_escape")?;
    if relative.as_os_str().is_empty()
        || relative
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
    {
        return Err("security_destination_escape".into());
    }
    no_links(path)
}

/// Allocate a private, fresh child instead of truncating predictable scratch files.
pub(crate) fn staging(root: &Path) -> Result<PathBuf, String> {
    no_links(root)?;
    fs::create_dir_all(root).map_err(error)?;
    no_links(root)?;
    let root = root.canonicalize().map_err(error)?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(error)?
        .as_nanos();
    for attempt in 0..100 {
        let child = root.join(format!("scmod-{}-{nonce}-{attempt}", std::process::id()));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&child) {
            Ok(()) => return Ok(child),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(error(e)),
        }
    }
    Err("security_staging_collision".into())
}

/// Bounded identity-checked receipts; self-described hashes do not authenticate an author.
pub(crate) fn receipt(game: &Path, id: &str) -> Result<serde_json::Value, String> {
    no_links(game)?;
    let canonical = game.canonicalize().map_err(error)?;
    let game = canonical.as_path();
    let path = crate::archive_install::installed_receipt(game, id);
    no_links(&path)?;
    if fs::metadata(&path).map_err(error)?.len() > 4 << 20 {
        return Err("security_receipt_limit".into());
    }
    let row: serde_json::Value =
        serde_json::from_slice(&fs::read(path).map_err(error)?).map_err(error)?;
    if row["format"] != "openscp.installed-scmod/1"
        || row["id"] != id
        || crate::capability_version(id).is_some()
    {
        return Err("security_receipt_identity".into());
    }
    semver::Version::parse(row["version"].as_str().ok_or("security_receipt_version")?)
        .map_err(error)?;
    scmod::Sha256Digest::try_from(
        row["archiveSha256"]
            .as_str()
            .ok_or("security_receipt_hash")?
            .to_owned(),
    )?;
    for file in row["files"].as_array().ok_or("security_receipt_files")? {
        let path = Path::new(
            file["destination"]
                .as_str()
                .ok_or("security_receipt_path")?,
        );
        if !path.is_absolute()
            || path
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        {
            return Err("security_receipt_path".into());
        }
        match file["target"].as_str() {
            Some("game-data") => destination(game, path)?,
            Some("save-family") => {
                safe_save_name(&path.to_string_lossy().replace('\\', "/"))?;
                no_links(path)?;
            }
            Some("none")
                if crate::native_8k::MEMBERS.iter().any(|(member, relative)| {
                    file["archive_path"] == *member
                        && game.parent().is_some_and(|p| p.join(relative) == path)
                }) =>
            {
                // Legacy receipts recorded snapshots of instance-wide files.
                // Their bytes belong to the current provider, not this package.
                no_links(path)?;
                continue;
            }
            _ => return Err("security_receipt_target".into()),
        }
        if file["sha256"] != crate::digest(&fs::read(path).map_err(error)?) {
            return Err("dependency_bytes_changed".into());
        }
    }
    Ok(row)
}
