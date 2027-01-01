#![cfg(feature = "llm-offline")]
use openscp_sdk::{
    ResourceId,
    extension_host::{
        BuildBindings, OfflineInputs, ToolContext, ToolRegistry, sdk_tools_for,
        sdk_tools_with_builds,
    },
    extensions::{ToolEffect, ToolError, ToolOutput},
    map::transport,
    package,
    save::Save,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
const OWNER: &str = "fixture";
const REV: &str = "r1";
const ROUTES: &str = "openscp.map.build-routes";
const WRITE: &str = "openscp.artifact.write";
fn dir() -> tempfile::TempDir {
    let root = std::env::var_os("TMP")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp/sdk-mcp-map-20270101")
        });
    fs::create_dir_all(&root).unwrap();
    tempfile::tempdir_in(root).unwrap()
}
fn bindings(out: &Path) -> BuildBindings {
    let mut config = BuildBindings::new(REV);
    config.output = Some(out.to_owned());
    config
}
fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(30)
}
fn authorized<'a>(r: &'a ToolRegistry, build: &str) -> ToolContext<'a> {
    let mut ctx = r.context(OWNER, Some(REV), deadline());
    ctx.grant(build, 1, ToolEffect::Build).unwrap();
    ctx.grant(WRITE, 1, ToolEffect::Write).unwrap();
    ctx
}
fn run(ctx: &ToolContext<'_>, id: &str, args: Value) -> Result<ToolOutput, ToolError> {
    let call = ctx.bind(
        &format!("{}_v1", id.replace('.', "_")),
        "call",
        args.to_string().as_bytes(),
    )?;
    ctx.execute(&call).outcome
}
fn routes(id: u32) -> Value {
    json!({"routes":[{"entryId":id,"vertices":[[0,0,0],[64,0,0]]}],"smooth":false})
}
fn write(ctx: &ToolContext<'_>, artifact: &ToolOutput) -> Result<ToolOutput, ToolError> {
    assert_eq!(artifact.artifacts[0], artifact.data["artifactId"]);
    run(ctx, WRITE, json!({"artifactId":artifact.artifacts[0]}))
}
#[test]
fn only_offline_destinations_and_current_session_artifacts_are_accepted() {
    let d = dir();
    for name in ["SimCityData", "SimCityUserData"] {
        let live = d.path().join(name);
        fs::create_dir(&live).unwrap();
        let config = bindings(&live.join("candidate.bin"));
        assert!(matches!(
            sdk_tools_with_builds(OWNER, Default::default(), config),
            Err(ToolError::Failed{reason}) if reason == "artifact.invalid_destination"
        ));
        assert_eq!(fs::read_dir(live).unwrap().count(), 0);
    }
    let path = d.path().join("routes.bin");
    let first = sdk_tools_with_builds(OWNER, Default::default(), bindings(&path)).unwrap();
    let second = sdk_tools_with_builds(OWNER, Default::default(), bindings(&path)).unwrap();
    let ctx = authorized(&first, ROUTES);
    let candidate = run(&ctx, ROUTES, routes(1)).unwrap();
    assert!(write(&authorized(&second, ROUTES), &candidate).is_err());
    assert!(run(&ctx, ROUTES, routes(0)).is_err());
    assert!(write(&ctx, &candidate).is_err());
    assert!(!path.exists());
}

