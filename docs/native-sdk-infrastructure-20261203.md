# Native SDK infrastructure baseline — 2026-12-03

Branch: `dev/native-sdk`. This increment prioritizes SCMOD migration and protocol
primitives; full save parsing and multiplayer services remain separate work.

## SCMOD migration

Cherry-picked `8d40788a5943249a4bb30fba2b949f1e928c3d06` from
`dev/rendering-optimisation` as `4bf3457`. `crates/scmod` is unchanged from the
source commit. Workspace/app manifest conflicts retain native-sdk's existing
members and dependencies and add only scmod; unrelated sc-map/rendering/app
publishing/install code is not imported. The accompanying format and planning
documents are retained as migration context.

The codec supports bounded archive reads/writes, manifest/path validation,
payload hash verification, deterministic output and write readback. Its tests
include multi-package and save-family containers. These do not establish EGB
semantic validity, installation behavior or in-game acceptance.

The source README's reference to `src-tauri/src/distribution` describes the source
branch adapter; that adapter is not part of this cherry-pick.

## SDK entry points

```toml
# Source checkout; these extensions are not published to crates.io yet.
openscp-sdk = { path = "path/to/crates/openscp-sdk", default-features = false,
                features = ["distribution", "protocol"] }
```

`distribution` re-exports scmod without copying its types. `protocol` re-exports
the new dependency-free `sc-protocol` crate. Existing default features and the
four published format-library implementations are unchanged. Neither extension
imports Tauri, SQLite, registry, game discovery or an async runtime.

## Protocol foundation

The application message codec implements recovered WS IDs 400/401/403/406/407/
609/452/453 with big-endian fields, explicit directions and caller-supplied input
and output limits. Decode borrows opaque UI/unknown payload bytes. Fixed records
reject short or trailing data; that strictness is a library policy rather than
a claim about the original client's acceptance of trailing bytes. Unknown records
cannot disguise known IDs on encode.

`ContentMd5` represents the game's exact lowercase hex header and can format a
caller-computed 16-byte digest. It does not calculate or verify body hashes.
The handshake version-8 constant records client evidence; no WS transport is
implemented. Transport adapters must bound buffers before reassembly, handle
masking/fragmentation, establish cookies/sessions and verify version compatibility.

No speculative login JSON, server-side delta generation or play-to-server delta
conversion is implemented. Contracts derive from the static census, not captures.

## Impact and checks

Affected callers are opt-in SDK consumers. Persistence is limited to the already
ported scmod stream codec; the new protocol codec has no I/O. Existing DBPF,
PROP, RW4, EGB, application startup, package deployment and SQLite implementations
are untouched. Tests exercise positive wire vectors, every truncation of fixed
records, extra bytes, wrong directions, size boundaries, unknown extensions,
opaque UI preservation, MD5 syntax and facade type identity.

The SDK check script now covers both new features independently and together,
scmod/sc-protocol tests, an independent SCMOD write/verify/copy consumer, and the
SDK consumer with both extensions. It also rejects host dependencies in the
extended consumer's normal dependency graph. TMP/TEMP are set under project tmp.

Local results: `python scripts/check_native_sdk.py` passed (65 normal dependency
packages for the extended consumer); all 20 scmod codec tests passed, as did the
three protocol tests and SDK feature/consumer matrix. `cargo clippy --locked -p
sc-protocol --all-targets -- -D warnings`, formatting and diff whitespace checks
passed. These are static/offline checks; game/network acceptance was not run.
Full output: `tmp/sdk-protocol-20261203/sdk-checks.log` (local, git-ignored).

Next save work should expose a bounded EGB inspection contract while preserving
unknown data and separating container validity from simulation compatibility.
Next protocol work should reconstruct REST/login schemas and delta envelopes
from evidence before selecting a network runtime or implementing server rules.
No game launch, deployment, registry publication or push is part of this increment.
