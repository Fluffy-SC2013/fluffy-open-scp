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
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let (resolved, events) = ModDispatcher::<u32>::open("", &requests, &[provider], deadline);
    let events = events.unwrap();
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

    // The host owns just one entry and relays each event (never cache it).
    let mut runtime = CooperativeRuntime::<u32, u32>::bind(
        r#"{"session":"offline","capabilities":["world.city.enter"]}"#,
        &intent.inspect(evidence.clone()),
        &offers,
        deadline,
    )
    .unwrap();
    let observed = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    for owner in &binding.owners {
        let key = owner.clone();
        let log = observed.clone();
        events
            .register(
                id,
                owner,
                Callback::Event(Box::new(move |city| {
                    log.borrow_mut().push((key.clone(), *city));
                    Ok(())
                })),
            )
            .unwrap();
    }
    events
        .dispatch("", id, &7, |key| runtime.active(key))
        .unwrap();
    events.unload("example.first").unwrap();
    events
        .dispatch("", id, &8, |key| runtime.active(key))
        .unwrap();
    assert_eq!(
        *observed.borrow(),
        [
            ("example.first".to_string(), 7),
            ("example.second".to_string(), 7),
            ("example.second".to_string(), 8)
        ]
    );
    runtime.disconnect();
    assert_eq!(
        events.dispatch("", id, &9, |key| runtime.active(key)),
        Err(DispatchError::Inactive)
    );
    assert_eq!(std::rc::Rc::strong_count(&observed), 1);
    events.disconnect();
    evidence.build = Some("different-build".into());
    let refused = intent.negotiate(Route::IsolatedChild, evidence, &offers);
    assert_eq!(refused.decisions()[id], Decision::Unverified);
    assert_eq!(refused.profile_mismatches()[id], ProfileMismatch::GameBuild);
}
