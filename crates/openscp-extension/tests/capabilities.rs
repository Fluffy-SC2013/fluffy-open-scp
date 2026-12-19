use openscp_extension::{CapabilityFailure::*, CapabilityMode::*, *};

fn request(owner: &str) -> CapabilityRequest {
    CapabilityRequest {
        owner: owner.into(),
        id: "game.tick".into(),
        min_major: 1,
        max_major: 2,
        mode: Event,
        required: true,
        scope: String::new(),
        order: 0,
    }
}
fn provider() -> CapabilityProvider {
    CapabilityProvider {
        provider: "host".into(),
        id: "game.tick".into(),
        major: 1,
        mode: Event,
        authorized: true,
        requires: Default::default(),
        conflicts: Default::default(),
    }
}

#[test]
fn one_launch_offer_for_two_mods() {
    let a = request("a");
    let mut b = request("b");
    b.scope = "city".into();
    let mut v2 = provider();
    v2.major = 2;
    let catalog = [provider(), v2];
    let plan = resolve_capabilities("city", &[b.clone(), a.clone()], &catalog);
    assert!(plan.is_ready());
    assert_eq!(plan.selected.len(), 1);
    let tick = &plan.selected["game.tick"];
    assert_eq!(tick.major, 2);
    assert_eq!(tick.owners, ["a", "b"]);
    assert_eq!(
        resolve_capabilities("other", &[a, b], &catalog).selected["game.tick"].owners,
        ["a"]
    );
}
#[test]
fn no_implicit_provider_tie_break_or_unauthorized_fallback() {
    let mut other = provider();
    other.provider = "other".into();
    let req = [request("a")];
    assert_eq!(
        resolve_capabilities("", &req, &[provider(), other.clone()]).issues[0].reason,
        Ambiguous
    );
    other.authorized = false;
    assert_eq!(
        resolve_capabilities("", &req, &[other]).issues[0].reason,
        Unauthorized
    );
    let mut b = request("b");
    b.min_major = 2;
    let mut a = request("a");
    a.max_major = 1;
    let mut v2 = provider();
    v2.major = 2;
    let plan = resolve_capabilities("", &[a, b], &[provider(), v2]);
    assert!(!plan.is_ready());
    assert!(plan.issues.iter().all(|i| i.reason == Version));
}
#[test]
fn required_failure_blocks_whole_scope_optional_is_reported() {
    let mut b = request("b");
    b.id = "game.paint".into();
    let a = request("a");
    let plan = resolve_capabilities("", &[a.clone(), b.clone()], &[provider()]);
    assert!(!plan.is_ready());
    assert!(plan.selected.is_empty());
    b.required = false;
    let plan = resolve_capabilities("", &[a, b], &[provider()]);
    assert!(plan.is_ready());
    assert_eq!(plan.selected.len(), 1);
    assert_eq!(plan.issues[0].reason, Missing);
}
#[test]
fn transforms_ordered_exclusive_takeover_rejected() {
    let mut a = request("a");
    let mut b = request("b");
    let mut p = provider();
    b.order = -1;
    for mode in [Transform, Exclusive] {
        a.mode = mode;
        b.mode = mode;
        p.mode = mode;
        let plan = resolve_capabilities("", &[a.clone(), b.clone()], std::slice::from_ref(&p));
        if mode == Transform {
            assert_eq!(plan.selected["game.tick"].owners, ["b", "a"]);
        } else {
            assert!(!plan.is_ready());
            assert_eq!(plan.issues[0].reason, Conflict);
        }
    }
}
#[test]
fn cyclic_dependencies_and_one_sided_conflicts() {
    let mut b = request("b");
    b.id = "game.paint".into();
    let mut p = provider();
    let mut q = provider();
    q.id = b.id.clone();
    let requests = [request("a"), b];
    p.requires.insert(q.id.clone());
    q.requires.insert(p.id.clone());
    let plan = resolve_capabilities("", &requests, &[p.clone(), q.clone()]);
    assert!(!plan.is_ready());
    assert_eq!(plan.issues[0].reason, Dependency);
    q.requires.clear();
    assert!(resolve_capabilities("", &requests, &[p.clone(), q.clone()]).is_ready());
    q.conflicts.insert(p.id.clone());
    let plan = resolve_capabilities("", &requests, &[p, q]);
    assert_eq!(plan.issues.len(), 2);
    assert_eq!(plan.issues[0].reason, Conflict);
}
