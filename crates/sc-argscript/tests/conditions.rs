use sc_argscript::source::{Cause, parse_source};

fn rows(script: &str) -> Vec<String> {
    let mut seen = vec![];
    parse_source(script, |_, args| {
        seen.push(args[0].value.to_owned());
        Ok::<_, ()>(())
    })
    .unwrap();
    seen
}

#[test]
fn only_selected_clause_runs_substitution() {
    assert_eq!(
        rows(
            "set which Garage\nif false\nskip $missing\nelseifExtra (match($which,\"g?ra*\"))\nyes\nelseif $missing\nunused\nelse\nunused\neNdiF"
        ),
        ["yes"]
    );
    assert_eq!(rows("if false\nIF $missing\nelse\nyes\nendif"), ["yes"]);
}

#[test]
fn inactive_parent_still_checks_lowercase_nested_if() {
    let e = parse_source(
        "if false\nif $missing\nendif\nendif",
        |_, _| Ok::<_, ()>(()),
    )
    .unwrap_err();
    assert_eq!(e.site.line, 2);
    assert!(matches!(e.cause, Cause::Variable(_)));
    assert!(rows("if false\nif true\nunused\nelse\nunused\nendif\nendif").is_empty());
}

#[test]
fn boolean_rhs_is_evaluated_and_pattern_preserves_adjacent_stars() {
    let e = parse_source("if (true or unknown())", |_, _| Ok::<_, ()>(())).unwrap_err();
    assert!(matches!(e.cause, Cause::Condition(_)));
    assert_eq!(
        rows("if (not match(a,\"a**\") and match(\"\",\"*\"))\nyes\nendif"),
        ["yes"]
    );
}

#[test]
fn macro_condition_errors_keep_source_chain() {
    let e = parse_source("define M()\nif true\nenddef\ncreate M()", |_, _| {
        Ok::<_, ()>(())
    })
    .unwrap_err();
    assert_eq!(
        (e.site.line, e.site.calls, e.cause),
        (2, vec![4], Cause::UnclosedCondition)
    );
}
