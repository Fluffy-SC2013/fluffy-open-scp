# Shared SCMOD installer capabilities

## Save-only native 8 km requirements (0.2.9)

A save-only SCMOD may require `org.openscp.native-8k` without providing a runtime.
Only save-family destinations qualify. The requirement declares installer support.
Check the host's installed map environments against `org.openscp.save-map.native_environments`
before playing. No DLL is installed by this path. Native map packages still require
the full approved runtime declaration and matching file digests.


The default policy applies to both single-archive and managed installation.
See the [security model](../../docs/scmod-install-security-20261211.md) for enforced
restrictions and the distinction between integrity, publisher trust and runtime
code isolation. `ArchivePlan::security()` exposes the current policy report.
Same-ID/version catalog candidates with different hashes require explicit
`Catalog::pin(id, sha256)` selection or a frozen lock; no digest-order tie-break
is used to admit ambiguous content.

## Managed installation

New hosts should use `manager::{Catalog, Environment, resolve, install}` through
`openscp_sdk::distribution::install::manager`. This entry owns dependency and
compatibility decisions; hosts supply observed game facts, selected instance
roots, archive files, and one transactional inventory callback.

`Catalog::add` verifies the entire SCMOD and checks its explicit platform, build
and product requirements. `resolve` reads and hash-checks the SDK's instance
receipts, resolves required transitive dependencies with bounded backtracking,
checks present optional dependencies and conflicts in both directions, and
produces a `Resolution`. Explicit roots prefer the newest matching version;
other packages prefer their installed version. A dependency can upgrade when
the final graph requires it. Installed consumers participate in that graph.
Cycles, missing dependencies and incompatible assignments fail before deployment.
One version per Mod ID is supported: game resources share a global namespace.

`Resolution::lock()` contains exact versions and archive SHA-256 identities.
Passing a previous `PackageLock` to `resolve` enables frozen resolution: missing
or changed archives and any graph change are errors. `install` takes the opaque
resolution, rechecks archives/receipts, guards the instance against simultaneous
managed installations, and deploys dependencies before consumers. The existing
per-archive transactions are nested so any later failure rolls back the whole
graph, including capabilities, receipts and obsolete package replacements.
Final-graph checks replace intermediate dependency checks only inside this
managed transaction; native runtime/rendering/save gates remain active.

The successful transaction writes `.openscp/mod-lock.json` under the instance
root. The inventory callback receives the lock, all installation events, and all
deployed file records. Its failure restores the previous lock and graph. Hosts
must make their own database commit atomic and publish notifications only after
`install` returns successfully. An abandoned `.openscp-manager.lock` after a
process crash requires recovery; this release does not claim crash-journal recovery.

The catalog is an explicit local registry. Network transport/authentication,
remote registry protocols and a download service are not included. Unknown or
unmanaged native files cannot be adopted as dependency identities. Existing
precompiled runtime capability gates remain authoritative; bundled artifacts
do not imply that their parent Mod should be installed. The old single-archive
APIs remain available for existing hosts and retain their dependency checks.

Dawn migration and verification details:
[`docs/scmod-package-manager-20261211.md`](../../docs/scmod-package-manager-20261211.md).

`scmod-install` is the SDK installation component shared by OpenSCP and Dawn.
It applies native map requirements from verified package bytes and SCMOD
extensions, independently of the manifest's content category.

The runtime and shared UI implementations were migrated from OpenSCP's
`src-tauri/src/distribution/map_runtime.rs`, `map_ui.rs`,
`sc-map::runtime_contract`, `sc-map::identity`, and the existing Python runtime
and archive tools. Executable recognition, the 16 native gates, existing map
cards, unrelated package resources, and the archive ledger remain intact.

Hosts verify the archive and declared dependency versions, stage all native
payloads, then use `prepare_archive` and `install_archive`. The commit callback publishes
payloads and inventory together. Any failure restores the prior executable,
shared UI providers and runtime receipt. Hosts retain ownership of their own
inventory formats and package-file rollback. Presentation images stay outside
GameData. `native_install_name` preserves native load order for content-addressed,
map-priority and picture-filter-priority payloads. Filters use
`openscp.picture-filter-priority-v1` so the installed name retains
`000_0_PictureFilters_` and takes precedence over the launcher menu. Legacy
archives declaring `org.openscp.picture-filters` version 1 receive the same
priority name, allowing reinstall to migrate an old content-addressed file.

