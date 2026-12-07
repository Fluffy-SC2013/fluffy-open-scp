use sc_argscript::{Config, Parser, arguments::*, expression::Environment, numbers::NumericError};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

fn one(type_id: u16) -> ArgumentSpec {
    ArgumentSpec {
        arguments: vec![ArgInfo::new("value", type_id)],
        ..Default::default()
    }
}

#[test]
fn caller_can_resolve_a_deferred_route_through_the_unified_parser() {
    let argv = ["color", "custom"].map(String::from);
    let spec = one(10);
    let default = Parser::default().convert(&spec, &argv);
    assert!(!default.fully_converted());
    assert!(matches!(
        default.writes[0].value,
        Value::Deferred {
            route: "ParseRGB",
            ..
        }
    ));
    let mut config = Config::default();
    config.converters.register(
        "ParseRGB",
        Some(Arc::new(|text| {
            assert_eq!(text, "custom");
            Ok(Value::Vector(vec![0.1, 0.2, 0.3]))
        })),
    );
    let result = Parser::new(config).convert(&spec, &argv);
    assert!(result.fully_converted());
    assert_eq!(result.writes[0].value, Value::Vector(vec![0.1, 0.2, 0.3]));
    assert!(!Parser::default().convert(&spec, &argv).fully_converted());
}

#[test]
fn registration_is_exact_case_and_can_be_replaced_or_removed() {
    let mut registry = ConversionRegistry::default();
    let argv = ["command", "ignored"].map(String::from);
    let env = Environment::default();
    let spec = one(10);
    registry.register(
        "parsergb",
        Some(Arc::new(|_| Ok(Value::Vector(vec![1.0; 3])))),
    );
    assert!(
        !spec
            .parse_with_converters(&argv, Some(&env), &registry)
            .fully_converted()
    );
    registry.register(
        "ParseRGB",
        Some(Arc::new(|_| Ok(Value::Vector(vec![2.0; 3])))),
    );
    registry.register(
        "ParseRGB",
        Some(Arc::new(|_| Ok(Value::Vector(vec![3.0; 3])))),
    );
    assert_eq!(
        spec.parse_with_converters(&argv, Some(&env), &registry)
            .writes[0]
            .value,
        Value::Vector(vec![3.0; 3])
    );
    registry.register("ParseRGB", None);
    assert!(!registry.contains("ParseRGB"));
    assert!(
        !spec
            .parse_with_converters(&argv, Some(&env), &registry)
            .fully_converted()
    );
}

#[test]
fn converter_failures_keep_original_cursor_flags_and_prior_writes() {
    let mut first = ArgInfo::new("first", 2);
    first.flag = Some(5);
    let spec = ArgumentSpec {
        arguments: vec![first, ArgInfo::new("color", 10)],
        ..Default::default()
    };
    let mut registry = ConversionRegistry::default();
    registry.register(
        "ParseRGB",
        Some(Arc::new(|_| {
            Err(NumericError {
                offset: 2,
                message: "host palette failure".into(),
            })
        })),
    );
    let argv = ["command", "7", "bad"].map(String::from);
    let result = spec.parse_with_converters(&argv, Some(&Environment::default()), &registry);
    assert_eq!(result.cursor, 2);
    assert_eq!(result.flags, 1 << 5);
    assert_eq!(result.writes.len(), 1);
    let context = result.conversion_context.as_ref().unwrap();
    assert_eq!(context.route, Some("ParseRGB"));
    assert_eq!(context.argv_index, 2);
    assert_eq!(result.writes[0].value, Value::Int(7));
    assert_eq!(
        result.conversion_failure.unwrap().message,
        "host palette failure"
    );
}

#[test]
fn wrong_result_type_or_shape_cannot_pass_the_conversion_gate() {
    let env = Environment::default();
    let argv = ["command", "color"].map(String::from);
    for value in [
        Value::Int(3),
        Value::Vector(vec![1.0; 2]),
        Value::Text("not a color".into()),
    ] {
        let mut registry = ConversionRegistry::default();
        registry.register("ParseRGB", Some(Arc::new(move |_| Ok(value.clone()))));
        let result = one(10).parse_with_converters(&argv, Some(&env), &registry);
        assert!(!result.fully_converted());
        assert!(result.conversion_failure.is_some());
        assert!(result.writes.is_empty());
    }
}

#[test]
fn arrays_use_the_native_array_route_instead_of_the_scalar_route() {
    let mut registry = ConversionRegistry::default();
    registry.register("AtoI64", Some(Arc::new(|_| Ok(Value::Int(11)))));
    registry.register("StrtoI32", Some(Arc::new(|_| Ok(Value::Int(22)))));
    let argv = ["command", "2 3"].map(String::from);
    assert_eq!(
        one(2).parse_with_converters(&argv, None, &registry).writes[0].value,
        Value::Int(11)
    );
    let result = one(2 | VECTOR).parse_with_converters(&argv, None, &registry);
    assert!(result.fully_converted());
    assert_eq!(result.writes.len(), 2);
    assert!(
        result
            .writes
            .iter()
            .all(|w| w.append && w.value == Value::Int(22))
    );
}

#[test]
fn failed_or_deferred_conversion_never_calls_the_checked_consumer() {
    let calls = Arc::new(AtomicUsize::new(0));
    let env = Environment::default();
    let argv = ["command", "color"].map(String::from);
    let mut registry = ConversionRegistry::default();
    let spec = one(10);
    for _ in 0..2 {
        let captured = Arc::clone(&calls);
        assert!(
            spec.checked_execute_with_converters(&argv, Some(&env), &registry, move |_, _| {
                captured.fetch_add(1, Ordering::SeqCst)
            })
            .is_err()
        );
        registry.register(
            "ParseRGB",
            Some(Arc::new(|_| {
                Err(NumericError {
                    offset: 0,
                    message: "failed".into(),
                })
            })),
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    registry.register(
        "ParseRGB",
        Some(Arc::new(|_| Ok(Value::Vector(vec![1.0; 3])))),
    );
    spec.checked_execute_with_converters(&argv, Some(&env), &registry, |_, _| {
        calls.fetch_add(1, Ordering::SeqCst)
    })
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn destinationless_arguments_skip_host_conversion_and_clones_are_isolated() {
    let calls = Arc::new(AtomicUsize::new(0));
    let captured = Arc::clone(&calls);
    let mut registry = ConversionRegistry::default();
    registry.register(
        "ParseFloat",
        Some(Arc::new(move |_| {
            captured.fetch_add(1, Ordering::SeqCst);
            Ok(Value::Float(9.0))
        })),
    );
    let mut clone = registry.clone();
    clone.register("ParseFloat", None);
    assert!(registry.contains("ParseFloat"));
    let mut spec = one(3);
    spec.arguments[0].destination = None;
    assert!(
        spec.parse_with_converters(
            &["cmd".into(), "ignored".into()],
            Some(&Environment::default()),
            &registry
        )
        .fully_converted()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}
