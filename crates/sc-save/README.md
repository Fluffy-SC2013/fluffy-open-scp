# sc-save

Read-only, bounded EcoGame snapshot inspection, independent of the editor and
game installation. Raw decompressed states and single-member gzip EGB files are
supported. Original bytes, exact decoded bytes, header identities, ticks and
borrowed map cell views are available. No implicit paths, temporary files or I/O.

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

`openscp_sdk::save_editor` (feature `save-editor`) also exposes the existing native
brush and wind APIs for editor parity. No installation, delta replay, directory
discovery or bootstrap generation is exposed. Runtime acceptance is separate.
