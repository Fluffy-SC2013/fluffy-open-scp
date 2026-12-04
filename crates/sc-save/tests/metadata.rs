use sc_save::{
    Error,
    metadata::{RegionSummary, SnapshotName},
};
fn fixture() -> serde_json::Value {
    serde_json::json!({"id":2,"boxId":7,"name":"Region","updated":"1795631003467","template":{"name":"LittleGorge"},
      "map":{"cities":[{"uid":"1026","x":1,"y":2,"z":3}]},
      "boxes":[{"type":"CITY","id":8,"uid":1026,"name":"City","ticks":122452,"isClaimed":"true","abandoned":false,
        "updated":"1795453793447","resources":{"total_Residential":{"amount":18988},"simoleons":{"amount":2659189},"simoleonsForFrontEnd":{"amount":2700000}}},
        {"type":"CITY","id":9,"uid":1027,"isClaimed":false,"ticks":0}],"unknown":{"keep":true}})
}
fn parse(v: &serde_json::Value) -> Result<RegionSummary, Error> {
    RegionSummary::parse(&serde_json::to_vec(v).unwrap(), 1 << 20, 1024)
}
#[test]
fn parses_launcher_summary_without_conflating_ids_timestamps_or_economy() {
    let summary = parse(&fixture()).unwrap();
    assert_eq!(
        (summary.region_id, summary.region_box_id),
        (Some(2), Some(7))
    );
    assert_eq!(summary.template_name.as_deref(), Some("LittleGorge"));
    assert_eq!(summary.original["unknown"]["keep"], true);
    let c = &summary.cities[0];
    assert_eq!((c.box_id, c.slot_uid), (8, 1026));
    assert_eq!(c.name.as_deref(), Some("City"));
    assert_eq!(
        (c.population, c.simoleons, c.simoleons_for_front_end),
        (
            Some(sc_save::metadata::display_population(18988)),
            Some(2659189),
            Some(2700000)
        )
    );
    assert_eq!(c.position, Some([1., 2., 3.]));
    assert_eq!(c.has_simulated, Some(true));
    assert_eq!(c.updated_unix_ms, Some(1795453793447));
    assert_eq!(summary.cities[1].population, None);
    assert_eq!(summary.cities[1].has_simulated, Some(false));
}
#[test]
fn rejects_limits_duplicate_identities_bad_fields_and_coordinates() {
    let v = fixture();
    let b = serde_json::to_vec(&v).unwrap();
    assert!(RegionSummary::parse(&b, b.len() - 1, 1024).is_err());
    assert!(RegionSummary::parse(&b, b.len(), 1).is_err());
    for key in ["id", "uid"] {
        let mut bad = v.clone();
        bad["boxes"][1][key] = bad["boxes"][0][key].clone();
        assert!(parse(&bad).is_err());
    }
    for (key, value) in [
        ("ticks", serde_json::json!(-1)),
        ("isClaimed", serde_json::json!("yes")),
        ("name", serde_json::json!(7)),
    ] {
        let mut bad = v.clone();
        bad["boxes"][0][key] = value;
        assert!(parse(&bad).is_err());
    }
    let mut bad = v;
    bad["map"]["cities"][0]["x"] = serde_json::json!("wrong");
    assert!(parse(&bad).is_err());
}
#[test]
fn state_filename_is_time_source_not_duration() {
    let f = SnapshotName::parse("state_file_49384_1795531743061.egb").unwrap();
    assert_eq!((f.ticks, f.saved_unix_ms), (49384, 1795531743061));
    for f in [
        "state_file_-1_2.egb",
        "../state_file_1_2.egb",
        "state_file_1_2_3.egb",
        "state_file_+1_2.egb",
        "city.egb",
    ] {
        assert!(SnapshotName::parse(f).is_err());
    }
}

