use sc_argscript::source::{Cause, parse_source, parse_source_with_globals};
use sc_argscript::variables::VariableErrorKind;
use std::collections::HashMap;

#[test]
fn villain_building_parameter_selects_authored_threshold() {
    let input = "define Check(building)\nglobal VillainPoints atLeast ${Villain&{building}_VillainPointsNeeded}\nenddef\nset VillainGarage_VillainPointsNeeded 3000\nset VillainLab_VillainPointsNeeded 6000\ncreate Check(Garage)\ncreate Check(Lab)\ncreate Check(Other)";
    let mut seen = vec![];
    let err = parse_source(input, |site, args| {
        seen.push((site.calls.clone(), args[3].value.to_owned()));
        Ok::<_, ()>(())
    })
    .unwrap_err();
    assert_eq!(seen, [(vec![6], "3000".into()), (vec![7], "6000".into())]);
    assert_eq!((err.site.line, err.site.calls), (2, vec![8]));
    assert!(
        matches!(err.cause, Cause::Variable(e) if e.kind == VariableErrorKind::Unknown("VillainOther_VillainPointsNeeded".into()))
    );
}

#[test]
fn lookups_grouping_and_single_pass_assignment() {
    let globals = HashMap::from([
        ("Source".into(), "$unresolved".into()),
        (":Global".into(), "absolute".into()),
        ("Mixed".into(), "shadowed".into()),
        ("Empty".into(), "".into()),
    ]);
    let mut seen = vec![];
    parse_source_with_globals(
        "set MiXeD (a b)\nset copy $Source\nemit $:mixed ${Mixed} $copy ${:Global}\n${Empty}",
        globals,
        |_, args| {
            seen.extend(args.iter().map(|a| a.value.to_owned()));
            Ok::<_, ()>(())
        },
    )
    .unwrap();
    assert_eq!(seen, ["emit", "a b", "a", "b", "$unresolved", "absolute"]);
    let err = parse_source_with_globals(
        "emit $other",
        HashMap::from([("Other".into(), "1".into())]),
        |_, _| Ok::<_, ()>(()),
    )
    .unwrap_err();
    assert!(
        matches!(err.cause,Cause::Variable(e) if e.kind==VariableErrorKind::Unknown("other".into()) && e.span==(5..11))
    );
}

#[test]
fn input_limit_and_malformed_references() {
    for (line, kind) in [
        ("emit $".into(), VariableErrorKind::MissingName),
        ("emit $1".into(), VariableErrorKind::InvalidName),
        ("emit ${x".into(), VariableErrorKind::MissingBrace),
        (
            format!("{}$x", "a".repeat(2046)),
            VariableErrorKind::InputTooLong,
        ),
    ] {
        let err = parse_source(&line, |_, _| Ok::<_, ()>(())).unwrap_err();
        assert!(matches!(err.cause, Cause::Variable(e) if e.kind==kind));
    }
    let globals = HashMap::from([("x".into(), "v".repeat(3000))]);
    parse_source_with_globals(&format!("{}$x", "a".repeat(2045)), globals, |_, args| {
        assert_eq!(args[1].value.len(), 3000);
        Ok::<_, ()>(())
    })
    .unwrap();
}
