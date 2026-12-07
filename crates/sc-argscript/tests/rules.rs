use sc_argscript::{rules::*, source::parse_source};

#[test]
fn resolves_forward_and_macro_targets_and_keeps_action_only_out_of_graph() {
    let mut collector = RuleCollector::default();
    let source = "globalRule From\nchain t\nonSuccess -createUnit U (0,0,0)\nonFail Outside\nend\ndefine Make(x)\nunitRule &{x}\nonSuccess T -createUnit U (0,0,0)\nend\nenddef\ncreate Make(T)";
    parse_source(source, |s, a| collector.observe(s, a)).unwrap();
    let graph = collector.finish().unwrap();
    assert_eq!(graph.links.len(), 3);
    let (r, target) = &graph.links[0];
    assert_eq!(
        (r.owner, r.branch, r.site.line, target),
        (0, Branch::Chain, 2, &Resolution::Unique(1))
    );
    assert_eq!(graph.rules[1].site.calls, [11]);
    assert_eq!(graph.links[1].1, Resolution::Missing);
    assert_eq!(graph.links[2].1, Resolution::Unique(1));
}

#[test]
fn only_unit_definitions_are_candidates_and_duplicates_are_visible() {
    let mut c = RuleCollector::default();
    parse_source(
        "unitRule S\nchain A\nchain B\nend\nglobalRule B\nend\nunitRule A\nend\nunitRule a\nend",
        |s, a| c.observe(s, a),
    )
    .unwrap();
    let graph = c.finish().unwrap();
    assert_eq!(graph.links[0].1, Resolution::Ambiguous(vec![2, 3]));
    assert_eq!(graph.links[1].1, Resolution::Missing);
}