#[test]
fn binding_exposes_stale_metadata_and_requires_explicit_city_identity() {
    let summary = parse(&fixture()).unwrap();
    let bytes: Vec<u8> = [20u32, 1, 1, 0, 0x12345678, 0, 12, 10, 0, 4]
        .into_iter()
        .flat_map(u32::to_be_bytes)
        .collect();
    let save = sc_save::Save::parse(&bytes, Default::default()).unwrap();
    let bound = summary
        .bind_snapshot(1026, "state_file_12_1234.egb", &save)
        .unwrap();
    assert_eq!(
        (bound.region_id, bound.city_box_id, bound.slot_uid),
        (Some(2), 8, 1026)
    );
    assert_eq!(bound.metadata_matches_snapshot, Some(false));
    assert_eq!(bound.saved_unix_ms, 1234);
    assert!(
        summary
            .bind_snapshot(9999, "state_file_12_1234.egb", &save)
            .is_err()
    );
    assert!(
        summary
            .bind_snapshot(1026, "state_file_13_1234.egb", &save)
            .is_err()
    );
    let names = [
        "state_file_99_100.egb",
        "state_file_1_200.egb",
        "state_file_2_200.egb",
    ];
    assert_eq!(SnapshotName::latest(names, 3).unwrap(), Some(names[2]));
    assert!(SnapshotName::latest(names, 2).is_err());
}

#[test]
fn last_played_and_joined_follow_game_continue_card_sources() {
    let mut v = fixture();
    v["updated"] = serde_json::json!(9999999); // root isn't the card source.
    v["boxes"][0]["updated"] = serde_json::json!(1000);
    v["boxes"][0]["created"] = serde_json::json!(100);
    v["boxes"][0]["creator"] = serde_json::json!({"id":123});
    v["boxes"][1]["updated"] = serde_json::json!("2000");
    v["boxes"][1]["created"] = serde_json::json!("50");
    v["boxes"][1]["creator"] = serde_json::json!({"id":123});
    let summary = parse(&v).unwrap();
    assert_eq!(summary.updated_unix_ms, Some(9999999));
    assert_eq!(summary.last_played_unix_ms, Some(2000));
    assert_eq!(summary.cities[0].last_played_unix_ms, Some(1000));
    // Zero ticks: city card says "JustClaimed", while the region still includes
    // that city's update in its max activity time.
    assert_eq!(summary.cities[1].last_played_unix_ms, None);
    assert_eq!(summary.joined_unix_ms(123).unwrap(), Some(50));
    assert_eq!(summary.joined_unix_ms(456).unwrap(), None);
    v["boxes"][0]["updated"] = serde_json::Value::Null;
    v["boxes"][1]["updated"] = serde_json::json!(0);
    assert_eq!(parse(&v).unwrap().last_played_unix_ms, None);
}

#[test]
fn retail_card_population_and_balance_regression() {
    use sc_save::metadata::display_population;
    for (agents, displayed) in [
        (0, 0),
        (500, 500),
        (501, 501),
        (19257, 134713),
        (40844, 336961),
        (40845, 336971),
        (40846, 336979),
        (100000, 825000),
        (1000000, 8250000),
    ] {
        assert_eq!(display_population(agents), displayed);
    }
    let mut v = fixture();
    v["boxes"][0]["resources"] = serde_json::json!({
        "total_Residential": {"amount":19257}, "simoleons":{"amount":842856},
        "simoleonsForFrontEnd":{"amount":847014},
        "unknownCommodity":{"amount":-3,"capacity":9,"future":true}});
    let summary = parse(&v).unwrap();
    let c = &summary.cities[0];
    assert_eq!(c.population, Some(134713));
    assert_eq!(c.residential_agents, Some(19257));
    assert_eq!(c.simoleons, Some(842856));
    assert_eq!(c.displayed_simoleons, Some(847014));
    assert_eq!(c.resources["unknownCommodity"]["future"], true);
    assert_eq!(summary.cities[1].displayed_simoleons, Some(50000));
    v["boxes"][0]["resources"]["simoleonsForFrontEnd"] = serde_json::Value::Null;
    assert_eq!(parse(&v).unwrap().cities[0].displayed_simoleons, None);
    v["boxes"][0]["ticks"] = serde_json::Value::Null;
    assert_eq!(parse(&v).unwrap().cities[0].displayed_simoleons, None);
}
