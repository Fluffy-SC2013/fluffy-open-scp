# Shared SCMOD installer capabilities

`scmod-install` is the SDK installation component shared by OpenSCP and Dawn.
It applies native map requirements from verified package bytes and SCMOD
extensions, independently of the manifest's content category.

The runtime and shared UI implementations were migrated from OpenSCP's
`src-tauri/src/distribution/map_runtime.rs`, `map_ui.rs`,
`sc-map::runtime_contract`, `sc-map::identity`, and the existing Python runtime
and archive tools. Executable recognition, the 16 native gates, existing map
cards, unrelated package resources, and the archive ledger remain intact.

Hosts verify the archive and declared dependency versions, stage all native
payloads, then call `prepare` and `transaction`. The commit callback publishes
payloads and inventory together. Any failure restores the prior executable,
shared UI providers and runtime receipt. Hosts retain ownership of their own
inventory formats and package-file rollback. Presentation images stay outside
GameData. `native_install_name` preserves native load order for content-addressed,
map-priority and picture-filter-priority payloads. Filters use
`openscp.picture-filter-priority-v1` so the installed name retains
`000_0_PictureFilters_` and takes precedence over the launcher menu. Legacy
archives declaring `org.openscp.picture-filters` version 1 receive the same
priority name, allowing reinstall to migrate an old content-addressed file.

The installer capabilities are `org.openscp.map-runtime` and
`org.openscp.map-ui` and `org.openscp.panel-runtime`, version 1.0.0. They are adapters, not separately installed
mods. Other dependencies still require verification by the host. No content
category is used as an installation allowlist. Save-family targets use the same archive installer and are routed exclusively
to the supplied save root; they must never be copied into SimCityData.

All installer code is Rust. No Python executable, host-side map adapter or
editor frontend is required. Native game deployment is tested on Windows. A missing map executable can be initialized from the recognized stock
image using the embedded binary delta. Both input and reconstructed golden
output require exact SHA-256 matches; the original SimCity.exe stays untouched.
Unsupported executable images or dimensions fail before deployment.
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
