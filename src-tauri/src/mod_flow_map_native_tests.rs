use super::{map_editor, map_editor_terrain};
use serde_json::json;

#[test]
#[ignore = "requires OPENSCP_MAP_SOURCE_DIR and offline retail scripts"]
fn great_work_with_highway_exit_8k() {
    let source = std::path::PathBuf::from(std::env::var_os("OPENSCP_MAP_SOURCE_DIR").unwrap());
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp/lib-tests").join(format!(
        "great-work-8k-{}-{}", std::process::id(), crate::asset_build_m1::events::now_ms()
    ));
    std::fs::create_dir(&root).unwrap();
    super::initialize(&root, "Great Works", "OpenSCP", "Single city", "map", "half-coast").unwrap();
    let initial = map_editor::open(&root).unwrap();
    let mut recipe = initial["recipe"].clone();
    for (key, file) in [
        ("terrain", "SimCity_RegionTerrain0.package"),
        ("ep1", "SimCityDataEP1.package"),
        ("app", "SimCity_App.package"),
        ("game", "SimCity_Game.package"),
        ("locale", "Locale/en-us/Data.package"),
    ] {
        recipe["sources"][key] = json!(source.join(file));
    }
    recipe["shared_sources"]["launcher"] = json!(source.join("SimCity_App.package"));
    recipe["shared_sources"]["panel"] = json!(source.join("SimCity_Game.package"));
    let mut draft = map_editor::defaults(523);
    draft.great_works.extend([[1420.25, 512.5], [2050.75, -1250.5]]);
    draft.highway_exits = serde_json::from_value(json!([
        {"routeId":"route-0","cityUid":"1026","fraction":0.28,"side":"left"}
    ])).unwrap();
    map_editor::save(&root, &json!({
        "revision":initial["revision"],"draft":draft,"recipe":recipe
    })).unwrap();
    assert_eq!(map_editor::open(&root).unwrap()["draft"]["greatWorks"], json!(draft.great_works));
    let ticket = super::map_project::project_schema(&root).unwrap().unwrap();
    let (tx, _rx) = std::sync::mpsc::channel();
    let built = super::map_project::build_saved(&root, &ticket, tx).unwrap();
    let bytes = std::fs::read(&built.path).unwrap();
    assert_eq!(super::digest(&bytes), built.sha256);
    let package = dbpf::Package::open(&built.path).unwrap();
    let city = sc_map::runtime_contract::inspect(&package).unwrap();
    assert_eq!(city.len(), 1);
    sc_map::native_8k::release::verify(&bytes, city[0].environment).unwrap();
    let mut rows = dbpf::memory::entries(&bytes).unwrap();
    for tier in 0x40804300..=0x40804302 {
        let row = rows.iter_mut().find(|row| row.id.type_id == 0xea5118b0
            && row.id.group == tier && row.id.instance != 0x622b9cd7).unwrap();
        let fx = sc_properties::swarm::SwarmCollection::parse(&row.data).unwrap();
        let edges: Vec<_> = fx.visual_effects.iter().flat_map(|v| &v.blocks)
            .filter(|b| b.type_code == 16 && (1..=3).contains(&b.component_index)).collect();
        assert_eq!(edges.len(), 12);
        for edge in &edges {
            let [x, y, z] = edge.transform.offset;
            assert_eq!([x.abs()+y.abs(), z], [4096., 0.]);
        }
        if tier == 0x40804302 {
            let pos = edges[0].translation_at;
            row.data[pos..pos+4].copy_from_slice(&(-1024f32).to_be_bytes());
        }
    }
    let stale = dbpf::write_uncompressed_overlay(&rows).unwrap();
    assert!(sc_map::native_8k::release::verify(&stale, city[0].environment).is_err());
    let templates = sc_properties::region_3d::parse_region_templates(&package);
    assert_eq!(templates.len(), 1);
    assert_eq!(templates[0].cities.len(), 1);
    assert_eq!(templates[0].great_works, vec![
        ("Region_GreatWorks_Empty".into(), 1420.25, 512.5),
        ("Region_GreatWorks_Empty".into(), 2050.75, -1250.5),
    ]);
    let ledger = super::read_json(&built.path.parent().unwrap().join("build.json")).unwrap();
    assert_eq!(ledger["native8k"]["highwayConnectionControllers"], 2);
    assert!(ledger["native8k"]["cityHighwayUtilityPaths"].as_u64().unwrap() >= 3);
    for stock in [sc_map::transport::HIGHWAY_GROUND, sc_map::great_works::ACCESS, sc_map::interchange::INTERNAL] {
        let instance = sc_map::native_8k::utility_entry(city[0].environment, stock);
        assert!(package.entry(dbpf::ResourceId { type_id: 0x00b1b104, group: 0x40e0c400, instance }).is_some());
    }
    for sidecar in ledger["shared_ui"].as_array().unwrap() {
        let text = std::fs::read_to_string(root.join(sidecar["path"].as_str().unwrap())).unwrap();
        if sidecar["tgi"].as_str().unwrap().ends_with(":7CCC548C") {
            assert!(text.contains("openSCPRegionTemplates"));
        } else {
            // Both the isometric icon layer and saved-region total are data-driven.
            assert!(text.contains("mRegionData.map.greatWorks"));
            assert!(text.contains(".greatWorks.length"));
        }
    }
    let published = crate::distribution::finalize(&root, &built).unwrap().unwrap();
    let scmod = root.join(published["path"].as_str().unwrap());
    let archive = scmod::read_manifest(
        std::fs::File::open(&scmod).unwrap(),
        &scmod::Limits::default(),
    ).unwrap();
    assert!(archive.manifest.extensions.contains_key("org.openscp.native-8k"));
    let card = &archive.manifest.extensions["org.openscp.map-ui"]["cards"][0];
    assert_eq!(card["template"], templates[0].name);
    assert!(card["body"].as_str().unwrap().contains("1026:{"));
    println!("Great Works 8K {} {}", built.sha256, built.path.display());
    drop(package);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn native_gray_and_noise_preview_sample_the_packaged_field_and_keep_sea_independent() {
    let root=crate::test_scratch::scratch_base().join(format!("native-map-fields-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut image=image::GrayImage::new(2,2);
    for (i,v) in [0,255,64,128].into_iter().enumerate() {image.put_pixel((i%2) as u32,(i/2) as u32,image::Luma([v]));}
    image.save(root.join("height.png")).unwrap();
    let mut draft=map_editor::defaults(523);
    draft.generation.native_heights=true;
    draft.generation.auto_water_depth=false;
    for (mode,maximum) in [("grayscale",None),("noise",None),("grayscale",Some(-500.)),("noise",Some(-500.)),("grayscale",Some(-950.))] {
        draft.generation.mode=mode.into();
        draft.generation.max_elevation=maximum;
        draft.generation.asset="height.png".into();
        draft.generation.noise=Some(sc_map::procedural::NoiseSettings::default());
        let built=map_editor_terrain::height_field(&root,&draft).unwrap();
        if let Some(maximum)=maximum {assert_eq!(*built.iter().max().unwrap(),sc_map::native_height::from_world(maximum).unwrap());}
        let preview=map_editor::preview(&root,&json!({"draft":draft})).unwrap();
        assert_eq!(preview["heightDiv"],sc_map::native_height::RAW_PER_METER);
        use base64::Engine;
        let png=base64::engine::general_purpose::STANDARD.decode(preview["heightPngBase64"].as_str().unwrap()).unwrap();
        let decoded=image::load_from_memory(&png).unwrap().to_rgba8();
        let side=(built.len() as f64).sqrt() as usize;
        for (x,y) in [(0,0),(128,128),(511,511)] {
            let px=decoded.get_pixel(x,y).0;
            let sample=u16::from(px[0])*256+u16::from(px[1]);
            assert_eq!(sample,built[(y as usize*side/512)*side+x as usize*side/512]);
        }
        draft.sea_level=-950.;
        assert_eq!(built,map_editor_terrain::height_field(&root,&draft).unwrap());
        let serialized=serde_json::to_vec(&draft).unwrap();
        let loaded:map_editor::Draft=serde_json::from_slice(&serialized).unwrap();
        assert!(loaded.generation.native_heights);
        assert_eq!(built,map_editor_terrain::height_field(&root,&loaded).unwrap());
    }
    let legacy=map_editor::defaults(523);
    assert!(!serde_json::to_string(&legacy).unwrap().contains("nativeHeights"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires OPENSCP_HALF_COAST_SOURCE_DIR and OPENSCP_NATIVE_HEIGHT_PNG"]
fn native_gray_and_noise_build_through_saved_actions_ticket() {
    build_sources(false);
}

#[test]
#[ignore = "requires OPENSCP_HALF_COAST_SOURCE_DIR and OPENSCP_NATIVE_HEIGHT_PNG"]
fn processed_sources_build_through_saved_actions_ticket() {
    build_sources(true);
}

fn build_sources(processed:bool) {
    let source=std::path::PathBuf::from(std::env::var_os("OPENSCP_HALF_COAST_SOURCE_DIR").unwrap());
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tmp/lib-tests").join(format!("native-map-build-{processed}-{}-{}",std::process::id(),super::digest(&std::fs::read(std::env::var_os("OPENSCP_NATIVE_HEIGHT_PNG").unwrap()).unwrap())[..8].to_string()));
    std::fs::create_dir(&root).unwrap();
    super::initialize(&root,"Native map checks","OpenSCP","Offline native heights","map","half-coast").unwrap();
    let initial=map_editor::open(&root).unwrap();
    let mut recipe=initial["recipe"].clone();
    for (key,file) in [("terrain","SimCity_RegionTerrain0.package"),("ep1","SimCityDataEP1.package"),("app","SimCity_App.package"),("game","SimCity_Game.package"),("locale","Locale/en-us/Data.package")] {
        recipe["sources"][key]=json!(source.join(file));
    }
    recipe["shared_sources"]["launcher"]=json!(source.join("000_LauncherTweak.package"));
    recipe["shared_sources"]["panel"]=json!(source.join("openscp-panel-runtime-v1.package"));
    let mut draft:map_editor::Draft=serde_json::from_value(initial["draft"].clone()).unwrap();
    draft.generation.native_heights=true;
    draft.generation.noise=Some(sc_map::procedural::NoiseSettings::default());
    draft.generation.asset=map_editor::import_height(&root,&json!({"path":std::path::PathBuf::from(std::env::var_os("OPENSCP_NATIVE_HEIGHT_PNG").unwrap())})).unwrap()["asset"].as_str().unwrap().into();
    let cases = [("grayscale",None),("noise",None),("grayscale",Some(-500.)),("noise",Some(-500.)),("grayscale",Some(-950.))];
    for &(mode,maximum) in &cases[..if processed {2} else {cases.len()}] {
        if processed {
            draft.generation.processing=Some(map_editor::Processing::default());
            draft.generation.realistic=mode=="noise";
            draft.generation.amplitude=140.;
            draft.generation.noise=None;
        }
        draft.generation.mode=mode.into();
        draft.generation.max_elevation=maximum;
        let current=map_editor::open(&root).unwrap();
        // Exercise the real saved-project compiler with ordered smooth waypoints.
        draft.routes[0].smooth=Some(true);
        draft.routes[0].snap_to_ground=Some(true);
        draft.routes[0].vertices=vec![[-4096.,-2000.,0.],[-1000.,-1000.,0.],[1000.,500.,0.],[4096.,2000.,0.]];
        map_editor::save(&root,&json!({"revision":current["revision"],"draft":draft,"recipe":recipe})).unwrap();
        let ticket=super::map_project::project_schema(&root).unwrap().unwrap();
        let (tx,_)=std::sync::mpsc::channel();
        let output=super::map_project::build_saved(&root,&ticket,tx).unwrap();
        assert!(std::fs::metadata(&output.path).unwrap().len()>1024);
        assert_ne!(output.sha256,sc_map::half_coast::GOLDEN_SHA256);
        println!("native {mode} maximum={maximum:?}: {} {}",output.sha256,output.path.display());
    }
}


#[test]
fn maximum_height_persists_and_applies_to_brushes() {
    let root=crate::test_scratch::scratch_base().join(format!("maximum-map-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    super::initialize(&root,"Maximum map","OpenSCP","Ceiling regression","map","half-coast").unwrap();
    let initial=map_editor::open(&root).unwrap();
    let mut draft:map_editor::Draft=serde_json::from_value(initial["draft"].clone()).unwrap();
    draft.generation.mode="noise".into();
    draft.generation.native_heights=true;
    draft.generation.max_elevation=Some(-500.);
    draft.strokes.push(map_editor::Stroke {kind:"raise".into(),x:0.,y:0.,radius:4096.,strength:512.,points:None});
    let saved=map_editor::save(&root,&json!({"revision":initial["revision"],"draft":draft,"recipe":initial["recipe"]})).unwrap();
    assert_eq!(saved["draft"]["generation"]["maxElevation"],-500.);
    let reloaded:map_editor::Draft=serde_json::from_value(map_editor::open(&root).unwrap()["draft"].clone()).unwrap();
    let built=map_editor_terrain::height_field(&root,&reloaded).unwrap();
    assert!(*built.iter().max().unwrap()<=sc_map::native_height::from_world(-500.).unwrap());
    let preview=map_editor::preview(&root,&json!({"draft":reloaded})).unwrap();
    use base64::Engine;
    let bytes=base64::engine::general_purpose::STANDARD.decode(preview["heightPngBase64"].as_str().unwrap()).unwrap();
    let pixels=image::load_from_memory(&bytes).unwrap().to_rgba8();
    assert!(pixels.pixels().all(|p|u16::from(p.0[0])*256+u16::from(p.0[1])<=sc_map::native_height::from_world(-500.).unwrap()));
    let mut invalid=reloaded;invalid.generation.max_elevation=Some(1025.);
    assert!(map_editor::preview(&root,&json!({"draft":invalid})).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn retail_multi_city_region_builds_and_publishes_scmod_without_8k_runtime() {
    retail_multi_city(false);
}

#[test]
fn retail_multi_city_with_opposite_highway_exits() {
    retail_multi_city(true);
}

fn retail_multi_city(with_exits: bool) {
    let Some(source_dir) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
        return;
    };
    let source = std::path::PathBuf::from(source_dir);
    if !source.join("SimCity_RegionTerrain0.package").is_file() {
        return;
    }
    let root = std::env::temp_dir().join(format!(
        "retail-multicity-e2e-{with_exits}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    super::initialize(
        &root,
        "翡翠三城群岛",
        "OpenSCP",
        "Retail 1-region 3-city test",
        "map",
        "half-coast",
    )
    .unwrap();
    let initial = map_editor::open(&root).unwrap();
    let mut recipe = initial["recipe"].clone();
    let locale_rel = if source.join("Locale/en-us/Data.package").is_file() {
        "Locale/en-us/Data.package"
    } else {
        "Locale/zh-cn/Data.package"
    };
    for (key, file) in [
        ("terrain", "SimCity_RegionTerrain0.package"),
        ("ep1", "SimCityDataEP1.package"),
        ("app", "SimCity_App.package"),
        ("game", "SimCity_Game.package"),
        ("locale", locale_rel),
    ] {
        recipe["sources"][key] = json!(source.join(file));
    }
    recipe["shared_sources"]["launcher"] = json!(source.join("SimCity_App.package"));
    recipe["shared_sources"]["panel"] = json!(source.join("SimCity_Game.package"));

    let mut draft: map_editor::Draft = serde_json::from_value(initial["draft"].clone()).unwrap();
    draft.side_meters = 16384.0;
    draft.biome = "tropical".into();
    draft.generation.mode = "noise".into();
    draft.generation.native_heights = true;
    draft.generation.max_elevation = Some(-650.0);
    draft.generation.noise = Some(sc_map::procedural::NoiseSettings {
        algorithm: "coastal_eroded".into(),
        ..sc_map::procedural::NoiseSettings::default()
    });
    draft.cities = vec![
        map_editor::City {
            uid: "1026".into(),
            x: -4096.0,
            y: 0.0,
            size: 2048.0,
            width: None,
            height: None,
            name_zh: "翡翠西港".into(),
            name_en: "Jade West".into(),
        },
        map_editor::City {
            uid: "1027".into(),
            x: 0.0,
            y: 0.0,
            size: 2048.0,
            width: None,
            height: None,
            name_zh: "中央河谷".into(),
            name_en: "Central Valley".into(),
        },
        map_editor::City {
            uid: "1028".into(),
            x: 4096.0,
            y: 0.0,
            size: 2048.0,
            width: None,
            height: None,
            name_zh: "东山矿镇".into(),
            name_en: "East Ore".into(),
        },
    ];
    draft.routes = vec![
        map_editor::Route {
            id: "route-1".into(),
            kind: "highway".into(),
            smooth: Some(true),
            manual_elevation: None, snap_to_ground: Some(true),
            vertices: vec![[-7000.0, 0.0, -840.0], [0.0, 0.0, -840.0], [7000.0, 0.0, -840.0]],
        },
        map_editor::Route {
            id: "route-2".into(),
            kind: "rail".into(),
            smooth: Some(true),
            manual_elevation: None, snap_to_ground: Some(true),
            vertices: vec![[-7000.0, 256.0, -840.0], [7000.0, 256.0, -840.0]],
        },
    ];
    if with_exits {
        draft.cities[0].y = 1280.;
        draft.cities[2].y = -1280.;
        draft.routes[0].snap_to_ground = Some(false);
        draft.highway_exits = serde_json::from_value(json!([
            {"routeId":"route-1","cityUid":"1026","fraction":0.21,"side":"left"},
            {"routeId":"route-1","cityUid":"1028","fraction":0.79,"side":"right"}
        ])).unwrap();
    }
    draft.resource_layers.push(super::map_editor_generation::ResourceLayer {
        id: "forest-1".into(),
        kind: "forest".into(),
        enabled: true,
        seed: 77,
        frequency: 5.0,
        noise: sc_map::procedural::NoiseSettings::default(),
        coverage: 0.7,
        density: 0.85,
        blend: "max".into(),
        terrain_mask: "humid_slope".into(),
    });

    map_editor::save(
        &root,
        &json!({"revision":initial["revision"],"draft":draft,"recipe":recipe}),
    )
    .unwrap();
    let ticket = super::map_project::project_schema(&root).unwrap().unwrap();
    let (tx, _rx) = std::sync::mpsc::channel();
    let built = super::map_project::build_saved(&root, &ticket, tx).unwrap();
    assert!(std::fs::metadata(&built.path).unwrap().len() > 1024);

    let ledger = super::read_json(&built.path.parent().unwrap().join("build.json")).unwrap();
    assert!(ledger.get("native8k").is_none());
    assert_eq!(ledger["map_runtime"], json!([]));

    // Publish `.scmod` and verify it carries `org.openscp.map-ui` for all 3 cities with zero `native-8k` dependency.
    let published = crate::distribution::finalize(&root, &built).unwrap().unwrap();
    let scmod_path = root.join(published["path"].as_str().unwrap());
    let archive = scmod::read_manifest(
        std::fs::File::open(&scmod_path).unwrap(),
        &scmod::Limits::default(),
    )
    .unwrap();
    assert!(!archive.manifest.extensions.contains_key("org.openscp.native-8k"));
    let ui_ext = &archive.manifest.extensions["org.openscp.map-ui"];
    let card_body = ui_ext["cards"][0]["body"].as_str().unwrap();
    for uid in ["1026:{", "1027:{", "1028:{"] {
        assert!(card_body.contains(uid), "missing city {uid} in published UI card");
    }
    let _ = std::fs::remove_dir_all(root);
}
