use super::*;

fn setup_security() -> (PathBuf, Targets) {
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
#[test]
fn save_payloads_cannot_drop_scripts_binaries_or_disguised_executables() {
    for (name, bytes) in [
        ("run.cmd", b"echo bad".as_slice()),
        ("tool.dll", b"data"),
        ("safe.dat", b"MZexecutable"),
        ("metadata", b"#!/bin/sh\necho bad"),
    ] {
        let (root, targets) = setup_security();
        let (mut manifest, mut sources) = fixture("save", false, true);
        let file = manifest
            .files
            .iter_mut()
            .find(|f| f.kind == FileKind::SaveMetadata)
            .unwrap();
        let old = file.path.clone();
        let new = format!("payload/saves/city-a/{name}");
        file.path = new.clone();
        file.kind = FileKind::Opaque;
        file.size = bytes.len() as u64;
        file.sha256 = Sha256Digest::of(bytes);
        sources.0.remove(&old);
        sources.0.insert(new.clone(), bytes.to_vec());
        for member in &mut manifest.save_families[0].members {
            if *member == old {
                *member = new.clone();
            }
        }
        let path = archive(&root, &manifest, &mut sources);
        let reason = prepare_archive(
            &path,
            &targets,
            &root.join("stage"),
            &Default::default(),
            &Default::default(),
        )
        .err()
        .unwrap();
        assert!(reason.starts_with("security_"), "{reason}");
        assert_eq!(fs::read_dir(&targets.saves).unwrap().count(), 0);
    }
}
#[test]
fn predictable_staging_hardlink_is_never_truncated_and_public_plan_tampering_fails() {
    let (root, targets) = setup_security();
    let (manifest, mut sources) = fixture("building", true, false);
    let path = archive(&root, &manifest, &mut sources);
    let staging = root.join("stage");
    fs::create_dir(&staging).unwrap();
    let victim = root.join("victim");
    fs::write(&victim, b"preserve me").unwrap();
    fs::hard_link(&victim, staging.join("archive-payload-0")).unwrap();
    let mut plan = prepare_archive(
        &path,
        &targets,
        &staging,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    assert_eq!(fs::read(&victim).unwrap(), b"preserve me");
    assert_eq!(plan.security().policy, scmod_install::security::POLICY);
    assert!(!plan.security().install_hooks);
    assert!(!plan.security().game_content_sandboxed);
    plan.files[0].destination = victim.clone();
    assert_eq!(
        install_archive(&plan, &staging, |_| Ok(())).unwrap_err(),
        "security_plan_changed"
    );
    assert_eq!(fs::read(victim).unwrap(), b"preserve me");
    assert_eq!(fs::read_dir(&targets.game_data).unwrap().count(), 0);
}
#[test]
fn forged_receipt_paths_and_reserved_installer_identities_are_rejected() {
    let (root, targets) = setup_security();
    let (mut manifest, mut sources) = fixture("building", true, false);
    let path = archive(&root, &manifest, &mut sources);
    let stage = root.join("stage");
    let plan = prepare_archive(
        &path,
        &targets,
        &stage,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    install_archive(&plan, &stage, |_| Ok(())).unwrap();
    let receipt = installed_receipt(&targets.game_data, &manifest.id);
    let mut row: serde_json::Value = serde_json::from_slice(&fs::read(&receipt).unwrap()).unwrap();
    let victim = root.join("victim");
    fs::write(&victim, b"not a dependency").unwrap();
    row["files"][0]["destination"] = serde_json::json!(targets.game_data.join("../victim"));
    row["files"][0]["sha256"] = serde_json::json!(Sha256Digest::of(b"not a dependency"));
    fs::write(&receipt, serde_json::to_vec(&row).unwrap()).unwrap();
    assert!(!is_installed(
        &targets.game_data,
        &manifest.id,
        &plan.archive_sha256
    ));
    manifest.id = "org.openscp.panel-runtime".into();
    let path = archive(&root, &manifest, &mut sources);
    assert_eq!(
        prepare_archive(
            &path,
            &targets,
            &root.join("reserved"),
            &Default::default(),
            &Default::default()
        )
        .err()
        .unwrap(),
        "security_reserved_identity"
    );
}
#[cfg(unix)]
#[test]
fn linked_staging_root_cannot_redirect_installer_writes() {
    let (root, targets) = setup_security();
    let (manifest, mut sources) = fixture("building", true, false);
    let path = archive(&root, &manifest, &mut sources);
    let outside = root.join("outside");
    fs::create_dir(&outside).unwrap();
    let stage = root.join("stage");
    std::os::unix::fs::symlink(&outside, &stage).unwrap();
    assert!(
        prepare_archive(
            &path,
            &targets,
            &stage,
            &Default::default(),
            &Default::default()
        )
        .is_err()
    );
    assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
}

#[test]
fn legacy_shared_snapshots_do_not_pin_mutable_files_or_weaken_package_checks() {
    let (root, targets) = setup_security();
    let game = targets.game_data.canonicalize().unwrap();
    let (manifest, mut sources) = fixture("building", true, false);
    let path = archive(&root, &manifest, &mut sources);
    let stage = root.join("install");
    let plan = prepare_archive(
        &path,
        &targets,
        &stage,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    install_archive(&plan, &stage, |_| Ok(())).unwrap();
    let receipt = installed_receipt(&game, &manifest.id);
    let mut row: serde_json::Value = serde_json::from_slice(&fs::read(&receipt).unwrap()).unwrap();
    let dll = game.parent().unwrap().join("SimCity/d3d9.dll");
    fs::create_dir_all(dll.parent().unwrap()).unwrap();
    fs::write(&dll, b"externally upgraded").unwrap();
    row["files"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "target":"none", "archive_path":"payload/runtime/d3d9.dll",
            "destination":dll, "sha256":Sha256Digest::of(b"previous release")
        }));
    let check = |value: &serde_json::Value| {
        fs::write(&receipt, serde_json::to_vec(value).unwrap()).unwrap();
        is_installed(&game, &manifest.id, &plan.archive_sha256)
    };
    assert!(check(&row));
    let mut forged = row.clone();
    forged["files"][1]["destination"] = row["files"][0]["destination"].clone();
    assert!(!check(&forged));
    forged = row.clone();
    forged["files"][1]["archive_path"] = serde_json::json!("payload/runtime/other.dll");
    assert!(!check(&forged));
    fs::write(&plan.files[0].destination, b"tampered").unwrap();
    assert!(!check(&row));
}
