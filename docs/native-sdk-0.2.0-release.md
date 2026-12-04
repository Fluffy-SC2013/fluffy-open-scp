# Native SDK 0.2.0 — 2026-12-04

Release set: openscp-sdk 0.2.0, sc-save 0.2.0, sc-launch 0.1.1,
scmod-install 0.1.2. Existing format libraries, scmod and sc-protocol retain their
published versions. The released 0.1.2 SDK installer entry point is preserved;
the installer source is copied unchanged from 1b3d475e except its version and
sc-save dependency. Format and manifest re-exports resolve from the registry as
in published SDK 0.1.2 to preserve type identity with the installer.

## Migration and correctness

`CitySummary.population` now returns the retail displayed population. Use
`residential_agents` for raw total_Residential. This semantic change requires
0.2 rather than a 0.1 patch. Raw 19,257 becomes 134,713 in the user's actual
unit_rule save (region ID/directory 14, region Box ID 94, city slot 1026).
The extracted retail JavaScript display function was compared against the SDK
for every integer from 0 through 1,000,000: all 1,000,001 results match exactly.
Branch boundaries 500/501 and 40845/40846 have permanent regression coverage.

For city cards use `displayed_simoleons` (847,014 in that save). `simoleons`
continues to expose raw treasury (842,856). The 4,158 difference is not an SDK
arithmetic conversion and its transaction provenance is not claimed.

Six resource layers (coal, ore, oil, groundwater, ground pollution, radiation)
support Parameters/Png/Both. PNG is fixed 512x512, with exact raw cells and image
mapping parameters in JSON. Actual outputs were checked pixel-by-pixel; source
save hashes remain unchanged. Existing clock conversion from log analysis is
available through RETAIL_DAY_CLOCK (26,380 ticks -> 14:40:00).

Windows process scanning matches installation paths and identifies instances by
PID plus creation time. Errors/unresolved identities do not become false exits.
Monotonic observation timing separates credited running intervals from unknown
gaps, restarts and missed polls. WOW64 uses Sysnative PowerShell when available;
this fixed an actual failing i686 backend test before publication.

## Validation and bounds

Logs are in `tmp/sdk-release-20261204/`: population-proof.log, actual-city.log,
full-regression-final.log, i686-process-retry.log, i686-save.log, package dry runs
and rustdoc-final.log. Checks cover the SDK feature matrix, independent consumers,
source format contracts, installer regression tests, x64/i686 save and native
process backend tests, strict sc-save/sc-launch Clippy and SDK Rustdoc.

Actual SimCity startup/exit lifecycle remains user-owned and was not exercised:
the game stayed closed; native positive/negative backend checks use the running
test process. Runtime accounting is observed OS process time, including menus,
pause and background, not active simulation time. No live package deployment or
save changes are part of this release. Linux was not executed in this local
Windows environment (WSL unavailable); no new Linux runtime acceptance is claimed.

Publication precedes the final source commit as explicitly requested. Cargo uses
--allow-dirty; receipts retain package hashes and base revision rather than
claiming that the archived Cargo VCS metadata points at the later commit.
Registry consumers must verify the uploaded packages, including population,
resources, process accounting and preservation of distribution::install.

## Published result

All four versions are published on crates.io. Registry-only x64 and i686 consumers
each passed four tests covering exact population/card balance, six resource PNG
outputs and clock, process identity/accounting, and the preserved installer entry.
Upload archive hashes match crates.io and the registry consumer lock. Published
source files match the final working tree. See `releases/native-sdk-0.2.0.json`.
