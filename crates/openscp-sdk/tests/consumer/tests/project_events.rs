#![cfg(feature = "extension-api")]
use ProjectEvent::*;
use openscp_sdk::extensions::*;
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

type Bus = ProjectEvents<u32>;
fn scope() -> ProjectScope {
    ProjectScope {
        project: "demo".into(),
        operation: 3,
    }
}
fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(60)
}
fn catalog(events: &[ProjectEvent]) -> (Vec<CapabilityRequest>, Vec<CapabilityProvider>) {
    let mut req = vec![];
    let mut providers = vec![];
    for e in events {
        providers.push(CapabilityProvider {
            provider: "editor".into(),
            id: e.id().into(),
            major: 1,
            mode: e.mode(),
            authorized: true,
            requires: Default::default(),
            conflicts: Default::default(),
        });
        for (owner, order) in [("mod.a", 2), ("mod.b", 1)] {
            req.push(CapabilityRequest {
                owner: owner.into(),
                id: e.id().into(),
                mode: e.mode(),
                min_major: 1,
                max_major: 1,
                required: true,
                scope: "demo".into(),
                order,
            });
        }
    }
    (req, providers)
}
fn open(events: &[ProjectEvent]) -> Bus {
    let (r, p) = catalog(events);
    Bus::open(scope(), &r, &p, deadline()).1.unwrap()
}
fn digest(v: &u32) -> [u8; 4] {
    v.to_le_bytes()
}
fn observer() -> Callback<u32> {
    Callback::Event(Box::new(|_| Ok(())))
}

#[test]
fn project_lifecycle_has_scoped_ordered_receipts() {
    let events = [Opened, MaterialsVerified, PlanGenerated, Closed];
    for removed in ["mod.a", "mod.b"] {
        let bus = open(&events);
        for event in events {
            for owner in ["mod.b", "mod.a"] {
                bus.register(event, owner, observer()).unwrap();
            }
        }
        let wrong = ProjectScope {
            operation: 2,
            ..scope()
        };
        assert_eq!(
            bus.deliver(&wrong, Closed, &0, digest),
            Err(DispatchError::WrongScope)
        );
        for (i, event) in events.into_iter().enumerate() {
            if i == 2 {
                assert_eq!(bus.unload(removed), Ok(4));
            }
            let row = bus.deliver(&scope(), event, &17, digest).unwrap();
            assert_eq!(row.sequence, i as u64 + 1);
            assert_eq!(row.scope, scope());
            assert_eq!(row.event, event);
            assert_eq!(row.input_digest, row.output_digest);
            let owners: Vec<_> = ["mod.a", "mod.b"]
                .into_iter()
                .filter(|o| i < 2 || *o != removed)
                .collect();
            assert_eq!(row.result.invoked, owners);
        }
        assert!(!bus.is_active());
    }
}

#[test]
fn incomplete_and_failed_transforms_never_commit() {
    for fail in [false, true] {
        let bus = open(&[PlanTransform]);
        bus.register(
            PlanTransform,
            "mod.b",
            Callback::Transform(Box::new(|x| Ok(x + 2))),
        )
        .unwrap();
        assert_eq!(
            bus.deliver(&scope(), PlanTransform, &3, digest),
            Err(DispatchError::Inactive)
        );
        bus.register(
            PlanTransform,
            "mod.a",
            Callback::Transform(Box::new(move |x| {
                if fail {
                    Err("failed".into())
                } else {
                    Ok(x * 2)
                }
            })),
        )
        .unwrap();
        for _ in 0..if fail { 1 } else { 2 } {
            let row = bus.deliver(&scope(), PlanTransform, &3, digest).unwrap();
            assert_eq!(row.result.invoked, ["mod.b", "mod.a"]);
            assert_eq!(row.result.replacement, if fail { None } else { Some(10) });
            assert_eq!(row.output_digest, digest(if fail { &3 } else { &10 }));
            assert_eq!(row.result.faults.len(), usize::from(fail));
        }
        assert_eq!(bus.is_active(), !fail);
    }
}
#[test]
fn reject_duplicate_exclusive_and_unavailable_sources() {
    let (r, p) = catalog(&[PlanExclusive]);
    assert!(Bus::open(scope(), &r, &p, deadline()).1.is_none());
    let (mut r, mut p) = catalog(&[Opened]);
    for q in &mut r {
        q.id = "world.city.enter".into();
    }
    p[0].id = r[0].id.clone();
    assert!(Bus::open(scope(), &r, &p, deadline()).1.is_none());
}

#[test]
fn project_switch_disconnect_and_expiration_release_owned_callbacks() {
    for action in 0..3 {
        let (r, p) = catalog(&[Opened]);
        let until = if action == 2 {
            Instant::now() + Duration::from_millis(100)
        } else {
            deadline()
        };
        let bus = Rc::new(Bus::open(scope(), &r, &p, until).1.unwrap());
        let marker = Rc::new(());
        let kept = marker.clone();
        let weak = Rc::downgrade(&bus);
        bus.register(
            Opened,
            "mod.a",
            Callback::Event(Box::new(move |_| {
                let _ = &kept;
                assert_eq!(
                    weak.upgrade()
                        .unwrap()
                        .deliver(&scope(), Opened, &2, digest),
                    Err(DispatchError::Reentrant)
                );
                Ok(())
            })),
        )
        .unwrap();
        bus.register(Opened, "mod.b", observer()).unwrap();
        assert!(
            bus.deliver(&scope(), Opened, &1, digest)
                .unwrap()
                .result
                .faults
                .is_empty()
        );
        match action {
            0 => {
                let next = ProjectScope {
                    project: "other".into(),
                    operation: 4,
                };
                let new = bus.switch(next.clone(), &r, &p, deadline()).1.unwrap();
                assert_eq!(
                    new.deliver(&next, Opened, &1, digest),
                    Err(DispatchError::Inactive)
                );
            }
            1 => bus.disconnect(),
            _ => std::thread::sleep(Duration::from_millis(110)),
        }
        assert!(!bus.is_active());
        assert_eq!(Rc::strong_count(&marker), 1);
    }
}
