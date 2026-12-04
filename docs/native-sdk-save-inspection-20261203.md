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
complete save or game loadability. Surgical cell patching is now provided as
described below; no full-state reserializer, directory discovery, save import,
delta replay or game invocation is introduced.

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

Remaining work: bounded unit/path and later-record parsing, save-history
selection and evidence-based delta replay. Full-save validation is
not inferred from the implemented map checks.

## Current launcher-facing information coverage

| Information | `openscp_sdk::save` status |
|---|---|
| Compression, state/map versions, game/scripts identity | Parsed |
| Environment ID, simulation ticks, next UID | Parsed; environment is not a region-instance ID |
| Map ID, dimensions, signed cells and checksum | Parsed, validated and surgically editable |
| City population, treasury, separate front-end balance, mayor rating | Parsed from companion MetaData; income/expenses remain unavailable |
| Region ID/name, city Box ID/name, map template | Parsed from companion MetaData, not a bare EGB |
| City slot UID, claim/abandoned state, creator ID, coordinates | Parsed from companion MetaData |
| Metadata update time / snapshot filename save time | Parsed separately; neither is measured wall-clock session duration |
| Game UI last-played / joining labels | max(boxes.updated) / min(created for current creator), confirmed from Continue-tab UI; see launch/lastplayed follow-up |
| Units, paths, later simulation records and play/server history | Unvalidated tail / not replayed |

The older `properties::region_state` API also exposes a map/unit/path subset and
can use `misc/MetaData` template identity for discovery. That is not a typed save
summary API and does not supply the missing population/economy/name/slot contract.
SCMOD `save_families[].region_id/city_id` fields are publisher declarations, not
values extracted and verified from a game's save. A launcher must not display
them as parsed save facts. The new bounded companion-metadata reader fills the
summary gap; it does not replace evidence-backed delta/history selection. Missing
values remain unknown rather than being inferred as zero.

## Resource-editor acceptance follow-up

`sc-save::edit::patch_maps` and `Save::with_map_edits` now support surgical cell
edits and same-encoding EGB readback without a terrain package or region folder.
Unknown decoded bytes are preserved. `openscp_sdk::save_editor` additionally
exposes the existing native brush and wind APIs, gated by `save-editor`.
Source reference: `region_state/edit.rs::patch_maps`; brush/wind implementations
are re-exported unchanged. Existing application code has not been rerouted.

Local verification used existing archived user files directly, read-only: played
city slot 1036 and unplayed slot 1030 in a LittleGorge region. Both passed new-vs-
existing map-patch byte equality, wind changes, complete decoded-byte undo, metadata
binding and original-file preservation. Actual save metadata exposes 16 slots.
The normal SDK suite and independent consumer checks passed (66 normal dependency
packages); save tests and strict sc-save Clippy passed. Input hashes and probe
logs are under `tmp/sdk-save-family-20261203/`. These are offline file checks,
not a game launch or proof that an edited save loads in-game.

A single EGB is sufficient for the SDK's resource grid edits. It does not contain
the regional overview mesh/texture assets or the complete region/city summary.
The current application's screenshot flow still requires a terrain package for
its 3D preview; simplifying that UI is not implemented by this SDK increment.
For a launcher or future file-picker, selecting one EGB can be the user action,
while a host adapter optionally resolves `misc/MetaData` from its parent save
family and existing game assets from the selected install. With a standalone
copied/renamed EGB those fields must stay unknown; do not synthesize a new region
or overwrite the original save family to fill them in.
