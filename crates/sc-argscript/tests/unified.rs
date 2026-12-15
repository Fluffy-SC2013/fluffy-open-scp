use sc_argscript::{
    arguments::*,
    expression::{Dialect, Environment, Function, Type, Value as Number},
    numbers::*,
    parser::{Config, Parser},
    source::Cause,
    syntax,
};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[test]
fn pinned_python_numeric_differential() {
    let env = Environment::default();
    for row in include_str!("data/python-numeric.tsv").lines() {
        let fields = row.split('\t').collect::<Vec<_>>();
        let (kind, text, want) = (fields[0], fields[1], fields[2]);
        let kind = match kind {
            "int" => Type::Int,
            "uint" => Type::Uint,
            "bool" => Type::Bool,
            _ => Type::Real,
        };
        let result = env.parse(text, kind);
        if want == "ERROR" {
            assert!(result.is_err(), "{text}: {result:?}");
            continue;
        }
        let value = result.unwrap_or_else(|e| panic!("{text}: {e}"));
        let actual = match value {
            Number::Int(v) => v.to_string(),
            Number::Uint(v) => v.to_string(),
            Number::Bool(v) => u8::from(v).to_string(),
            Number::Real(v) => {
                let bytes = (v as f32).to_le_bytes();
                bytes.iter().map(|b| format!("{b:02x}")).collect()
            }
        };
        // NaN payload/sign is not part of the portable model contract.
        if let Number::Real(v) = value
            && v.is_nan()
        {
            let bits = u32::from_le_bytes(std::array::from_fn(|i| {
                u8::from_str_radix(&want[i * 2..i * 2 + 2], 16).unwrap()
            }));
            assert!(f32::from_bits(bits).is_nan());
        } else {
            assert_eq!(actual, want, "{text}");
        }
    }
}
#[test]
fn raw_numeric_width_clamping_and_incomplete_exponent() {
    for (text, bits, end, overflow) in [
        ("  -12tail", (-12i64) as u64, 5, false),
        ("9223372036854775808", i64::MAX as u64, 19, true),
        ("0x", 0, 0, false),
    ] {
        let read = read_integer(text, 0, if text == "0x" { 0 } else { 10 }, false).unwrap();
        assert_eq!((read.bits, read.end, read.overflow), (bits, end, overflow));
    }
    assert_eq!(
        read_integer("-18446744073709551616", 0, 10, true)
            .unwrap()
            .bits,
        1
    );
    assert_eq!(
        read_real("1e+", 0).unwrap(),
        RealRead { value: 1.0, end: 3 }
    );
    assert_eq!(read_real("0.3", 0).unwrap().value, 3.0 * 0.1);
    assert_eq!(
        read_real("-0", 0).unwrap().value.to_bits(),
        (-0.0f64).to_bits()
    );
}
#[test]
fn cpp_dialect_functions_are_explicit_and_do_not_change_game_dispatch() {
    let mut cpp = Environment::default();
    cpp.dialect = Dialect::OpenSource;
    assert_eq!(cpp.real("sqr(3+5)").unwrap(), 64.0);
    assert_eq!(cpp.real("round(-1.5)").unwrap(), -2.0);
    assert_eq!(cpp.real("-7%3").unwrap(), 2.0);
    assert_eq!(cpp.real("erf(0)").unwrap(), 0.0);
    assert_eq!(
        cpp.parse("floor(1.9)+true", Type::Int).unwrap(),
        Number::Int(2)
    );
    let game = Environment::default();
    assert_eq!(game.real("sqr(4)").unwrap(), 2.0);
    assert_eq!(game.real("wrap(-7,3)").unwrap(), 2.0);
    assert!(game.real("erf(0)").is_err());
    assert!(cpp.real("s(9)").is_err());
}
#[test]
fn registration_consumption_case_and_no_short_circuit() {
    let count = Arc::new(AtomicUsize::new(0));
    let calls = Arc::clone(&count);
    let mut env = Environment::default();
    env.register(
        "probe",
        Some(Function {
            integer: Arc::new(move |r| {
                r.strings(0)?;
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(1.0)
            }),
            real: None,
        }),
    );
    assert_eq!(
        env.parse("true or probe()", Type::Bool).unwrap(),
        Number::Bool(true)
    );
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert!(env.parse("Probe()", Type::Int).is_err());
    assert!(env.real("probe()").is_err());
    env.register("probe", None);
    assert!(env.parse("probe()", Type::Int).is_err());
    assert!(env.real(&"(".repeat(200)).is_err());
}
#[test]
fn vectors_preserve_broadcast_rgba_and_trailing_component_behavior() {
    let env = Environment::default();
    assert_eq!(env.vector("2", 3, false).unwrap(), [2.0; 3]);
    assert_eq!(env.vector("1,2,3", 4, true).unwrap(), [1.0, 2.0, 3.0, 1.0]);
    assert!(env.vector("1,2", 3, false).is_err());
    assert_eq!(
        env.vector("1,2,3,extra", 3, false).unwrap(),
        [1.0, 2.0, 3.0]
    );
}
#[test]
fn specs_preserve_flags_partial_writes_and_conversion_failure() {
    let mut spec = ArgumentSpec::default();
    let mut first = ArgInfo::new("first", 2);
    first.flag = Some(3);
    spec.arguments = vec![first, ArgInfo::new("second", 2)];
    let argv = ["cmd", "7", "1/0"].map(String::from);
    let result = spec.parse(&argv, Some(&Environment::default()));
    assert_eq!(result.flags, 8);
    assert_eq!(result.cursor, 2);
    assert_eq!(result.writes[0].value, Value::Int(7));
    assert_eq!(result.writes.len(), 1);
    assert!(result.conversion_failure.is_some());
    assert!(!result.fully_converted());
    let argv = ["cmd", "-mystery"].map(String::from);
    assert_eq!(spec.parse(&argv, None).native_code, 5);
}
#[test]
fn specs_support_dependency_repeat_nested_vector_and_enum_precedence() {
    let rows = vec![
        ("required".into(), Some(ArgInfo::new("required", 6))),
        ("[optional]".into(), Some(ArgInfo::new("optional", 6))),
    ];
    let mut spec = ArgumentSpec {
        arguments: dependency_slots(&rows).unwrap(),
        ..Default::default()
    };
    assert!(
        spec.parse(&["cmd".into(), "one".into()], None)
            .fully_converted()
    );
    spec.arguments = vec![ArgInfo::new("values", 2 | VECTOR | REPEAT)];
    let r = spec.parse(
        &["cmd".into(), "1".into(), "2".into()],
        Some(&Environment::default()),
    );
    assert!(r.fully_converted());
    assert!(r.writes.iter().all(|w| w.append));
    spec.arguments = vec![ArgInfo::new("enum", 12)];
    spec.enums = vec![EnumSpec {
        name: "color".into(),
        values: vec![("red".into(), 1)],
        help_values: vec![("RED".into(), 2)],
    }];
    assert_eq!(
        spec.parse(&["cmd".into(), "red".into()], None).writes[0].value,
        Value::Int(2)
    );
}
#[test]
fn command_args_keep_repeated_options_and_original_storage() {
    let mut args = CommandArgs::parse("cmd main -x one -x two -1").unwrap();
    args.chomp();
    assert_eq!(args.main(), ["main"]);
    assert_eq!(args.argv[0].value, "cmd");
    assert_eq!(args.option("x").unwrap(), ["one"]);
    assert_eq!(args.unhandled(), ["-x"]);
    assert_eq!(args.option("x").unwrap(), ["two", "-1"]);
    assert!(args.unhandled().is_empty());
}
#[test]
fn typed_setters_meta_functions_and_macro_arrays_share_frontend() {
    let script = "seti a (2+3*4)\nsetu u -1\nsetb yes (2>1)\nsetf f (16777216+1)\nsetv3 v 2\ndefine M(i n)\nemit &i &n $a $u $yes $f $v\nenddef\nif (varExists(a) and defExists(m) and commandExists(SET))\narrayCreate M 2\nendif";
    let mut rows = vec![];
    Parser::default()
        .parse(Path::new("main"), script, &|_| unreachable!(), |_, args| {
            rows.push(args.iter().map(|a| a.value.to_owned()).collect::<Vec<_>>());
            Ok::<_, ()>(())
        })
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        [
            "emit",
            "0",
            "2",
            "14",
            "4294967295",
            "1",
            "16777217.000000",
            "2.000000,2.000000,2.000000"
        ]
    );
}
#[test]
fn silent_macro_failure_retains_raw_error_and_compile_rejects_it() {
    let script = "define M()\nerror broken\nenddef\nscreate M()\noutput continued";
    let parser = Parser::default();
    let report = parser
        .parse(Path::new("main"), script, &|_| unreachable!(), |_, _| {
            Ok::<_, ()>(())
        })
        .unwrap();
    assert_eq!(report.suppressed.len(), 1);
    assert!(matches!(&report.suppressed[0].cause,Cause::ExplicitError(s) if s=="broken"));
    assert!(matches!(
        parser.compile(Path::new("main"), script, &|_| unreachable!()),
        Err(sc_argscript::parser::CompileError::SuppressedFailure(_))
    ));
}
#[test]
fn lossless_comments_and_crlf_keep_discontinuous_original_spans() {
    let source = "foo#< removed #>bar\r\nemit \"a#b\"\r\n";
    let doc = syntax::scan(source);
    assert!(doc.diagnostics.is_empty());
    assert_eq!(doc.lines.iter().map(|l| l.raw).collect::<String>(), source);
    assert_eq!(doc.lines[0].tokens[0].value, "foobar");
    assert_eq!(doc.lines[0].tokens[0].source_segments, [0..3, 16..19]);
    assert_eq!(doc.lines[1].tokens[1].value, "a#b");
}
#[test]
fn compile_gate_rejects_unknown_commands_unresolved_edges_and_implicit_policy() {
    let parser = Parser::default();
    let loader = |_: &Path| unreachable!();
    for source in [
        "unitRule A\nunknown x\nend",
        "unitRule A\nchain Missing\nend",
        "unitRule A\nlocal Mail out 1\nend",
    ] {
        assert!(
            parser.compile(Path::new("main"), source, &loader).is_err(),
            "{source}"
        );
    }
    assert!(
        parser
            .compile(
                Path::new("main"),
                "unitRule A\napplyCount 1\nlocal Mail out 1\nend",
                &loader
            )
            .is_ok()
    );
}
#[test]
fn configured_versions_and_directory_loader_keep_origins() {
    let config = Config {
        versions: Some((1, 3)),
        ..Default::default()
    };
    let parser = Parser::new(config);
    let mut values = vec![];
    parser
        .parse(
            Path::new("main"),
            "version 2\npushDir other\ninclude child\npopDir",
            &|p| {
                assert_eq!(p, Path::new("other/child"));
                Ok("emit here".into())
            },
            |s, a| {
                values.push((s.origin.file.clone(), a[1].value.to_owned()));
                Ok::<_, ()>(())
            },
        )
        .unwrap();
    assert_eq!(values[0].0, Path::new("other/child"));
    assert_eq!(values[0].1, "here");
}
#[test]
fn flags_and_global_flags_accept_ifnot_and_reject_malformed_ifnot() {
    use sc_argscript::er2::{Instruction, symbol_id};

    let parser = Parser::default();
    let loader = |_: &Path| unreachable!();
    let source = "\
globalRule EnableCrime
globalFlags -if SandboxActive -ifNot CrimeEnabled -set CrimeEnabled
end
unitRule LocalGuard
flags -ifNot IsOnFire -clear Burning
end";
    let (program, _) = parser
        .analyze(Path::new("main"), source, &loader)
        .expect("flags and globalFlags should accept -ifNot");
    assert_eq!(program.rules.len(), 2);

    match &program.rules[0].body[0].instruction {
        Instruction::Flags { global, operations } => {
            assert!(*global);
            assert_eq!(operations.len(), 3);
            assert_eq!(operations[0].0, "if");
            assert_eq!(operations[0].1[0].name, "SandboxActive");
            assert_eq!(operations[1].0, "ifnot");
            assert_eq!(operations[1].1[0].name, "CrimeEnabled");
            assert_eq!(operations[1].1[0].id, symbol_id("CrimeEnabled"));
            assert_eq!(operations[2].0, "set");
            assert_eq!(operations[2].1[0].name, "CrimeEnabled");
        }
        other => panic!("expected Instruction::Flags, got {other:?}"),
    }

    match &program.rules[1].body[0].instruction {
        Instruction::Flags { global, operations } => {
            assert!(!*global);
            assert_eq!(operations.len(), 2);
            assert_eq!(operations[0].0, "ifnot");
            assert_eq!(operations[0].1[0].name, "IsOnFire");
            assert_eq!(operations[1].0, "clear");
            assert_eq!(operations[1].1[0].name, "Burning");
        }
        other => panic!("expected Instruction::Flags, got {other:?}"),
    }

    for invalid in [
        "unitRule Bad\nflags -ifNot\nend",
        "unitRule Bad\nflags -ifNot A -ifNot B\nend",
        "unitRule Bad\nflags -ifNot 123Bad\nend",
    ] {
        assert!(
            parser.analyze(Path::new("main"), invalid, &loader).is_err(),
            "expected error for: {invalid}"
        );
    }
}
