# Native 8K build processor

Contract `openscp.native-8k/2026-12-14-r12`

Saved editor projects, untouched material drafts and legacy generated
noise/grayscale graphs with one 8192 × 8192 city run through
`src-tauri/src/mod_flow_native_8k.rs` after map identity isolation. The build
tracks the selected city simulation package from the game installation as an input.
The processor checks its internal version against the city bootstrap, preserves
the authored state and records the output and runtime digests in `build.json`.
The old material name is a saved schema identifier. The application no
longer calls the historical reference builder or emits a height-only package
for generated projects. Editing an existing region's height remains separate.

The build host supplies its configured game data directory. Empty or stale
source fields use the same discovery routine as the editor, including locale
fallback. The installation must contain the stock packages and offline scripts.
No author-selected EXE or DLL is needed. The two known shader library families
are checked as complete four-quality sets against their respective digests.

SCMOD publication embeds `payload/runtime/d3d9.dll` and
`payload/runtime/OpenSCP-map-runtime.ini` under `org.openscp.native-8k`.
The descriptor comes from the compiled environment ID. The files are opaque
archive members with target `none` for generic routing. The native 8K installer
capability >=1.0.0 and <2.0.0 binds the verified pair to `SimCity/d3d9.dll` and
`SimCity/OpenSCP-map-runtime.ini` relative to the selected installation root.
The shared SDK validates these bindings at publication and installation.
Dawn can review new contract and digest pairs with capability 1.0.0. Hosts without review support need a built-in R12 pin.
Each archive declares one environment. At launch the runtime discovers every installed content-addressed OpenSCP package matching the 1024-square city height field contract.

The x86 runtime built from `probes/runtime/native_map_runtime` has SHA-256
`5b4d509a5a6cabda138db1ae47ae83453c3b6b84c1f9326825d6a7c2409ef0ae`.
It requests 1024-square height and normal targets while retaining 512-square
physics and control grids. Road appearance improved in the Lanzhou playtest.
Longer gameplay evaluation is ongoing. Earlier trials below are historical.

## R12 external D3D9 wrapper chaining

When a valid third-party x86 D3D9 wrapper or translator (such as dgVoodoo2
paired with ReShade/DLSS via `dxgi.dll`, or DXVK) already occupies
`SimCity/d3d9.dll`, deploying an R12 archive atomically preserves that module
at `SimCity/OpenSCP-d3d9-backend.dll` inside the rollback boundary and installs
the OpenSCP proxy at `SimCity/d3d9.dll`. At launch R12 chains to
`OpenSCP-d3d9-backend.dll` (or an explicit single-segment `[runtime] backend=`
filename in `OpenSCP-map-runtime.ini`, with `backend=system` forcing Windows
`System32\d3d9.dll`), resolves only named exports so foreign ordinal tables are
never misinterpreted as Windows unnamed ordinals 16..23, supplies stdcall-safe
fallbacks for Windows appcompat shims (`Direct3D9EnableMaximizedWindowedModeShim`),
hooks contour pixel-shader binding across distinct `IDirect3D9` and
`IDirect3D9Ex` (`CreateDevice` / `CreateDeviceEx`) COM vtables, rejects
accidental recursive copies of OpenSCP `d3d9.dll`, and records `"d3d9Backend"`
in `SimCity/OpenSCP-map-runtime.status.json`.

## R11 startup diagnostics and offline installation resilience

When `OpenSCP-map-runtime.ini` is present alongside `d3d9.dll` and the host
module is `SimCity.exe` or a renamed x86 SimCity game executable containing
the `SimCity_App.package` module marker, the runtime writes a bounded startup
status receipt `SimCity/OpenSCP-map-runtime.status.json` recording the PE
timestamp, image size, named anchor or zoning-method failure reason, and hook
transaction verdict without exposing host filesystem paths. Thread suspension
skips short-lived threads that exit during snapshot enumeration and retries
deferred hook installation across subsequent factory calls.

## R10 Direct3D compatibility

The proxy resolves named system exports by name. Basic Direct3D 9 works
without the Ex factory or profiling exports. Missing Ex returns
`D3DERR_NOTAVAILABLE`. The DLL digest identifies the distributed artifact.
No host EXE digest selects the runtime. The existing instruction layout
checks still apply. Offline tests do not establish in-game startup.

## R9 distribution and contour verification

R8 used 256 words of scratch space for shaders whose source bodies can reach
850 words. The R9 build of the standard x86 proxy includes 4ac21619 and uses
896 words. Keep the dependency pin in sync with scmod-install. Older shared
runtimes can upgrade to R9, and installing older maps must keep the newer DLL.
Do not bundle the experimental graphics proxy. The map payload alone cannot
activate the correction when the game selects a cached stock shader.

