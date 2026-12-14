# sc-save

Bounded EcoGame snapshot inspection, independent of the editor and
game installation. Raw decompressed states and single-member gzip EGB files are
supported. Original bytes, exact decoded bytes, header identities, ticks and
borrowed map cell views are available. The default features do not access the filesystem.

## Share a region (feature `share`)

Call `share::RegionArchive::read(region_dir)` on one closed region, not a profile
or an individual city. Inspect `summary()`, `entries()`, `initial_tick_offsets()`
and `native_environments()` before calling `write(empty_seekable_target, id,
version, name, game)`. The game descriptor is `share::scmod::manifest::Game`.
Publish the target only after successful verification. Never share a save without
the owner's consent. Original metadata and snapshots can include account identifiers,
creator names and private region content. Nothing is uploaded by this API.

The snapshot keeps region and city EGBs, metadata, hexadecimal slot companions
and SLDelta files. Links, unknown members, missing region or simulated-city states,
changed inventories and invalid maps fail capture. Limits are 4096 entries, 128 MiB
per file and 512 MiB total source bytes. Initial city files whose filename and
metadata both say tick zero may contain an advanced bootstrap state. These are
reported unchanged. Normal snapshot binding remains strict.

Only CITY slots with 512 by 512 simulation grids declare the native 8 km
capability. The archive records environment IDs and the region template under
`org.openscp.save-map`. It contains no DLLs, game packages or mod collection.
Recipients need the corresponding map and other mods. Use scmod-install 0.2.9
or a compatible consumer for capability-only saves.

```rust
fn inspect(bytes: &[u8]) -> Result<(), sc_save::Error> {
    let save = sc_save::Save::parse(bytes, sc_save::Limits::default())?;
    let snapshot = save.inspect()?;
    for map in &snapshot.maps {
        println!("{:08x}: {} cells", map.id, map.values().len());
    }
    Ok(())
}
```

The header/map contract follows the existing `sc-properties/src/region_state.rs`
`map_reader` and map portion of `read_state_prefix`: retail state versions
17/18/20 and map versions 3/4, square maps and signed-sum checksums. Addon and
skill collections are skipped with checked bounds and remain in decoded bytes.
Units, paths and all later records are an explicit **unvalidated opaque tail**.
Success means header/map validation only, not a complete or loadable save.

Limits cover encoded/decoded bytes, map count, cells per map and total cells.
Gzip CRC/truncation errors and trailing/concatenated members are rejected. Limits
are per buffer, not a global allocator budget: Save retains both original and
decoded input. Maps borrow cell bytes rather than expanding them into vectors.
Use Snapshot::parse for already-decoded input without copying it.

`edit::patch_maps` patches only specified cell bytes and their checksum in decoded
states and validates the result. All other decoded bytes are preserved, including
the opaque tail. Compression, publication and installation remain caller-owned.
It does not reserialize units/paths or call the legacy lossy write_state function.

`metadata::RegionSummary::parse` reads an explicitly supplied `misc/MetaData` JSON
document with byte/count budgets. It exposes region and city names, template name,
region ID/Box ID, city Box ID/slot UID, claim/abandoned state, coordinates, ticks,
population, treasury and separate front-end balance, rating and update times.
Unknown JSON is retained. Missing amounts stay None; statistics are metadata
observations, not values recomputed from simulation or replayed history.

`metadata::SnapshotName` parses `state_file_<ticks>_<unix-ms>.egb` and selects the
latest explicit filename by timestamp then tick. `RegionSummary::bind_snapshot`
requires an explicit metadata slot and matching filename/header ticks. It exposes
metadata-vs-state tick disagreement rather than certifying freshness. No arbitrary
environment-to-slot mapping is inferred. Bare EGB bytes cannot supply region/city
names, wall-clock last-played time, all slots or population/economy summaries.
Metadata updated time and filename saved time are distinct persisted observations;
neither is a measured session duration. Simulation ticks are not wall-clock hours.

