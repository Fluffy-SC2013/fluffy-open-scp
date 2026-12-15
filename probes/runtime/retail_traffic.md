# Retail traffic replay

Use a graphics capture and the verified same-stem entries file from one run.
Keep the local export under the project tmp directory. Node 24 uses the
workspace Three.js dependency and imports the existing editor helpers directly.

```powershell
cargo run -p sc-exporter --example traffic_assets -- "$stem.entries.json" "$out/assets" "$data/SimCityDataEP1.package" "$data/SimCity_DLC0.package" "$data/SimCity_App.package" "$data/SimCity_Game.package" "$data/SimCity_Graphics.package"
node probes/runtime/bake_traffic.mjs "$out/assets"
cargo run -p openscp-sdk --features native-render --example city_present -- dx12 $egb $map $data 120 --traffic "$out/assets/replay.json" --replay --fxaa
```

Pass a recorded pedestrian slot after the assets directory to Node for a
close-up. Slots can be reused. The viewer checks the environment and overlays
the local recording on a static city save, which may be from a different tick.
Space pauses and the wheel zooms. The timeline uses nominal 50 ms polls.
Only sampled actors are included. Vehicle geometry uses the first resolved
model. Pedestrian appearance uses a slot seed, animation uses the descriptor
hash and 24 shared phases per clip. The pass uses the city's plain material.
Appearance, heading and timing are approximate. Actors do not participate in picking.


## Live traffic and camera

Prepare a library from the verified entry table. This reads all resolvable
graphics keys, including entries absent from the first capture. Use an
independent directory for the library and keep the winning package order.
Rebuild after changing installed resources. Use the exact city save used to
generate the sampler bindings.

```powershell
cargo run -p sc-exporter --example traffic_assets -- "$stem.entries.json" "$out/library" --catalog "$data/SimCityDataEP1.package" "$data/SimCity_DLC0.package" "$data/SimCity_App.package" "$data/SimCity_Game.package" "$data/SimCity_Graphics.package"
```

Start a new file capture with graphics enabled. Once the first packet is
flushed, use its new stem below. Only the reader needs access to the game.
Use a binary-preserving pipe (PowerShell 7.4+ or cmd) and a prebuilt viewer.

```powershell
node probes/runtime/bake_traffic.mjs "$out/library" --live "$newStem" | & $exe dx12 $egb $map $data 68 --live-traffic --replay --fxaa
```

The bridge follows the two files until five seconds of inactivity. A verified
catalog maps live indices by property group and instance. Missing entries are
counted and skipped. A handler can supply a standalone mesh or a composite.
Positions hold between simulation samples while clip phases follow packet
sequence. The extension is local to the example. It starts with a u32 LE
byte length and JSON [environment, meshes], then each unchanged SCP1 packet
is followed by length-prefixed JSON [sequence, tick, placements]. The viewer
validates the pairing before applying the camera and actor frame. Ordinary
--stream, session envelopes and offline --traffic recordings are separate.
