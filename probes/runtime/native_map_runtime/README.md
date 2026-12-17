# Shared map runtime validation candidate

This x86 DLL adapts loaded game code without writing `SimCity.exe`. It is an
experimental local validation candidate, **not a released SCMOD runtime contract**.
The adjacent INI enables discovery. Only matching OpenSCP packages with a
1024-square city height field and an EcoGame bootstrap enable 8K adaptations; the private zoning grid additionally requires exact
±4096 bounds and 256 m parcel chunks. Other maps retain the original route.

The D3D9 proxy forwards 23 exports to the Windows system library. It loads the
system library and initializes hooks from the factory call, outside DllMain.
The game must be closed for deployment; only the user starts it.

## Build and checks

Use the existing read-only retail capture's `metadata.json`:

```powershell
./probes/runtime/native_map_runtime/verify.ps1 -Snapshot <metadata.json>
```

Requires x86 MSVC Build Tools, Python/capstone, and Unicorn for the Python
regression suite. The local Unicorn dependency is in project
`tmp/map-native-packaging-20261208/python-deps`. All generated files and process
TMP/TEMP remain under `tmp/map-shared-runtime-20261209`.

`generate_recipe.py` emits instruction-layout fingerprints, masks and relocation
operations, not original game function bodies. There is no EXE hash whitelist.
Only the verified instruction layout is accepted; incompatible or inaccessible
code disables the runtime with a log message. This does not assert support for
every compiler layout or make map packaging depend on the local EXE.

Checks performed:

- MSVC x86 build with `/W4 /WX`.
- Native host maps a rebased, synthetic image built from the user's capture.
  It validates recipe resolution and all 16 hooks, rejection of a changed
  preimage without partial installation, 961 private buckets, a far-corner
  query through the hooked original entry, stock/8K switching, shutdown and
  destructor cleanup. Allocator callbacks are mocked; this is not a save test.
- Separate host loads the actual DLL, resolves all exports and successfully
  calls the system `Direct3DCreate9` factory and releases the returned object.
- 46 Python regression checks covering snapshot integrity, signatures, x86
  surface execution, zoning relocation and existing coordinate/query models.

## Local deployment, 2026-12-09

`deploy_test.py` uses the existing archive ledger helper and only targets the
user-selected retail install, `D:/real-ea/SimCity/SimCity`. It refuses an existing
D3D9 proxy/configuration instead of overwriting another loader. It installs:

- `d3d9.dll`: SHA-256
  `6895b394be26161435224286a6b54b4732316a0f8417bdeca536fc1ba3f6851a`.
- `OpenSCP-map-runtime.ini`: opts in Lanzhou environment `D818B3A4`, width 8192.

Deployment readback matches the build. The disk EXE retains SHA-256
`4e5f136a7bf58a52c4b97ed9c9a615a118d4a696e13aa8caa6a0a51fd4516d35`;
all 22 loaded package hashes are unchanged. The existing s2 map is unchanged.
Receipt: `tmp/map-shared-runtime-20261209/deployment.json`. Ledger:
`D:/real-ea/SimCity/test-archive/MANIFEST.md`. Runtime diagnostics:
`tmp/map-shared-runtime-20261209/runtime.log`.

Rollback while the game is closed: use `scripts/archive_test_package.py` with
its `GAME_DATA` set to the exact EXE directory and the same retail archive to
archive the two files above. Do not remove or replace any package or save.

## Acceptance still pending

Cold start and menu-load acceptance are performed by the user. If the menu
loads normally, create a disposable Lanzhou city to check the central terrain,
road collision, building ground, RCI placement and resource overlays. Confirm
returning to a stock map and loading another 8K city after that. The native host
checks cannot establish rendering, terrain collision or full game simulation.

The captured layout is verified, but actual startup unpacking timing, full
allocator/parcel lifecycle and rendering remain game acceptance items. No game
was launched by the agent. The diagnostic DLL has not yet been integrated with
the production SDK/SCMOD shared-runtime manifest, installer ownership/deduplication
or author-configured multiple-map descriptors; those follow runtime validation
on the SDK branch. Dawn must consume built artifacts, not build this DLL.

