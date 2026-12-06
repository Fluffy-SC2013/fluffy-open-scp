use super::*;
use scmod::update::ModChange;

fn setup() -> (PathBuf, Targets) {
    let root = root();
    let targets = Targets {
        game_data: root.join("game/SimCityData"),
        saves: root.join("saves"),
        updates: BTreeMap::new(),
    };
    fs::create_dir_all(&targets.game_data).unwrap();
    fs::create_dir(&targets.saves).unwrap();
    (root, targets)
}
fn plan(
    root: &std::path::Path,
    targets: &Targets,
    manifest: &Manifest,
    sources: &mut Sources,
    stage: &str,
) -> (ArchivePlan, PathBuf) {
    let archive = archive(root, manifest, sources);
    let staging = root.join(stage);
    (
        prepare_archive(
            &archive,
            targets,
            &staging,
            &Default::default(),
            &Default::default(),
        )
        .unwrap(),
        staging,
    )
}
fn change_native(manifest: &mut Manifest, sources: &mut Sources, text: &[u8]) {
    let bytes = dbpf::write_uncompressed_overlay(&[dbpf::OverlayEntry::new(
        dbpf::ResourceId {
            type_id: 1,
            group: 2,
            instance: 3,
        },
        text,
    )])
    .unwrap();
    let hash = Sha256Digest::of(&bytes);
    let path = format!("payload/packages/{}", hash.package_name());
    manifest.files[0].path = path.clone();
    manifest.files[0].sha256 = hash;
    manifest.files[0].size = bytes.len() as u64;
    sources.0.insert(path, bytes);
}

#[test]
fn same_version_content_update_emits_event_and_rolls_back_without_uninstalling() {
    let (root, targets) = setup();
    let (mut manifest, mut sources) = fixture("building", true, false);
    let (first, stage) = plan(&root, &targets, &manifest, &mut sources, "first");
    assert_eq!(first.event().change, ModChange::Install);
    let mut inventory = BTreeMap::new();
    install_archive_with_event(&first, &stage, |event, _| {
        inventory.insert(event.current.id.clone(), event.current.clone());
        Ok(())
    })
    .unwrap();
    let old = first.files[0].destination.clone();
    let receipt = installed_receipt(&targets.game_data, &manifest.id);
    let before = fs::read(&receipt).unwrap();
    change_native(&mut manifest, &mut sources, b"same version updated content");
    let (next, stage) = plan(&root, &targets, &manifest, &mut sources, "next");
    assert!(matches!(
        next.event().change,
        ModChange::Update {
            version_changed: false,
            content_changed: Some(true),
            ..
        }
    ));
    assert!(old.exists());
    let failed: std::result::Result<(), String> =
        install_archive_with_event(&next, &stage, |event, _| {
            assert_eq!(event.previous.as_ref().unwrap().id, event.current.id);
            assert!(!old.exists());
            Err("host inventory failure".into())
        });
    assert!(failed.is_err());
    assert!(old.exists());
    assert!(!next.files[0].destination.exists());
    assert_eq!(fs::read(&receipt).unwrap(), before);
    assert_eq!(inventory.len(), 1);
    install_archive_with_event(&next, &stage, |event, _| {
        inventory.insert(event.current.id.clone(), event.current.clone());
        Ok(())
    })
    .unwrap();
    assert!(!old.exists());
    assert!(next.files[0].destination.exists());
    assert_eq!(inventory.len(), 1);
    assert_eq!(inventory[&manifest.id], next.event().current);
    assert!(is_installed(
        &targets.game_data,
        &manifest.id,
        &next.archive_sha256
    ));
}

