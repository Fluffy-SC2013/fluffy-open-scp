#![cfg(feature = "extensions")]
use openscp_sdk::{
    ResourceId,
    distribution::catalog::*,
    package::{MemoryParseError, MemoryParseLimits, OverlayEntry, write_uncompressed_overlay},
};
fn package(instance: u32, value: u8) -> Vec<u8> {
    write_uncompressed_overlay(&[OverlayEntry::new(
        ResourceId {
            type_id: 1,
            group: 0,
            instance,
        },
        vec![value],
    )])
    .unwrap()
}
fn revision() -> Revision<'static> {
    Revision {
        build: "game-a",
        parser: "1",
        config: "default",
        arguments: "all",
        project: "p@1",
    }
}
fn limits() -> MemoryParseLimits {
    MemoryParseLimits {
        max_input_bytes: 4096,
        max_entries: 2,
    }
}

#[test]
fn snapshot_matches_uncached_even_after_failure() {
    let (a, b, c) = (package(1, 10), package(2, 11), package(2, 12));
    let mut cache = CatalogCache::default();
    let mut baseline = CatalogCache::default();
    baseline.disconnect();
    let ab = [a.as_slice(), b.as_slice()];
    let ba = [b.as_slice(), a.as_slice()];
    let ca = [c.as_slice(), a.as_slice()];
    for (input, route) in [
        (&ab, Route::Cold),
        (&ab, Route::Hit),
        (&ba, Route::ContentOrOrderChanged),
        (&ca, Route::ContentOrOrderChanged),
    ] {
        let reference = baseline.read(input, revision(), limits());
        let actual = cache.read(input, revision(), limits());
        assert_eq!(actual.route, route);
        assert_eq!(reference.parsed, 2);
        assert_eq!(actual.parsed, if route == Route::Hit { 0 } else { 2 });
        let result = actual.result.unwrap();
        assert_eq!(result, reference.result.unwrap());
        assert_eq!(
            result.packages[0][0].instance,
            if input == &ab { 1 } else { 2 }
        );
        println!(
            "{route:?} parsed={} directory={} elapsed={:?} baseline={:?}",
            actual.parsed,
            result.digest.as_str(),
            actual.elapsed,
            reference.elapsed
        );
    }
    let bad = [a.as_slice(), b"invalid"];
    let error = cache.read(&bad, revision(), limits());
    assert_eq!(error.parsed, 2);
    assert_eq!(
        error.result.unwrap_err().to_string(),
        baseline
            .read(&bad, revision(), limits())
            .result
            .unwrap_err()
            .to_string()
    );
    assert_eq!(cache.read(&ca, revision(), limits()).route, Route::Cold);
    cache.disconnect();
    for _ in 0..2 {
        let r = cache.read(&ca, revision(), limits());
        assert_eq!((r.route, r.parsed), (Route::Disconnected, 2));
        assert_eq!(
            r.result.unwrap(),
            baseline.read(&ca, revision(), limits()).result.unwrap()
        );
    }
}
#[test]
fn all_context_fields_and_limits_scope_the_result() {
    let a = package(1, 1);
    let input = [a.as_slice(), a.as_slice()];
    let mut cache = CatalogCache::default();
    for rev in [
        Revision {
            build: "b",
            ..revision()
        },
        Revision {
            parser: "2",
            ..revision()
        },
        Revision {
            config: "custom",
            ..revision()
        },
        Revision {
            arguments: "ids",
            ..revision()
        },
        Revision {
            project: "p@2",
            ..revision()
        },
    ] {
        cache.read(&input, revision(), limits()).result.unwrap();
        let changed = cache.read(&input, rev, limits());
        assert_eq!((changed.route, changed.parsed), (Route::ContextChanged, 2));
        assert_eq!(changed.result.unwrap().packages.len(), 2);
    }
    let r = cache.read(
        &input,
        Revision {
            parser: " ",
            ..revision()
        },
        limits(),
    );
    assert_eq!((r.route, r.parsed), (Route::MissingIdentity, 2));
    assert_eq!(cache.read(&input, revision(), limits()).route, Route::Cold);
    let limited = cache.read(
        &input,
        revision(),
        MemoryParseLimits {
            max_entries: 1,
            ..limits()
        },
    );
    assert!(matches!(
        limited.result,
        Err(MemoryParseError::EntryLimit { .. })
    ));
    cache.read(&input, revision(), limits()).result.unwrap();
    let limited = cache.read(
        &input,
        revision(),
        MemoryParseLimits {
            max_input_bytes: a.len(),
            ..limits()
        },
    );
    assert!(matches!(
        limited.result,
        Err(MemoryParseError::InputLimit { .. })
    ));
}