## First game feedback and height-read correction

The user confirmed that the central duplicate terrain disappeared with the
first DLL. Resource overlays remained misplaced, some roads did not follow the
ground, RCI placement still failed, and building snapping was no longer visible.
The captured first-run log confirms all 16 hooks and the 31x31 grid were active;
it also records grid release and re-entry. This is partial acceptance only.

The loaded retail `PointSampleOriginalHeight` path calls a coordinate converter
using 255 as its sample maximum, then flattens the result as `y*256+x`.
The deployed Lanzhou F0 resource `03E421F0:D818B3A4:8238C400` is 2,097,172 bytes
(20-byte header plus 1024x1024 unsigned 16-bit samples). The native package
contract is one sample per eight metres. The previous runtime omitted this
original-height reader, despite an equivalent adaptation in
`half_coast_zoning_stage.py`.

`height_sampling.h` adds a seventeenth hook at that exact call site. It validates
the caller's resource-key stack layout and the old 255-sample conversion. The
replacement is enabled only with the active authored map, F0 resource type and
matching environment group. It maps ±4096 to samples 0..1023, clamps boundaries,
and supplies four times the row index to preserve the caller's 256 stride. It
does not change other resources or the resource-overlay rendering path.

The native harness, DLL forwarding smoke test and all 46 Python regressions pass
again. Native tests additionally check height-coordinate endpoints, row stride
and out-of-range bounds. Full game placement/physics is still pending: a fixed
height reader is not proof that every RCI or snapping failure has been resolved.

After the user closed the game, the first DLL was archived and replaced with
SHA-256 `1aa6cfe6ffa8ff0c0cbcf9cbf85a74fff57666bd1adae1addccaf9532b0ab1c9`.
The EXE and all 22 packages retain their hashes. Receipt:
`tmp/map-shared-runtime-20261209/height-deployment.json`. First-run evidence:
`tmp/map-shared-runtime-20261209/runtime-first-run.log`.
The next run should report `installed 17 hooks` and, when the path is exercised,
`height: selected F0 sampled with 1024-column stride`. Test newly drawn roads
and new placements; existing road geometry may retain its saved elevations.

## Second game feedback: transport and road surface still pending

On 2026-12-09 the user confirmed building placement, RCI zoning and building
ground rendering work with the height-reader DLL. These are specific runtime
acceptances, not acceptance of traffic, road heights or resource overlays.
The user still sees raised roads, no incoming vehicles and no external road
connection. Preserve the accepted terrain/zoning/placement implementation.

Read-only inspection of the actual retail s2 package and the saved Lanzhou city
confirms road/rail portals and boundary markers exist; do not attempt to fix
this by duplicating their units. Evidence and unresolved checks are recorded in
`docs/re/retail-lanzhou-transport-audit-20261209.md`.

## Vehicle attachment diagnostic candidate

The next candidate adds an eighteenth hook at the signature-resolved retail
vehicle `AttachSinkToRoad` entry (captured address 0071EA60). It calls the
original function once, preserving its result and output, and records at most
128 active-map calls: sink slot, capacity, XYZ, search radius, attachment result
and segment. Stock-map calls are forwarded without observing their inputs.
The harness covers successful/failed forwarding in both active and stock modes.
This is instrumentation, not a traffic fix. It has not been installed while
the user's game is running. Native tests, D3D9 smoke checks and 46 Python tests
pass. Candidate SHA-256:
`31de975adfe087f39a825d88bd5a7756efa453ab94298493a7a6e69e8d134a48`.

## Highway terrain groove — 2026-12-09

Lanzhou 9fc16b9e, runtime 3e1667b4. The retail slot 730 getter returned its
default path 10 times in 8 seconds. The default at 0xDFCB4C was
(1, 0, 1/2048, 0.5). Both centre and shoulder lookups in roadMaskPS use zw.
At (-1671.5, 3277.3) the authored highway and nearest F0 sample are both
-927.2 m. Stock UV clamps to the north-west corner at -943.5 m, a 16.25 m
difference that passes the full terrain adjustment threshold. Across the
decoded highway curves, 65 samples per segment, maximum absolute road/F0
difference was 1.13 m. These are package measurements, not screen coordinates.

