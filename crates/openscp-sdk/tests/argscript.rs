#![cfg(feature = "argscript")]

use openscp_sdk::argscript::{
    rules::{Resolution, RuleCollector},
    source::{self, Cause},
};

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