The Las Vegas 0.4.1 snapshot built the same archive with absent, unknown and
retail host executables. Its native map stayed byte-identical to 0.4.0.
Fresh and R8 upgrade installs passed in isolated directories. The D3D9 fixture
passed 24 variants across stock/8K/stock switches. In-game community validation
of resource overlays beyond the central 2 km remains pending.

## Highway and market verification

The new-city recipe restores Cape Trinity starter E5B99030. Of the 120 retail
city bootstraps with trade controllers, 114 have two, four have four and two
have none. The editor places one per marked highway exit on the decoded spline.
Rules 15A83166 and BA84F7FC spawn A9C0518D and 0BAE5713. The generator replaces
itself during simulation. Inspect the reciprocal pair in a played city with
`python -B probes/runtime/inspect_city_traffic.py <city.egb>`.

In Confluence site 1030 the west starter lies at x = -1535.05 m with a
-1024 m city boundary. Both pairs are outside the city at tick 20. The r4
candidate continues each marked highway by 512 m along its exit direction
in both path tables. Only the new outer path carries the starter at its tip.
Reject a build if either spawned unit would lie inside the city. Verify
immediate ambient traffic in a new empty city before accepting this candidate.

The r4 playtest failed. Lanzhou tick 329 had two pairs and global flags
`00000000C0060004`. Confluence tick 20 had two pairs and `00000000C0060006`.
All 14 transport rules in bundle 5A66DD4A require mask and expected value 2.
The sole setter BFFC7D9E is a periodic rule of 8C232375 on CDC29DB0.
The r5 builder clones Cape Trinity slot 9 with its eleven empty bins on each
approach. The game sets its own flags after initialization. Check
`ambientTrafficEnabled` in a played save alongside actual visible traffic.

Record market deliveries, industrial freight and worker flows separately.
A pair is evidence of initialization only. A road connection counter does not
establish deliveries. A single playable box has no claimed neighbor supplying
workers or jobs. The donor trade target 1027 is still unresolved in single-city
projects. Do not redirect it to the local city or manufacture partner balances.

Lanzhou r5 package `4fddafc3ce280080c3220cab3801c03c6d5829f5b561c5b2d3bc5341b9581855`
passed the user's in-game check for passing regional cars and a highway sign.
The receipt records both starter and connection controller counts. Other
builds still require their own playtests.

The editor scans EcoGame packages beside the selected game data. It chooses
the highest internal city revision with simulation properties and compiled
rules. Conflicting files for the same selected revision stop the build.
The city bootstrap and receipt use that revision. The processor checks
the binding again before isolating the rules.
Test with a disposable new city. Old saves carry a different version and unit
table. These changes do not migrate them.

## Frozen boundary

The accepted map is SHA-256
`408ea3ff6ba535fa6c3240aa1675922d35baccf8f7a92e899e11f4daf23c4978`.
User feedback confirmed removal of central duplicate terrain, building placement
and ground rendering, RCI zone drawing, train spawning and the regional
connection indicator. Wind coverage is retained. This does not claim that every road height,
building operation or RCI growth case has passed.

The processor fails closed unless:

- Exactly one city has 8192 × 8192 dimensions and 512 × 512 simulation fields
  (16-metre cells).
- Authored highway/rail paths retain their required original transport units.
- All twelve accepted terrain/height/collision shader resources match their
  decoded payload hashes, and required spatial fixes remain present.
- The supplied shared runtime matches the accepted revision. This pins our own
  runtime artifact, **not any SimCity.exe version**; no EXE input is required.
- Original compiled simulation rules are copied byte-for-byte under the private
  city script identity. Missing rules are an error, never a fallback.
- City initial state is byte-identical except its script identity. Simulation
  properties only change cell bounds, playable area and graphics binding;
  graphics properties only change collision scale and terrain binding.
- Other input resources survive output readback unchanged.

These gates preserve the implementation behind positive feedback; they are not
a substitute for observing in-game behavior. Every output receipt explicitly
marks its own game acceptance pending, separately from the accepted baseline.

## Contour candidate

The original contour pixel shaders use 2048-metre UV mapping and ±1024 clipping.
For each of four variants at each of four graphics qualities, the new mapping
uses the supplied texture size: 128 cells remains 2048 metres; 512 cells becomes
8192 metres. Texel coordinates are `world / 16 + textureSize / 2 - 0.5`, with
clipping at `textureSize * 8`. Resource values, colors, filters and wind shaders
are untouched. This fixes projection, not simulation rules or influence radii.

The patch verifies original instruction shapes, reserves unused r31/c223,
preserves CTAB bindings and shader slot lengths, and rejects repeat application.
Only debug comments are removed to make instruction space. Unsupported inputs
fail rather than guessing offsets. Baseline hashes deliberately describe the
actual user-accepted payload, not a newly regenerated approximation.