#[test]
fn separate_grants_scope_and_live_revision_are_required() {
    let d = dir();
    let path = d.path().join("out.bin");
    let cfg = bindings(&path);
    let revision = cfg.revision.clone();
    let r = sdk_tools_with_builds(OWNER, Default::default(), cfg).unwrap();
    let read = sdk_tools_for(OWNER, Default::default()).unwrap();
    assert!(read.inventory().all(|s| s.effect == ToolEffect::Read));
    let mut ctx = r.context(OWNER, None, deadline());
    assert_eq!(
        ctx.grant(ROUTES, 1, ToolEffect::Build),
        Err(ToolError::StaleRevision)
    );
    assert_eq!(
        ctx.grant(WRITE, 1, ToolEffect::Write),
        Err(ToolError::StaleRevision)
    );
    let mut other = r.context("other", Some(REV), deadline());
    other.grant(ROUTES, 1, ToolEffect::Build).unwrap();
    assert_eq!(run(&other, ROUTES, routes(1)), Err(ToolError::Unauthorized));
    let mut ctx = r.context(OWNER, Some(REV), deadline());
    assert_eq!(
        ctx.grant(ROUTES, 1, ToolEffect::Read),
        Err(ToolError::Unauthorized)
    );
    ctx.grant(ROUTES, 1, ToolEffect::Build).unwrap();
    let artifact = run(&ctx, ROUTES, routes(1)).unwrap();
    assert_eq!(write(&ctx, &artifact), Err(ToolError::Unauthorized));
    ctx.grant(WRITE, 1, ToolEffect::Write).unwrap();
    let forged = json!({"artifactId":artifact.artifacts[0],"path":"other.bin"});
    assert!(matches!(
        run(&ctx, WRITE, forged),
        Err(ToolError::InvalidInput { .. })
    ));
    *revision.write().unwrap() = "r2".into();
    assert_eq!(write(&ctx, &artifact), Err(ToolError::StaleRevision));
    let mut newer = r.context(OWNER, Some("r2"), deadline());
    newer.grant(WRITE, 1, ToolEffect::Write).unwrap();
    assert_eq!(write(&newer, &artifact), Err(ToolError::StaleRevision));
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 0);
}
#[test]
fn only_the_latest_artifact_can_be_published_and_never_overwritten() {
    let d = dir();
    let path = d.path().join("out.bin");
    let r = sdk_tools_with_builds(OWNER, Default::default(), bindings(&path)).unwrap();
    let ctx = authorized(&r, ROUTES);
    let first = run(&ctx, ROUTES, routes(1)).unwrap();
    let second = run(&ctx, ROUTES, routes(2)).unwrap();
    assert!(write(&ctx, &first).is_err());
    assert!(!path.exists());
    let out = write(&ctx, &second).unwrap();
    assert_eq!(out.data["verified"], true);
    let bytes = fs::read(&path).unwrap();
    assert_eq!(transport::decode_paths(&bytes).unwrap()[0].entry_id, 2);
    assert_eq!(
        out.data["sha256"],
        openscp_sdk::distribution::Sha256Digest::of(&bytes).as_str()
    );
    assert!(write(&ctx, &second).is_err());
    let next = run(&ctx, ROUTES, routes(3)).unwrap();
    assert_eq!(
        write(&ctx, &next),
        Err(ToolError::Failed {
            reason: "artifact.exists".into()
        })
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
}
#[test]
fn cancelled_or_revoked_calls_cannot_export() {
    let d = dir();
    let path = d.path().join("out.bin");
    let r = sdk_tools_with_builds(OWNER, Default::default(), bindings(&path)).unwrap();
    let mut ctx = authorized(&r, ROUTES);
    let artifact = run(&ctx, ROUTES, routes(1)).unwrap();
    let call = ctx
        .bind(
            "openscp_artifact_write_v1",
            "export",
            json!({"artifactId":artifact.artifacts[0]})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
    assert!(ctx.revoke(WRITE, 1));
    assert_eq!(ctx.execute(&call).outcome, Err(ToolError::Unauthorized));
    ctx.grant(WRITE, 1, ToolEffect::Write).unwrap();
    ctx.cancel();
    assert_eq!(ctx.execute(&call).outcome, Err(ToolError::Cancelled));
    assert!(!path.exists());
}
#[test]
fn custom_region_inputs_are_closed_and_validated_before_compilation() {
    use openscp_sdk::{extension_host::CoastalSources, properties::region_authoring::RegionLocale};
    let d = dir();
    let src = d.path().join("empty.package");
    fs::write(
        &src,
        package::write_uncompressed_overlay(&[package::OverlayEntry::new(
            ResourceId {
                type_id: 1,
                group: 2,
                instance: 3,
            },
            vec![0],
        )])
        .unwrap(),
    )
    .unwrap();
    let open = || package::Package::open(&src).unwrap();
    let target = d.path().join("map.package");
    let mut b = bindings(&target);
    b.coastal = Some(CoastalSources {
        terrain: open(),
        ep1: open(),
        app: open(),
        game: open(),
        locale: open(),
        language: RegionLocale::EnUs,
    });
    let r = sdk_tools_with_builds(OWNER, OfflineInputs::default(), b).unwrap();
    let tool = "openscp.map.build-region";
    let mut ctx = r.context(OWNER, Some(REV), deadline());
    assert!(
        ctx.grant("openscp.map.build-registry", 1, ToolEffect::Build)
            .is_err()
    );
    let mut a = json!({"name":"West","terrain":{"baseMeters":20,"reliefMeters":0,"frequency":2,"brushes":[]},
        "seed":73,"cities":[{"name":"A","x":0,"y":0}],"resources":[]});
    assert_eq!(
        run(&ctx, tool, a.clone()).unwrap_err(),
        ToolError::Unauthorized
    );
    ctx.grant(tool, 1, ToolEffect::Build).unwrap();
    for (field, value, reason) in [
        ("name", json!("  "), "map.invalid_label"),
        ("mapKey", json!("../map"), "map.invalid_key"),
        ("sideMeters", json!(5000), "map.invalid_side"),
        (
            "cities",
            json!([{"name":"A","x":0,"y":0},{"name":"B","x":1500,"y":500}]),
            "map.city_overlap",
        ),
        (
            "cities",
            json!([{"name":"A","x":3073,"y":0}]),
            "map.city_out_of_bounds",
        ),
        (
            "resources",
            json!([{"kind":"oil","x":2000,"y":0,"radius":64,"value":5}]),
            "map.resource_outside_cities",
        ),
        (
            "terrain",
            json!({"baseMeters":20,"reliefMeters":0,"frequency":2,"brushes":[{"x":5000,"y":0,"radius":100,"deltaMeters":30}]}),
            "map.invalid_terrain_brush",
        ),
    ] {
        let mut invalid = a.clone();
        invalid[field] = value;
        assert_eq!(
            run(&ctx, tool, invalid).unwrap_err(),
            ToolError::Failed {
                reason: reason.into()
            }
        );
    }
    a["path"] = json!("elsewhere.package");
    assert!(run(&ctx, tool, a).is_err());
    assert!(!target.exists());
}

#[test]
fn overlay_and_save_are_separate_copies() {
    let d = dir();
    let id = ResourceId {
        type_id: 0x00b1b104,
        group: 1,
        instance: 2,
    };
    let prop = [1u32, 1, 0x000a8000, 100]
        .into_iter()
        .flat_map(u32::to_be_bytes)
        .collect::<Vec<_>>();
    let original =
        package::write_uncompressed_overlay(&[package::OverlayEntry::new(id, prop)]).unwrap();
    let source = d.path().join("source.package");
    fs::write(&source, &original).unwrap();
    let target = d.path().join("overlay.package");
    let r = sdk_tools_with_builds(
        OWNER,
        OfflineInputs {
            package: Some(Arc::new(package::Package::open(&source).unwrap())),
            ..Default::default()
        },
        bindings(&target),
    )
    .unwrap();
    let tool = "openscp.resource.build-property-overlay";
    let ctx = authorized(&r, tool);
    let artifact = run(
        &ctx,
        tool,
        json!({"tgi":"00B1B104:00000001:00000002","hash":1,"operation":"add","operand":4}),
    )
    .unwrap();
    assert_eq!(artifact.data["after"], 104);
    write(&ctx, &artifact).unwrap();
    let overlay = package::Package::open(target).unwrap();
    assert_eq!(
        &overlay.read(overlay.entry(id).unwrap()).unwrap()[12..],
        &104u32.to_be_bytes()
    );
    assert_eq!(fs::read(source).unwrap(), original);

    use openscp_sdk::properties::region_state::{self, RegionState, StateMap};
    let state = RegionState {
        version: 20,
        environment: 7,
        maps: vec![StateMap {
            id: 42,
            size: 2,
            values: vec![0, 1, 2, 3],
        }],
        curves: vec![],
        units: vec![],
    };
    for (name, bytes) in [
        ("raw.egb", region_state::write_state(&state).unwrap()),
        ("gzip.egb", region_state::write_state_gzip(&state).unwrap()),
    ] {
        let original = Save::parse(&bytes, Default::default()).unwrap();
        let path = d.path().join(name);
        let r = sdk_tools_with_builds(
            OWNER,
            OfflineInputs {
                save: Some(Save::parse(&bytes, Default::default()).unwrap()),
                ..Default::default()
            },
            bindings(&path),
        )
        .unwrap();
        let tool = "openscp.save-editor.build-cells";
        let ctx = authorized(&r, tool);
        let artifact = run(
            &ctx,
            tool,
            json!({"mapId":42,"edits":[{"x":0,"y":0,"value":88}]}),
        )
        .unwrap();
        assert_eq!(artifact.data["changedCells"], 1);
        write(&ctx, &artifact).unwrap();
        let file = Save::parse(&fs::read(&path).unwrap(), Default::default()).unwrap();
        assert_eq!(file.encoding(), original.encoding());
        assert_eq!(
            file.inspect().unwrap().opaque_tail,
            original.inspect().unwrap().opaque_tail
        );
        assert_eq!(file.inspect().unwrap().maps[0].values().next(), Some(88));
    }
}
