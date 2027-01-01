# Changelog

## 0.4.0

- Separate [native Rust entry points and LLM v1 tools](INTERFACES.md). Use
  `llm` for contracts and a local registry or `llm-offline` for scoped inputs.
  Tools start with no grants. Builds and create-only exports require separate grants.
- Add [per-launch native profiles](native-profile/README.md) with
  `extensions,launch`. Choose pathfinding, sun motion, water, glass and layered
  clouds independently for verified EA x86 adapters. UI Fast 3.3 is a separate,
  default-off overlay. Legacy launch paths and default SDK features are preserved.
- Ship the standalone openscp-mcp 0.4.0 stdio server separately. It exposes up to
  65 reads, six builds and one writer. Custom regions own independent identities
  and share one generated registry per installation set.
- Update exact dependency versions together. Pin `openscp-sdk = "=0.4.0"` and
  refresh the consumer lockfile. Use SDK re-exports for shared resource types.
  Code constructing `BuildBindings` should start with `BuildBindings::new`.
  The map library archive omits the desktop-only bundled 8 km runtime.

## 0.3.15 — 2026-12-20

- Use scmod-install 0.2.12 to restore regional budget and population for single-city map templates without inbound trade connections.

## 0.3.14 — 2026-12-20

- Add optional EcoPathSet v6 transport encoding and round-trip decoding.
- Expose read-only terrain, ecology, city plots, templates and static curves with `map` and `properties`.

## 0.3.13 — 2026-12-19

- Require serde 1.0.230 or newer in the shared serialization dependencies.
- Align exact dependencies with scmod-install 0.2.11 and its stricter release
  approval checks. Keep all R5–R12 pins and reject duplicate runtime members.
- Add opt-in materials, offline package composition and directory caching,
  save-content checks and host project events. No live game integration.
- Support offline EcoMap reads and cell edits through the existing properties
  feature. See examples/scmap in the repository for an independent consumer.

## 0.3.12 — 2026-12-16

- Use sc-launch 0.1.4 for explicitly selected game executables, isolated
  launch sessions, capability negotiation and cooperative adapter receipts.
- Use scmod-install 0.2.10 for installation-scoped process checks, verified
  R11/R12 map runtimes, provider reuse and city-specific runtime selection.
- Keep the standard launch API. Custom entries require explicit host selection.

## 0.3.11 — 2026-12-14

- `save-visualization` adds orthographic PNG rendering, selectable layers, camera
  controls and a reusable city scene with optional facade, normal and room data.
- `save-share` exports an explicitly selected region as a new SCMOD save family.
  The native 8 km requirement targets the 1.x capability and carries no binary pin.
- Use sc-properties 0.12.1 for unit identity, sc-save 0.2.1 and scmod-install 0.2.9.

## 0.3.8 — 2026-12-11

- Add instance-wide SCMOD dependency resolution, pinned archive locks, compatible
  joint updates and whole-graph transactional installation via scmod-install 0.2.6.
- Apply default installation security checks to both legacy and managed entries:
  private staging, bounded/identity-checked receipts, active save-payload blocking,
  sealed plans and reserved SDK identities. scmod 0.2.2 rejects linked ZIP members.
- Reject ambiguous same-ID/version catalog content unless explicitly hash-pinned;
  enforce aggregate graph budgets alongside existing archive budgets.
- Preserve SCMOD v1 authoring and normal install APIs. Integrity is not publisher
  authentication or a runtime sandbox for game-loaded packages.
- Retain existing native DLL/EXE byte contracts, shared UI and save-update gates.

## 0.3.3 — 2026-12-06

- Add explicit local-edition policy for the user's Razor1911/1911 versus other
  named region creators convention. Missing/conflicting names stay unknown;
  multiple matching groups remain ambiguous. This is not license verification.

- Add opt-in `save-context`: installation/launch-identity-bound local save resolution,
  explicit unknown/ambiguous/conflict results, scoped catalogs/previews/launch plans,
  and group-scoped SCMOD import/update plans. Verified configuration hashes are
  rechecked before access/commit; no executable-name or numeric-user-ID folder guesses.

