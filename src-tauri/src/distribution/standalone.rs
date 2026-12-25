//! Projectless import of a standalone SCMOD archive.
//! Save-bearing archives receive the save root explicitly from the user;
//! nothing is inferred from projects or defaults. Package-only archives keep
//! the existing installer path untouched.
use super::*;
use scmod::{Limits, OperationContext, manifest::Target};

/// Routes on the declared targets only; both paths fully verify the archive.
pub(super) fn install(
    root: &Path,
    directory: &Path,
    source: &Path,
    expected_sha256: &str,
    save_directory: Option<&str>,
    preflight: impl Fn(&Path, &Path) -> Result<(), CommandError>,
) -> Result<Value, CommandError> {
    let declared = scmod::read_manifest(
        fs::File::open(source).map_err(error)?,
        &Limits::default(),
    )
    .map_err(error)?
    .manifest
    .files
    .iter()
    .any(|file| file.target == Target::SaveFamily);
    if !declared {
        return install::install_archive(
            root,
            directory,
            source,
            expected_sha256,
            None,
            preflight,
        );
    }
    let saves = save_directory
        .map(str::trim)
        .filter(|saves| !saves.is_empty())
        .ok_or_else(|| error("save_destination_required"))?;
    install_save_archive(
        directory,
        source,
        expected_sha256,
        Path::new(saves),
        root,
        preflight,
    )
}