## Verification and remaining acceptance

- `cargo test -p sc-map`: default map unit/workflow suites passed.
- `tests/native_8k.rs`: explicitly run with installed retail sources and both
  San Francisco/Lanzhou fixtures; both builds and negative guards passed.
- `probes/runtime/verify_native_8k_contours.py`: 16/16 actual shader disassembly,
  expected instruction comparison, reassembly and roundtrip checks passed;
  unrelated shader-library bytes unchanged; both sample shader sets match.
- Final Lanzhou package SHA-256:
  `2baa179165cd555d2a4b59b5c9c7a5df5e3eb673e3ed40148efa3195f47f201b`.
  Compared with the deployed baseline, four contour libraries changed and 736
  decoded resource payloads are identical. EXE, shared DLL and 22 other packages
  remained unchanged. Ledger and receipts are in `tmp/native-8k-final-20261209/`
  and `D:/real-ea/SimCity/test-archive/MANIFEST.md`.

User cold-start/game acceptance of ground contour alignment remains pending.
Road height and full building-operation/RCI-growth acceptance remain open.
At the user's request, the final deployed candidate also includes the separately
implemented region-preview route artwork. Combined package SHA-256:
`9fc16b9e89e71d320f6b5ff5d7cff8463740c00ce715735f585e68118adf43f4`.
Both SF and Lanzhou rebuilt successfully (10 and 2 routes respectively); only
the isometric PNG changed from each contour candidate, with 739 other payloads
unchanged. Uploaded card covers were preserved. Deployment replaced the earlier
contour-only package; EXE, DLL and other packages are unchanged. Both preview and
contour game acceptance remain pending. Receipts: `tmp/map-combined-final-20261209/`.
Do not widen acceptance from static tests.

## User acceptance update — 2026-12-09, end of session

For combined package `9fc16b9e89e71d320f6b5ff5d7cff8463740c00ce715735f585e68118adf43f4`:

- **PASS (user confirmed):** map-selection road/rail preview.
- **FAIL (user confirmed):** statistical ground contour positioning still wrong.
  The land-value screenshot shows a displaced ground influence patch. The
  sixteen pixel-shader edits passing static checks did not solve the runtime
  problem. Do not mark this contour candidate as accepted or assume this proves
  which runtime shader path or coordinate input is responsible.
- The previously confirmed native-8K progress remains: the retail game loads the
  enlarged city without modifying the on-disk EXE, using the shared runtime.
  This is not an all-EXE-version compatibility claim.

Screenshot preserved at
`tmp/map-combined-final-20261209/user-contour-still-failing.png`.
The deployment ledger records this scoped result; the combined package is not
an entirely working GOLDEN baseline. User requested stopping for today. No
additional build, runtime replacement, game launch or package deployment was
performed for this acceptance update. Resume with contour display unresolved;
retain accepted preview and original simulation/traffic rules.

## Native contour runtime trial (2026-12-09)

The installed 9fc16b9e map contained r1, but a live Lanzhou draw bound the stock
fourth variant (identical executable code in qualities 1–3). c10 was
(512,512,1/512,1/512) while s6 level zero was 128 square. Do not derive city
size from the physical texture. The user reported basically normal positioning
after a temporary exact-code substitution. This does not establish why the
stock code won or confirm every data layer.

The experimental x86 runtime now intercepts Direct3DCreate9 → CreateDevice →
CreatePixelShader after successful native hook installation. It recognizes eight
distinct stock instruction streams, passes r1 and unrelated shaders through,
and uses the same grid-based projection as r1. Direct3DCreate9Ex remains forwarded.
Build contour_smoke.cpp with x86 MSVC and d3d9.lib user32.lib. Run
python probes/runtime/check_native_8k_observer.py <fixture-output> <smoke-exe>
to compare all 16 actual D3D9 shader creations with the Rust-generated code.

DLL 3e1667b40127fcef7b9651bc17e931fff359cbaa683f4a1475f409fbb95aeaca
was deployed with EXE and 23 packages unchanged. Cold-start acceptance remains
pending. Keep the processor's accepted DLL pin frozen until confirmed.
Evidence is under tmp/stats-20261209/ (live.jsonl, trial.jsonl, deployment.json).

## Statistical overlay acceptance — 2026-12-09

The user confirmed the native 8K statistical overlay issue is resolved.
The installed files matched the delivery artifacts by SHA-256.

- Lanzhou map 9fc16b9e89e71d320f6b5ff5d7cff8463740c00ce715735f585e68118adf43f4
- Shared runtime 3e1667b40127fcef7b9651bc17e931fff359cbaa683f4a1475f409fbb95aeaca

This supersedes the pending contour status above. That revision pinned this
runtime. Keep the original terrain and traffic reference unchanged. Road issues
remain open and are outside this acceptance.