The new hook only replaces the slot's default pointer in the active 8K
environment. Renderer overrides still bypass it. No simulation, curve, height
payload or contour changes. The synthetic-image test executes the fallback
through stock → 8K → stock. In-game groove and contour checks remain pending.
Evidence: tmp/road-groove-20261209/slot.txt and hits.txt.

## Map isolation — 2026-12-09

The proxy loads for the process. The INI must select width 8192 and an explicit
environment. Road slot 730 and contour binding use the same terrain activation
flag. Shader creation preserves the game-owned object even when the shader is
created before the first city. On each SetPixelShader, only the active authored
environment receives the corrected contour. Stock binds use the original object.
The D3D9 smoke test checks object identity and executable bytes across repeated
stock/8K switches for all 16 variants. In-game switching still needs confirmation.

## Retail crash and rollback — 2026-12-09

Do not attach Frida to SimCity. The retail Windows Application Error 1000 for
PID 21232 identifies frida-agent.dll + 0x63ad4, access violation 0xc0000005.
Use offline fixtures and runtime-owned logging. Earlier crashes on other game
builds cannot be attributed to their distribution from this evidence.

b9df9a72 regressed contours and left highway pits, severe shoreline steps and
smaller hillside steps. The installed DLL was rolled back to 3e1667b4 for its
confirmed contours. That baseline predates per-city contour isolation.

The live road mask used a 256-square height texture. Besides the corrected
default, explicit (1/2/4, 0, 1/2048, 0.5) values reached draws. The new offline
candidate routes those three vectors through the same active-city gate without
changing their expansion width. The actual height copy was stock, with a
512-square control texture. The four-tap shader in the map assumes 2048, so
it cannot be substituted directly. The origin of the remaining steps and the
contour regression still require verification. The observer records the shader
requested at SetPixelShader entry, not necessarily the one bound after the hook.
Evidence: tmp/road-steps-20261209/{live.jsonl,crash.txt}.

## Road grid candidate, 2026-12-09

The user confirmed highway pits disappeared on bc25a3ad, with shoreline and
foothill steps unchanged. All four slot 730 routes logged. Preserve this
baseline separately from the contour-only baseline.
The captured ground allocator pushes 256 at 0xBF7BCB. UpdatePhysicsMap divides
face by eco side and control width by face. The new conditional 512 argument
matches the prior San Diego allocation and the observed 512 control texture.
The native log records the actual allocation and the first update ratios.
The physical grid is distinct from the GPU height target. Visual improvement
and the live controlMap4Cpu dimensions require in-game verification.

## GPU height and normal targets — 2026-12-09

783cb65e logged physics=512 eco=512 control=512, both strides 1. The user
still observed shoreline steps. The captured retail cTerrainHeightMap::Init
has independent 256 arguments at 0xC08946 and 0xC0899E (development reference
SC/cTerrainHeightMap/Init.c lines 114 and 136). Both call the same texture
factory. The candidate requests 1024 for both only on the selected terrain.
Each request logs separately. This does not raise the shared 512 control
target, or change the physics face. Effective resolution and shoreline visuals
remain unverified. Deployment receipt in tmp/road-resolution-20261209/.

## Retail Vulkan pilot (2026-12-13)

This build targets D:/real-ea/SimCity only. Compile the existing x86 runtime
with /DOPENSCP_GRAPHICS_TEST added to the cl invocation. Use the same recipe
as the contour fix. Normal builds keep the system path. The pilot uses only
the named Direct3DCreate9 factory of the sibling OpenSCP-dxvk-x86.dll.
The other exports, including Direct3DCreate9Ex, retain system forwarding.
The 8K discovery, terrain logic and shader cache are unchanged. Absence of
the sibling or failure to create the factory selects system D3D9. There is
no automatic retry after device creation or game startup fails.