The game's UI provides the intended **last-played label** semantics:
`RegionSummary.last_played_unix_ms` is max(boxes[].updated), matching the Continue
region card; `joined_unix_ms(user_id)` is min(created) among that user's boxes.
`CitySummary.last_played_unix_ms` uses updated only for nonzero ticks; a zero-tick
city is displayed as JustClaimed by the game. These fields reproduce the UI's
data selection, not a claim about exact session exit or elapsed play duration.
Hosts localize relative/absolute date presentation from the returned epoch ms.

## Retail display and resource observations (2026-12-04)

`CitySummary.population` now means displayed population, using the retail
exponential curve. `residential_agents` preserves raw `total_Residential.amount`.
Callers counting agents must migrate to that field. Sum displayed populations
per city for a region; do not apply the curve to summed agents.

City cards must use `displayed_simoleons`: front-end balance for nonzero ticks,
50,000 for zero ticks, unknown for absent ticks. `simoleons` retains its raw
treasury meaning; `simoleons_for_front_end` retains the literal metadata value.
`resources` retains all metadata resource entries, including unknown fields.
Metadata observations may differ from an EGB: check `bind_snapshot` first.

`Snapshot::resource_grids()` summarizes coal, ore, oil and groundwater layers
present in the selected EGB. It reports dimensions, positive/negative cell counts,
min/max and signed/positive totals. Totals are raw grid units, not tonnes or
claim-card ratings. Exact cells remain under `maps`; missing layers are omitted.

`inspection::ClockPeriod::at_tick` derives simulated elapsed seconds and cycle
phase using explicit clock properties from matching scripts. No default clock
is assumed. This does not measure real play time, calendar date or session length.
See `docs/save-sdk-citybox-20261204.md` for evidence and remaining boundaries.

`openscp_sdk::save_editor` (feature `save-editor`) also exposes the existing native
brush and wind APIs for editor parity. No installation, delta replay, directory
discovery or bootstrap generation is exposed. Runtime acceptance is separate.

For the existing retail log clock contract, use
`inspection::RETAIL_DAY_CLOCK.at_tick(snapshot.header.ticks)`; it returns game
clock seconds and hour/minute/second directly. It ports the existing offline log
analyzer formula (tick * inverseLength + phase) and preserves captured Float32
configuration. Custom scripts may supply `DayClock { inverse_length, phase }`.
The inspect example labels its retail profile explicitly. Integer tick conversion
resolves the game minute; live periodTimes may include within-tick interpolation.

## Resource parameters and 512x512 PNG

`Snapshot::resource_output(map_id, mode, scale)` supports
`resource_output::OutputMode::{Parameters, Png, Both}`. The SDK facade exposes
the same API under `openscp_sdk::save`; no editor or game installation is needed.
The result contains optional parameters and PNG bytes, with no filesystem writes.
Absent resource layers return None; a present all-zero layer remains an output.

Parameters serialize to JSON: snapshot tick, resource ID/kind, source grid side,
exact signed row-major values, summary statistics, image dimensions, explicit
scale endpoints, endpoint colors, negative-value color and sampling convention.
PNG is fixed 512x512 RGBA, nearest-neighbor in source row/column order, without
rotation or flipping. This is a resource grid view, not terrain/region rendering
or a promise of geographic orientation. For grids larger than 512, the PNG samples
cells; the parameters still retain every source cell. Negative cells are magenta.
The default linear range is 0..65535 raw units; custom nonnegative ordered ranges
are supported. Out-of-range colors clamp, while parameter values remain exact.
The scale is a visualization choice, not a conversion to tonnes or percentages.

Explicit export example (creates new files, refuses to overwrite existing files):

```text
cargo run -p sc-save --example export_resources -- <snapshot.egb> <output-dir> both
```

Use `parameters` or `png` instead of `both` for only one output format.

Known resource exports also include `groundPollution` (F69DF1C6) and `radiation`
(1D716F2E), following existing runtime map_resource_watch IDs. Both use the same
parameter/PNG/both API, signed-grid statistics and explicit image scale. Pollution
is purple and radiation green, following the existing region-map palette. Their
totals are raw simulation-grid units, not pollution percentages or radiation dose.
