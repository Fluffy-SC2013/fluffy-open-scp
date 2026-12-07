use sc_argscript::source::{BlockKind, Cause, parse_with_loader};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
};

#[test]
fn macro_include_uses_execution_directory_and_preserves_both_origins() {
    let sources = [
        (
            "root/defs/macros.er2",
            "define M()\ninclude child.er2\nenddef",
        ),
        ("root/run/start.er2", "create M()"),
        ("root/run/child.er2", "set value ok\nemit $value\nfail"),
    ];
    let mut seen = vec![];
    let e = parse_with_loader(
        Path::new("root/main.er2"),
        "include defs/macros.er2\ninclude run/start.er2",
        HashMap::new(),
        &|p| {
            sources
                .iter()
                .find(|(k, _)| Path::new(k) == p)
                .map(|(_, s)| s.to_string())
                .ok_or_else(|| io::ErrorKind::NotFound.into())
        },
        |site, args| {
            if args[0].value == "fail" {
                return Err("stop");
            }
            seen.push((site.line, args[1].value.to_owned()));
            Ok(())
        },
    )
    .unwrap_err();
    assert_eq!(seen, [(2, "ok".into())]);
    assert_eq!(e.cause, Cause::Command("stop"));
    assert_eq!(e.site.origin.file, Path::new("root/run/child.er2"));
    assert_eq!(e.site.line, 3);
    assert_eq!(e.site.calls, [1]);
    assert_eq!(
        e.site.origin.call_files,
        [PathBuf::from("root/run/start.er2")]
    );
    assert_eq!(
        e.site.origin.includes,
        [
            (PathBuf::from("root/main.er2"), 2),
            (PathBuf::from("root/defs/macros.er2"), 2)
        ]
    );
}

#[test]
fn optional_include_skips_only_missing_files_and_allows_repeated_includes() {
    let mut seen = vec![];
    let e = parse_with_loader(
        Path::new("main"),
        "sinclude missing\ninclude yes\ninclude yes\nsinclude denied",
        HashMap::new(),
        &|p| match p.to_str().unwrap() {
            "yes" => Ok("emit".into()),
            "missing" => Err(io::ErrorKind::NotFound.into()),
            _ => Err(io::ErrorKind::PermissionDenied.into()),
        },
        |_, args| {
            seen.push(args[0].value.to_owned());
            Ok::<_, ()>(())
        },
    )
    .unwrap_err();
    assert_eq!(seen, ["emit", "emit"]);
    assert!(matches!(
        e.cause,
        Cause::IncludeRead(_, io::ErrorKind::PermissionDenied, _)
    ));
}

#[test]
fn cycles_and_unbalanced_child_streams_report_the_child_site() {
    for (text, cause) in [
        (
            "include main",
            Cause::IncludeCycleOrDepth(PathBuf::from("main")),
        ),
        (
            "namespace Inner",
            Cause::UnclosedBlock(BlockKind::Namespace),
        ),
        ("end", Cause::StreamBalance),
    ] {
        let e = parse_with_loader(
            Path::new("main"),
            "namespace Outer\nsinclude child\nend",
            HashMap::new(),
            &|_| Ok(text.into()),
            |_, _| Ok::<_, ()>(()),
        )
        .unwrap_err();
        assert_eq!(e.cause, cause);
        assert_eq!(e.site.origin.file, Path::new("child"));
    }
}
