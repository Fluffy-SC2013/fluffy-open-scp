# Pollution resources and process monitoring — 2026-12-04

## Resource scope

Added F69DF1C6 groundPollution and 1D716F2E radiation to the new SDK inspection
module. IDs come from the already implemented `probes/runtime/map_resource_watch.py`
LAYERS; colors match `crates/sc-properties/src/region_map.rs`. Existing resource
IDs, raw values, PNG mapping and write/edit paths are unchanged. Both additions
support Parameters/Png/Both modes and fixed 512x512 output through the existing
resource_output contract, with exact signed values and explicit scale metadata.

Current city source remains region 14, slot 1026, tick 26380. Ground pollution:
4002 positive cells, max 15611, total 1620671 raw units. Radiation: all zero.
Exports: `tmp/citybox-pollution-radiation-20261204/` (six resource pairs).
No source save, deployed package or frozen database/render boundary was modified.

## Process detection and timer scope

New `sc-launch::process`, re-exported through `openscp_sdk::launch`, provides
installation-scoped ProcessScanner, PID/creation-time identities, tri-state
ProcessSnapshot, OS lifetime and explicit PlayTimeTracker observation sessions.
Existing LaunchPlan/direct spawn/official URI paths remain unchanged. The new
scanner deliberately does not use the spawned Child as the game-session identity:
the existing single-instance forwarding path can exit that child immediately.

The backend uses hidden, noninteractive local Windows PowerShell/CIM. A fixed
script reads only name/PID/executable path/creation time, with a five-second
timeout and bounded result admission. Failed scans propagate errors; unresolved
identity remains Unknown. The helper cannot start SimCity. Non-Windows scanning
returns UnsupportedHost. No shell-quoted installation paths, process killing,
memory reads, foreground hooks or telemetry storage are introduced.

Timer inputs are monotonic elapsed timestamps and snapshots (None on error).
Intervals credit only a process identity present at both endpoints, count overlap
once, and retain unknown/boundary/long-gap durations separately. Polling has an
explicit resolution limit; this is observed OS-running time including menus,
pause/background, not simulation progress or proof the launcher created a game.
Hosts decide when their own session starts/attaches and persist accounting.

## Regression and evidence

Scope: old launch argument/URI contracts; SDK facade/error and feature combinations;
same-name other installation; missing path/start time; path case/slash variants;
PID reuse; concurrent processes; failed polls; unknown/stop/restart transitions;
sleep-sized gaps; time reversal; old resource outputs and signed values; new
pollution/radiation JSON/PNG readback. No game is launched by tests.

Targeted suites: sc-save has 18 integration tests and one doctest; sc-launch has
one native backend test, five integration tests and two doctests. Strict all-target
Clippy covers both crates. Native backend tests enumerate their current test
process repeatedly, verify path/creation identity and successful empty enumeration.
Read-only installed-game scan returned NotRunning. Real SimCity startup/exit
lifecycle remains unverified because the game was closed and only the user may
launch it. In-game acceptance of that lifecycle remains pending.

Full SDK regression log: `tmp/sdk-pollution-process-regression-20261204.log`.
The full matrix and independent consumers passed (67 normal dependency packages).
Final targeted reruns and SDK save+launch facade tests passed after scanner
refinements. Both new real PNGs were independently checked pixel-by-pixel against
their JSON; the source save SHA-256 still matches the earlier recorded value.
Missing/empty paths remain Unknown candidates, while a missing configured game
executable is an explicit MissingExecutable error. No existing Tauri scanning or
launcher UI was rerouted; consumers opt into the SDK process module.
