# Native 8K experimental processor

Contract: `openscp.native-8k/2026-12-09-r1`.

`process` is a standalone finalization processor for an authored native package,
before `native_scripts::isolate`. It is **not registered with the editor, Actions,
CLI or SDK**, and is not yet a replacement for heightmap/road authoring. Migrate
the complete authoring pipeline only after the 8K product is accepted.

## Frozen boundary

The accepted map is SHA-256
`408ea3ff6ba535fa6c3240aa1675922d35baccf8f7a92e899e11f4daf23c4978`.
User feedback confirmed removal of central duplicate terrain, building placement
and ground rendering, RCI zone drawing, natural road/train traffic and regional
connection. Wind coverage is retained. This does not claim that every road height,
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
