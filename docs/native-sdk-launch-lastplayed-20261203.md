# Game launch and last-played UI contract — 2026-12-03

## Last-played evidence and implementation

The existing game UI resolves the timestamp interpretation. In the extracted
`tmp/ui-bridge-retail/launcher-696447EA.js`, lines 575–580,
`cMyGamesUIHandler.ContinueTab.LoadRegionGridLayouts` fetches region details and:

- Sets `GRID_MAP_LASTPLAYED` from the maximum `boxes[].updated` through
  `PrettyDateUtcMs`, using locale `kRegionLastActivityDateText`.
- Sets `GRID_REGION_JOIN_TIME` from the minimum `created` among boxes whose
  `creator.id` equals the session user, using `kRegionJoiningTimeText`.

This is the same Continue grid shown in the user's screenshot; offline mode
changes layout/slot counts in this function without replacing that timestamp
selection. The region root `updated` is not used for this card. City cards at
lines 505 and 524 use their Box's `updated` when `ticks` is truthy, otherwise
displaying `kJustClaimed`. The region-view item similarly sets `lastPlayedText`
from Box `updated` in `game-7CCC548C.js:1005`.

The toolbox implementation (`launcher-696447EA.js:39` and
`tmp/launch-analysis-20261203/ui-a9a16769.js:35`) passes UTC milliseconds through
local-date conversion to relative-date presentation, using a localized date for
larger intervals. Thus the UI is not displaying cumulative play hours.

`sc-save::metadata` now provides:

- `RegionSummary.last_played_unix_ms`: nonzero maximum Box update timestamp.
- `RegionSummary::joined_unix_ms(user_id)`: earliest matching creator's timestamp.
- `CitySummary.last_played_unix_ms`: nonzero updated timestamp for ticks > 0.

Raw update/created fields remain available. A missing timestamp stays unknown;
zero-tick city activity remains distinguishable through `has_simulated`. The
returned data matches the UI's source semantics; it does not independently
measure session end or play duration. Regression tests distinguish the root
timestamp, latest Box update, joining time and the JustClaimed city case.

## Explicit launch capability

`sc-launch`, exposed by `openscp_sdk::launch` with the opt-in `launch` feature,
adds side-effect-free `LaunchPlan` construction and explicit Windows `spawn`.
The host supplies an absolute installed `SimCity.exe` path. The executable parent
is the working directory; std::process::Command supplies separate OS arguments.

Supported targets are main menu, `-loadBox <BoxId>`, and `gb:loadbox/<BoxId>`.
Optional `-noUpdates` and `-userID` are explicit, not automatic. `BoxId` is a
checked nonzero u32 to reflect downstream narrowing. Metadata city `box_id`, not
slot UID, drives a city launch request. A cross-module test verifies that city
Box 18/slot 1036 generates `-loadBox 18`.

`OfficialClientUri` formats the supplied investigation's
`Origin://launchgame/<contentId>` for a host-owned OS URI handler. The SDK does not
guess content IDs or infer authorization state from `1911.dll` presence. No DLL,
EXE, preferences, save files or update configuration is changed. The implementation
does not implement authorization bypasses, inject commands or access game pipes.

The same executable/arguments can be launched again to use the game's built-in
single-instance forwarding. A child process or exit status does not prove that
forwarding or loading succeeded. Direct Box loading may enter REST region lookup;
the supplied document explicitly leaves its offline behavior unverified. That
caveat is retained. Raw script/EGB cheat targets are not stable launch API.

## Validation and evidence boundary

Tests inspect command program/working directory/arguments, Unicode/space paths,
switch options, main-menu/protocol targets, ID bounds, invalid executable names,
official URI input rejection, SDK error conversion and metadata-to-launch identity.
No test calls spawn; no game or official client was launched. Process startup,
single-instance forwarding and actual city loading still require user execution.

Local results: the complete SDK feature matrix, independent consumer checks and
host-dependency admission passed (67 normal dependency packages with extensions).
Strict Clippy for sc-save/sc-launch passed. The existing real-save probes remain
offline; this increment adds no live game execution test.

Local evidence snapshots/hashes, including the user-supplied `message (2).txt`,
are retained under `tmp/sdk-launch-20261203/evidence/`. This pass inspects existing
exported JS/decompilation with ordinary repository tools; it creates no new REA
Evidence ID or runtime capture. It updates the interpretation of earlier cautious
notes about update time: this is now confirmed as the game's displayed last-played
source, while cumulative duration remains unavailable.

## Downstream handoff order

User-approved sequence: merge the native-sdk PR into master, publish the SDK
crates, then integrate the published SDK into rendering-optimisation and dawn.
The already-published openscp-sdk 0.1.0 version must be advanced before publishing
this expanded API. Publish any new leaf-crate versions (scmod, sc-protocol,
sc-save, sc-launch) before the facade that depends on them. This work has not
bumped versions, pushed branches or published registry artifacts.

- rendering-optimisation: use distribution for SCMOD presentation/verification;
  use save/save-editor for EGB resource editing, brush/wind parity and readback.
  Simplify the file-picker to a single EGB selection with explicit host resolution
  of companion metadata and installed terrain assets where available. Preserve
  the validated render/build/deployment contracts and original save files.
- dawn: use distribution for mod cards/details and archive verification; save
  for region/city lists, map templates, slot/Box identity, last-played and joining
  timestamps, population and balance; launch for explicit main-menu/city requests.
  Runtime launch/forwarding acceptance remains user-performed. Both consumers
  must use the SDK's codecs instead of independently duplicating these contracts.
