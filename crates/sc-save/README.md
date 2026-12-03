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

No rewriting, normalization, installation, delta replay, directory discovery or
bootstrap generation is exposed. In particular, this does not call the legacy
lossy write_state function. File-family selection and state/play/server history
remain caller responsibilities. Runtime acceptance requires separate evidence.
