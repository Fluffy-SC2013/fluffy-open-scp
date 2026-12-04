# Unified SCMOD SDK installation — 2026-12-04

`openscp-sdk 0.1.2` and its transitive installer, `scmod-install 0.1.1`, are
published on crates.io. OpenSCP and Dawn now depend on the same registry SDK
version. Neither application's production dependency points at a sibling checkout.

```toml
[dependencies]
openscp-sdk = { version = "=0.1.2", default-features = false, features = ["distribution"] }
```

The public installation entry is
`openscp_sdk::distribution::install::archive_install::{prepare_archive, install_archive, Targets}`.
Hosts supply the selected instance's game-data/save roots, an explicit selected
save-update target when applicable, and their inventory commit callback.

## Shared behavior

Building, road, map, runtime, save and mixed manifests use the same entry. File
targets select deployment: native packages go to game data, complete save-family
member paths go to the supplied save root, and presentation assets remain in the
archive/cache. Content kind does not select an installation allowlist.

The SDK verifies archives, applies native naming policies, checks dependencies,
prepares map runtime/UI and shared panel support, commits payloads and its receipt,
and rolls back those writes if installation or host inventory commit fails.
Native updates withdraw only the previously registered, hash-matching packages
owned by that identity. The SDK records their archive and deployment hashes.

New save imports receive an isolated destination. Save updates require an explicit
region/city identity and the exact `save_fingerprint` of the selected family;
the fingerprint is checked again before commit. Native and save members of a
mixed archive share the rollback boundary. Existing saves are not implicitly
selected or overwritten. A bare EGB import does not manufacture missing region
metadata; file installation does not establish in-game load acceptance.

`org.openscp.map-runtime`, `org.openscp.map-ui`, and
`org.openscp.panel-runtime` are SDK installer capabilities, version 1.0.0.
Their implementation and resources ship transitively with the SDK. Installation
uses Rust and does not require a Python executable or an editor frontend.

The map runtime initializes a separate executable from an exactly recognized
stock image. The original `SimCity.exe` remains unchanged. Source recognition,
the reconstructed golden image, all 16 executable gates, and final PE bytes are
verified; unknown executable images and unsupported expanded dimensions fail
preflight. The launcher resolves the installed executable through a hash-checked
SDK receipt.

## Evidence

- A registry-only independent project with just the dependency above compiled
  and tested all three capability exports and the common installation API.
- Dawn's 11 SDK/application tests passed against registry SDK 0.1.2, including
  its normal install entry with the actual LanZhou SCMOD and a stock-only fake
  game installation. Dawn UI compilation passed.
- OpenSCP's 13 distribution regressions passed against registry SDK 0.1.2,
  including city/region save imports, native replacement, archive ownership,
  artwork isolation and real-map preparation.
- The SDK shared-panel compiler's output matched the frozen editor compiler
  byte-for-byte for real stock `Game.js`.
- Installer tests covered all six content kinds, mixed native/save rollback,
  save-update identity/baseline checks, native replacement rollback, and exact
  preservation of unrelated shared-provider resource payloads.
- The Rust executable port matched the previous Python reference for both short
  and long environment-branch encodings. The actual LanZhou runtime output was
  `e65cc90ed14fc7d3bad13b5293149ceb3f08129b6fbdfd28eb06cc60078eda0f`.
- Loading-icon and distribution-form checks passed (19 tests); Vue type checking
  and targeted ESLint checks passed.

The actual selected game installation received read-only preflight only. All
deployment/rollback tests used isolated fixtures beneath the project's `tmp/`.
No game was launched. In-game acceptance remains a user-operated check.

## Published archive identities

| Crate | Version | SHA-256 of the downloaded `.crate` |
| --- | --- | --- |
| openscp-sdk | 0.1.2 | `a352843e954ecde142d2c26bcad821e9855bbf5d30d422555d246ffe68106b8f` |
| scmod-install | 0.1.1 | `8f5293b490c69127c33243a48ed5b6887edf07f45a63d2eedb072d5d61ad7274` |

Both consumers' lockfiles resolve these registry checksums. Release verification
included the packaged SDK with all features enabled and its registry dependencies.