The installer capabilities include `org.openscp.bundled-runtime`, `org.openscp.map-runtime` and
`org.openscp.map-ui` and `org.openscp.panel-runtime`, version 1.0.0. They are adapters, not separately installed
mods. Other dependencies still require verification by the host. No content
category is used as an installation allowlist. Save-family targets use the same archive installer and are routed exclusively
to the supplied save root; they must never be copied into SimCityData.

All installer code is Rust. No Python executable, host-side map adapter or
editor frontend is required. Native game deployment is tested on Windows.
Runtime-bearing SCMOD archives must contain prebuilt dependencies; installation
never reconstructs or compiles an executable or UI runtime. Old archives without
these artifacts fail with `mapEditor.runtimeBundleRequired` before target writes.
The low-level `prepare` API remains available to OpenSCP's build pipeline only.
`effective_executable` selects the prepared executable from its hash-checked
receipt; it never launches a game.

The `prepare-map` example stages an actual SCMOD and performs read-only target
preflight. It does not deploy files or launch a process. The integration tests
exercise real map archives against isolated fixtures, including rollback.

Consumers enable `openscp-sdk`'s `distribution` feature and use
`openscp_sdk::distribution::install::archive_install::{prepare_archive, install_archive, Targets}`.
The SDK resolves the versioned installer and all of its dependencies through Cargo.
Hosts supply the game-data/save roots and commit their own inventory in the callback.
The SDK owns archive verification, payload naming/routing, capability preparation,
all native/save file writes, an installation receipt, and rollback.

The same entry accepts building, road, map, runtime, save and mixed content kinds.
Routing follows `files[].target`; no kind-specific installation allowlist exists.
`target:none` presentation/media stays in the archive. Save-family member paths
are preserved beneath a separate new-import directory under the supplied save root.
A save update requires an explicit selected family identity and an exact whole-family
fingerprint (`save_fingerprint`), checked again before commit. This is file-level
installation; it does not invent missing region metadata or claim in-game load acceptance.

The bundled shared-panel compiler is migrated from the frozen OpenSCP runtime
bundle/registry and exact JS/catalog resources. Native map-card edits refresh the
bundle receipt while retaining every patch byte. Old prefix-only edits can be
normalized only if all recorded patch bytes still pass their hashes.

Runtime initialization pins source SHA-256
`2b0aff527baa3aa536aca6c68332c208d1dbd904695f0f985d17d56b128d48ab`
and reconstructs golden SHA-256
`ec73512ead5b540ab0f205b83f0380cf05baf76a9284bef61d2b705e5e61f993`.
The Rust port matches the Python reference's short- and long-branch encodings
byte-for-byte; unknown executables and unsupported native dimensions fail preflight.


Numeric priority and future categories
--------------------------------------
`priority:N` (unsigned 16-bit) installs as `000_NNNNN_OpenSCP_<sha256>.package`.
Native file naming and targets are independent of `content_kinds`. Unknown
classifications and optional extension metadata do not require installer changes.
The existing map/filter-specific policy names are legacy aliases only; new
builders declare generic priority rather than adding another policy per Mod type.

## Updating an installed Mod (0.2.1)

Use the same `prepare_archive` entry for both install and update. Its
`ArchivePlan::event()` exposes the shared `scmod::update::ModInstallEvent`.
`install_archive_with_event` passes that event and the new file list to the host's
inventory callback inside the existing rollback boundary. Upsert inventory by
`event.current.id`; do not uninstall first or create a second identity. The old
`install_archive` entry remains supported and uses the same replacement path.

Only obsolete native files owned exclusively by this Mod are withdrawn. Files
still referenced by another Mod remain; shared runtime/UI providers retain their
existing preparation and validation. Replacements, the SDK receipt and capability
files roll back if commit fails. Hosts must keep their own inventory callback
transactional and publish notifications only after success. Stale registry or
payload preimages stop the operation before writes. Registry admission is bounded
to 4096 receipts, 4 MiB each and 64 MiB total. Existing dependents and declared
conflicts are checked against the incoming version.