Local validation used the x32/d3d9.dll from the upstream DXVK 3.2.1 release
(SHA-256 a55b3977be2d0772acdecab9c8dd77737ca796482cc9153ebd98e4a915bcfa99).
Keep the sibling and test proxy out of SCMOD and the pinned SDK installer.
Do not overwrite the proxy with the upstream DLL. Check the retail archive
ledger for original and pilot hashes. Local switch and restore scripts are
in tmp/graphics-20261213 and require the game to be closed.

The 32-bit test device completed 240 Present calls on the RTX 5060 Laptop.
Both backends passed 24 shader variants, stock to 8K and back. Map discovery
found E11F2425, D818B3A4 and F3EE9272. The synthetic native host passed.
In-game acceptance is separate. Check cold start, DXVK HUD, resource overlays,
road dragging, terrain, day/night materials and camera motion. Repeat a fixed
view paused and at high simulation speed after shader compilation settles.
The HUD measures rendering, not simulation ticks. Check runtime.log for the
selected factory and SimCity_d3d9.log for Vulkan device diagnostics in the
configured log directory.

## EAWebKit clock fix — 2026-12-17

Fixes the random 0–512 s stall on the main menu and city loading screen.
EAWebKit's `WTF::currentTime` returns `max(lastTime, appTimeCallback())` and
stores it. SimCity's callback raises x87 precision to 64 bits, reads
`GetSystemTimeAsFileTime`, restores the caller's precision and only then
computes `ft * 1e-7 - 11644473600`. Direct3D 9 keeps the main thread at 24-bit
precision, so the result moves in 1024 s steps. In the upper half of a step it
rounds into the future, `lastTime` latches it, and every EAWebKit timer (the
menu and `loadGame` timers among them) waits for real time to catch up.

`webkit_clock_fix.h` runs on a worker thread started by `bootstrap()`. It does
not depend on the 8K descriptor. It waits for `EAWebkit.dll` and the callback,
then requires:

- exactly one `currentTime` instruction layout in EAWebKit's code, with
  consistent, aligned callback-slot and `lastTime` operands in writable data;
- the callback in the host's executable section with the stock layout, both
  import slots inside the host image, and constants 1e-7 and 11644473600.

It copies the stock prologue to a private page, moves `fild/fmul/fsub` before
the precision restore and keeps the result in memory across that call. Then it
swaps EAWebKit's callback pointer to the copy (one aligned dword,
compare-exchange). No code in either image is written. A `lastTime` more than
1 s ahead of real time is moved past latched + 1 s once, so overdue timers
fire. It is then set to real time. Any other layout or operand is refused
with no write.

An identical copy installed by another tool is adopted and not touched. That
includes the Simoder `sc13-webkit-clock-fix` v0.4 mod: on SimCity 10.3.6.0 the
copy built here is byte-identical to that mod's. Repeated passes are no-ops.
Stopping the worker, or a dynamic unload, puts the stock pointer back. The page
is never freed. Nothing is written at process exit. Disable the fix with
`[runtime] webkitClockFix=0`.
`OpenSCP-map-runtime.status.json` reports `webkitClockFix` (`off`, `waiting`,
`applied`, `already-fixed`, `refused`, `stopped`), `webkitClockDetail` and
`webkitClockResets`. The worker rewrites the receipt at most 32 times.

`runtime-selftest.exe --webkit-clock` checks the fix on synthetic SimCity and
EAWebKit images assembled from the verified layouts, under `_PC_24`. It
reproduces the latch (+512 s worst case) and checks fail-closed refusals with
byte-identical memory. It checks the +172 s unlatch, a monotonic clock within
10 µs over a full 1024 s cycle, idempotence, restore, adoption of the Simoder
page, and worker start/stop. `verify.ps1` runs these after the 8K harness.
The layouts come from the live 10.3.6.0 process (EAWebkit.dll 12.4.2.2). The
EAWebKit layout is unique in the shipped DLL. In-game acceptance is pending.
