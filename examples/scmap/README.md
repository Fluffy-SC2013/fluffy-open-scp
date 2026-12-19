# Offline EcoMap example for Rust consumers

The dependency name `scmap` in this example is a local Cargo alias for the
OpenSCP SDK candidate. There is no separate `scmap` package in this release plan.
The example needs only the `properties` feature. Version 0.3.13 is staged locally,
so use a local registry containing the candidate until it is released.

```toml
[dependencies]
scmap = { package = "openscp-sdk", version = "=0.3.13", default-features = false, features = ["properties"] }
```

Run `cargo run --manifest-path examples/scmap/Cargo.toml` with that registry.
The example builds a synthetic EcoGame fixture, reads two layers, edits a cell,
checks that the other layer stays intact and restores the original bytes.
It rejects a mismatched environment and truncated input. It never opens a game
installation or a save.

For an existing decompressed EcoGame record use
`scmap::properties::region_state::read_state` to inspect its maps and
`edit::patch_maps` to apply changes to a copy. Supply the expected environment
from your host. The example uses `write_state` only to create a fixture.
It serializes a subset and discards unknown state when used as a round trip.
Do not use it to rewrite existing saves.

This interface covers EcoMap grids. Regional terrain generation, authoring
new regions, editor projects, package installation and game hooks are outside
this example. The application-local `sc-map` crate has a larger dependency
surface. Its release would require separate review.
