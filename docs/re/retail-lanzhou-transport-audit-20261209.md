# Retail Lanzhou transport audit — 2026-12-09

## Selection preview image repair (not deployed)

Read-only extraction from the retail install's SimCity_App.package resource
`67771F5C:40464200:696447EA` confirms the launcher calls
`IsometricMapController.DrawTerrain -> GetBackground`, selecting
`Graphics/GameEntry/Map_Images/<template>_IsometricMap.png`.
The map editor replaced that image using `authored_artwork::png_for_biome`,
which received heights and biome but no routes. Thus the missing launcher
road lines are an artwork omission, independently of functioning traffic.

`artwork_routes::overlay` now draws yellow highways and white railways from
the already compiled routes using the terrain image's projection and the
same shared Hermite tangents as the path writer. The saved-draft build adds
this generated image to the IsometricMap slot before identity remapping.
No traffic rules, bootstrap curves, region paths or uploaded covers change.
The historical untouched-template build remains unchanged.

Validation: projection/type-filter tests and application `cargo check --lib`
pass. The real San Francisco and Lanzhou packages were read, their city paths
used to generate candidate images, and all output resources read back: exactly
one IsometricMap image differs in each package; the other 739 resource payloads
are unchanged. Both generated previews were visually inspected. Evidence and
candidate packages: `tmp/map-preview-20261209/`. These are image-only sample
checks, not a full saved-project rebuild or in-game display acceptance.
The game was running, so no installed package or DLL was replaced.

## User-confirmed traffic milestone

After the compiled-rule-only repair described below, the user confirmed trains
spawn immediately, road vehicles appear immediately, and the regional connection
failure disappears. Screenshots show a passenger train and a road vehicle.
This validates those three behaviors for the deployed Lanzhou candidate
`408ea3ff6ba535fa6c3240aa1675922d35baccf8f7a92e899e11f4daf23c4978`.
The earlier pending traffic status below is historical and superseded by this report.

Preserve this transport configuration: no new vehicle spawning rules, portal
types, controller rewrites or connectivity workarounds are needed for these
reported failures. The repair restored the original compiled rules unchanged;
all 739 preceding resource payloads remained unchanged. Freeze this accepted
path while addressing spatial defects. Building activation, actual RCI growth,
road height, resource overlays and region-preview lines are not accepted by
this feedback. No game files were changed while recording this milestone.

## Follow-up: missing private compiled rules repaired

The diagnostic DLL recorded 128 successful attachment calls, including nonzero
capacities on highway segments 0 and 73. Attachment failure was therefore not
established by this run. The user subsequently reported plopped buildings closed
without a power button and no RCI construction.

`native_scripts::isolate` changed the city's script identity but omitted the
matching `08068AEB:40800200:<private script ID>` compiled rule resource.
Community `GB/cEcoGameScripts/Init.cpp` lines 221–250 loads rules using that
identity and falls back to `CreateNullRules` when the resource is absent.
`GB/global/RegisterRulesResourceFactory.cpp` maps binary type 08068AEB to the
requested EcoRules type 08068AE9. The fix copies the original compiled payload
under the private identity without changing its rules; missing input now fails
construction, and output readback checks payload equality.

Both San Francisco and Lanzhou real-data isolation tests passed, including
byte equality of compiled rules and preservation of other existing resources.
After the user closed the game, Lanzhou candidate
`408ea3ff6ba535fa6c3240aa1675922d35baccf8f7a92e899e11f4daf23c4978`
replaced the old map. Its only resource addition is
`08068AEB:40800200:EF35D083`; all 739 previous resource payloads are identical.
The original compiled source is SimCity-Scripts_257365692.package,
`08068AEB:40800200:622B9CD7`. All 22 other packages, runtime DLL and disk EXE
remain unchanged. Receipt: `tmp/map-rules-fix-20261209/deployment.json`.
Game acceptance of building activation, RCI construction and empty-city traffic
is pending. Region-view lines, road deformation and resource overlays remain
separate unresolved issues. Do not treat earlier placement-only acceptance as
acceptance of building operation or simulation.

## Scope and identity

Read-only investigation, no game launch and no game-file replacement.
Target installation: `D:/real-ea/SimCity` only.

- Deployed map SHA-256, verified before decoding:
  `a1318e4031d595a5383dddb327f886924c19a80fe868fbb48ca8ecb6c3aec4bf`.
