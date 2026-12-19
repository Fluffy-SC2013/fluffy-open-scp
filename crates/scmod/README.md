# scmod

Host-independent Rust infrastructure for SCMOD v1 distribution archives. This crate
does not depend on Tauri, an application database, a game directory, or an async
runtime. It performs no installation, file discovery, execution, or implicit
temporary-file creation. OpenSCP's application adapter lives in
`src-tauri/src/distribution`; this library remains independent of that adapter.

## Implemented

- Strict typed manifests, duplicate-key rejection, explicit format/features,
  content-addressed package names, save-family membership, and dependency syntax.
- Complete SHA-256 byte hashes and `OpenSCP_<sha256>.package` / `.scmod` names.
- Deterministic ZIP writing with sorted manifest/file sets, fixed UNIX permissions,
  DOS epoch timestamps and Deflate level 6. The writer rereads every output before
  returning success; the outer hash is computed from the finalized seekable file.
  Byte reproducibility requires the same dependency lock and writer configuration;
  the writer profile is an algorithm identifier, not a dependency-lock fingerprint.
- Store/Deflate and ZIP64 reading; bounded central-directory preflight before the
  ZIP backend allocates metadata; strict local/central header consistency.
- UTF-8/NFC paths, Unicode case-folded collisions, Windows reserved names, duplicate
  paths, file/parent collisions, overlapping entries, and non-regular-file checks.
- Streaming size/hash/CRC verification, per-file/total/archive/metadata/ratio limits,
  cancellation, progress, and structured error code/phase/path diagnostics.
- Revalidated copying from a verified archive into a caller-provided staging sink.

This is a **container and manifest codec**, not a claim that contained DBPF/EGB
files are semantically valid or that a game/save can run them. Dependency ranges
can be parsed/matched, but dependency resolution, game detection, DBPF reference
scanning, installation inventories, transactions and SDK umbrella exports remain
separate layers. Bundled SCMOD dependencies currently fail with
`unsupported_feature`; they are never silently accepted without verification.
Resource-index files are hash-checked opaque data; their TGI claims are not trusted.
Save-family files are carried with their original paths; there is no save import.

## API

### Optional launcher presentation metadata

`name` and `authors` retain their existing meanings. New optional fields:

```json
{
  "description": {"en-US": "Detailed mod information", "zh-CN": "模组详细介绍"},
  "avatar": "assets/avatar.png",
  "gallery": [
    {"path": "assets/day.png", "caption": {"en-US": "Daytime", "zh-CN": "日间"}},
    {"path": "assets/night.png"}
  ]
}
```

The snippet extends a complete manifest. `avatar` is the mod's thumbnail; gallery
entries preserve authored order and may have localized captions. `description`
and captions are plain text, not HTML. Missing/empty description or gallery and
missing avatar are omitted on write; existing manifests remain valid.

Every referenced image must also be declared in `files` with `kind: "image"`,
`target: "none"`, size and SHA-256. The existing archive verification/copy APIs
apply unchanged. References are archive-relative paths, not URLs or filesystem
paths. A preview exposes metadata before payload verification; use `verify` and
`copy_file` before displaying bundled image bytes. Image decoding is the host's
responsibility; the archive codec verifies bytes, not image format validity.

Available unchanged via `openscp_sdk::distribution::Manifest` and
`openscp_sdk::distribution::manifest::GalleryImage`. New fields require an updated
SDK: older strict v1 readers reject unknown fields. No format-version bump or
automatic compatibility with older readers is claimed. Programmatic struct
initializers must supply the added fields; serde defaults cover JSON readers.

`Manifest::from_slice` validates typed JSON under `Limits`.
`Manifest::canonical_bytes` normalizes set ordering for reproducible serialization.
`read_manifest` returns `ManifestPreview`; payload integrity is **unverified**.
`verify` returns `VerifiedArchive<R>` only after checking every declared file.
Only manifest-listed payloads can be copied through `VerifiedArchive::copy_file`.

`write` takes an empty `Read + Write + Seek` target, a manifest, an `ArtifactSource`,
limits and operation context, and returns the target and `WriteReport`. The Read
bound supports full readback and an accurate final archive digest, including ZIP
header backpatches. Targets may be `Cursor<Vec<u8>>` or a caller-opened staging file;
payload streams do not need Seek. A failed write may leave a partial target; do
not publish it. A failed copy may leave partial bytes; only commit a staging sink
after success. No filesystem extraction API is provided, so the host remains
responsible for no-follow/reparse-point-safe staging and atomic publication.

```rust
use scmod::{Manifest, Limits, OperationContext, read_manifest, verify};
use std::io::Cursor;

fn inspect(bytes: Vec<u8>) -> scmod::Result<()> {
    let limits = Limits::default();
    let preview = read_manifest(Cursor::new(&bytes), &limits)?;
    println!("Candidate: {} {}", preview.manifest.id, preview.manifest.version);

    let mut archive = verify(Cursor::new(bytes), &limits, &OperationContext::default())?;
    let path = archive.manifest().files[0].path.clone();
    let mut staging = Vec::new();
    archive.copy_file(&path, &mut staging, &OperationContext::default())?;
    // The container bytes are verified. Installation/game validity is a separate step.
    Ok(())
}
```

