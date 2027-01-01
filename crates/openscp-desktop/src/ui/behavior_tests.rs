use super::{
    Draft, Locale, ModProjectCreateRequest, PathBuf, Services, Value, graph::*, json,
    mod_project_create, service, workflow,
};
use crate::document::{self, Content, Loaded, Open};
use std::fs;

#[test]
fn ordinary_recipe_mode_keeps_the_graph_and_extensions() {
    let scene = json!({"logic":{"nodes":[{"id":"info-1","kind":"building-info","position":[13,26],"custom":1}],"params":{"info-1":{"workers":27,"custom":[1,2]}}},
        "megaTower":{"floors":[{"kind":"commercial","offsetZ":2.5,"params":{"x":91}}],"version":7}});
    let mut d = Draft::new(scene.clone());
    d.toggle("office", true);
    assert_eq!(recipes(&d.data), ["commercial", "office"]);
    d.toggle("tourism", true);
    assert_eq!(recipes(&d.data), ["commercial", "office"]);
    d.toggle("office", false);
    d.toggle("commercial", false);
    d.toggle("commercial", true);
    d.mode(false);
    assert_eq!(d.data["logic"], scene["logic"]);
    assert!(d.data.get("megaTower").is_none());
    d.mode(true);
    assert_eq!(d.data, scene);
    assert!(!conflict(&["residence", "tourism"]));
    assert!(conflict(&["residence", "education"]));
    assert!(conflict(&["hotel", "tourism"]));
    assert!(conflict(&["commercial", "office", "tourism"]));
    assert!(conflict(&["park", "park"]));
    assert!(conflict(&["commercial", "education"]));
    assert_eq!(limit(), 4);
}

