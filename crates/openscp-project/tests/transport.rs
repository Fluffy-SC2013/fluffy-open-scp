use openscp_project::MapProject;
use sc_map::transport::{HIGHWAY_GROUND, SHIPPING_MAIN, SHIPPING_SHORE, encode_paths_smooth};
use serde_json::{Value, json};
use std::fs;
mod support;

fn channel(test: &str) -> (MapProject, Vec<u16>) {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tmp/map-auto-shore-20261231")
        .join(format!("{test}-{}", std::process::id()));
    support::fixture(&root);
    let file = root.join("schemas/map/original.json");
    let mut draft: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    draft["generation"]["mode"] = json!("baked");
    draft["generation"]["asset"] = json!("channel.png");
    draft["sideMeters"] = json!(8192.);
    draft["cities"][0]["size"] = json!(8192.);
    draft["autoShore"] = json!(true);
    draft["routes"] = json!([{
        "id":"river", "kind":"shipping", "smooth":true,
        "vertices":[[-300., -3600., -863.], [-300., 3000., -863.]]
    }]);
    fs::write(file, draft.to_string()).unwrap();
    image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_fn(1024, 1024, |x, _| {
        let z = if x < 512 { -894. } else { -844. };
        image::Luma([sc_map::native_height::from_world(z).unwrap()])
    })
    .save(root.join("channel.png"))
    .unwrap();
    MapProject::open(&root).unwrap()
}

#[test]
fn preview_derives_shore_without_highway_and_never_saves_generated_geometry() {
    let (mut project, heights) = channel("save");
    let enabled = project.transport_input(&heights).compile().unwrap();
    assert!(enabled.routes.iter().any(|r| r.entry_id == SHIPPING_SHORE));
    assert!(
        enabled
            .routes
            .iter()
            .any(|r| r.entry_id == SHIPPING_MAIN && r.vertices[0][1] == -4096.)
    );
    let bytes = encode_paths_smooth(&enabled.routes).unwrap();
    project.save(&heights).unwrap();
    let (mut reopened, loaded) = MapProject::open(project.root()).unwrap();
    assert_eq!(reopened.lanes().len(), 1);
    assert_eq!(reopened.lanes()[0].vertices[0][1], -3600.);
    assert_eq!(reopened.map_features().1, Some(true));
    let preview = reopened.transport_input(&loaded).compile().unwrap();
    assert_eq!(encode_paths_smooth(&preview.routes).unwrap(), bytes);
    reopened.replace_map_features(&mut (true, Some(false)));
    assert_eq!(
        reopened
            .transport_input(&loaded)
            .compile()
            .unwrap()
            .routes
            .len(),
        1
    );
}

#[test]
fn preview_bad_exit_and_incomplete_lane_keep_road_and_docks() {
    let (mut project, heights) = channel("bad-exit");
    let mut patch = project.sidebar_settings();
    let routes = patch["routes"].as_array_mut().unwrap();
    routes.push(json!({"id":"highway","kind":"highway","vertices":[[200., -1024., -844.], [200., 1024., -844.]]}));
    routes.push(json!({"id":"incomplete","kind":"highway","vertices":[[200., -1024., -844.]]}));
    patch["highwayExits"] =
        json!([{"routeId":"highway","cityUid":"1026","fraction":0.,"side":"left"}]);
    project.apply_sidebar(&patch).unwrap();
    let result = project.transport_input(&heights).compile().unwrap();
    assert_eq!(result.warning.as_deref(), Some("mapEditor.exitClearance"));
    assert!(result.exits.is_empty());
    assert!(
        result
            .routes
            .iter()
            .any(|r| r.entry_id == HIGHWAY_GROUND && r.vertices.last().unwrap()[1] == 4096.)
    );
    assert!(result.routes.iter().any(|r| r.entry_id == SHIPPING_SHORE));
    patch["highwayExits"][0]["fraction"] = json!(0.5);
    project.apply_sidebar(&patch).unwrap();
    let result = project.transport_input(&heights).compile().unwrap();
    assert!(result.warning.is_none());
    assert_eq!(result.exits.len(), 1);
    assert_eq!(result.highway_paths.len(), 1);
    let (id, line) = &result.highway_paths[0];
    assert_eq!(id, "highway");
    assert_eq!(line.first().unwrap()[1], -4096.);
    assert_eq!(line.last().unwrap()[1], 4096.);
    assert_eq!(result.exits[0].position[1], 0.);
    assert!(
        result
            .routes
            .iter()
            .any(|r| r.entry_id == sc_map::interchange::CITY_ROAD)
    );
    assert!(
        result
            .routes
            .iter()
            .any(|r| r.entry_id == sc_map::interchange::INTERNAL)
    );
}