New receipts add a canonical revision without changing the v1 receipt format.
Old receipts are accepted; unknown legacy content differences are not invented.
Save-family policy is independent of Mod revision: `save-update` still requires
an explicit target and baseline, while an updated `new-save-import` creates a new
import and leaves the previously played city untouched. An unchanged archive's
existing import retains the existing destination-exists rejection.

Normal write paths call the common `sc-launch` installation-scoped guard,
including runtime/UI application. `ensure_game_closed()` remains only a deprecated
global compatibility entry. Use `ensure_installation_closed(root)` in new hosts.

## Bundled runtime contract (0.2.2)

The extension `org.openscp.bundled-runtime` has version 1. Dependencies are declared
in `files` as `kind: opaque`, `role: bundled-runtime`, `target: none`, beneath
`payload/runtime/`. The archive installer extracts and verifies these members,
rebases the executable, baseline and UI destinations to the selected installation,
and retains the existing transaction and rollback boundary. Do not skip these
members as presentation metadata or build replacements in the host.

The executable's sixteen gates and supported environment set are verified before
deployment. A bundle cannot remove support for already installed environments.
Shared UI files use one fixed name per provider. Matching bytes are reusable;
unknown existing bytes fail as a conflict rather than being overwritten. The
runtime receipt remains the source for `effective_executable`.

## Native maps without executable dependencies

OpenSCP SDK 0.3.5 / scmod-install 0.2.3 advertises bundled-runtime capability 1.1.0. Native map dimensions do not imply an EXE requirement. Data-only maps bundle their shared UI with `runtime: null`; installation neither reads nor generates an EXE. Explicit legacy executable-runtime declarations still receive their existing validation. Consumers such as Dawn must upgrade before accepting capability `>=1.1.0 <2.0.0`.

## Native 8K maps

Use the archive installer with the selected SimCityData. The native 8K capability
1.0.0 resolves only SimCity/d3d9.dll and SimCity/OpenSCP-map-runtime.ini under the
same game root. The DLL is pinned by SHA-256 and the configuration is bound to
the packaged city. Both join the archive transaction and installation receipt.
Old R5 declarations without explicit destinations use the same fixed pair.
R6 discovers installed 8K maps at startup and switches terrain sampling when
the active city changes. Installation upgrades the pinned R5 DLL to R6 and
keeps R6 when adding an older map. Unknown DLLs and unrelated configuration
are never replaced. The installer merges city cards into both UI scripts,
including installations with the OpenSCP picture filter or legacy launcher.
Hosts own uninstall and must not delete a shared runtime on removal of one map.

## Native 8K R7 compatibility (SDK 0.3.9)

scmod-install 0.2.7 accepts `openscp.native-8k/2026-12-11-r7` only with
DLL SHA-256 `7a2ae9ba8bf00904e1f0827b915114887aba535afd55cf75be02ee067e3bdc9a`.
R5/R6 archives remain supported. Installing R7 upgrades trusted older runtimes;
installing older maps preserves R7. Unknown runtimes remain conflicts.

## Native 8K R8 compatibility (SDK 0.3.10)

scmod-install 0.2.8 accepts `openscp.native-8k/2026-12-11-r8` only with
DLL SHA-256 `2702b0ff88bbb8ea88f93a1404cf71a459ecbb6d1d4692686291c31c818fc0a8`.
R5/R6/R7 archives remain supported; installing R8 upgrades trusted older runtimes
and never downgrades R8 when older maps are installed.

## Native 8K release policy (0.2.11 candidate)

R5 through R12 retain their exact contract and SHA-256 pairs. In particular
the R9 through R12 pins include those used by OpenSCP's local 0.2.8 patch.
Keep a known newer installed release. Reject unknown incoming DLLs by default.
The archive cannot authorize a release. A review request is not a trust decision.
Only a host with independent evidence can approve a new contract and digest
via RuntimeCatalog::trust_release. Require a valid YYYY-MM-DD and canonical
positive revision without padding. A local preserve/replace decision applies
only to the selected file and never grants incoming trust.
