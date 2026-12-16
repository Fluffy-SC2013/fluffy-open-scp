use super::*;
use scmod_install::manager::*;
fn setup_manager() -> (PathBuf, Targets, Environment) {
    let root = root();
    let targets = Targets {
        game_data: root.join("game/SimCityData"),
        saves: root.join("saves"),
        updates: BTreeMap::new(),
    };
    fs::create_dir_all(&targets.game_data).unwrap();
    fs::create_dir_all(&targets.saves).unwrap();
    let (manifest, _) = fixture("building", true, false);
    let game = manifest.runtime.game;
    (
        root,
        targets,
        Environment {
            platform: game.platforms[0].clone(),
            build_id: game.build_ids[0].clone(),
            products: game.required_products.into_iter().collect(),
        },
    )
}
fn add(
    catalog: &mut Catalog,
    root: &std::path::Path,
    env: &Environment,
    id: &str,
    version: &str,
    requires: &[(&str, &str)],
) -> PathBuf {
    let (mut manifest, mut sources) = fixture("building", true, false);
    manifest.id = id.into();
    manifest.version = version.into();
    manifest.runtime.requires = requires
        .iter()
        .map(|(id, v)| Dependency {
            id: (*id).into(),
            version: (*v).into(),
        })
        .collect();
    let dir = root.join(format!("{id}-{version}"));
    fs::create_dir_all(&dir).unwrap();
    let path = archive(&dir, &manifest, &mut sources);
    catalog
        .add(&path, env, &Default::default(), &Default::default())
        .unwrap();
    path
}
fn request(id: &str) -> Vec<Dependency> {
    vec![Dependency {
        id: id.into(),
        version: ">=1.0.0".into(),
    }]
}
#[test]
fn conflicting_archive_identity_requires_an_explicit_content_pin() {
    let (root, targets, env) = setup_manager();
    let mut catalog = Catalog::default();
    add(&mut catalog, &root, &env, "org.test.app", "1.0.0", &[]);
    let (mut manifest, mut sources) = fixture("building", true, false);
    manifest.id = "org.test.app".into();
    // Different manifest content, same ID and version, without altering native bytes.
    manifest
        .name
        .insert("en-US".into(), "Other publisher content".into());
    let dir = root.join("other-content");
    fs::create_dir(&dir).unwrap();
    let path = archive(&dir, &manifest, &mut sources);
    catalog
        .add(&path, &env, &Default::default(), &Default::default())
        .unwrap();
    assert!(
        resolve(&catalog, &request("org.test.app"), &targets, None)
            .err()
            .unwrap()
            .starts_with("security_ambiguous_identity")
    );
    let archive = scmod::verify(
        fs::File::open(&path).unwrap(),
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    let hash = archive.report().archive_sha256.as_str();
    catalog.pin("org.test.app", hash).unwrap();
    let plan = resolve(&catalog, &request("org.test.app"), &targets, None).unwrap();
    assert_eq!(plan.lock().packages["org.test.app"].archive_sha256, hash);
}
#[test]
fn graph_budgets_and_lock_preimages_are_checked_before_any_deployment() {
    let (root, targets, env) = setup_manager();
    let mut catalog = Catalog::default();
    add(
        &mut catalog,
        &root,
        &env,
        "org.test.app",
        "1.0.0",
        &[("org.test.lib", ">=1.0.0")],
    );
    add(&mut catalog, &root, &env, "org.test.lib", "1.0.0", &[]);
    let plan = resolve(&catalog, &request("org.test.app"), &targets, None).unwrap();
    let limits = scmod::Limits {
        max_files: 1,
        ..Default::default()
    };
    assert_eq!(
        install(
            &plan,
            &targets,
            &root.join("budget"),
            &limits,
            &Default::default(),
            |_, _, _| Ok(())
        )
        .unwrap_err(),
        "security_graph_budget"
    );
    assert_eq!(fs::read_dir(&targets.game_data).unwrap().count(), 0);
    let directory = targets.game_data.parent().unwrap().join(".openscp");
    fs::create_dir_all(&directory).unwrap();
    fs::write(
        directory.join("mod-lock.json"),
        serde_json::to_vec(plan.lock()).unwrap(),
    )
    .unwrap();
    assert_eq!(read_lock(&targets).unwrap().as_ref(), Some(plan.lock()));
    assert_eq!(
        install(
            &plan,
            &targets,
            &root.join("stale-lock"),
            &Default::default(),
            &Default::default(),
            |_, _, _| Ok(())
        )
        .unwrap_err(),
        "registry_changed"
    );
    assert_eq!(fs::read_dir(&targets.game_data).unwrap().count(), 0);
}
#[test]
fn graph_resolves_transitive_versions_freezes_and_rolls_back_all_packages() {
    let (root, targets, env) = setup_manager();
    let mut catalog = Catalog::default();
    add(
        &mut catalog,
        &root,
        &env,
        "org.test.app",
        "1.0.0",
        &[("org.test.lib", "<2.0.0")],
    );
    add(&mut catalog, &root, &env, "org.test.lib", "2.0.0", &[]);
    add(&mut catalog, &root, &env, "org.test.lib", "1.5.0", &[]);
    let resolution = resolve(&catalog, &request("org.test.app"), &targets, None).unwrap();
    assert_eq!(resolution.lock().packages["org.test.lib"].version, "1.5.0");
    let frozen = resolution.lock().clone();
    assert!(resolve(&catalog, &request("org.test.app"), &targets, Some(&frozen)).is_ok());
    let result = install(
        &resolution,
        &targets,
        &root.join("failed"),
        &Default::default(),
        &Default::default(),
        |_, events, _| {
            assert_eq!(events.len(), 2);
            Err::<(), _>("host inventory failed".into())
        },
    );
    let reason = result.unwrap_err();
    assert!(reason.contains("host inventory failed"), "{reason}");
    assert!(!installed_receipt(&targets.game_data, "org.test.lib").exists());
    assert!(!installed_receipt(&targets.game_data, "org.test.app").exists());
    let resolution = resolve(&catalog, &request("org.test.app"), &targets, None).unwrap();
    install(
        &resolution,
        &targets,
        &root.join("success"),
        &Default::default(),
        &Default::default(),
        |lock, events, _| {
            assert_eq!(lock, &frozen);
            assert_eq!(events[0].current.id, "org.test.lib");
            Ok(())
        },
    )
    .unwrap();
    assert!(installed_receipt(&targets.game_data, "org.test.app").exists());
}
#[test]
fn missing_cycles_stale_archives_and_incompatible_games_fail() {
    let (root, targets, mut env) = setup_manager();
    let mut catalog = Catalog::default();
    let path = add(
        &mut catalog,
        &root,
        &env,
        "org.test.app",
        "1.0.0",
        &[("org.test.lib", ">=1.0.0")],
    );
    assert!(resolve(&catalog, &request("org.test.app"), &targets, None).is_err());
    add(
        &mut catalog,
        &root,
        &env,
        "org.test.lib",
        "1.0.0",
        &[("org.test.app", ">=1.0.0")],
    );
    assert!(
        resolve(&catalog, &request("org.test.app"), &targets, None)
            .err()
            .unwrap()
            .starts_with("dependency_cycle")
    );
    env.build_id = "unknown".into();
    assert!(
        Catalog::default()
            .add(&path, &env, &Default::default(), &Default::default())
            .unwrap_err()
            .starts_with("game_incompatible")
    );
}

#[test]
fn coordinated_upgrade_honors_final_graph_and_preserves_previous_lock_on_failure() {
    let (root, targets, env) = setup_manager();
    let mut catalog = Catalog::default();
    add(
        &mut catalog,
        &root,
        &env,
        "org.test.app",
        "1.0.0",
        &[("org.test.lib", "=1.0.0")],
    );
    add(&mut catalog, &root, &env, "org.test.lib", "1.0.0", &[]);
    let plan = resolve(&catalog, &request("org.test.app"), &targets, None).unwrap();
    install(
        &plan,
        &targets,
        &root.join("v1"),
        &Default::default(),
        &Default::default(),
        |_, _, _| Ok(()),
    )
    .unwrap();
    let lock_path = targets
        .game_data
        .parent()
        .unwrap()
        .join(".openscp/mod-lock.json");
    let old = fs::read(&lock_path).unwrap();
    add(
        &mut catalog,
        &root,
        &env,
        "org.test.app",
        "2.0.0",
        &[("org.test.lib", "=2.0.0")],
    );
    add(&mut catalog, &root, &env, "org.test.lib", "2.0.0", &[]);
    let plan = resolve(&catalog, &request("org.test.app"), &targets, None).unwrap();
    assert_eq!(plan.lock().packages["org.test.lib"].version, "2.0.0");
    assert!(
        install(
            &plan,
            &targets,
            &root.join("v2-fail"),
            &Default::default(),
            &Default::default(),
            |_, _, _| Err::<(), _>("fail".into())
        )
        .is_err()
    );
    assert_eq!(fs::read(&lock_path).unwrap(), old);
    let receipt: serde_json::Value = serde_json::from_slice(
        &fs::read(installed_receipt(&targets.game_data, "org.test.lib")).unwrap(),
    )
    .unwrap();
    assert_eq!(receipt["version"], "1.0.0");
    let plan = resolve(&catalog, &request("org.test.app"), &targets, None).unwrap();
    install(
        &plan,
        &targets,
        &root.join("v2"),
        &Default::default(),
        &Default::default(),
        |_, _, _| Ok(()),
    )
    .unwrap();
    assert_ne!(fs::read(lock_path).unwrap(), old);
}

#[test]
fn mutated_archive_and_frozen_hash_are_rejected_before_installation() {
    let (root, targets, env) = setup_manager();
    let mut catalog = Catalog::default();
    let path = add(&mut catalog, &root, &env, "org.test.app", "1.0.0", &[]);
    let plan = resolve(&catalog, &request("org.test.app"), &targets, None).unwrap();
    let mut frozen = plan.lock().clone();
    frozen
        .packages
        .get_mut("org.test.app")
        .unwrap()
        .archive_sha256 = "a".repeat(64);
    assert!(resolve(&catalog, &request("org.test.app"), &targets, Some(&frozen)).is_err());
    fs::write(path, b"changed archive").unwrap();
    assert!(
        install(
            &plan,
            &targets,
            &root.join("changed"),
            &Default::default(),
            &Default::default(),
            |_, _, _| Ok(())
        )
        .is_err()
    );
    assert!(!installed_receipt(&targets.game_data, "org.test.app").exists());
}

#[test]
fn optional_and_reverse_conflicts_constrain_the_whole_instance() {
    let (root, targets, env) = setup_manager();
    for optional in [false, true] {
        let mut catalog = Catalog::default();
        add(&mut catalog, &root, &env, "org.test.app", "1.0.0", &[]);
        let (mut manifest, mut sources) = fixture("building", true, false);
        manifest.id = "org.test.other".into();
        let dependency = Dependency {
            id: "org.test.app".into(),
            version: if optional { "<1.0.0" } else { ">=1.0.0" }.into(),
        };
        if optional {
            manifest.runtime.optional.push(dependency);
        } else {
            manifest.runtime.conflicts.push(dependency);
        }
        let dir = root.join(format!("other-{optional}"));
        fs::create_dir(&dir).unwrap();
        let path = archive(&dir, &manifest, &mut sources);
        catalog
            .add(&path, &env, &Default::default(), &Default::default())
            .unwrap();
        let mut roots = request("org.test.app");
        roots.extend(request("org.test.other"));
        assert!(resolve(&catalog, &roots, &targets, None).is_err());
        // An absent optional dependency is never automatically installed.
        assert!(resolve(&catalog, &request("org.test.other"), &targets, None).is_ok());
    }
}

#[test]
fn cached_graph_fetches_transitive_archives_only_when_not_installed() {
    let (root, targets, env) = setup_manager();
    let mut registry = Catalog::default();
    let mut hints = Vec::new();
    for (id, deps) in [
        ("org.test.lib", vec![("org.test.base", ">=1.0.0")]),
        ("org.test.base", vec![]),
    ] {
        let path = add(&mut registry, &root, &env, id, "1.0.0", &deps);
        let hash = scmod_install::digest(&fs::read(&path).unwrap());
        hints.push((id.to_owned(), hash, path, false));
    }
    for i in 0..2 {
        let mut catalog = Catalog::default();
        let id = format!("org.test.app{i}");
        add(
            &mut catalog,
            &root,
            &env,
            &id,
            "1.0.0",
            &[("org.test.lib", ">=1.0.0")],
        );
        let graph = catalog
            .resolve_cached(
                request(&id).remove(0),
                &targets,
                &env,
                &Default::default(),
                &Default::default(),
                hints.clone().into_iter(),
            )
            .unwrap();
        let order: Vec<_> = graph.deployments().map(|(id, _)| id).collect();
        if i == 0 {
            assert_eq!(order, ["org.test.base", "org.test.lib", &id]);
        } else {
            assert_eq!(order, [&id]);
        }
        install(
            &graph,
            &targets,
            &root.join(format!("stage{i}")),
            &Default::default(),
            &Default::default(),
            |_, _, _| Ok(()),
        )
        .unwrap();
        if i == 0 {
            for (_, _, path, _) in &hints {
                fs::remove_file(path).unwrap();
            }
        }
    }
}

#[test]
fn portable_export_preserves_platform_products_and_explicit_pins() {
    let (root, _, mut env) = setup_manager();
    let (mut manifest, mut sources) = fixture("building", true, false);
    let label = "openscp-local-development";
    manifest.runtime.game.build_ids = vec![label.into()];
    let dir = root.join("Community maps 地图");
    fs::create_dir_all(&dir).unwrap();
    let path = archive(&dir, &manifest, &mut sources);
    let check = |env: &Environment| {
        Catalog::default().add(&path, env, &Default::default(), &Default::default())
    };
    for build in ["", "arbitrary-build", label] {
        env.build_id = build.into();
        check(&env).unwrap();
    }
    env.build_id = "another-build".into();
    let platform = std::mem::replace(&mut env.platform, "other".into());
    assert!(check(&env).unwrap_err().starts_with("game_incompatible"));
    env.platform = platform;
    let products = std::mem::take(&mut env.products);
    assert!(check(&env).unwrap_err().starts_with("game_incompatible"));
    env.products = products;
    manifest.runtime.game.build_ids.push("specific-build".into());
    let (_, mut other) = fixture("building", true, false);
    let pinned = archive(&root, &manifest, &mut other);
    assert!(Catalog::default()
        .add(&pinned, &env, &Default::default(), &Default::default())
        .unwrap_err().starts_with("game_incompatible"));
}
