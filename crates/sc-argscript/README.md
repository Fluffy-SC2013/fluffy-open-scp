# sc-argscript

Host-independent Rust ArgScript SDK. Use the standalone crate or enable the
`argscript` feature and import `openscp_sdk::argscript`. Source development only;
not a new crates.io release. Python and C++ are reference inputs, never runtime
subprocesses. The only normal dependency is the Rust `libm` math library.

**Migration is incomplete.** The unified frontend and bounded native encoding
are implemented; complete native ER2 compilation is not accepted yet.
See [MIGRATION.md](MIGRATION.md) for tested scope and remaining capabilities.

```rust
use sc_argscript::Parser;
use std::path::Path;
let bytes = Parser::default().compile(
    Path::new("example.er2"),
    "unitRule Example\napplyCount 1\nlocal Mail out 2\nend",
    &|_| Err(std::io::ErrorKind::NotFound.into()),
).unwrap();
assert_eq!(&bytes[..12], &[0,0,0,5,0,0,0,2,0,0,0,14]);
```

## Entry points

- `Parser::parse`: preprocessor plus host command callback; returns effects and
  raw suppressed errors. Effects such as output/wait/help are explicit host work.
- `Parser::analyze`: preprocessor plus typed ER2 domain IR. This does not imply
  that symbolic values, external rule links or native binary encoding are resolved.
- `Parser::compile`: strict preprocessing, IR validation, link validation and
  bounded retail ERZ (5/2/14) encoding. Unsupported instructions fail before
  returning any bytes. Production packaging is not connected to this API.
- `Parser::convert`: typed specification consumption with the configured expression
  environment and explicit caller-owned conversion routes. Missing native routes
  remain deferred; incompatible callback result types or vector shapes fail.
- `Parser::evaluate`, `expression::Environment`: integer/unsigned/boolean/real
  expressions, vectors/RGBA, exact-case function registration and explicit dialect.
- `arguments`: typed argument/option/enum specifications, dependency brackets,
  arrays/repetition, flags, partial writes, conversion route/index diagnostics and
  checked consumer dispatch. `ConversionRegistry` supports exact-case registration,
  replacement/removal and per-instance configuration; it introduces no global hooks.
- `variables::Variables`: scoped variables, exact-case global fallback, single-pass
  substitution and setters; no hidden global parser state.
- `syntax::scan`: original physical text/CRLF, comments and discontinuous byte spans.
- Existing `split_arguments`, `source::*`, `rules::*` and macro APIs remain available.

## Compatibility

`Dialect::Development` preserves recovered game dispatch, including prefix names,
`sqr` matching `sqrt` in real expressions, float32 stores and the SSE remainder
model. `Dialect::OpenSource` explicitly selects public C++ complete-name dispatch,
its `sqr`/`round` behavior and `erf`. These dialects are not interchangeable.
Portable libm and binary64 intermediates do not prove x87 bit identity.

Include loading, external globals, versions and external rule identities are host
inputs. Missing inputs are errors. Analysis may explicitly preserve external
symbols; compilation cannot use them as invented numbers. Diagnostics retain the
file/physical line and macro/include chains. Expression offsets are relative to
expanded arguments; complete original-column mapping through substitutions is
still pending. Callback effects are not rolled back on failure.

The experimental encoder accepts resource operations and explicit application
bounds. Other native instructions, globalRule encoding, implicit application
policy, flags/events/transport layouts and game operation remain unaccepted.
A structurally readable ERZ is not evidence of original-byte or runtime equality.

## Verification

With TMP and TEMP set to an existing project `tmp/` child:

```text
cargo test -p sc-argscript
cargo test -p openscp-sdk --no-default-features --features argscript,package
cargo clippy -p sc-argscript --all-targets -- -D warnings
```

`research/` pins Python implementations and evidence, excluded from the published
crate. `tests/data/python-numeric.tsv` contains 453 differential expression cases
from those models (including the registered match environment) and fixed-seed
arithmetic inputs. NaN payload/sign is outside the model contract.

Real-corpus reproduction and results are in MIGRATION.md. The corpus checker
returns nonzero while full compilation is blocked; successful subset checks
never turn the complete acceptance gate green.