Keep an input stable during verify; the retained source handle is not a filesystem
lock. `copy_file` rechecks size, CRC and SHA-256, including for sources modified
after verification. The initial archive hash describes the initial verification
snapshot, not future mutations. A read report never guesses the writer profile;
`writer_profile` is Some only on the report returned by this crate's writer.

Canonical JSON forbids floats, including in extensions. Unknown schema fields and
unknown required features are rejected. Dependency ranges accept full explicit
comparators (`>=1.0.0 <2.0.0 || =3.0.0`), not Maven, caret or wildcard syntax.
Archive hashes identify exact bytes; they do not authenticate publishers.

Default budgets are documented by `Limits::default`: 100,000 files including the
manifest, 8 GiB/file, 32 GiB total uncompressed, 40 GiB archive, 64 MiB ZIP metadata,
1 MiB manifest, 64 MiB resource index, ratio 200:1 for files larger than 1 MiB.
Highly compressible content exceeding the ratio budget is rejected even by the
writer's own readback; a host must explicitly choose a larger compatible budget.
ZIP64 extensible end records and split/encrypted archives are unsupported.

## Validation

From this repository, create the task's `tmp/` directory and set TMP, TEMP and
CARGO_TARGET_DIR before running Cargo:

```powershell
$taskTmp = 'D:/rust/packages/fluffy-open-scp/tmp/scmod-20261202'
New-Item -ItemType Directory -Force -Path $taskTmp | Out-Null
$env:TMP = $taskTmp
$env:TEMP = $taskTmp
$env:CARGO_TARGET_DIR = "$taskTmp/target"
cargo test -p scmod --locked
cargo clippy -p scmod --all-targets --locked -- -D warnings
```

Tests use synthetic payloads, never proprietary game fixtures or game deployment.
See [the format design](../../docs/scmod-format-and-native-sdk-design-20261202.md)
for the remaining SDK layers and integration acceptance scope.


### Forward-compatible classifications and load order
`content_kinds` preserves unknown bounded identifiers. Known `ContentKind`
variants remain available; `Other(String)` and `as_str()` allow generic consumers.
Classification never determines file routing. A native payload declares either
`content-addressed` or numeric `priority:0` through `priority:65535`; these values
are interpreted by every SDK consumer without per-Mod-type code. Legacy map and
picture-filter naming strings remain supported. Optional unknown extension data
is preserved, while unsupported required features continue to fail explicitly.

## Mod identity and update events (0.2.1)

`update::ModRevision::from_manifest` fingerprints a validated manifest, including
declared file hashes and metadata, with the version field normalized away.
Use it only after archive verification. `update::classify_change` reports
`Install`, `Unchanged`, or `Update` for one stable Mod ID. Same-version payload
changes and version-only changes are updates. Different IDs cannot form an
update. A ZIP-only repack is unchanged when both canonical fingerprints are
available. Version direction is reported as a change without imposing a
downgrade policy. Legacy receipts without a canonical fingerprint fall back to
archive SHA-256 and explicitly report unknown content differences.

`ModInstallEvent` carries the old/new revisions and change reasons. It is a
host-independent value, not a background event bus. The shared installer exposes
it during preflight and its transaction callback; hosts publish success only
after the transaction returns successfully.

## Declarative material archives (opt-in, unreleased)

A material archive keeps the v1 envelope. Declare the same feature in both
places so native-only readers reject the entire package, including mixed
archives. This fragment illustrates a recipe with no static files.

```json
{
  "required_features": ["org.openscp.materials-v1"],
  "extensions": {
    "org.openscp.materials-v1": {
      "capabilities": {"resource.register": 1},
      "recipes": [{
        "id": "example.building",
        "version": "1.0.0",
        "output": [1, 2, 4],
        "inputs": [],
        "parameters": {"jobs": 42}
      }]
    }
  },
  "files": []
}
```

Use `assets` to map input names to declared non-deployable image, text or
opaque files. Use `base` to map other input names to `[[type, group, instance],
"decoded SHA-256"]`. All three identity components are unsigned 32-bit values.
Recipe inputs refer to these names. Recipe versions are exact. Shared dependency
ranges and conflicts use the existing runtime fields.

1. Inspect with `read_material_manifest` and `MaterialSpec::from_manifest`.
   Preview data is untrusted. Do not use archive declarations as authorization.
2. Populate `MaterialCatalog` from the selected scope's authorized capability
   majors, verified base resources, installed dependencies and trusted recipes.
   A required capability must belong to this mod's resolved plan.
3. Call `MaterialCatalog::verify` before consuming any payload. For authoring,
   call `MaterialCatalog::write` with an empty staging target and publish only
   after success. An unresolved prerequisite fails before the first ZIP write.
4. The codec does not execute recipes, install the result or authorize changes
   to a live save. The host must check recipe-specific inputs, compose all
   outputs with native packages, and preflight the final resource order.

The original `read_manifest`, `verify` and `write` entry points remain native-only.
