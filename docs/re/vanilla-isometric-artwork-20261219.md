# Vanilla-style isometric artwork for map editor builds (2026-12-19)

## Result

OpenSCP now renders its own Vanilla-framed isometric previews instead of the flat
`authored_artwork::png_for_biome` placeholder plus route overlay:

- Region selection art (`IsometricMap`): 1280x720 RGBA, transparent background, terrain block
  with 76 px cut sides, textured terrain, water/foam, forest canopy and yellow roads and white railways.
- City tile art (`<template>_<uid>_Zoom`): 350x245 RGBA, transparent background, the city box
  (2048 m retail cities, 8192 m expanded city) rendered with the same camera and cut sides.
- Author uploads remain untouched: `thumb`, `loadingBackdrop` and `BrowseSellSheet` are still
  taken only from the project image slots; the region isometric is never copied into them.

New module: `crates/sc-map/src/vanilla_artwork.rs` (`render_region_png`,
`render_city_zoom_png`, `ArtworkField`, `ArtworkAssets`, `load_native_assets_from_game_dir`).
`ArtworkAssets` carries optional native terrain detail PNGs (grass, dirt, cliff, sand), the
native `beach_foam` PNG and forest models. Missing/invalid assets fall back to a procedural
palette, so the renderer works without a game installation. Valid forest models are depth-tested against the projected surface. The density mask drives both native trees and fallback canopies.

## Wiring

- `src-tauri/src/mod_flow_map_recipe.rs`: both normal multi-city and expanded 8k paths render
  the region PNG and upload it to `ISOMETRIC_SLOT`; city Zoom PNGs are rendered per draft city
  and passed to `multi_city::build`. Native assets are loaded best-effort from the game source
  directory; authored forest/soil fields are resampled from the 16 m resource maps.
- `crates/sc-map/src/multi_city.rs`: emits one `2F7D0004:0:fnv1_lower("OpenSCPHalfCoast_<uid>_Zoom")`
  row per city before stock collision checks; a missing/unknown/empty Zoom input fails the build.
- `crates/sc-map/src/identity.rs`: remaps `<old>_<uid>_Zoom` names to the project's template.
- Expanded 8k legacy projects (no `map_identity`) keep the historical 740-entry set and gain no
  Zoom row; new identity projects gain one Zoom row. Region isometric is regenerated for both.
- `crates/sc-map/src/artwork_routes.rs`: route overlay projection aligned to the Vanilla
  orientation used by `vanilla_artwork`.

## Rendering

- The height field displaces the terrain vertically. The displacement tapers at the
  cut perimeter to keep the silhouette inside the stock frame. Trees and route
  samples follow the same displacement.
- Slopes and soil coverage control the blend of grass, dirt, cliff and sand.
  Terrain normals provide directional lighting. The water surface combines bottom
  colour, depth attenuation, foam and directional reflections. The cut reveals
  a variable water column and sediment bands above a flat base.
- The region legend uses yellow for highways, local roads and connectors, and
  white for railways. Shipping routes are omitted. City zooms omit all routes.

## Offline verification

Set `OPENSCP_SIMCITY_DATA` and `OPENSCP_MAP_SOURCE_DIR` to the installed
`SimCityData` directory. Set `VANILLA_ARTWORK_SAMPLE_DIR` to a writable
preview directory if a custom output location is needed.

- `cargo test -p sc-map --lib` checks the frame, route colours, elevated roads,
  cut depth, sediment layers, missing assets and deterministic previews.
- `cargo test -p sc-map --lib real_vanilla_region_preview -- --ignored` loads
  Cape Trinity heights, environmental layers, bootstrap paths and embedded
  junctions from installed packages. Check that the run writes
  `cape-trinity-1280x720.png` and `cape-trinity-zoom-350x245.png`. The test
  skips when the local data is absent.
- On Windows, use the repository runner for the packaged region and city readback.
  It embeds the Common Controls 6 manifest in a local test copy, which provides
  `TaskDialogIndirect` at startup.

  ```powershell
  python scripts/run_lib_tests.py --source-dir "$env:OPENSCP_MAP_SOURCE_DIR" -- build_emits_generated_vanilla_region_and_city_zoom_artwork
  ```

The renderer approximates stock artwork. Tree placement, cliff shading, water
reflections and city framing can differ from the original illustrations.
