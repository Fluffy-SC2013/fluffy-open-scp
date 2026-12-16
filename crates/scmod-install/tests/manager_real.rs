//! Isolated package-byte acceptance; never modifies a live installation or launches the game.
use scmod_install::{archive_install::Targets, manager::*};
use std::{fs, path::PathBuf};

#[test]
#[ignore = "requires OPENSCP_MANAGER_ARCHIVE and the local archived launcher/panel fixtures"]
fn real_map_uses_manager_entry_and_inventory_failure_restores_all_target_bytes()
-> Result<(), String> {
    let archive =
        PathBuf::from(std::env::var_os("OPENSCP_MANAGER_ARCHIVE").ok_or("Missing archive")?);
    let verified = scmod::verify(
        fs::File::open(&archive).unwrap(),
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    let manifest = verified.manifest();
    let game = &manifest.runtime.game;
    let environment = Environment {
        platform: game.platforms[0].clone(),
        build_id: game.build_ids[0].clone(),
        products: game.required_products.iter().cloned().collect(),
    };
    let id = manifest.id.clone();
    let expected_dll = manifest
        .files
        .iter()
        .find(|f| f.path == scmod_install::native_8k::DLL)
        .ok_or("Fixture requires a bundled native 8K DLL")?
        .sha256
        .as_str()
        .to_owned();
    let root = PathBuf::from(std::env::var_os("TMP").unwrap())
        .join(format!("manager-real-{}", std::process::id()));
    let targets = Targets {
        game_data: root.join("SimCityData"),
        saves: root.join("saves"),
        updates: Default::default(),
    };
    for path in [&targets.game_data, &targets.saves, &root.join("SimCity")] {
        fs::create_dir_all(path).unwrap();
    }
    let source =
        PathBuf::from(std::env::var_os("OPENSCP_ARCHIVE").ok_or("Missing OPENSCP_ARCHIVE")?);
    let mut before = Vec::new();
    for (name, source_name) in [
        (
            "000_LauncherTweak.package",
            "000_LauncherTweak-c5069eb6.package",
        ),
        (
            "openscp-panel-runtime-v1.package",
            "openscp-panel-runtime-v1-037c514d.package",
        ),
    ] {
        let bytes = fs::read(source.join(source_name)).unwrap();
        fs::write(targets.game_data.join(name), &bytes).unwrap();
        before.push((name, bytes));
    }
    let mut catalog = Catalog::default();
    catalog.add(
        &archive,
        &environment,
        &Default::default(),
        &Default::default(),
    )?;
    let roots = vec![scmod::manifest::Dependency {
        id,
        version: format!("={}", manifest.version),
    }];
    let plan = resolve(&catalog, &roots, &targets, None)?;
    assert!(
        install(
            &plan,
            &targets,
            &root.join("fail"),
            &Default::default(),
            &Default::default(),
            |_, _, _| Err::<(), _>("inventory failure".into())
        )
        .unwrap_err()
        .contains("inventory failure")
    );
    for (name, bytes) in &before {
        assert_eq!(fs::read(targets.game_data.join(name)).unwrap(), *bytes);
    }
    assert!(!root.join("SimCity/d3d9.dll").exists());
    let plan = resolve(&catalog, &roots, &targets, None)?;
    install(
        &plan,
        &targets,
        &root.join("ok"),
        &Default::default(),
        &Default::default(),
        |_, _, _| Ok(()),
    )?;
    let dll = fs::read(root.join("SimCity/d3d9.dll")).unwrap();
    assert_eq!(scmod_install::digest(&dll), expected_dll);
    assert!(root.join(".openscp/mod-lock.json").is_file());
    // A later host-approved provider must survive reinstalling an older
    // archive. Use inert bytes to exercise policy without loading any code.
    let path = root.join("SimCity/d3d9.dll");
    let marker = b"synthetic compatible release r20";
    fs::write(&path, marker).unwrap();
    let mut plan = resolve(&catalog, &roots, &targets, None)?;
    let deploy = |graph: &Resolution, name: &str| {
        install(
            graph,
            &targets,
            &root.join(name),
            &Default::default(),
            &Default::default(),
            |_, _, _| Ok(()),
        )
    };
    assert!(
        deploy(&plan, "untrusted")
            .unwrap_err()
            .contains("Unrecognized SimCity/d3d9.dll")
    );
    assert_eq!(fs::read(&path).unwrap(), marker);
    plan.native_releases().unwrap().trust_release(
        "openscp.native-8k/2027-01-01-r20",
        &scmod_install::digest(marker),
    )?;
    deploy(&plan, "trusted")?;
    assert_eq!(fs::read(&path).unwrap(), marker);
    Ok(())
}
