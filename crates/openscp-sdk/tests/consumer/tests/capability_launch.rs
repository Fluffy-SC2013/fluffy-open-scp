#![cfg(all(feature = "extensions", feature = "extension-api"))]

use openscp_sdk::{extensions::*, launch::*};

#[test]
fn shared_event_is_negotiated_once_and_checked_against_the_target_build() {
    let id = "world.city.enter";
    let requests = ["example.first", "example.second"].map(|owner| CapabilityRequest {
        owner: owner.into(),
        id: id.into(),
        min_major: 1,
        max_major: 1,
        required: true,
        scope: String::new(),
        mode: CapabilityMode::Event,
        order: 0,
    });
    let provider = CapabilityProvider {
        provider: "example.adapter".into(),
        id: id.into(),
        major: 1,
        mode: CapabilityMode::Event,
        authorized: true,
        requires: Default::default(),
        conflicts: Default::default(),
    };
    let resolved = resolve_capabilities("", &requests, &[provider]);
    assert!(resolved.is_ready());
    assert_eq!(resolved.selected.len(), 1);
    let binding = &resolved.selected[id];
    assert_eq!(binding.provider, "example.adapter");
    assert_eq!(binding.owners, ["example.first", "example.second"]);
    use openscp_sdk::distribution::{MaterialCatalog, material_capabilities};
    let host = MaterialCatalog {
        capabilities: material_capabilities("example.first", &resolved),
        ..Default::default()
    };
    assert_eq!(host.capabilities[id], 1);
    assert!(material_capabilities("example.other", &resolved).is_empty());

    let intent = LaunchIntent::new(
        std::env::current_exe().unwrap(),
        std::env::current_dir().unwrap(),
        vec![],
    )
    .unwrap();
    let mut evidence = RuntimeEvidence {
        build: Some("fixture-build".into()),
        execution_os: Some("windows".into()),
        process_arch: Some(Architecture::X86),
        ..Default::default()
    };
    evidence.set_adapter_revision(id, "fixture-adapter-1");
    let offers = resolved
        .selected
        .keys()
        .map(|key| CapabilityOffer {
            id: key.clone(),
            authorized: true,
            verified_for: Some(intent.inspect(evidence.clone())),
            ..Default::default()
        })
        .collect::<Vec<_>>();
    let selected = intent
        .clone()
        .negotiate(Route::IsolatedChild, evidence.clone(), &offers);
    assert_eq!(selected.decisions()[id], Decision::Selected);
    evidence.build = Some("different-build".into());
    let refused = intent.negotiate(Route::IsolatedChild, evidence, &offers);
    assert_eq!(refused.decisions()[id], Decision::Unverified);
    assert_eq!(refused.profile_mismatches()[id], ProfileMismatch::GameBuild);
}
