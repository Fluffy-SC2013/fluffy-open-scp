# Citybox save inspection — 2026-12-04

## Corrected summary contract

Live input: `Documents/SimCity/Games/9a3b6720a2b84853/14/misc/MetaData`.
Region ID 14, region Box ID 94, city Box ID 95, slot UID 1026: 三位一體角.
Directory identity must not be guessed from Box ID.

Retail launcher reference: `tmp/half-coast/candidate/launcher.js` line 66
(`gUIToolbox.GetExponentialPopulation`), lines 481/488 (initial balance and
resource IDs), line 699 (localized city population and simoleons getters).
Formula: <=500 identity; >40845 floor(8.25*n); otherwise
round((n-500)^1.2+500). Raw 19,257 agents become displayed population 134,713.
Raw treasury is 842,856; front-end balance is 847,014. This reproduces both
screenshots without assuming stale metadata.

Population difference is a deliberate presentation curve, not a count of newly
simulated agents. The previous SDK wrongly used raw agents as the UI population.
Money has two independently stored resources, not a population-style conversion:
simoleons versus simoleonsForFrontEnd. The UI explicitly selects the latter.
The exact transaction/update mechanism behind this city's 4,158 difference has
not been traced; it must not be labeled tax, expense, debt or corruption without
evidence. The SDK error was using raw treasury to match a front-end card.

Card consumers must use `population` and `displayed_simoleons`. Agent-count
consumers must migrate to `residential_agents`. `simoleons` keeps its existing
raw treasury meaning. All resource entries are exposed under `resources`.
The external launcher must adopt the new balance field; its brown list UI is
not part of this repository and has not been updated here.

## Resource inspection

Snapshot `14/1026/state_file_26380_1796384533815.egb` has 36 checked maps.
Coal D779C976, ore D74AF22B, oil 76D10FF2, groundwater 0F92DC56 are 128x128.
Coal/ore/oil are zero throughout this snapshot. Groundwater has 16,384 positive
cells, min 28,416, max 65,535, raw total 946,440,412. These are raw grid units,
not extracted tonnes or production rates. IDs follow the existing
`src-tauri/src/map_resources/selection_ratings.rs` FIELDS contract.

## Other data and time

Already parsed: region/city identities, names, templates, creator ID, claim and
abandoned state, coordinates, mayor rating (81), ticks (26,380), metadata dates,
filename save timestamp, state/scripts/environment versions, next UID and all
map IDs/dimensions/cells/checksums. Unknown metadata JSON is retained.

Clock calculation follows `probes/runtime/school_rule_schedule.py` lines
119–126 and 222: tick rate 07E0AC04, period IDs 083950BC, lengths 083950BD,
phases 083950BE. Existing retail dump
`tmp/school-rule-schedule-20261023/property-40800200-622b9cd7.txt` records
2 ticks/sec, a 720-second day period, phase about 7/24. With that configuration,
26,380 ticks means 18 complete cycles since tick zero and approximately 14:40.
Follow-up: the existing log parsing chain already implements this capability.
`src-tauri/src/runtime_observer/bridge_time.rs` converts periodTimes/0 to seconds;
`probes/runtime/asset_watch.py::day_clock` reads period 12952639;
`probes/runtime/analyze_school_timed_watch.py` verifies
`tick * inverseLengths[day] + phases[day]` against captured cycle/time values.
The SDK now exposes this same conversion as `DayClock::at_tick` and the existing
retail profile as `RETAIL_DAY_CLOCK`, preserving Float32 constants. The inspect
example reports profile and HH:MM:SS directly: this save is 14:40:00 under the
established retail profile. Custom script periods can be supplied explicitly.
Three real school captures cross-check conversion: integer ticks resolve minute
boundaries while live periodTimes includes interpolation inside that minute.
This ports existing capability into the SDK; no live capture was started.

Not yet decoded/validated: buildings/units, paths, per-building bins, transport,
detailed tax/income/expense tables, calendar date, session duration and MFS delta
replay. The older properties reader has a unit/path subset; it is not a complete
simulation reader. No values are invented for these fields. Resource observations
describe the selected EGB, not unapplied deltas or a running game.

## Regression scope

Save facade and consumer feature combinations; missing metadata and unknown
resources; population boundaries; played/unplayed slots; raw/gzip map validation;
signed resource cells; clock errors; existing surgical editor behavior. The SDK
regression script also covers package/properties/RW4/distribution/protocol/launch.
No SQLite, build recipes, deployed packages or source saves are changed.
Offline file checks remain separate from runtime acceptance. No game launched.

Validation results: `cargo test --locked -p sc-save` passed (15 integration tests
and one doctest); strict all-target sc-save Clippy passed;
`python scripts/check_native_sdk.py` passed including independent consumers and
67 normal dependency packages. Read-only probes passed on 38 live files across
five region metadata documents and 33 snapshots, including played/unplayed slots.
SHA-256 before/after matched for every input. Logs:
`tmp/sdk-save-regression-20261204.log`, `tmp/save-citybox-probe-20261204.json`.
The probe initially hit a shared example executable name collision after the
workspace checks; rebuilding sc-save examples resolved it before the final run.

Clock follow-up checks: sc-save tests, strict Clippy, SDK save facade tests,
existing offline school analyzer (2 tests) and asset observer (4 tests) passed.

## Resource output follow-up

`resource_output` adds Parameters/Png/Both modes for a selected resource map.
PNG is fixed 512x512 RGBA; JSON retains all signed cells and includes summary,
snapshot tick and explicit image sampling/scale/color parameters. Default range
0..65535 is a display choice; no physical quantity conversion is inferred.
Source row-major order is preserved with nearest sampling and no rotation.
Missing layers return None; present zero-valued layers still export.
The PNG dependency is the already locked png 0.18.1; no image service is used.

Actual current-city exports: `tmp/citybox-resource-output-20261204/`, four PNGs
and four JSON files. Independent Pillow readback confirmed dimensions and every
pixel against the JSON. Source SHA-256 before/after is unchanged:
`656b52d0fdd583e91e02cf119473356880ac724ca48867e10ca2fb65772998e2`.
New tests decode PNG and check signed cells, orientation, nearest scaling,
clipping, mode selection, absent layers and invalid scales. sc-save now has
17 passing integration tests and one doctest; strict Clippy passed. Full SDK
regression log: `tmp/sdk-resource-output-regression-20261204.log`.
Full SDK matrix and independent consumer checks passed, with 67 normal dependency
packages and no forbidden host dependencies. These are offline checks; no game
launch or source-save write was performed.
