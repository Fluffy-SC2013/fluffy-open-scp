#![cfg(feature = "save-context")]
use openscp_sdk::{launch::Options, save_context::*};
use std::{collections::BTreeMap, fs, io::Cursor, path::PathBuf};
const GROUPS: [&str; 3] = ["0000000000000001", "9a3b6720a2b84853", "9a3b6720cd3c03da"];
struct Fixture {
    root: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        // Parallel tests can observe the same clock tick on Windows. Only
        // clean up directories created exclusively by this fixture.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let tmp = PathBuf::from(std::env::var_os("TMP").expect("TMP must be project tmp"));
        let root = loop {
            let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = tmp.join(format!("save-context-{}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => break path,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create fixture directory {path:?}: {e}"),
            }
        };
        for instance in ["retail", "offline"] {
            fs::create_dir_all(root.join(instance).join("SimCityData")).unwrap();
            fs::create_dir_all(root.join(instance).join("SimCity")).unwrap();
            fs::write(
                root.join(instance).join("SimCity/SimCity.exe"),
                b"fixture, never executed",
            )
            .unwrap();
        }
        for (index, group) in GROUPS.iter().enumerate() {
            let region = root.join("Games").join(group).join("1");
            fs::create_dir_all(region.join("misc")).unwrap();
            fs::create_dir_all(region.join("1036")).unwrap();
            fs::write(region.join("misc/MetaData"),serde_json::to_vec(&serde_json::json!({
                "id":index+10,"boxId":100,"name":group,"boxes":[{"id":17,"uid":1036,"type":"CITY","name":group,"creator":{"id":1},"ticks":56}]
            })).unwrap()).unwrap();
            fs::write(region.join("1036/state_file_56_2.egb"), snapshot()).unwrap();
        }
        Self { root }
    }
    fn instance(&self, name: &str, user_id: Option<u32>) -> Instance {
        Instance::new(
            &self.root.join(name).join("SimCity/SimCity.exe"),
            &self.root.join(name).join("SimCityData"),
            &self.root.join("Games"),
            Options {
                no_updates: true,
                user_id,
            },
        )
        .unwrap()
    }
    fn context(&self, name: &str, index: usize) -> Context {
        let instance = self.instance(name, None);
        resolved(
            instance
                .resolve(&[instance.evidence(
                    GroupId::parse(GROUPS[index]).unwrap(),
                    EvidenceSource::ObservedGameAccess {
                        observation: "verified fixture identity".into(),
                    },
                )])
                .unwrap(),
        )
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn resolved(value: Resolution) -> Context {
    match value {
        Resolution::Resolved(context) => context,
        other => panic!("{other:?}"),
    }
}
fn snapshot() -> Vec<u8> {
    [
        20u32,
        12,
        34,
        1,
        111,
        222,
        0xc04182e4,
        1,
        333,
        444,
        56,
        78,
        1,
        3,
        0x12345678,
        4,
        1,
        (-2i32) as u32,
        3,
        4,
        6,
        0,
    ]
    .into_iter()
    .flat_map(u32::to_be_bytes)
    .collect()
}

#[cfg(feature = "save-share")]
#[test]
fn export_rechecks_the_selected_region_and_preserves_group_scope() {
    let f = Fixture::new();
    let ctx = f.context("retail", 0);
    let region = ctx.scan(Default::default()).unwrap().regions.remove(0);
    fs::create_dir(region.directory().join("0")).unwrap();
    fs::write(region.directory().join("0/state_file_56_3.egb"), snapshot()).unwrap();
    let captured = region.share().unwrap();
    assert_eq!(captured.summary().region_id, Some(10));
    set_creator(&f, 0, "Changed");
    assert!(matches!(region.share(), Err(Error::SelectionChanged)));
}

fn set_creator(f: &Fixture, index: usize, name: &str) {
    let path = f
        .root
        .join("Games")
        .join(GROUPS[index])
        .join("1/misc/MetaData");
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    value["creatorName"] = serde_json::json!(name);
    fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
}
#[test]
fn local_1911_convention_selects_groups_without_changing_default_identity_resolution() {
    let f = Fixture::new();
    set_creator(&f, 1, "Razor1911");
    fs::create_dir(f.root.join("Games").join(GROUPS[1]).join("empty-staging")).unwrap();
    set_creator(&f, 2, "cityxxl");
    let instance = f.instance("retail", None);
    assert!(matches!(
        instance.resolve(&[]).unwrap(),
        Resolution::Ambiguous { .. }
    ));
    let result = instance
        .resolve_local_edition(LocalEdition::Other, Default::default())
        .unwrap();
    assert_eq!(result.groups.len(), 3);
    let context = resolved(result.resolution);
    assert_eq!(context.group().as_str(), GROUPS[2]);
    let catalog = context.scan(Default::default()).unwrap();
    assert!(matches!(
        context.launch_city(&catalog.regions[0].cities[0], Default::default()),
        Err(Error::IdentityUnverified)
    ));
    assert_eq!(
        resolved(
            instance
                .resolve_local_edition(LocalEdition::Razor1911, Default::default())
                .unwrap()
                .resolution
        )
        .group()
        .as_str(),
        GROUPS[1]
    );
    assert_eq!(
        edition_for_creator("  razor1911 "),
        Some(LocalEdition::Razor1911)
    );
    assert_eq!(edition_for_creator("1911"), Some(LocalEdition::Razor1911));
    assert_eq!(edition_for_creator("player1911"), Some(LocalEdition::Other));
    assert_eq!(edition_for_creator(" "), None);
}
#[test]
fn local_edition_never_merges_multiple_other_profiles_or_guesses_missing_names() {
    let f = Fixture::new();
    let instance = f.instance("retail", None);
    assert!(matches!(
        instance
            .resolve_local_edition(LocalEdition::Other, Default::default())
            .unwrap()
            .resolution,
        Resolution::Unknown { .. }
    ));
    set_creator(&f, 1, "cityxxl");
    set_creator(&f, 2, "another-account");
    assert!(
        matches!(instance.resolve_local_edition(LocalEdition::Other, Default::default()).unwrap().resolution, Resolution::Ambiguous { candidates } if candidates.len()==2)
    );
    let path = f.root.join("Games").join(GROUPS[1]).join("1/misc/MetaData");
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    value["creator"] = serde_json::json!({"screenName":"Razor1911"});
    fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
    let result = instance
        .resolve_local_edition(LocalEdition::Razor1911, Default::default())
        .unwrap();
    assert!(matches!(result.resolution, Resolution::Unknown { .. }));
    assert!(
        result
            .groups
            .iter()
            .find(|g| g.candidate.group.as_str() == GROUPS[1])
            .unwrap()
            .edition
            .is_none()
    );
}

#[test]
fn unresolved_shared_root_never_merges_and_numeric_user_id_does_not_guess_a_group() {
    let f = Fixture::new();
    for name in ["retail", "offline"] {
        match f.instance(name, Some(1)).resolve(&[]).unwrap() {
            Resolution::Ambiguous { candidates } => assert_eq!(candidates.len(), 3),
            other => panic!("{other:?}"),
        }
    }
    for group in &GROUPS[1..] {
        fs::remove_dir_all(f.root.join("Games").join(group)).unwrap();
    }
    assert!(matches!(
        f.instance("retail", Some(1)).resolve(&[]).unwrap(),
        Resolution::Unknown { .. }
    ));
    fs::remove_dir_all(f.root.join("Games").join(GROUPS[0])).unwrap();
    assert!(matches!(
        f.instance("retail", None).resolve(&[]).unwrap(),
        Resolution::Unknown { .. }
    ));
}
#[test]
fn bindings_are_scoped_to_executable_root_and_launch_identity_and_conflicts_do_not_fallback() {
    let f = Fixture::new();
    let a = f.instance("retail", Some(1));
    let b = f.instance("offline", Some(1));
    let evidence = a.evidence(
        GroupId::parse(GROUPS[1]).unwrap(),
        EvidenceSource::ExplicitInstanceBinding,
    );
    assert!(matches!(
        b.resolve(&[evidence.clone()]).unwrap(),
        Resolution::Conflict { .. }
    ));
    assert!(matches!(
        f.instance("retail", Some(2))
            .resolve(&[evidence.clone()])
            .unwrap(),
        Resolution::Conflict { .. }
    ));
    let other = a.evidence(
        GroupId::parse(GROUPS[2]).unwrap(),
        EvidenceSource::ObservedGameAccess {
            observation: "host-verified test".into(),
        },
    );
    assert!(matches!(
        a.resolve(&[evidence, other]).unwrap(),
        Resolution::Conflict { .. }
    ));
    let missing = a.evidence(
        GroupId::parse("ffffffffffffffff").unwrap(),
        EvidenceSource::ExplicitInstanceBinding,
    );
    assert!(matches!(
        a.resolve(&[missing]).unwrap(),
        Resolution::Unknown { .. }
    ));
    for bad in ["../foo", "1", "9a3b6720a2b8485/", "gggggggggggggggg"] {
        assert!(GroupId::parse(bad).is_err());
    }
}
#[test]
fn a_verified_configuration_change_invalidates_context_before_scan_launch_and_install() {
    let f = Fixture::new();
    let instance = f.instance("retail", None);
    let config = f.root.join("verified-identity.json");
    let bytes = br#"{"group":"9a3b6720a2b84853"}"#;
    fs::write(&config, bytes).unwrap();
    let evidence = instance.evidence(
        GroupId::parse(GROUPS[1]).unwrap(),
        EvidenceSource::VerifiedUserConfiguration {
            source: config.clone(),
            sha256: scmod::Sha256Digest::of(bytes),
        },
    );
    let context = resolved(instance.resolve(&[evidence.clone()]).unwrap());
    let catalog = context.scan(Default::default()).unwrap();
    let city = &catalog.regions[0].cities[0];
    let archive = archive(&f);
    let plan = context
        .prepare_install(
            &archive,
            &f.root.join("staging"),
            BTreeMap::new(),
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
    let destination = plan.files()[0].destination.clone();
    fs::write(config, b"different identity configuration").unwrap();
    assert!(matches!(
        instance.resolve(&[evidence]).unwrap(),
        Resolution::Conflict { .. }
    ));
    assert!(matches!(
        context.scan(Default::default()),
        Err(Error::ContextChanged)
    ));
    assert!(matches!(
        context.launch_city(city, Default::default()),
        Err(Error::ContextChanged)
    ));
    assert!(matches!(
        plan.install(|_| Ok(serde_json::Value::Null)),
        Err(Error::ContextChanged)
    ));
    assert!(!destination.exists());
}
#[test]
fn same_box_ids_in_other_groups_cannot_cross_scan_preview_or_launch() {
    let f = Fixture::new();
    let a = f.context("retail", 1);
    let b = f.context("offline", 2);
    let catalog = a.scan(Default::default()).unwrap();
    assert!(catalog.issues.is_empty());
    assert_eq!(catalog.regions.len(), 1);
    assert_eq!(catalog.regions[0].summary.name.as_deref(), Some(GROUPS[1]));
    let city = &catalog.regions[0].cities[0];
    assert_eq!(
        a.preview_city(city, Default::default(), Default::default())
            .unwrap()
            .original_bytes(),
        snapshot()
    );
    let plan = a.launch_city(city, Default::default()).unwrap();
    assert_eq!(
        plan.target(),
        openscp_sdk::launch::Target::LoadBox(openscp_sdk::launch::BoxId::try_from(17).unwrap())
    );
    assert!(matches!(
        b.preview_city(city, Default::default(), Default::default()),
        Err(Error::OutsideContext)
    ));
    assert!(matches!(
        b.launch_city(city, Default::default()),
        Err(Error::OutsideContext)
    ));
    let mut metadata: serde_json::Value = serde_json::from_slice(
        &fs::read(catalog.regions[0].directory().join("misc/MetaData")).unwrap(),
    )
    .unwrap();
    metadata["id"] = serde_json::json!(999);
    fs::write(
        catalog.regions[0].directory().join("misc/MetaData"),
        serde_json::to_vec(&metadata).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        a.launch_city(city, Default::default()),
        Err(Error::SelectionChanged)
    ));
}
#[test]
fn an_explicit_browsing_selection_cannot_claim_the_game_will_launch_that_identity() {
    let f = Fixture::new();
    let instance = f.instance("retail", None);
    let context = resolved(
        instance
            .resolve(&[instance.evidence(
                GroupId::parse(GROUPS[1]).unwrap(),
                EvidenceSource::ExplicitInstanceBinding,
            )])
            .unwrap(),
    );
    let catalog = context.scan(Default::default()).unwrap();
    let city = &catalog.regions[0].cities[0];
    assert!(
        context
            .preview_city(city, Default::default(), Default::default())
            .is_ok()
    );
    assert!(matches!(
        context.launch_city(city, Default::default()),
        Err(Error::IdentityUnverified)
    ));
}
#[test]
fn corrupt_metadata_and_limits_remain_visible_without_reading_another_group() {
    let f = Fixture::new();
    let a = f.context("retail", 1);
    let broken = a.effective_save_root().join("broken");
    fs::create_dir(&broken).unwrap();
    fs::create_dir(broken.join("misc")).unwrap();
    fs::write(broken.join("misc/MetaData"), b"invalid").unwrap();
    let catalog = a.scan(Default::default()).unwrap();
    assert_eq!(catalog.regions.len(), 1);
    assert_eq!(catalog.issues.len(), 1);
    assert_eq!(catalog.issues[0].code, "save.invalid");
    assert!(matches!(
        a.scan(ScanLimits {
            max_regions: 1,
            ..Default::default()
        }),
        Err(Error::Limit(_))
    ));
}
struct Source(Vec<u8>);
impl scmod::ArtifactSource for Source {
    fn open(&mut self, _: &str) -> scmod::Result<Box<dyn std::io::Read + '_>> {
        Ok(Box::new(Cursor::new(&self.0)))
    }
}
fn archive(f: &Fixture) -> PathBuf {
    let bytes = snapshot();
    let hash = scmod::Sha256Digest::of(&bytes);
    let member = "payload/saves/city/1036/state_file_56_2.egb";
    let manifest:scmod::Manifest=serde_json::from_value(serde_json::json!({"format":"openscp.distribution","format_version":1,"id":"org.test.identity","version":"1.0.0","name":{"en-US":"Identity"},"content_kinds":["save"],"runtime":{"game":{"id":"simcity-2013","platforms":["windows-x86"],"build_ids":["test"],"required_products":["base"]}},
        "files":[{"path":member,"sha256":hash,"size":bytes.len(),"kind":"egb","role":"save-member","target":"save-family","family_id":"city"}],"save_families":[{"family_id":"city","install_policy":"new-save-import","members":[member]}]})).unwrap();
    let path = f.root.join("city.scmod");
    scmod::write(
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap(),
        &manifest,
        &mut Source(bytes),
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    path
}
#[test]
fn imports_and_updates_share_the_group_scope_and_rollback_preserves_other_identities() {
    let f = Fixture::new();
    let a = f.context("retail", 1);
    let archive = archive(&f);
    let plan = a
        .prepare_install(
            &archive,
            &f.root.join("stage1"),
            BTreeMap::new(),
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
    assert!(!plan.files().is_empty());
    let destination = plan.files()[0].destination.clone();
    assert!(destination.starts_with(a.effective_save_root()));
    assert!(!destination.starts_with(f.context("offline", 2).effective_save_root()));
    plan.install(|_| Ok(serde_json::Value::Null)).unwrap();
    assert_eq!(fs::read(destination).unwrap(), snapshot());
    let updates = [(
        "city".into(),
        scmod_install::archive_install::SaveUpdateTarget {
            directory: f.root.join("Games").join(GROUPS[2]).join("1"),
            region_id: "1".into(),
            city_id: "17".into(),
        },
    )]
    .into_iter()
    .collect();
    assert!(matches!(
        a.prepare_install(
            &archive,
            &f.root.join("bad-stage"),
            updates,
            &Default::default(),
            &Default::default()
        ),
        Err(Error::OutsideContext)
    ));
    let other = f.context("offline", 2);
    let failed = other
        .prepare_install(
            &archive,
            &f.root.join("stage2"),
            BTreeMap::new(),
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
    let destination = failed.files()[0].destination.clone();
    assert!(failed.install(|_| Err("inventory failed".into())).is_err());
    assert!(!destination.exists());
    assert_eq!(
        fs::read(
            f.root
                .join("Games")
                .join(GROUPS[0])
                .join("1/1036/state_file_56_2.egb")
        )
        .unwrap(),
        snapshot()
    );
}
#[test]
fn selected_group_updates_preserve_baseline_checks_and_common_install_events() {
    let f = Fixture::new();
    let context = f.context("retail", 1);
    let source = archive(&f);
    let mut manifest = scmod::read_manifest(fs::File::open(source).unwrap(), &Default::default())
        .unwrap()
        .manifest;
    let selected = context.effective_save_root().join("1");
    let family = &mut manifest.save_families[0];
    family.install_policy = scmod::manifest::SavePolicy::SaveUpdate;
    family.region_id = Some("11".into());
    family.city_id = Some("17".into());
    family.baseline_sha256 = Some(
        scmod_install::archive_install::save_fingerprint(&selected)
            .unwrap()
            .try_into()
            .unwrap(),
    );
    let mut bytes = snapshot();
    bytes.extend_from_slice(b"changed opaque tail");
    manifest.files[0].sha256 = scmod::Sha256Digest::of(&bytes);
    manifest.files[0].size = bytes.len() as u64;
    let source = f.root.join("update.scmod");
    scmod::write(
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&source)
            .unwrap(),
        &manifest,
        &mut Source(bytes.clone()),
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    let updates = || {
        [(
            "city".into(),
            scmod_install::archive_install::SaveUpdateTarget {
                directory: selected.clone(),
                region_id: "11".into(),
                city_id: "17".into(),
            },
        )]
        .into_iter()
        .collect()
    };
    let plan = context
        .prepare_install(
            &source,
            &f.root.join("update-stage"),
            updates(),
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
    fs::write(selected.join("changed-after-prepare"), b"changed").unwrap();
    assert!(plan.install(|_| Ok(serde_json::Value::Null)).is_err());
    assert_eq!(
        fs::read(selected.join("1036/state_file_56_2.egb")).unwrap(),
        snapshot()
    );
    fs::remove_file(selected.join("changed-after-prepare")).unwrap();
    context
        .prepare_install(
            &source,
            &f.root.join("update-stage2"),
            updates(),
            &Default::default(),
            &Default::default(),
        )
        .unwrap()
        .install_with_event(|event, files| {
            assert_eq!(event.current.id, "org.test.identity");
            assert!(!files.is_empty());
            Ok(serde_json::Value::Null)
        })
        .unwrap();
    assert_eq!(
        fs::read(selected.join("1036/state_file_56_2.egb")).unwrap(),
        bytes
    );
    assert_eq!(
        fs::read(
            f.root
                .join("Games")
                .join(GROUPS[2])
                .join("1/1036/state_file_56_2.egb")
        )
        .unwrap(),
        snapshot()
    );
}
#[cfg(windows)]
#[test]
fn a_group_replaced_by_a_junction_or_symlink_is_not_followed() {
    use std::os::windows::fs::symlink_dir;
    let f = Fixture::new();
    let context = f.context("retail", 1);
    let group = f.root.join("Games").join(GROUPS[1]);
    fs::rename(&group, f.root.join("moved-group")).unwrap();
    match symlink_dir(f.root.join("Games").join(GROUPS[2]), &group) {
        Ok(()) => {
            assert!(matches!(
                context.scan(Default::default()),
                Err(Error::OutsideContext)
            ));
            fs::remove_dir(group).unwrap();
        }
        Err(error) if error.raw_os_error() == Some(1314) => {
            /* Unprivileged Windows host: disappearance is still rejected. */
            assert!(context.scan(Default::default()).is_err());
        }
        Err(error) => panic!("{error}"),
    }
}

#[test]
fn content_preflight_preserves_effective_order_identity_and_live_bindings() {
    use Activation::*;
    use openscp_sdk::distribution::Sha256Digest;
    let f = Fixture::new();
    let ctx = f.context("retail", 0);
    let city = ctx
        .scan(Default::default())
        .unwrap()
        .regions
        .remove(0)
        .cities
        .remove(0);
    let path = f
        .root
        .join("Games")
        .join(GROUPS[0])
        .join("1/1036/state_file_56_2.egb");
    let original = fs::read(&path).unwrap();
    let mut plan = ContentPlan {
        resources: vec![
            ResourceBinding {
                tgi: (1, 2, 3),
                digest: Sha256Digest::of(b"unit"),
                source: BindingSource::Package,
            },
            ResourceBinding {
                tgi: (1, 2, 4),
                digest: Sha256Digest::of(b"model"),
                source: BindingSource::Memory,
            },
        ],
        recipes: BTreeMap::from([("building".into(), "1".into())]),
        providers: BTreeMap::from([("renderer".into(), "2".into())]),
    };
    let lock = ctx
        .capture_content_lock(&city, Default::default(), &plan)
        .unwrap();
    let saved = lock.digest();
    assert_eq!(saved, Sha256Digest::of(lock.record()));
    let check = |candidate: &ContentPlan, phase: Activation<'_>| {
        ctx.preflight_content(&city, Default::default(), candidate, Some(&saved), phase)
    };
    assert!(check(&plan, BeforeLaunch).unwrap().is_some());
    assert!(check(&plan, Running(&saved)).unwrap().is_none());
    assert!(matches!(
        ctx.preflight_content(&city, Default::default(), &plan, None, BeforeLaunch),
        Err(BindingError::UnknownSave)
    ));
    for other in [f.context("offline", 0), f.context("retail", 1)] {
        let selected = other
            .scan(Default::default())
            .unwrap()
            .regions
            .remove(0)
            .cities
            .remove(0);
        assert!(matches!(
            other.preflight_content(
                &selected,
                Default::default(),
                &plan,
                Some(&saved),
                BeforeLaunch
            ),
            Err(BindingError::Changed)
        ));
    }
    for change in [
        |p: &mut ContentPlan| p.resources.swap(0, 1),
        |p: &mut ContentPlan| {
            p.resources.remove(0);
        },
        |p: &mut ContentPlan| p.resources[0].source = BindingSource::Memory,
        |p: &mut ContentPlan| p.resources[0].digest = Sha256Digest::of(b"changed"),
        |p: &mut ContentPlan| p.providers.clear(),
        |p: &mut ContentPlan| p.recipes.clear(),
    ] {
        let mut candidate = plan.clone();
        change(&mut candidate);
        assert!(matches!(
            check(&candidate, BeforeLaunch),
            Err(BindingError::Changed)
        ));
        assert!(matches!(
            check(&candidate, Running(&saved)),
            Err(BindingError::LiveChange)
        ));
    }
    plan.resources[1].tgi = plan.resources[0].tgi;
    assert!(matches!(
        check(&plan, BeforeLaunch),
        Err(BindingError::DuplicateResource(_))
    ));
    assert_eq!(fs::read(path).unwrap(), original);
}