/// Same SDK boundary as project installs of save families, with one difference:
/// the save root comes from this request instead of a project's package.json.
fn install_save_archive(
    directory: &Path,
    source: &Path,
    expected_sha256: &str,
    saves: &Path,
    root: &Path,
    preflight: impl Fn(&Path, &Path) -> Result<(), CommandError>,
) -> Result<Value, CommandError> {
    let directory = install::validate_directory(directory)?;
    let saves = install::validate_directory(saves)?;
    let archive = scmod::verify(
        fs::File::open(source).map_err(error)?,
        &Limits::default(),
        &OperationContext::default(),
    )
    .map_err(error)?;
    if archive.report().archive_sha256.as_str() != expected_sha256 {
        return Err(error("scmod_hash_mismatch"));
    }
    drop(archive);
    let staging = root
        .join(".build/install")
        .join(format!("save-{}", crate::asset_build_m1::events::now_ms()));
    let targets = openscp_sdk::distribution::install::archive_install::Targets {
        game_data: directory.clone(),
        saves: saves.clone(),
        updates: Default::default(),
    };
    let plan = openscp_sdk::distribution::install::archive_install::prepare_archive(
        source,
        &targets,
        &staging,
        &Limits::default(),
        &OperationContext::default(),
    )
    .map_err(error)?;
    if plan.archive_sha256 != expected_sha256 {
        return Err(error("scmod_hash_mismatch"));
    }
    openscp_sdk::distribution::install::archive_install::install_archive(
        &plan,
        &staging,
        |files| {
            for file in files.iter().filter(|file| file.target == Target::GameData) {
                preflight(&file.destination, &directory).map_err(|e| e.message)?;
            }
            Ok(json!({"directory":convert::display(&saves),
                "installed":files.iter().map(|file|file.destination.to_string_lossy().into_owned()).collect::<Vec<_>>(),
                "archive":expected_sha256}))
        },
    )
    .map_err(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distribution::convert::{self, ConvertRequest};

    fn fixture() -> (PathBuf, PathBuf, PathBuf, PathBuf) {
        static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("tmp/scmod-standalone-tests-20261204")
            .join(format!(
                "{}-{}-{}",
                std::process::id(),
                crate::asset_build_m1::events::now_ms(),
                SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
        let game = base.join("game/SimCityData");
        let saves = base.join("Games");
        let imports = base.join("scmod-imports");
        let sources = base.join("sources");
        for folder in [&game, &saves, &imports, &sources] {
            fs::create_dir_all(folder).unwrap();
        }
        (
            fs::canonicalize(base).unwrap(),
            fs::canonicalize(&game).unwrap(),
            fs::canonicalize(&saves).unwrap(),
            fs::canonicalize(&imports).unwrap(),
        )
    }
    fn city_snapshot() -> Vec<u8> {
        sc_properties::region_state::write_state(
            &sc_properties::region_state::RegionState {
                version: 20,
                environment: 7,
                maps: vec![],
                curves: vec![],
                units: vec![],
            },
        )
        .unwrap()
    }
    fn request(sources: &[PathBuf], out: &Path) -> ConvertRequest {
        ConvertRequest {
            sources: sources
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            id: "org.example.standalone".into(),
            version: "1.0.0".into(),
            name: [("en-US".to_owned(), "Standalone".to_owned())]
                .into_iter()
                .collect(),
            description: Default::default(),
            authors: vec![],
            kind: Some("building".into()),
            avatar: None,
            gallery: vec![],
            destination: Some(out.to_string_lossy().into_owned()),
        }
    }
    /// Returns the built archive path and its verified hash.
    fn convert(sources: &[PathBuf], base: &Path, tag: &str) -> (PathBuf, String) {
        let out = base.join(tag);
        fs::create_dir_all(&out).unwrap();
        let result = convert::build(&request(sources, &fs::canonicalize(&out).unwrap())).unwrap();
        (
            PathBuf::from(result["path"].as_str().unwrap()),
            result["sha256"].as_str().unwrap().to_owned(),
        )
    }

    #[test]
    fn standalone_save_archives_install_only_into_an_explicit_save_root() {
        let (base, game_data, saves, imports) = fixture();
        let snapshot = city_snapshot();
        let egb = base.join("sources/City.egb");
        fs::write(&egb, &snapshot).unwrap();
        let (archive, sha) = convert(&[egb], &base, "save-out");
        let preview = scmod::verify(
            fs::File::open(&archive).unwrap(),
            &Limits::default(),
            &OperationContext::default(),
        )
        .unwrap();
        assert!(preview.manifest().content_kinds.contains(&scmod::manifest::ContentKind::Save));

        // Without a save root nothing is written, and a wrong hash is rejected.
        assert_eq!(
            install(&imports, &game_data, &archive, &sha, None, |_, _| Ok(()))
                .unwrap_err()
                .message,
            "save_destination_required"
        );
        assert!(install(&imports, &game_data, &archive, &"0".repeat(64), Some("  "), |_, _| Ok(())).is_err());
        assert_eq!(fs::read_dir(&saves).unwrap().count(), 0);
        assert_eq!(fs::read_dir(&game_data).unwrap().count(), 0);

        let installed = install(
            &imports,
            &game_data,
            &archive,
            &sha,
            Some(saves.to_str().unwrap()),
            |_, _| Ok(()),
        )
        .unwrap();
        let members: Vec<String> = installed["installed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap().to_owned())
            .collect();
        assert_eq!(members.len(), 1);
        let imported = PathBuf::from(&members[0]);
        let folder = imported.parent().unwrap();
        assert_eq!(
            fs::canonicalize(folder).unwrap().parent(),
            Some(saves.as_path()),
            "the save imports into its own folder under the chosen root"
        );
        assert!(folder
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("OpenSCP_")));
        assert_eq!(fs::read(&imported).unwrap(), snapshot, "save bytes are reused as-is");
        assert_eq!(fs::read_dir(&game_data).unwrap().count(), 0, "saves never land in game data");
    }

    #[test]
    fn standalone_package_archives_keep_the_existing_installer_path() {
        let (base, game_data, saves, imports) = fixture();
        let package = base.join("sources/legacy.package");
        fs::write(&package, dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
            dbpf::ResourceId { type_id: 1, group: 2, instance: 3 },
            vec![1, 2, 3],
        )]).unwrap()).unwrap();
        let (archive, sha) = convert(&[package], &base, "package-out");
        install(&imports, &game_data, &archive, &sha, None, |_, _| Ok(())).unwrap();
        // The installer also keeps its installation record beside the packages.
        let deployed: Vec<String> = fs::read_dir(&game_data)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".package"))
            .collect();
        assert_eq!(deployed.len(), 1);
        assert!(deployed[0].starts_with("OpenSCP_"));
        assert_eq!(library::read_inventory(&game_data).unwrap().len(), 1);
        assert_eq!(fs::read_dir(&saves).unwrap().count(), 0);
    }
}