#[test]
fn preview_updates_existing_network_for_sites_terrain_and_invalid_lanes() {
    let (mut project, heights) = channel("site");
    let mut patch = project.sidebar_settings();
    let routes = patch["routes"].as_array_mut().unwrap();
    routes.push(json!({"id":"highway","kind":"highway","vertices":[[200., -1024., -844.], [200., 1024., -844.]]}));
    patch["greatWorks"] = json!([[1200., 480.]]);
    project.apply_sidebar(&patch).unwrap();
    let result = project.transport_input(&heights).compile().unwrap();
    assert_eq!(result.warning, None);
    assert!(
        result
            .routes
            .iter()
            .any(|r| r.entry_id == sc_map::great_works::ACCESS
                && r.vertices.last().unwrap()[..2] == [1200., 480.])
    );
    encode_paths_smooth(&result.routes).unwrap();

    // Place two on the same highway and ensure no entry overwrites another.
    patch["greatWorks"] = json!([[1200., 480.], [900., -920.]]);
    project.apply_sidebar(&patch).unwrap();
    let multi = project.transport_input(&heights).compile().unwrap();
    assert_eq!(multi.warning, None);
    let ends: Vec<_> = multi
        .routes
        .iter()
        .filter(|r| r.entry_id == sc_map::great_works::ACCESS)
        .map(|r| &r.vertices.last().unwrap()[..2])
        .collect();
    assert_eq!(ends, vec![&[1200., 480.][..], &[900., -920.][..]]);
    encode_paths_smooth(&multi.routes).unwrap();
    patch["greatWorks"] = json!([[1200., 480.], [1200., 480.]]);
    assert!(project.apply_sidebar(&patch).is_err());
    assert_eq!(project.great_works(), &[[1200., 480.], [900., -920.]]);
    patch["greatWorks"] = json!([[-1200., 480.], [900., -920.]]);
    project.apply_sidebar(&patch).unwrap();
    let partial = project.transport_input(&heights).compile().unwrap();
    assert_eq!(
        partial.warning.as_deref(),
        Some("mapEditor.invalidGreatWork")
    );
    assert!(
        partial
            .routes
            .iter()
            .any(|r| r.entry_id == sc_map::great_works::ACCESS
                && r.vertices.last().unwrap()[..2] == [900., -920.])
    );
    patch["greatWorks"] = json!([[-1200., 480.]]);
    project.apply_sidebar(&patch).unwrap();
    let submerged = project.transport_input(&heights).compile().unwrap();
    assert_eq!(
        submerged.warning.as_deref(),
        Some("mapEditor.invalidGreatWork")
    );
    assert!(
        submerged
            .routes
            .iter()
            .all(|r| r.entry_id != sc_map::great_works::ACCESS)
    );

    patch["greatWorks"] = json!([]);
    patch["routes"].as_array_mut().unwrap().push(json!({
        "id":"bad", "kind":"shipping","vertices":[[5.,5.,-863.],[5.,5.,-863.]]
    }));
    project.apply_sidebar(&patch).unwrap();
    let duplicate = project.transport_input(&heights).compile().unwrap();
    assert_eq!(
        duplicate.warning.as_deref(),
        Some("map.routes.zeroLength: bad")
    );
    assert!(
        duplicate
            .routes
            .iter()
            .any(|r| r.entry_id == HIGHWAY_GROUND)
    );
    assert!(
        duplicate
            .routes
            .iter()
            .any(|r| r.entry_id == SHIPPING_SHORE)
    );

    patch["routes"].as_array_mut().unwrap().pop();
    project.apply_sidebar(&patch).unwrap();
    let no_coast = vec![sc_map::native_height::from_world(-844.).unwrap(); heights.len()];
    let result = project.transport_input(&no_coast).compile().unwrap();
    assert_eq!(
        result.warning.as_deref(),
        Some("mapEditor.noConnectedShore")
    );
    assert!(result.routes.iter().all(|r| r.entry_id != SHIPPING_SHORE));
}
