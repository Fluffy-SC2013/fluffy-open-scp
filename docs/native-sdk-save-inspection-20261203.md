# Save inspection and unified SDK errors — 2026-12-03

Previous infrastructure committed as `0b7c8c8`; SCMOD migration is `4bf3457`.

New `sc-save` exposes bounded, read-only `Save::parse` for raw/single-member gzip
snapshots and borrowed `Snapshot::parse` for decoded data. It follows the existing
`sc-properties/src/region_state.rs::map_reader` and map loop in
`read_state_prefix`, without modifying or calling the existing save write paths.
Supported state versions are 17/18/20 and map versions 3/4. Parsed fields include
game/scripts identity, environment, ticks, next UID and maps with signed cell
values, square dimensions and checksums. Unknown bytes are retained exactly.

Scope is explicitly header/map inspection: units, paths and subsequent simulation
records remain an unvalidated opaque tail. A successful parse does not certify a
complete save or game loadability. No writer, directory discovery, save import,
family selection, delta replay, or game invocation is introduced.

Per-input, decompression, map-count, per-map-cell and aggregate-cell budgets are
checked before expensive traversal. Cell views borrow bytes rather than allocating
one integer vector per map. Save retains original and decoded buffers; limits are
per buffer rather than a global memory accounting mechanism. Gzip CRC, truncation,
concatenation and trailing-byte failures are explicit.

## Unified consumer contract

```toml
openscp-sdk = { path = "path/to/crates/openscp-sdk", default-features = false,
                features = ["save", "distribution", "protocol"] }
```

All three modules are opt-in re-exports. `save` does not activate the heavier
`properties` feature or depend on editor/game/database services. Their native
errors support `?` into `openscp_sdk::Error`, preserving source chains and native
machine-readable codes; existing error codes and default features remain intact.
The optional exports are source-only and have not been published to crates.io.

SDK-level tests cross-check map interpretation against a synthetic state produced
by the existing region_state bootstrap writer and parsed by its reader. This use
of the legacy writer is fixture generation only. The new library exposes no lossy
save rewrite API.

## Validation scope

Tests cover all six state/map version combinations in raw and gzip form, identity
fields, negative cells, unknown-tail preservation, every truncation of a fixed
fixture prefix, checksum corruption, unsupported versions/extensions, large counts,
individual and aggregate budgets, gzip CRC/truncation/trailing members, SDK error
composition and independent consumer imports. Inputs are synthetic; no retail save
or runtime game session was used for acceptance.

The existing SDK check script includes save-only, save+properties and all three
extensions together, plus downstream feature and host-dependency checks. Local
logs are under `tmp/sdk-save-20261203/`. Example inspection is available via
`cargo run -p sc-save --example inspect -- <explicit-file.egb>`; the caller must
set TMP/TEMP to the project's tmp directory before invoking Cargo on Windows.

Remaining work: bounded unit/path and later-record parsing, save-family metadata
and history selection, and evidence-based delta replay. Full-save validation is
not inferred from the implemented map checks.
