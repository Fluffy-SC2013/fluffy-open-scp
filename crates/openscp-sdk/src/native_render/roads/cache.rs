//! SDK road-layer snapshots. Length-prefix variable inputs so concatenating
//! different arrays or changing package order cannot alias a previous scene.
use super::*;
use crate::resource::PackageSource;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
};

mod codec;
const FORMAT: &[u8; 8] = b"OSCPRD06";
const MAX_BYTES: usize = 256 << 20;
const MAX_RECORDS: usize = 65536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheOutcome {
    Hit,
    Rebuilt,
    Uncached,
}

/// A host-owned directory for disposable, content-addressed SDK geometry.
/// One layer includes junctions, terrain-following models and portal masks.
/// This is not the game's object layout. Never supply a game data directory.
pub struct RoadCache {
    directory: PathBuf,
}

impl RoadCache {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    /// Use the exact decoded save for this city. Failed cache I/O cannot hide
    /// a source error or relax the triangle limit of the ordinary builder.
    pub fn load(
        &self,
        curves: &[StateCurve],
        assets: &RoadAssets,
        terrain: &[Point],
        game: &crate::package::Package,
        save: &[u8],
        budget: usize,
    ) -> Result<(RoadLayer, CacheOutcome), &'static str> {
        let build = || RoadLayer::with_junctions(curves, assets, terrain, game, budget);
        let Some(key) = fingerprint(curves, assets, terrain, game, save) else {
            return Ok((build()?, CacheOutcome::Uncached));
        };
        self.resolve(key, budget, build)
    }

    pub(super) fn resolve(
        &self,
        key: [u8; 32],
        budget: usize,
        build: impl FnOnce() -> Result<RoadLayer, &'static str>,
    ) -> Result<(RoadLayer, CacheOutcome), &'static str> {
        let id = key.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let path = self.directory.join(format!("{id}.road"));
        if let Some(layer) = codec::read(&path, &key, budget) {
            return Ok((layer, CacheOutcome::Hit));
        }
        let layer = build()?;
        let outcome = if self.store(&path, &key, &layer).is_ok() {
            CacheOutcome::Rebuilt
        } else {
            CacheOutcome::Uncached
        };
        Ok((layer, outcome))
    }

    fn store(&self, path: &Path, key: &[u8; 32], layer: &RoadLayer) -> io::Result<()> {
        fs::create_dir_all(&self.directory)?;
        let pending = path.with_extension(format!("{}.pending", std::process::id()));
        let file = File::create_new(&pending)?;
        let result = codec::write(file, key, layer).and_then(|_| fs::rename(&pending, path));
        if result.is_err() {
            let _ = fs::remove_file(pending);
        }
        result
    }
}

pub(super) fn stock_key(
    curves: &[StateCurve],
    assets: &RoadAssets,
    terrain: &[Point],
    game: &dyn PackageSource,
    save: &[u8],
    regional: &crate::visual::city::RegionalGround,
) -> Option<[u8; 32]> {
    let mut h = Sha256::new();
    h.update(b"regional-road-1");
    h.update(fingerprint(curves, assets, terrain, game, save)?);
    h.update(regional.group.to_le_bytes());
    h.update(bytemuck::bytes_of(&regional.center));
    for e in regional
        .map
        .entries()
        .iter()
        .filter(|e| e.id.type_id == 0x03e421f0 && e.id.group == regional.group)
    {
        h.update(e.id.instance.to_le_bytes());
        h.update(e.decompressed_size.to_le_bytes());
        h.update([e.compressed as u8]);
        let raw = regional.map.read_raw(e).ok()?;
        h.update((raw.len() as u64).to_le_bytes());
        h.update(raw);
    }
    Some(h.finalize().into())
}

fn fingerprint(
    curves: &[StateCurve],
    assets: &RoadAssets,
    terrain: &[Point],
    game: &dyn PackageSource,
    save: &[u8],
) -> Option<[u8; 32]> {
    fn field(h: &mut Sha256, bytes: &[u8]) {
        h.update((bytes.len() as u64).to_le_bytes());
        h.update(bytes);
    }
    let mut h = Sha256::new();
    h.update(FORMAT);
    field(&mut h, env!("CARGO_PKG_VERSION").as_bytes());
    field(&mut h, std::env::consts::ARCH.as_bytes());
    field(&mut h, save);
    field(&mut h, bytemuck::cast_slice(terrain));
    h.update((curves.len() as u64).to_le_bytes());
    for c in curves {
        h.update(c.entry_id.to_le_bytes());
        h.update((c.path as u64).to_le_bytes());
        h.update(bytemuck::bytes_of(&c.controls));
    }
    // Include the entire junction source, including ordered duplicate TGIs.
    h.update((game.entries().len() as u64).to_le_bytes());
    for e in game.entries() {
        for n in [e.id.type_id, e.id.group, e.id.instance, e.decompressed_size] {
            h.update(n.to_le_bytes());
        }
        h.update([e.compressed as u8]);
        field(&mut h, game.stored(e).ok()?);
    }
    h.update((assets.ribbons.len() as u64).to_le_bytes());
    for (id, rs) in &assets.ribbons {
        h.update(id.to_le_bytes());
        h.update((rs.len() as u64).to_le_bytes());
        for r in rs {
            h.update(r.component.to_le_bytes());
            h.update(r.texture.to_le_bytes());
            h.update(bytemuck::bytes_of(&[r.offset, r.scale, r.rotation]));
            h.update(bytemuck::bytes_of(&[r.world_size, r.uv_start, r.uv_end]));
        }
    }
    h.update((assets.sweeps.len() as u64).to_le_bytes());
    for (id, ss) in &assets.sweeps {
        h.update(id.to_le_bytes());
        h.update((ss.len() as u64).to_le_bytes());
        for s in ss {
            h.update(s.model.to_le_bytes());
            h.update(bytemuck::bytes_of(&[s.offset, s.scale, s.rotation]));
            h.update(bytemuck::bytes_of(&[
                s.interval, s.start, s.end, s.length, s.step,
            ]));
            h.update(
                [
                    s.distort,
                    s.repeat_uv,
                    s.round_intervals,
                    s.instance,
                    s.stack_to_ground,
                    s.relative_to_ground,
                ]
                .map(u8::from),
            );
        }
    }
    h.update((assets.textures.len() as u64).to_le_bytes());
    for (id, texture) in &assets.textures {
        h.update(id.to_le_bytes());
        field(&mut h, texture.as_bytes());
    }
    h.update((assets.models.len() as u64).to_le_bytes());
    for (id, m) in &assets.models {
        h.update(id.to_le_bytes());
        h.update(m.id.to_le_bytes());
        for data in [&m.positions, &m.normals, &m.uvs] {
            field(&mut h, bytemuck::cast_slice(data));
        }
        field(&mut h, bytemuck::cast_slice(&m.indices));
        field(&mut h, m.diffuse_png_base64.as_bytes());
    }
    Some(h.finalize().into())
}

#[cfg(test)]
mod tests;
