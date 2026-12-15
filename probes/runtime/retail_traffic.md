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
Appearance, heading and timing are approximate. No live traffic feed or actor picking.
