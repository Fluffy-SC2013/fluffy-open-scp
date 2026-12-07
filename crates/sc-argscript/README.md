# sc-argscript

Host-independent Rust ArgScript frontend with source-level ER2 rule links.
Zero dependencies; no UI, database, game process, package loader or Python runtime.
The source package is not yet published. Version 0.1.0 describes this bounded API,
not complete compatibility with every SimCity ArgScript dialect.

```rust
use sc_argscript::{rules::{RuleCollector, Resolution}, source::parse_source};

let mut rules = RuleCollector::default();
parse_source("unitRule A\nchain B\nend\nunitRule B\nend", |site, args| {
    rules.observe(site, args)
}).unwrap();
let graph = rules.finish().unwrap();
assert_eq!(graph.links[0].1, Resolution::Unique(1));
```

SDK consumers enable `openscp-sdk` feature `argscript` and use the identical API
under `openscp_sdk::argscript`. This feature is opt-in; defaults remain unchanged.

## Available Rust API

| Module | Scope |
|---|---|
| crate root | ASCII argument splitting, ordered/repeated options, byte spans, structured errors |
| `variables` | Namespace-aware variables and single-pass substitution |
| `macros` | Macro definition, parameter substitution and replay |
| `conditions` | Error types for the boolean/match subset used by the source frontend |
| `source` | Text/file/loader entry points, comments, macros, variables, namespaces, supported conditionals, include/sinclude, file/line/macro/include origins |
| `rules` | unitRule/globalRule collection and successor links; missing/ambiguous targets remain explicit |

`source::parse_with_loader` accepts a host-owned loader, so sources may come from
memory or an archive without adding DBPF dependencies. Hosts supply external
variables explicitly. Unknown domain commands are forwarded to the callback:
callback success means only that the host accepted the command, not that the SDK
validated its game semantics. `RuleCollector` validates links, not rule bodies.

Unsupported directives and expressions fail explicitly. Typed numeric setters,
full arithmetic, argument specifications, domain AST lowering and ERZ output are
not public Rust capabilities yet. Diagnostics preserve partial progress; callback
side effects are not rolled back. Source lines are one-based; argument spans and
syntax offsets refer to the command after substitution, not original columns.

## Development

Run from the repository root with TMP/TEMP set to an existing project `tmp/` child:

```text
cargo test -p sc-argscript
cargo test -p openscp-sdk --no-default-features --features argscript
cargo clippy -p sc-argscript --all-targets -- -D warnings
```

See [DESIGN.md](DESIGN.md) for the complete capability inventory and migration order.
`research/` contains pinned Python reference implementations, their tests and
historical evidence notes. It is excluded from the published crate and is never
called by the Rust library. Historical documents retain their original paths and
status dates; the inventory in DESIGN.md describes this extraction.
