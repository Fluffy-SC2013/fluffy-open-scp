use sc_argscript::source::{BlockKind, Cause, parse_source, parse_source_with_globals};
use std::collections::HashMap;

fn rows(script: &str) -> Vec<String> {
    let mut rows = Vec::new();
    parse_source(script, |_, args| {
        rows.push(
            args.iter()
                .map(|arg| arg.value)
                .collect::<Vec<_>>()
                .join(" "),
        );
        Ok::<_, ()>(())
    })
    .unwrap();
    rows
}

#[test]
fn macro_reads_the_callers_namespace_and_rule_end_preserves_it() {
    let script = "set cost 1\nnamespace Definition\nset cost 2\ndefine Build()\nunitRule Check\nglobal Points atLeast $Cost\nend\nenddef\nend\nnamespace Garage\nset cost 3000\ncreate Build()\nglobalRule Audit\nemit $cost $:cost\nend\nemit $cost\nend\nemit $cost $Garage:Cost";
    assert_eq!(
        rows(script),
        [
            "unitRule Check",
            "global Points atLeast 3000",
            "end",
            "globalRule Audit",
            "emit 3000 1",
            "end",
            "emit 3000",
            "emit 1 3000"
        ]
    );
}

#[test]
fn lookup_uses_pushed_boundaries_and_reentry_retains_bindings() {
    let script = "set x root\nset a:x misleading\nnamespace A:B\nemit $x\nset x outer\nnamespace C\nemit $X\nset :x literal\nemit ${:A:B:C::x}\nend\nend\nnamespace a:b\nemit $x\nend";
    assert_eq!(
        rows(script),
        ["emit root", "emit outer", "emit literal", "emit outer"]
    );
}

#[test]
fn macros_and_their_caller_share_the_block_stack() {
    let script = "define Open()\nnamespace Generated\nenddef\ndefine Close()\nend\nenddef\ncreate Open()\nset x injected\nunitRule R\ncreate Close()\nemit $x\ncreate Close()\nemit $Generated:x";
    assert_eq!(
        rows(script),
        ["unitRule R", "end", "emit injected", "emit injected"]
    );
}

#[test]
fn exact_global_fallback_uses_the_original_reference() {
    let globals = HashMap::from([
        (":Key".into(), "absolute".into()),
        ("Key".into(), "relative".into()),
    ]);
    let mut seen = vec![];
    parse_source_with_globals("namespace X\nemit $:Key $Key\nend", globals, |_, args| {
        seen.extend(args.iter().map(|arg| arg.value.to_owned()));
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(seen, ["emit", "absolute", "relative"]);
}

#[test]
fn diagnostics_identify_the_innermost_opening_or_invalid_end() {
    for (src, line, calls, cause) in [
        ("namespace", 1, vec![], Cause::ExpectedNamespaceName),
        ("namespace N\nend extra", 2, vec![], Cause::ExpectedBareEnd),
        ("end", 1, vec![], Cause::UnexpectedEnd),
        (
            "namespace N\nunitRule R",
            2,
            vec![],
            Cause::UnclosedBlock(BlockKind::UnitRule),
        ),
        (
            "define M()\nnamespace N\nenddef\ncreate M()",
            2,
            vec![4],
            Cause::UnclosedBlock(BlockKind::Namespace),
        ),
    ] {
        let err = parse_source(src, |_, _| Ok::<_, ()>(())).unwrap_err();
        assert_eq!(
            (err.site.line, err.site.calls, err.cause),
            (line, calls, cause)
        );
    }
}
