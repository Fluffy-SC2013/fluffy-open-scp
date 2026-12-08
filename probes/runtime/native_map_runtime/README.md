# Shared map runtime validation candidate

This x86 DLL adapts loaded game code without writing `SimCity.exe`. It is an
experimental local validation candidate, **not a released SCMOD runtime contract**.
Only the environment explicitly selected in its adjacent INI enables the 8K
surface adaptations; the private zoning grid additionally requires exact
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