- Add opt-in `extension-host` facade for authorized CLI execution, process-tree timeout/cancellation, bounded logs and task-local artifact verification. No application UI or MCP/RPC adapter is included.

- Add optional `extensions` facade: bounded community manifests, locale labels, capability compatibility and explicit CLI execution plans. No process execution or MCP/RPC adapter is provided in this increment.

## 0.3.2 — 2026-12-06

- Add common Mod revision classification and install/update events through scmod 0.2.1, including same-version content changes and version-only updates.
- Add transactional event callbacks through scmod-install 0.2.1. Preserve one Mod identity, old-receipt compatibility, native withdrawal/rollback and shared-file ownership; recheck registry preimages and installed dependents.
- Route installer runtime/UI and archive transactions through installation-scoped SDK process protection. Save update identity/baseline requirements remain unchanged.

## 0.3.1 — 2026-12-06

- Use sc-launch 0.1.3 for native Windows process identities, installation-scoped write protection and explicit renamed-runtime scanning. A running game in another installation no longer blocks writes to the selected installation.
- Keep unreadable process identities distinct from both running and stopped states; share the write-protection policy through the SDK.
- Use sc-protocol 0.1.1 for bounded CityBox gzip/state splitting, retail v29 play-log headers and known action prefixes, and the observed v4 server-delta subset with lossless encoding.
- Preserve the released 0.3.0 distribution, save and content-classification contracts. Protocol decoding does not claim complete replay or private-server compatibility.

## 0.3.0 — 2026-12-06

- Forward-compatible Mod classifications retain unknown names instead of rejecting new categories. `ContentKind` is now non-exhaustive, Clone rather than Copy, and exposes `as_str()`.
- Generic `priority:0` through `priority:65535` installation policy expresses native load order independently of Mod type; old map and filter policies remain aliases.
- Shared installation uses file target, kind and policy, never content classification. Optional unknown extensions survive archive roundtrips and do not block installation. Unsupported required capabilities still fail explicitly.
- Legacy picture-filter archives retain their priority prefix on reinstall, including transactional removal/rollback of the prior content-addressed path.
- Preserve the published SDK 0.2.1 save 0.2.0 and launch 0.1.2 interfaces.

Consumers upgrade once to the 0.3 contract; new classifications and numeric priority values need no later SDK or consumer update. A genuinely new required file format or executable capability remains a versioned feature change.


## 0.2.1 — 2026-12-04

- Fix Windows process enumeration cold-start timeouts: default 30 seconds with an explicit host-configurable deadline.
- Preserve timeout errors and helper cleanup; add native timeout regression coverage and i686 CI checks.
- Population, resources, clock, installer and accounting semantics remain as in 0.2.0.


## 0.2.0 — 2026-12-04

- Correct city-card population using the retail display curve; preserve raw residential counts separately.
- Expose card balance independently from raw treasury.
- Export coal, ore, oil, groundwater, ground pollution and radiation as raw parameters and/or 512x512 PNG.
- Port existing retail tick clock conversion into save inspection.
- Add installation-scoped Windows process detection and conservative observed runtime accounting.
- Preserve the released 0.1.2 distribution installer entry point, with the updated save dependency.

Migration: population now means displayed population; use residential_agents for raw counts.
Use displayed_simoleons for city cards. Runtime SimCity startup/exit validation remains user-owned.


## 0.1.0 — 2026-11-28

- Unified format/package/properties/RW4 Cargo facade with optional features.
- Shared ResourceId identity and checked conversion from u64 manifest instances.
- Borrowed memory package inspection, explicit input/index admission limits,
  and per-resource decoded output limits.
- Codec-preserving errors with machine-readable categories and source chains.
- Independent consumer, synthetic fixtures and real Simoder source adapter checks.
- Separate SDK release version from the desktop workspace version.

Release gates and exclusions: [0.1.0 contract](https://github.com/FluffyChi-Xing/fluffy-open-scp/blob/sdk-v0.1.0/docs/native-sdk-0.1.0-release.md).
