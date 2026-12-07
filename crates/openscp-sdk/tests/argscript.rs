#![cfg(feature = "argscript")]

use openscp_sdk::argscript::{
    rules::{Resolution, RuleCollector},
    source::{self, Cause},
};

#[test]
fn sdk_unified_parser_applies_only_the_callers_explicit_converter() {
    use openscp_sdk::argscript::{
        Config, Parser,
        arguments::{ArgInfo, ArgumentSpec, Value},
    };
    let spec = ArgumentSpec {
        arguments: vec![ArgInfo::new("color", 10)],
        ..Default::default()
    };
    let argv = ["color", "named-color"].map(String::from);
    assert!(!Parser::default().convert(&spec, &argv).fully_converted());
    let mut config = Config::default();
    config.converters.register(
        "ParseRGB",
        Some(std::sync::Arc::new(|_| {
            Ok(Value::Vector(vec![0.25, 0.5, 1.0]))
        })),
    );
    let result = Parser::new(config).convert(&spec, &argv);
    assert!(result.fully_converted());
    assert_eq!(result.writes[0].value, Value::Vector(vec![0.25, 0.5, 1.0]));
}

#[test]
fn sdk_frontend_links_macro_generated_rules_and_preserves_failure() {
    let mut collector = RuleCollector::default();
    source::parse_source(
        "define Make(name)\nunitRule &name\nchain Target\nend\nenddef\ncreate Make(From)\nunitRule Target\nend",
        |site, args| collector.observe(site, args),
    ).unwrap();
    let graph = collector.finish().unwrap();
    assert_eq!(graph.links[0].1, Resolution::Unique(1));
    assert_eq!(graph.rules[0].site.calls, [6]);
    let error = source::parse_source("emit $Missing", |_, _| Ok::<_, ()>(())).unwrap_err();
    assert!(matches!(error.cause, Cause::Variable(_)));
}

#[cfg(feature = "package")]
#[test]
fn unified_compile_entry_writes_native_layout_and_stops_on_unknown_semantics() {
    use openscp_sdk::argscript::parser::{CompileError, Parser};
    let parser = Parser::default();
    let loader = |_: &std::path::Path| unreachable!();
    let source = "unitRule Example\napplyCount 1\nlocal Mail in 2\nglobal Coins out 3\nend";
    let bytes = parser
        .compile(std::path::Path::new("example.er2"), source, &loader)
        .unwrap();
    let decoded = openscp_sdk::package::erz_parse_summary(&bytes).unwrap();
    assert!(decoded.exact);
    assert_eq!((decoded.major, decoded.minor, decoded.layout), (5, 2, 14));
    assert_eq!(decoded.rule_count, 1);
    assert_eq!(decoded.rule_samples[0].min_apply, 1);
    let error = parser
        .compile(
            std::path::Path::new("example.er2"),
            "unitRule Example\nrate 4\nend",
            &loader,
        )
        .unwrap_err();
    assert!(matches!(error, CompileError::Encoding(_)));
}
