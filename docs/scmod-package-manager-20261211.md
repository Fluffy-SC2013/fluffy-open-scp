# SCMOD managed dependency installation

The SDK now exposes `openscp_sdk::distribution::install::manager` as the
instance-scoped dependency management boundary. This change is on
`dev/native-sdk`; it does not publish a new SDK release or change Dawn's current
Cargo dependency/vendored installer.

## Evidence from Dawn

The inspected Dawn checkout is `D:/rust/packages/fluffy-dawn`, branch `dev`.
`crates/dawn-app/src/scmod.rs` checks platforms/products, looks up requirements
in its own inventory, validates their hashes, offers an unverified-dependency
override, checks conflicts, computes native destinations, and then calls the SDK
installer. Its SDK adapter also chooses panel provider archives in
`crates/dawn-sdk/src/distribution.rs::provider_archives`. The vendored installer
contains additional provider-selection and runtime-reuse changes relative to
the published native SDK branch. These changes are not silently imported here:
their panel/map behavior requires its own compatibility migration.

This is why host inventory must be a presentation/database projection rather
than the authority for SDK dependency admission. Managed installation uses
`.openscp/scmod` receipts and verified bytes as its authority. No
`allow_unverified_dependencies` argument exists on the new entry.

## Contract and modern package-manager references

The separation of resolution, pinned versions/checksums, and application of a
resolved graph follows [Cargo's resolver](https://doc.rust-lang.org/cargo/reference/resolver.html).
Content identity is independent of a cached file's pathname, inspired by
[pnpm's content-addressed package layout](https://pnpm.io/symlinked-node-modules-structure).
SCMOD does not use pnpm's symlink layout: SimCity has a shared resource namespace,
and existing installation targets reject linked destinations.

The resolver preserves all installed identities, permits joint compatible
updates, checks reverse consumers and conflicts, and backtracks over local
candidates. Optional dependencies constrain a present package but do not cause
installation. SDK capabilities are checked against SDK capability versions;
actual executable/UI/provider admission still happens in the existing native
preflight. Missing precompiled bundles fail rather than invoking a compiler.
Limits are 256 selected packages, 4096 catalog candidates and 100,000 solver
steps; cycles are rejected. Results are deterministic for the same catalog and
installed instance. Semantic-version grammar remains the SCMOD comparator/OR
grammar, with its existing prerelease rules.

## Host integration

1. Scan the selected instance and provide `Environment` (platform, build ID,
   installed products), `archive_install::Targets`, and explicit archive files.
2. Add archives to `manager::Catalog`. No host-written dependency verdict is
   accepted. Report SDK verification/incompatibility failures with their codes.
3. Call `manager::resolve` with requested `manifest::Dependency` roots and an
   optional frozen `PackageLock`. Present `Resolution::lock()` as the install
   plan; it includes all installed identities and selected dependencies.
4. Call `manager::install` in project scratch. In its callback, upsert every
   returned install event/file record into the host inventory atomically.
5. Refresh presentation and notify only after success. Do not pre-publish a
   root-only host inventory: dependencies installed by the SDK must be projected
   too. Save import/update targets still require explicit selected identities.

When Dawn adopts this entry, remove its version/conflict/hash admission loops,
unverified-dependency override, precomputed destination admission, and root-only
installation bookkeeping. Retain instance scanning/selection, localized error
presentation, save selection and atomic SCP inventory projection. Do not replace
its current adapter with the old `prepare_archive` and call the migration done.
Dawn's vendored panel-provider compatibility path still needs to be reconciled
before switching that application; this SDK commit alone does not remove its
currently executing host-side logic.

## Validation

`cargo test -p scmod-install` covers existing installer unit/integration suites
and the new graph tests. New tests exercise transitive selection, frozen hashes,
required/optional/conflict constraints, cycles, archive mutation, dependency-first
deployment, coordinated upgrades and callback rollback of the complete graph
and lock. `cargo test -p openscp-sdk --features distribution` covers the facade.

`manager_real` separately exercises the new public entry with an authored
San Francisco map SCMOD, archived launcher/panel fixtures and isolated targets
under project `tmp/`. It verifies byte restoration after injected inventory
failure, successful native DLL hash against the archive declaration, and lock
publication. The archive uses the supported R5 native contract; the test must
not mistake that artifact for R6 or rewrite its DLL to a newer contract.

The legacy `map_install` test returns early without its environment fixtures;
the legacy `shared_map_cards` test is ignored by default. Their default-run
counts are not evidence of actual-map execution. The explicit `manager_real`
run supplies actual archive coverage for this change. Multi-map legacy fixtures,
Dawn application integration and in-game behavior are not accepted by that test.
No game was launched and no live game package set was changed.
