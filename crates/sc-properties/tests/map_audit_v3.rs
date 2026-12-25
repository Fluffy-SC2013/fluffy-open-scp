use sc_properties::map_contract::report;
use sc_properties::map_frames::{EcoGrid, RegionFrame};
use sc_properties::play_area::{EdgeExpansion, PlayArea, PlayAreaIssue, plan_expansion};

#[test]
fn west_expansion_with_negative_eco_index_is_blocked() {
    let current = PlayArea::retail_city([0.0, 0.0]);
    let eco = EcoGrid::new(128, 1024.0);
    let region = RegionFrame::retail();

    let plan = plan_expansion(
        &current,
        EdgeExpansion {
            west: 1024.0,
            east: 0.0,
            south: 0.0,
            north: 0.0,
        },
        region,
        eco,
    );

    // EcoGrid::sample reports cell x = -64 (underflow = true) at after.min_xy[0] = -2048.0:
    let west_sample = eco.sample([plan.after.min_xy[0], 0.0]);
    assert_eq!(west_sample.x, -64);
    assert!(west_sample.underflow && !west_sample.in_grid());

    let has_exceeds_eco = plan
        .issues
        .iter()
        .any(|i| matches!(i, PlayAreaIssue::ExceedsEcoGrid { .. }));
    assert!(has_exceeds_eco && !plan.is_applicable());
}

#[test]
fn west_region_overflow_is_blocked() {
    let current = PlayArea::retail_city([0.0, 0.0]);
    let eco = EcoGrid::new(4096, 32768.0);
    let region = RegionFrame::retail();

    let plan = plan_expansion(
        &current,
        EdgeExpansion {
            west: 16000.0,
            east: 0.0,
            south: 0.0,
            north: 0.0,
        },
        region,
        eco,
    );

    assert_eq!(plan.after.min_xy[0], -17024.0);
    assert!(!region.contains([plan.after.min_xy[0], 0.0]));

    let has_exceeds_region = plan
        .issues
        .iter()
        .any(|i| matches!(i, PlayAreaIssue::ExceedsRegion { .. }));
    assert!(has_exceeds_region && !plan.is_applicable());
}

#[test]
fn shrinking_either_axis_reports_shrinks() {
    let current = PlayArea::retail_city([0.0, 0.0]);
    let eco = EcoGrid::new(128, 1024.0);
    let region = RegionFrame::retail();

    let plan_x = plan_expansion(
        &current,
        EdgeExpansion {
            west: -256.0,
            east: -256.0,
            south: 0.0,
            north: 0.0,
        },
        region,
        eco,
    );
    assert!(
        plan_x
            .issues
            .iter()
            .any(|i| matches!(i, PlayAreaIssue::Shrinks { .. }))
    );

    let plan_y = plan_expansion(
        &current,
        EdgeExpansion {
            west: 0.0,
            east: 0.0,
            south: -256.0,
            north: -256.0,
        },
        region,
        eco,
    );
    assert_eq!(plan_y.after.half_extent(), [1024.0, 768.0]);
    let has_y_shrink = plan_y
        .issues
        .iter()
        .any(|i| matches!(i, PlayAreaIssue::Shrinks { .. }));
    assert!(has_y_shrink && !plan_y.is_applicable());
}

#[test]
fn expanded_city_reports_retail_glide_reach() {
    let plots = vec![(
        "edgewater_1031".to_string(),
        Some("EdgeWater 4096m".to_string()),
        [0.0, 0.0],
        2048.0,
        "city".to_string(),
    )];
    let rep = report(RegionFrame::retail(), EcoGrid::new(256, 2048.0), &plots);
    assert_eq!(rep.landmarks[0].play_area.half_extent(), [2048.0, 2048.0]);
    assert_eq!(rep.landmarks[0].camera_reach_half, [2048.0 * 0.996; 2]);
}
