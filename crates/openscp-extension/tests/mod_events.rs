use CapabilityMode::*;
use openscp_extension::*;
use std::{
    rc::Rc,
    time::{Duration, Instant},
};
const ID: &str = "test.city";
fn fixtures(mode: CapabilityMode) -> ([CapabilityRequest; 2], [CapabilityProvider; 1]) {
    let requests = [("mod.a", 5), ("mod.b", 1)].map(|(owner, order)| CapabilityRequest {
        owner: owner.into(),
        id: ID.into(),
        mode,
        scope: "north".into(),
        min_major: 1,
        max_major: 1,
        required: true,
        order,
    });
    let provider = CapabilityProvider {
        provider: "trusted".into(),
        id: ID.into(),
        major: 1,
        mode,
        authorized: true,
        requires: Default::default(),
        conflicts: Default::default(),
    };
    (requests, [provider])
}
type Dispatcher = ModDispatcher<i32>;
fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(60)
}
fn open(mode: CapabilityMode) -> Dispatcher {
    let (r, p) = fixtures(mode);
    Dispatcher::open("north", &r, &p, deadline()).1.unwrap()
}
fn event() -> Callback<i32> {
    Callback::Event(Box::new(|_| Ok(())))
}
fn send(d: &Dispatcher) -> DispatchResult<i32> {
    d.dispatch("north", ID, &4, |_| true).unwrap()
}

#[test]
fn independent_unload_is_terminal_for_owner() {
    let d = open(Event);
    for owner in ["mod.b", "mod.a"] {
        d.register(ID, owner, event()).unwrap();
    }
    assert_eq!(send(&d).invoked, ["mod.a", "mod.b"]);
    assert_eq!(
        d.register(ID, "mod.a", event()),
        Err(DispatchError::Duplicate)
    );
    assert_eq!(d.unload("mod.b"), Ok(1));
    assert_eq!(send(&d).invoked, ["mod.a"]);
    assert_eq!(
        d.register(ID, "mod.b", event()),
        Err(DispatchError::WrongOwner)
    );
    assert_eq!(d.unload("mod.a"), Ok(1));
    assert!(send(&d).invoked.is_empty());
}

#[test]
fn ordered_transforms_and_atomic_failure() {
    let d = open(Transform);
    assert_eq!(
        d.register(ID, "mod.b", event()),
        Err(DispatchError::WrongMode)
    );
    let mut count = 0;
    d.register(
        ID,
        "mod.a",
        Callback::Transform(Box::new(move |x| {
            count += 1;
            if count == 3 {
                Err("bad".into())
            } else {
                Ok(x * 2)
            }
        })),
    )
    .unwrap();
    d.register(ID, "mod.b", Callback::Transform(Box::new(|x| Ok(x + 1))))
        .unwrap();
    for _ in 0..2 {
        assert_eq!(send(&d).replacement, Some(10));
    }
    let failed = send(&d);
    assert_eq!(failed.replacement, None);
    assert_eq!(
        failed.faults,
        [("mod.a".into(), CallbackFault::Returned("bad".into()))]
    );
    assert_eq!(send(&d).invoked, ["mod.b"]);
}

#[test]
fn takeover_requires_a_unique_owner() {
    let (r, p) = fixtures(Exclusive);
    assert!(Dispatcher::open("north", &r, &p, deadline()).1.is_none());
    let d = Dispatcher::open("north", &r[..1], &p, deadline())
        .1
        .unwrap();
    assert_eq!(send(&d).replacement, None);
    d.register(ID, "mod.a", Callback::Exclusive(Box::new(|_| Ok(71))))
        .unwrap();
    assert_eq!(send(&d).replacement, Some(71));
    assert_eq!(
        d.register(ID, "mod.b", Callback::Exclusive(Box::new(|_| Ok(72)))),
        Err(DispatchError::WrongOwner)
    );
}

#[test]
fn unwinding_observer_and_reentry_do_not_break_another_owner() {
    let d = Rc::new(open(Event));
    let weak = Rc::downgrade(&d);
    d.register(
        ID,
        "mod.a",
        Callback::Event(Box::new(|_| panic!("observer"))),
    )
    .unwrap();
    d.register(
        ID,
        "mod.b",
        Callback::Event(Box::new(move |_| {
            assert_eq!(
                weak.upgrade().unwrap().dispatch("north", ID, &0, |_| true),
                Err(DispatchError::Reentrant)
            );
            Ok(())
        })),
    )
    .unwrap();
    let result = send(&d);
    assert_eq!(result.faults, [("mod.a".into(), CallbackFault::Unwound)]);
    assert_eq!(send(&d).invoked, ["mod.b"]);
}

fn register_tracked(d: &Dispatcher) -> std::rc::Weak<()> {
    let token = Rc::new(());
    let weak = Rc::downgrade(&token);
    d.register(
        ID,
        "mod.a",
        Callback::Event(Box::new(move |_| {
            let _ = &token;
            Ok(())
        })),
    )
    .unwrap();
    weak
}

#[test]
fn switching_regions_drops_handlers_even_when_new_plan_fails() {
    for valid in [true, false] {
        let d = open(Event);
        let weak = register_tracked(&d);
        assert_eq!(
            d.dispatch("south", ID, &0, |_| true),
            Err(DispatchError::WrongScope)
        );
        let (mut r, mut p) = fixtures(Event);
        r[0].scope = "south".into();
        p[0].authorized = valid;
        let (_, next) = d.switch_scope("south", &r, &p).unwrap();
        assert!(weak.upgrade().is_none());
        assert!(!d.is_active());
        assert_eq!(next.is_some(), valid);
        if let Some(next) = next {
            assert!(
                next.dispatch("south", ID, &0, |_| true)
                    .unwrap()
                    .invoked
                    .is_empty()
            );
            assert_eq!(
                next.register(ID, "mod.b", event()),
                Err(DispatchError::WrongOwner)
            );
        }
    }
}

#[test]
fn session_loss_during_callback_cancels_remaining_owners() {
    let d = Rc::new(open(Event));
    let weak = Rc::downgrade(&d);
    d.register(
        ID,
        "mod.a",
        Callback::Event(Box::new(move |_| {
            weak.upgrade().unwrap().disconnect();
            Ok(())
        })),
    )
    .unwrap();
    let count = Rc::new(std::cell::Cell::new(0));
    let capture = count.clone();
    d.register(
        ID,
        "mod.b",
        Callback::Event(Box::new(move |_| {
            capture.set(1);
            Ok(())
        })),
    )
    .unwrap();
    assert_eq!(
        d.dispatch("north", ID, &0, |_| true),
        Err(DispatchError::Closed)
    );
    assert_eq!(count.get(), 0);
    assert_eq!(Rc::strong_count(&count), 1);
}

#[test]
fn idle_expiry_and_provider_revocation_release_closures() {
    let (r, p) = fixtures(Event);
    let end = Instant::now() + Duration::from_millis(100);
    let d = Dispatcher::open("north", &r, &p, end).1.unwrap();
    let weak = register_tracked(&d);
    std::thread::sleep(end.saturating_duration_since(Instant::now()) + Duration::from_millis(1));
    assert!(!d.is_active());
    assert!(weak.upgrade().is_none());
    let d = open(Event);
    let weak = register_tracked(&d);
    assert_eq!(
        d.dispatch("north", ID, &0, |_| false),
        Err(DispatchError::Inactive)
    );
    assert!(weak.upgrade().is_none());
    assert_eq!(
        d.dispatch("north", ID, &0, |_| true),
        Err(DispatchError::Inactive)
    );
}
