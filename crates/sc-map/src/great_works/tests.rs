use super::*;

#[test]
fn splits_only_compiled_ground_highway_and_shares_the_junction() {
    let mut routes = vec![
        Route {
            entry_id: crate::transport::HIGHWAY_BRIDGE,
            vertices: vec![[-500., 200., 0.], [500., 200., 0.]],
        },
        Route {
            entry_id: HIGHWAY_GROUND,
            vertices: vec![[-500., 0., 0.], [500., 0., 0.]],
        },
    ];
    let placement = connect(&mut routes, [100., 240.], -10., |_, _| 0.).unwrap();
    assert_eq!(placement.junction, [100., 0., 0.]);
    assert_eq!(routes[0].vertices.len(), 2);
    assert_eq!(routes[1].vertices[1], routes[2].vertices[0]);
    assert_eq!(routes[2].vertices[0], routes[3].vertices[0]);
    assert_eq!(routes[3].vertices.last(), Some(&[100., 240., 0.]));
    assert_eq!(routes[3].entry_id, ACCESS);
    assert!(!crate::transport::is_highway_entry(ACCESS));
    assert!(crate::transport::encode_paths_smooth(&routes).is_ok());
}

#[test]
fn cannot_place_in_water_outside_city_or_across_an_inlet() {
    let input = vec![Route {
        entry_id: HIGHWAY_GROUND,
        vertices: vec![[-500., 0., 0.], [500., 0., 0.]],
    }];
    let mut routes = input.clone();
    for p in [[f32::NAN, 1.], [5000., 0.], [0., 100.]] {
        assert_eq!(
            connect(&mut routes, p, -10., |_, _| -20.).err().as_deref(),
            Some(BAD)
        );
    }
    assert_eq!(
        connect(&mut routes, [0., 400.], -10., |_, y| {
            if (80.0..160.).contains(&y) { -20. } else { 0. }
        })
        .err()
        .as_deref(),
        Some(DISCONNECTED)
    );
    assert_eq!(input, routes);
}

#[test]
#[ignore = "needs OPENSCP_GAME_DATA pointing at an offline retail SimCityData"]
fn authored_city_and_region_link_a_single_site_and_preserve_the_city_card() {
    authored_sites(&[[1480.125, 204.5]]);
    authored_sites(&[[1480.125, 204.5], [-1350., 1260.], [860., -560.]]);
}

fn authored_sites(points: &[[f32; 2]]) {
    use sc_properties::region_authoring::{RegionLocale, RetailSources, build_coastal_region};
    let root = std::path::PathBuf::from(std::env::var_os("OPENSCP_GAME_DATA").unwrap());
    let open = |f: &str| Package::open(root.join(f)).unwrap();
    let sources = RetailSources {
        ep1: &open("SimCityDataEP1.package"),
        terrain: &open("SimCity_RegionTerrain0.package"),
        game: &open("SimCity_Game.package"),
        app: &open("SimCity_App.package"),
        locale: &open("Locale/en-us/Data.package"),
        language: RegionLocale::EnUs,
    };
    let base = build_coastal_region(&sources, Default::default()).unwrap();
    verify(&dbpf::memory::entries(&base).unwrap()).unwrap();
    let mut routes = crate::half_coast::routes();
    let sites: Vec<_> = points
        .iter()
        .map(|&p| connect(&mut routes, p, -870., |_, _| -846.).unwrap())
        .collect();
    let paths = crate::transport::encode_paths_smooth(&routes).unwrap();
    let mut built = crate::half_coast::overlay_with_paths(
        &sources,
        &base,
        &routes,
        &paths,
        &crate::half_coast::STARTERS,
        4096.,
        4096.,
    )
    .unwrap();
    built.map = crate::half_coast::authored_region_highways_smooth(&built.map, &routes).unwrap();
    built.map = install_all(&built.map, sources.ep1, &sites).unwrap();
    let built = crate::identity::isolate(
        built,
        "OpenSCPMap9876543210123456",
        "1012233445",
        sources.app,
        sources.game,
    )
    .unwrap();
    let mut rows = dbpf::memory::entries(&built.map).unwrap();
    verify(&rows).unwrap();
    // A valid route table alone cannot detect a displaced ring or a 2 km
    // border. Reject either defect even when all site IDs still agree.
    for (instance, id, field, wrong) in [
        (CITY, 0x9085_e5acu32, 0, 1600f32),
        (REGION, 0x8c9c_3f0f, 1, 1f32),
    ] {
        let i = index(&rows, BOOT, instance).unwrap();
        let mut raw = crate::multi_city::unpack_gz(&rows[i].data).unwrap();
        let mut ranges = vec![];
        let (state, _) =
            sc_properties::region_state::observe_unit_ranges(&raw, |_, r| ranges.push(r)).unwrap();
        let unit = state.units.iter().position(|u| u.id == id).unwrap();
        assert_eq!(state.units[unit].position[..2], [0., 0.]);
        let start = ranges[unit].start;
        let flags = raw[start + 29];
        let offset = if field == 1 {
            assert_eq!(state.units[unit].scale, 4.);
            30
        } else {
            assert_ne!(flags & 4, 0);
            30 + 4 * usize::from(flags & 1) + 36 * usize::from(flags & 2 != 0)
        };
        raw[start + offset..start + offset + 4].copy_from_slice(&wrong.to_be_bytes());
        let original = std::mem::replace(
            &mut rows[i].data,
            crate::multi_city::gzip_deterministic(&raw).unwrap(),
        );
        assert!(verify(&rows).is_err());
        rows[i].data = original;
    }
    let meta = index(&rows, 0x0a98_eaf0, META).unwrap();
    let mut data: Value = serde_json::from_slice(&rows[meta].data).unwrap();
    assert_eq!(locations(&data).unwrap(), points);
    if points.len() > 1 {
        let city = index(&rows, BOOT, CITY).unwrap();
        let mut raw = crate::multi_city::unpack_gz(&rows[city].data).unwrap();
        let wrong = [
            0x29bf_e583u32.to_be_bytes(),
            site_ids(1).unwrap().0.to_be_bytes(),
        ]
        .concat();
        let i = raw
            .windows(wrong.len())
            .position(|bytes| bytes == wrong)
            .unwrap();
        raw[i + 4..i + 8].copy_from_slice(&WORK_UID.to_be_bytes());
        let original = std::mem::replace(
            &mut rows[city].data,
            crate::multi_city::gzip_deterministic(&raw).unwrap(),
        );
        assert!(
            verify(&rows).is_err(),
            "a second city proxy targeting the first site must fail"
        );
        rows[city].data = original;
    }
    let routes = index(&rows, 0x0806_8aee, ROUTES).unwrap();
    rows[routes].data[65] ^= 1;
    assert!(verify(&rows).is_err());
    rows[routes].data[65] ^= 1;
    data["map"]["greatWorks"][points.len() - 1]["x"] = json!(222.);
    rows[meta].data = serde_json::to_vec(&data).unwrap();
    assert!(verify(&rows).is_err());
}