#[test]
fn version_only_and_unchanged_installs_preserve_native_bytes() {
    let (root, targets) = setup();
    let (mut manifest, mut sources) = fixture("building", true, false);
    let (first, stage) = plan(&root, &targets, &manifest, &mut sources, "first");
    install_archive(&first, &stage, |_| Ok(())).unwrap();
    let original = fs::read(&first.files[0].destination).unwrap();
    let (same, stage) = plan(&root, &targets, &manifest, &mut sources, "same");
    assert_eq!(same.event().change, ModChange::Unchanged);
    install_archive(&same, &stage, |_| Ok(())).unwrap();
    manifest.version = "1.1.0".into();
    let (next, stage) = plan(&root, &targets, &manifest, &mut sources, "version");
    assert!(matches!(
        next.event().change,
        ModChange::Update {
            version_changed: true,
            content_changed: Some(false),
            ..
        }
    ));
    install_archive(&next, &stage, |_| Ok(())).unwrap();
    assert_eq!(fs::read(&next.files[0].destination).unwrap(), original);
}

#[test]
fn updates_preserve_shared_packages_owned_by_another_mod() {
    let (root, targets) = setup();
    let (mut a, mut sources) = fixture("building", true, false);
    let (first, stage) = plan(&root, &targets, &a, &mut sources, "a");
    install_archive(&first, &stage, |_| Ok(())).unwrap();
    let mut b = a.clone();
    b.id = "org.example.shared-owner".into();
    let (other, stage) = plan(&root, &targets, &b, &mut sources, "b");
    install_archive(&other, &stage, |_| Ok(())).unwrap();
    change_native(&mut a, &mut sources, b"updated A");
    let (next, stage) = plan(&root, &targets, &a, &mut sources, "update");
    install_archive(&next, &stage, |_| Ok(())).unwrap();
    assert!(first.files[0].destination.exists());
    assert!(next.files[0].destination.exists());
    assert!(is_installed(
        &targets.game_data,
        &b.id,
        &other.archive_sha256
    ));
}

#[test]
fn incompatible_updates_respect_installed_required_and_optional_dependents() {
    for optional in [false, true] {
        let (root, targets) = setup();
        let (mut a, mut sources) = fixture("building", true, false);
        let (first, stage) = plan(&root, &targets, &a, &mut sources, "a");
        install_archive(&first, &stage, |_| Ok(())).unwrap();
        let mut b = a.clone();
        b.id = "org.example.dependent".into();
        let dependency =
            serde_json::from_value(serde_json::json!({"id":a.id,"version":">=1.0.0 <2.0.0"}))
                .unwrap();
        if optional {
            b.runtime.optional.push(dependency);
        } else {
            b.runtime.requires.push(dependency);
        }
        let (other, stage) = plan(&root, &targets, &b, &mut sources, "b");
        install_archive(&other, &stage, |_| Ok(())).unwrap();
        a.version = "2.0.0".into();
        let content = archive(&root, &a, &mut sources);
        let failed = prepare_archive(
            &content,
            &targets,
            &root.join("blocked"),
            &Default::default(),
            &Default::default(),
        );
        assert!(
            failed
                .err()
                .unwrap()
                .starts_with("installed_dependency_version_mismatch:")
        );
        assert!(is_installed(
            &targets.game_data,
            &a.id,
            &first.archive_sha256
        ));
        a.version = "1.1.0".into();
        let (next, stage) = plan(&root, &targets, &a, &mut sources, "compatible");
        install_archive(&next, &stage, |_| Ok(())).unwrap();
        assert!(is_installed(
            &targets.game_data,
            &b.id,
            &other.archive_sha256
        ));
    }
}

#[test]
fn legacy_receipt_migrates_and_registry_changes_abort_before_writes() {
    let (root, targets) = setup();
    let (mut manifest, mut sources) = fixture("building", true, false);
    let (first, stage) = plan(&root, &targets, &manifest, &mut sources, "first");
    install_archive(&first, &stage, |_| Ok(())).unwrap();
    let receipt = installed_receipt(&targets.game_data, &manifest.id);
    let mut record: serde_json::Value =
        serde_json::from_slice(&fs::read(&receipt).unwrap()).unwrap();
    record.as_object_mut().unwrap().remove("revision");
    fs::write(&receipt, serde_json::to_vec(&record).unwrap()).unwrap();
    let (same, stage) = plan(&root, &targets, &manifest, &mut sources, "legacy");
    assert_eq!(same.event().change, ModChange::Unchanged);
    install_archive(&same, &stage, |_| Ok(())).unwrap();
    manifest.version = "1.1.0".into();
    change_native(&mut manifest, &mut sources, b"later update");
    let (next, stage) = plan(&root, &targets, &manifest, &mut sources, "next");
    let before = fs::read(&receipt).unwrap();
    fs::write(&receipt, &serde_json::to_vec(&record).unwrap()).unwrap();
    assert_eq!(
        install_archive(&next, &stage, |_| Ok(())).unwrap_err(),
        "Installation registry changed"
    );
    assert!(first.files[0].destination.exists());
    assert!(!next.files[0].destination.exists());
    fs::write(&receipt, before).unwrap();
    install_archive(&next, &stage, |_| Ok(())).unwrap();
}