- Current height-reader DLL deployment receipt:
  `tmp/map-shared-runtime-20261209/height-deployment.json`, SHA-256
  `1aa6cfe6ffa8ff0c0cbcf9cbf85a74fff57666bd1adae1addccaf9532b0ab1c9`.
- Read-only save inspection: region slot 6, city 1026,
  `state_file_1475_1796754168342.egb`, SHA-256
  `89b04b1a3a7adaf264ec01ffd49b049bc1b2afe80aca1db4bed1a9bb2f4fc78f`.
  Its environment is `D818B3A4`, matching the map. This is a saved snapshot,
  not an observation of every current live-game object.

User confirms central duplicate terrain removal, building placement, RCI zoning
and building ground rendering. Road heights, external traffic and resource
overlay placement remain unaccepted. The runtime log records installation of
17 hooks and execution of the 1024-column original-height reader.

## What is actually packaged

Decoded with `dbpf::Package` and `sc_properties::region_state::read_state`.
The city bootstrap is `08068AED:D0A977B7:031BDB87`:

| Unit | Position XYZ, metres |
| --- | --- |
| Road portal `A70FD2CA` | 1406.41, 4032.10, -945.44 |
| Rail portal `A30B4F58` | 4049.94, -154.57, -945.44 |
| Boundary marker `22DD0345` | 1407.30, 4016.12, -945.44 |
| Boundary marker `22DD0345` | -2336.52, 4053.79, -927.25 |

There are 74 highway segments (`017A430A`) and 23 rail segments (`7B7A0394`).
Sampling their cubic curves at 101 points per segment finds a point within
0.46 m of each portal/marker. This is a sampled geometric distance, not proof
of successful sink attachment or an exact minimum-distance calculation.

The region bootstrap `08068AED:D0A977B7:7439CB9C` has 74 highway segments and
no rail segments. The builder's `authored_region_highways_smooth` deliberately
filters highway entries. This observation alone does not establish that adding
region rail curves is required for city train traffic; compare native regional
transport conventions before changing this contract.

The saved city retains the road and rail portals and controller links
`7 -> [8, 9, 10]`. Nine boundary markers are present, including both packaged
markers and seven additional ones. Four units have `FF885C09` (AccessToOutside)
equal to zero; the other 38 do not carry that bin. Thus missing bootstrap
portals/markers is not the explanation for this saved city's failure.

## Road height evidence

Extracted city F0 `03E421F0:D818B3A4:8238C400`: 20-byte header plus
1024x1024 little-endian u16 samples. Decode height as `raw/65535*2048-1024`;
bilinear coordinates follow the builder's `(world/8192+0.5)*1024`, clamped.
Sample each cubic at 11 evenly spaced parameters:

- Packaged highway minus packaged terrain: min -0.7862 m, median approximately
  zero, max +1.0514 m (814 samples).
- Packaged rail minus packaged terrain: approximately +0.000022 m throughout
  (253 samples).
- Saved highway geometry has essentially the same sampled range.
- Both packaged markers and transport portals match the packaged ground height.

These are package/save geometry comparisons, not measurements of the rendered
or runtime-deformed terrain. They do not explain the large retaining walls in
the screenshots and do not justify raising/lowering authored routes.

The trade controller retains donor Z=244.7 while roads are near -900. Do not
declare this a defect merely from distance: the stock census already found
controllers far from highways. Its role differs from physical portal sinks.

## Next unresolved boundary

The existing stock-map investigation identifies the external-access chain as
boundary marker -> usable cartraffic sink pool -> connectivity carriers ->
AccessToOutside, not simply presence of a visible highway. Community source
`SC/cTransportVehicle/AttachSinkToRoad.cpp` and
`SC/cVehiclePathPool/AddSink.cpp` separate nearest-path attachment from capacity
registration. Their decompiler output has ABI warnings and must be checked
against the captured retail instructions before instrumentation.

Still needed: live sink attachment outcome, active path mask, pool capacity,
and road deformation/surface samples. Neither static unit presence nor saved
bins identify which runtime step failed. Do not modify the accepted placement
hooks or insert duplicate portals on this evidence alone.

Reproduction tools and decoded output are under
`tmp/map-transport-audit-20261209/`: the Cargo probe, `audit.py`,
`save_audit.py`, `height_audit.py`, `deployed-state.json`,
`saved-state-detail.json`, and `saved-curves.json`.
