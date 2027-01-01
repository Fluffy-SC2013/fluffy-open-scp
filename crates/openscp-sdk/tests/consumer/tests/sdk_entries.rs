//! These checks also run against the crate archives in the release registry.
#[cfg(feature = "llm")]
#[test]
fn lightweight_host_exposes_the_format_probe() {
    let registry = openscp_sdk::extension_host::sdk_tools().unwrap();
    assert!(registry.inventory().any(|s| s.id == "openscp.format.probe"));
}

#[cfg(feature = "llm-offline")]
#[test]
fn offline_registration_grants_nothing() {
    use openscp_sdk::extension_host::{BuildBindings, OfflineInputs, sdk_tools_with_builds};
    use std::time::{Duration, Instant};
    let registry = sdk_tools_with_builds(
        "consumer",
        OfflineInputs::default(),
        BuildBindings::new("v1"),
    )
    .unwrap();
    assert!(
        registry
            .inventory()
            .any(|tool| tool.id == "openscp.map.build-routes")
    );
    assert!(
        !registry
            .inventory()
            .any(|tool| tool.id == "openscp.artifact.write")
    );
    assert_eq!(
        registry
            .context(
                "consumer",
                Some("v1"),
                Instant::now() + Duration::from_secs(5)
            )
            .list()
            .count(),
        0
    );
}

#[cfg(feature = "native-profile")]
#[test]
fn third_party_profile_uses_explicit_selection() {
    use openscp_sdk::{
        extensions::NativeProfile,
        launch::{NativePlanner, PATHFINDING},
    };
    let profile = NativeProfile::parse(
        br#"{"format":"openscp.native/1","capabilities":{"traffic.pathfinding":{"major":1}}}"#,
    )
    .unwrap();
    assert!(profile.capabilities().contains_key(PATHFINDING));
    let _ = NativePlanner::new;
}

#[cfg(feature = "ui-fast")]
#[test]
fn ui_optimization_requires_opt_in() {
    use openscp_sdk::{distribution::UiFastInstallation, resource::UiFastProfile};
    assert_eq!(UiFastProfile::default(), UiFastProfile::Off);
    assert!(UiFastProfile::default().compose(&[]).unwrap().is_none());
    let _ = UiFastInstallation::scan;
}