#[test]
fn changed_old_payload_is_never_silently_removed_by_update() {
    let (root, targets) = setup();
    let (mut manifest, mut sources) = fixture("building", true, false);
    let (first, stage) = plan(&root, &targets, &manifest, &mut sources, "first");
    install_archive(&first, &stage, |_| Ok(())).unwrap();
    fs::write(&first.files[0].destination, b"user modified old package").unwrap();
    change_native(&mut manifest, &mut sources, b"new package");
    let content = archive(&root, &manifest, &mut sources);
    assert_eq!(
        prepare_archive(
            &content,
            &targets,
            &root.join("blocked"),
            &Default::default(),
            &Default::default()
        )
        .err()
        .unwrap(),
        "Installed package changed"
    );
    assert_eq!(
        fs::read(&first.files[0].destination).unwrap(),
        b"user modified old package"
    );
}

#[test]
fn mixed_mod_update_preserves_previously_imported_and_modified_save() {
    let (root, targets) = setup();
    let (mut manifest, mut sources) = fixture("mixed", true, true);
    let (first, stage) = plan(&root, &targets, &manifest, &mut sources, "first");
    install_archive(&first, &stage, |_| Ok(())).unwrap();
    let imported = first
        .files
        .iter()
        .find(|f| f.target == Target::SaveFamily)
        .unwrap()
        .destination
        .clone();
    fs::write(&imported, b"user's progressed city").unwrap();
    manifest.version = "1.1.0".into();
    change_native(&mut manifest, &mut sources, b"new mixed native");
    let (next, stage) = plan(&root, &targets, &manifest, &mut sources, "next");
    install_archive(&next, &stage, |_| Ok(())).unwrap();
    assert_eq!(fs::read(&imported).unwrap(), b"user's progressed city");
    assert!(
        next.files
            .iter()
            .any(|f| f.target == Target::SaveFamily && f.destination != imported)
    );
}

#[test]
fn incoming_and_installed_conflicts_are_checked_for_updates() {
    for reverse in [false, true] {
        let (root, targets) = setup();
        let (mut a, mut sources) = fixture("building", true, false);
        let (first, stage) = plan(&root, &targets, &a, &mut sources, "a");
        install_archive(&first, &stage, |_| Ok(())).unwrap();
        let mut b = a.clone();
        b.id = "org.example.conflict".into();
        if reverse {
            b.runtime.conflicts.push(
                serde_json::from_value(serde_json::json!({"id":a.id,"version":">=2.0.0"})).unwrap(),
            );
        }
        let (other, stage) = plan(&root, &targets, &b, &mut sources, "b");
        install_archive(&other, &stage, |_| Ok(())).unwrap();
        a.version = "2.0.0".into();
        if !reverse {
            a.runtime.conflicts.push(
                serde_json::from_value(serde_json::json!({"id":b.id,"version":">=1.0.0"})).unwrap(),
            );
        }
        let content = archive(&root, &a, &mut sources);
        assert!(
            prepare_archive(
                &content,
                &targets,
                &root.join("blocked"),
                &Default::default(),
                &Default::default()
            )
            .err()
            .unwrap()
            .starts_with("declared_conflict:")
        );
        assert!(is_installed(
            &targets.game_data,
            &a.id,
            &first.archive_sha256
        ));
    }
}