#[test]
fn graph_edits_preserve_unknown_data_and_follow_port_rules() {
    let l = Locale(false);
    let mut g = json!({"logic":{"version":11,"nodes":[{"kind":"behavior-core","id":"core-7","position":[20,450]}],
        "edges":[{"source":"core-7","target":"asset","targetHandle":"behavior","extra":123}],
        "params":{"core-7":{"custom":true},"leaf-park-8":{"untouched":87}}}});
    let original = g.clone();
    let leaf = add(&mut g, "park", l).unwrap();
    assert_eq!(leaf, "leaf-park-9");
    assert_eq!(
        g["logic"]["edges"][1],
        json!({"id":"e-leaf-park-9-core-7-leaf","source":leaf,"target":"core-7","targetHandle":"leaf"})
    );
    remove(&mut g, "core-7");
    assert_eq!(nodes(&g).len(), 2);
    assert!(add(&mut g, "park", l).is_none());
    remove(&mut g, &leaf);
    assert_eq!(g, original);
    let mut g = json!({});
    assert!(add(&mut g, "casino", l).is_none());
    add(&mut g, "tourism", l).unwrap();
    add(&mut g, "casino", l).unwrap();
    assert!(add(&mut g, "office", l).is_none());
    let mut g = json!({});
    add(&mut g, "controlnet", l).unwrap();
    add(&mut g, "tree", l).unwrap();
    add(&mut g, "landvalue", l).unwrap();
    assert!(add(&mut g, "park", l).is_none());
    assert!(add(&mut g, "fusion-power", l).is_none());
    let mut g = json!({});
    add(&mut g, "fusion-power", l).unwrap();
    assert!(add(&mut g, "education", l).is_none());
    for k in LEAVES.into_iter().chain([INFO, CORE]) {
        assert_ne!(label(k, Locale(true)), label(k, Locale(false)));
        if k != CORE && k != INFO {
            assert_eq!(defaults(k)["type"], k)
        }
    }
}
#[test]
fn saved_workbench_logic_reaches_the_real_compiler() {
    let mut data = json!({});
    add(&mut data, INFO, Locale(false)).unwrap();
    let education = add(&mut data, "education", Locale(false)).unwrap();
    let compile = |v: &Value| {
        service::asset_build_m1::workbench_logic::compile(
            &json!({"editor":{"workbench":v}}),
            &|_| false,
        )
    };
    let compiled = compile(&data).unwrap();
    assert!(compiled.logic_present);
    assert_eq!(compiled.labor.unwrap()["workers"], 25);
    assert!(compiled.behaviors.iter().any(|v| v["type"] == "education"));
    data["logic"]["edges"].as_array_mut().unwrap().pop();
    assert!(compile(&data).unwrap_err().join(" ").contains(&education));
    connect(&mut data, &education);
    assert!(compile(&data).is_ok());
    data["logic"]["params"]["info-1"]["schedule"][0] = json!(1000);
    assert!(compile(&data).unwrap_err().join(" ").contains("schedule"));
    data["logic"]["params"]["info-1"]["schedule"][0] = json!(5);
    let mut d = Draft::new(data);
    d.mode(true);
    d.toggle("office", true);
    let merged = compile(&d.data).unwrap();
    let selection = merged.mega_tower.unwrap();
    assert_eq!(selection["labor"]["workers"], 25);
    assert_eq!(selection["labor"]["schedule"][0], 5);
    assert_eq!(selection["floors"].as_array().unwrap().len(), 2);
    assert!(!merged.logic_present);
    assert!(d.data["megaTower"].get("labor").is_none());
}
pub(super) fn isolated() -> (PathBuf, Services, String) {
    isolated_with_resources(None)
}
pub(super) fn isolated_with_resources(resources: Option<PathBuf>) -> (PathBuf, Services, String) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/gpui-studio-assets-20261230")
        .join(uuid::Uuid::new_v4().to_string());
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    drop(sc_store::Store::open(root.join("openscp.db")).unwrap());
    let a = Services::open(service::Paths {
        local: root.clone(),
        resources: resources.unwrap_or_else(|| root.clone()),
        roaming: root.clone(),
    })
    .unwrap();
    let item = a
        .block_on(mod_project_create(
            &a.state,
            ModProjectCreateRequest {
                name: "Behavior tests".into(),
                group_id: None,
                description: None,
                author: None,
                mod_type: Some("assets".into()),
            },
        ))
        .unwrap();
    let folder = PathBuf::from(item.folder_path.unwrap())
        .canonicalize()
        .unwrap();
    assert!(folder.starts_with(&root));
    (folder, a, item.rel_path)
}
#[test]
fn isolated_scene_revision_matches_viewport_and_preserves_authored_data() {
    let (folder, a, project) = isolated();
    let file = folder.join("asset.lot.json");
    assert!(!file.exists());
    assert_eq!(
        workflow::load_behavior(&a, &project).err().unwrap(),
        "behavior.missing"
    );
    let mut fixture = json!({"units":[{"kind":"prop","bin":3,"transform":{"matrix":[1,0,0,0,1,0,0,0,1,4,5,6]}}],
        "editor":{"workbench":{"writes":["terrain"],"modelRemoved":true,"custom":{"keep":19},"sourceLot":{"typeId":789}}}});
    fs::write(&file, fixture.to_string()).unwrap();
    let Loaded::Doc(doc) = document::open(&file, Open::Auto).unwrap() else {
        panic!()
    };
    let mut ed = crate::edit::Editor::new(doc);
    let (base, _) = workflow::load_behavior(&a, &project).unwrap();
    let mut changes = base.authored.clone();
    add(&mut changes, INFO, Locale(true)).unwrap();
    add(&mut changes, "park", Locale(true)).unwrap();
    let (_, report) =
        workflow::check_behavior(&a, &project, &base, changes.clone(), false).unwrap();
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(fs::read(&file).unwrap(), *base.revision);
    let (after, _) = workflow::check_behavior(&a, &project, &base, changes.clone(), true).unwrap();
    assert_eq!(after.authored, changes);
    assert_eq!(
        workflow::load_behavior(&a, &project).unwrap().0.authored,
        changes
    );
    let Content::Scene {
        source: Some(source),
        json,
        ..
    } = &mut ed.doc.content
    else {
        panic!()
    };
    let mut unrelated = base.clone();
    unrelated.path = folder.join("different.json");
    assert!(!source.rebase_behavior(json, &unrelated, &after));
    assert!(source.rebase_behavior(json, &base, &after));
    assert!(!source.rebase_behavior(json, &base, &after));
    fixture["editor"]["workbench"]["logic"] = changes["logic"].clone();
    assert_eq!(*json, fixture);
    ed.cycle_unit(1);
    assert_eq!(ed.selected, Some(0));
    ed.translate(glam::Vec3::Y);
    ed.finish();
    ed.doc.save(None).unwrap();
    let changed = fs::read(&file).unwrap();
    let current: Value = serde_json::from_slice(&changed).unwrap();
    assert_eq!(current["editor"]["workbench"]["logic"], changes["logic"]);
    assert_eq!(current["units"][0]["transform"]["matrix"][10], 6.0);
    assert_eq!(
        workflow::check_behavior(&a, &project, &after, json!({}), true)
            .err()
            .unwrap(),
        "flow.stale"
    );
    assert_eq!(fs::read(&file).unwrap(), changed);
    fs::write(&file, br#"{"editor":{"workbench":{"logic":{"nodes":{}}}}}"#).unwrap();
    assert_eq!(
        workflow::load_behavior(&a, &project).err().unwrap(),
        "behavior.invalid"
    );
}

#[test]
fn studio_prop_layout_requires_explicit_full_bin_removal() {
    let (folder,a,project)=isolated();
    let file=folder.join("asset.lot.json");
    let scene=json!({"editor":{"workbench":{"writes":["lights"]}},
        "units":[{"kind":"prop","bin":0},{"kind":"decal","id":"decal:0"},
            {"kind":"prop","bin":9},{"kind":"light","id":"light:0"},{"kind":"prop","bin":0},
            {"kind":"spawner","id":"spawner:1"},{"kind":"effect","id":"effect:0"}]});
    fs::write(&file,scene.to_string()).unwrap();
    let (base,_)=workflow::load_behavior(&a,&project).unwrap();
    let mut changes=base.authored.clone();
    changes.as_object_mut().unwrap().remove("savedUnits");
    assert_eq!(base.scene_snapshot(&project,&changes).unwrap()["units"],scene["units"]);
    let mut changes=base.authored.clone();
    changes["savedUnits"].as_array_mut().unwrap().remove(0);
    assert!(base.scene_snapshot(&project,&changes).is_err());
    changes["replaceSavedProps"]=json!(true);
    assert!(base.scene_snapshot(&project,&changes).is_err());
    changes["savedUnits"].as_array_mut().unwrap().retain(|u|u["kind"]!="prop");
    let updated=base.scene_snapshot(&project,&changes).unwrap();
    assert_eq!(updated["units"],json!([scene["units"][1],scene["units"][3],scene["units"][5],scene["units"][6]]));
    assert_eq!(updated["editor"]["workbench"]["writes"],json!(["lights","props:0","props:9"]));
    assert!(updated["editor"]["workbench"].get("replaceSavedProps").is_none());
}

#[test]
fn studio_selection_deletes_exact_saved_units_and_persists_empty_families() {
    let (folder, app, project) = isolated();
    let file = folder.join("asset.lot.json");
    let rows = json!([
        {"kind":"prop","id":"prop:2:0","bin":2,"scale":0.9},
        {"kind":"light","id":"light:0","length":3.},
        {"kind":"decal","id":"decal:0"},
        {"kind":"prop","id":"prop:2:1","bin":2,"scale":1.2},
        {"kind":"effect","id":"effect:5"},
        {"kind":"spawner","id":"spawner:1"},
        {"kind":"prop","id":"prop:6:4","bin":6,"fieldRows":[{"unknown":42}]}
    ]);
    let original = json!({"editor":{"workbench":{"writes":[]}},"units":rows});
    fs::write(&file, original.to_string()).unwrap();
    let (base, _) = workflow::load_behavior(&app, &project).unwrap();
    let mut changes = base.authored.clone();
    for i in [2, 2, 1, 1] {
        assert!(base.remove_scene_unit(&mut changes, false, i));
    }
    assert!(base.remove_scene_unit(&mut changes, true, 0));
    assert!(!base.remove_scene_unit(&mut changes, true, 0));
    let mut bad = changes.clone();
    bad["removedSceneRows"]["savedUnits"][0] = json!(9999);
    assert!(base.scene_snapshot(&project, &bad).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), original.to_string());
    let mut combined = changes.clone();
    combined["replaceSavedProps"] = json!(true);
    combined["savedUnits"] = json!([]);
    assert_eq!(
        base.scene_snapshot(&project, &combined).unwrap()["units"],
        json!([])
    );
    let (saved, _) = workflow::check_behavior(&app, &project, &base, changes, true).unwrap();
    let (reopened, _) = workflow::load_behavior(&app, &project).unwrap();
    assert_eq!(reopened.authored, saved.authored);
    let scene: Value = serde_json::from_slice(&reopened.revision).unwrap();
    assert_eq!(scene["units"], json!([rows[0], rows[6]]));
    let wb = &scene["editor"]["workbench"];
    assert!(wb.get("removedSceneRows").is_none());
    let writes = wb["writes"].as_array().unwrap();
    for k in ["props:2", "lights", "effects", "spawners", "decals"] {
        assert!(writes.contains(&json!(k)), "{k} {writes:?}");
    }
    assert!(!writes.contains(&json!("props:6")));
}

#[test]
fn studio_behavior_bins_share_the_authoritative_workforce() {
    let mut data = json!({"logic":{
        "nodes":[{"id":"info","kind":INFO},{"id":"core","kind":CORE}],
        "edges":[{"source":"land","target":"core","targetHandle":"leaf"},
                 {"source":"tree","target":"core","targetHandle":"leaf"},
                 {"source":"office","target":"core","targetHandle":"leaf"}],
        "params":{"info":{"workers":110,"w1":200,"w2":50,"w3":0,"openingMinimum":30},
                  "land":{"type":"landvalue"},"tree":{"type":"tree"},
                  "office":{"type":"office","allocation":{"w1":200,"w2":50,"w3":0}}}
    }});
    assert_eq!(bins(&data, false), Vec::<String>::new());
    normalize_workers(&mut data);
    assert_eq!(data["logic"]["params"]["info"]["workers"], 250);
    data["logic"]["params"]["office"]["allocation"]["w1"] = json!(201);
    assert!(bins(&data, false).iter().any(|e| e.contains("w1 exceeds building allocation")));
    data["logic"]["nodes"].as_array_mut().unwrap().remove(0);
    assert!(bins(&data, false).iter().any(|e| e.contains("missing workforce")));
}
