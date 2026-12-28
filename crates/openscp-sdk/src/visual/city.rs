//! Read-only saved-city inputs for a host renderer. A unit type is not a model TGI.
use super::{
    playback::{self, Camera, Instance, Pose, World},
    timeline::Snapshot,
};
use crate::{
    ResourceId,
    package::Package,
    properties::region_state::{self, StateCurve, StateUnit, UnitIdentity},
    rw4,
    save::{Header, Save},
};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Save(#[from] crate::save::Error),
    #[error("visual.city_state: {0}")]
    State(String),
    #[error("visual.city_transform: slot {0}")]
    Transform(u32),
    #[error("visual.city_terrain")]
    Terrain,
    #[error(transparent)]
    Package(#[from] crate::package::Error),
    #[error(transparent)]
    Playback(#[from] playback::Error),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Save(e) => e.code(),
            Self::State(_) => "visual.city_state",
            Self::Terrain => "visual.city_terrain",
            Self::Transform(_) => "visual.city_transform",
            Self::Package(_) => "visual.city_package",
            Self::Playback(_) => "visual.city_playback",
        }
    }
}

pub struct City {
    pub header: Header,
    pub units: Vec<Unit>,
    pub curves: Vec<StateCurve>,
}
pub struct Unit {
    pub identity: UnitIdentity,
    pub state: StateUnit,
}

impl Unit {
    /// Slot is unique within this city, UID disambiguates reuse. Bootstrap
    /// records may have UID zero. Never carry a channel across a load.
    pub fn key(&self) -> u64 {
        (u64::from(self.identity.uid) << 32) | u64::from(self.identity.slot)
    }
    /// Preserve the saved uniform scale. The saved triples are world-space
    /// basis axes. Copy each directly into a column of the draw matrix.
    pub fn matrix(&self) -> rw4::Mat4 {
        let u = &self.state;
        let mut m = [0.; 16];
        for col in 0..3 {
            for row in 0..3 {
                m[col * 4 + row] = u.rotation[col * 3 + row] * u.scale;
            }
        }
        m[12..15].copy_from_slice(&u.position);
        m[15] = 1.;
        m
    }
    fn pose(&self) -> Result<Pose, Error> {
        let m = self.matrix();
        let (position, q, _) = rw4::mat4_decompose_trs(&m);
        let pose = Pose::new(position, q).map_err(|_| Error::Transform(self.identity.slot))?;
        // A rigid transform cannot reproduce a reflection, skew or invalid basis.
        if pose.matrix()[..12].iter().zip(&m[..12]).any(|(a, b)| {
            !b.is_finite() || (a * self.state.scale - b).abs() > 0.001 * self.state.scale.abs()
        }) || self.state.scale <= 0.
        {
            return Err(Error::Transform(self.identity.slot));
        }
        Ok(pose)
    }
}

/// Scale stays alongside the immutable snapshot for use in a draw batch.
pub struct Prepared {
    pub snapshot: Snapshot<World>,
    pub scales: std::collections::BTreeMap<u64, f32>,
    pub unresolved: Vec<UnitIdentity>,
}

impl City {
    pub fn read(save: &Save, unit_limit: usize, curve_limit: usize) -> Result<Self, Error> {
        let view = save.inspect()?;
        let (state, ids) =
            region_state::read_state_with_identity(save.decoded_bytes(), unit_limit, curve_limit)
                .map_err(Error::State)?;
        if state.environment != view.header.environment || ids.len() != state.units.len() {
            return Err(Error::State("inconsistent city".into()));
        }
        if state
            .curves
            .iter()
            .flat_map(|c| c.controls.iter().flatten())
            .any(|v| !v.is_finite())
        {
            return Err(Error::State("invalid curve".into()));
        }
        let units = ids
            .into_iter()
            .zip(state.units)
            .map(|(identity, state)| Unit { identity, state })
            .collect();
        Ok(Self {
            header: view.header,
            units,
            curves: state.curves,
        })
    }

    /// Host supplies verified model bindings and a generation for discrete
    /// changes (including changes of scale). Unresolved records remain visible.
    pub fn prepare(
        &self,
        at: Duration,
        camera: Camera,
        mut bind: impl FnMut(&Unit) -> Option<(ResourceId, u64)>,
    ) -> Result<Prepared, Error> {
        let mut unresolved = Vec::new();
        let mut instances = Vec::new();
        let mut scales = std::collections::BTreeMap::new();
        for unit in &self.units {
            let Some((model, generation)) = bind(unit) else {
                unresolved.push(unit.identity);
                continue;
            };
            let id = unit.key();
            instances.push(Instance {
                id,
                generation,
                model,
                pose: unit.pose()?,
            });
            scales.insert(id, unit.state.scale);
        }
        let snapshot = Snapshot {
            at,
            tick: u64::from(self.header.ticks),
            value: World::new(camera, instances, self.units.len())?,
        };
        Ok(Prepared {
            snapshot,
            scales,
            unresolved,
        })
    }

    /// Exact city F0 for the authored 8192 m profile. Do not silently use a
    /// region image, a different environment or the original 2 km profile.
    pub fn terrain_8k(&self, package: &Package) -> Result<Terrain, Error> {
        let id = ResourceId {
            type_id: 0x03e421f0,
            group: self.header.environment,
            instance: 0x8238c400,
        };
        let mut matching = package.entries().iter().filter(|e| e.id == id);
        let entry = matching.next().ok_or(Error::Terrain)?;
        if matching.next().is_some()
            || entry.compressed
            || entry.stored_len() != 0x200014
            || entry.decompressed_size != 0x200014
        {
            return Err(Error::Terrain);
        }
        Terrain::decode(&package.read(entry)?)
    }
}

pub struct Terrain {
    samples: Vec<u16>,
    side: usize,
}
/// Native height samples for three 2048 m tiles across, centered on the city.
#[cfg(feature = "native-render")]
pub const STOCK_GROUND_SIDE: usize = 768;

#[cfg(feature = "native-render")]
pub(crate) fn tile_window<T: Default + Copy>(
    grid: &[[u32; 16]; 16],
    tile: usize,
    [left, top]: [usize; 2],
    side: usize,
    mut decode: impl FnMut(u32) -> Result<Vec<T>, Error>,
) -> Result<Vec<T>, Error> {
    if tile == 0
        || side == 0
        || left.saturating_add(side) > 16 * tile
        || top.saturating_add(side) > 16 * tile
    {
        return Err(Error::Terrain);
    }
    let mut samples = vec![T::default(); side * side];
    for y in top / tile..=(top + side - 1) / tile {
        for x in left / tile..=(left + side - 1) / tile {
            let data = decode(grid[y][x])?;
            if data.len() != tile * tile {
                return Err(Error::Terrain);
            }
            let start = left.max(tile * x);
            let width = (left + side).min(tile * x + tile) - start;
            for row in top.max(tile * y)..(top + side).min(tile * y + tile) {
                let src = (row % tile) * tile + start % tile;
                let dst = (row - top) * side + start - left;
                samples[dst..dst + width].copy_from_slice(&data[src..src + width]);
            }
        }
    }
    Ok(samples)
}

#[cfg(feature = "native-render")]
pub(crate) fn stock_tile(map: &Package, id: ResourceId, len: u32) -> Result<Vec<u8>, Error> {
    let mut entries = map.entries().iter().filter(|e| e.id == id);
    let tile = entries.next().ok_or(Error::Terrain)?;
    if entries.next().is_some() || tile.decompressed_size != len || tile.stored_len() > 4 << 20 {
        return Err(Error::Terrain);
    }
    Ok(map.read(tile)?)
}

/// Sparse height samples for regional road structures outside the city mesh.
/// Load just the F0 tiles touched by pier stacks and terrain-following parts.
#[cfg(feature = "native-render")]
pub(crate) struct RegionalGround<'a> {
    pub map: &'a Package,
    pub group: u32,
    pub center: [i32; 2],
    tiles: std::cell::RefCell<std::collections::BTreeMap<u32, Terrain>>,
}
#[cfg(feature = "native-render")]
impl<'a> RegionalGround<'a> {
    pub fn new(map: &'a Package, group: u32, center: [i32; 2]) -> Self {
        Self {
            map,
            group,
            center,
            tiles: Default::default(),
        }
    }
    pub fn height(&self, x: f32, y: f32) -> Result<f32, &'static str> {
        let axis = |v: f32, k: usize| (v + self.center[k] as f32) / 8. + 2048.;
        let (x, y) = (axis(x, 0), axis(y, 1));
        if !(0.0..4095.).contains(&x) || !(0.0..4095.).contains(&y) {
            return Err("road outside regional F0");
        }
        let mut tiles = self.tiles.borrow_mut();
        let mut sample = |i: usize, j: usize| -> Result<f32, &'static str> {
            let instance = crate::properties::region_map::SHARED_TILE_GRID[j / 256][i / 256];
            let id = ResourceId {
                type_id: 0x03e421f0,
                group: self.group,
                instance,
            };
            if let std::collections::btree_map::Entry::Vacant(slot) = tiles.entry(instance) {
                let raw =
                    stock_tile(self.map, id, 0x20014).map_err(|_| "missing regional road tile")?;
                slot.insert(Terrain::decode_side(&raw, 256).map_err(|_| "bad regional road tile")?);
            }
            Ok(tiles[&instance].vertex(i % 256, j % 256).unwrap()[2])
        };
        let (i, j) = (x as usize, y as usize);
        let mut row = |j| -> Result<f32, &'static str> {
            Ok(sample(i, j)? * (1. - x.fract()) + sample(i + 1, j)? * x.fract())
        };
        Ok(row(j)? * (1. - y.fract()) + row(j + 1)? * y.fract())
    }
}
impl Terrain {
    fn decode(bytes: &[u8]) -> Result<Self, Error> {
        Self::decode_side(bytes, 1024)
    }
    #[cfg(any(feature = "save-visualization", feature = "native-render"))]
    pub(crate) fn for_grid(city: &City, package: &Package, cells: usize) -> Result<Self, Error> {
        if cells == 512 {
            return city.terrain_8k(package);
        }
        if !matches!(cells, 128 | 256) {
            return Err(Error::Terrain);
        }
        let id = ResourceId {
            type_id: 0x03e421f0,
            group: city.header.environment,
            instance: 0x8238c400,
        };
        let mut list = package.entries().iter().filter(|e| e.id == id);
        let item = list.next().ok_or(Error::Terrain)?;
        let side = cells * 2;
        if list.next().is_some()
            || item.decompressed_size as usize != 20 + side * side * 2
            || item.stored_len() > 4 << 20
        {
            return Err(Error::Terrain);
        }
        Self::decode_side(&package.read(item)?, side)
    }
    pub(crate) fn side(&self) -> usize {
        self.side
    }
    /// Keep the exact city F0 in the middle of the regional terrain.
    #[cfg(feature = "native-render")]
    pub(crate) fn with_surroundings(
        self,
        map: &Package,
        region: u32,
        center_m: [i32; 2],
    ) -> Result<Self, Error> {
        use crate::properties::region_map::SHARED_TILE_GRID;
        let side = STOCK_GROUND_SIDE;
        if self.side != 256
            || center_m
                .iter()
                .any(|v| v % 8 != 0 || v.unsigned_abs() > 13296)
        {
            return Err(Error::Terrain);
        }
        let origin = center_m.map(|v| (2048 + v / 8) as usize - side / 2);
        let mut samples = tile_window(&SHARED_TILE_GRID, 256, origin, side, |instance| {
            let id = ResourceId {
                type_id: 0x03e421f0,
                group: region,
                instance,
            };
            Ok(Self::decode_side(&stock_tile(map, id, 0x20014)?, 256)?.samples)
        })?;
        let inset = (side - self.side) / 2;
        for (y, row) in self.samples.chunks_exact(self.side).enumerate() {
            let dst = (inset + y) * side + inset;
            samples[dst..dst + self.side].copy_from_slice(row);
        }
        Ok(Self { side, samples })
    }
    fn decode_side(bytes: &[u8], side: usize) -> Result<Self, Error> {
        let header: [u32; 5] = [0, side as u32, side as u32, 7, (side * side * 2) as u32];
        if bytes.len() != 20 + side * side * 2
            || !bytes[..20]
                .iter()
                .copied()
                .eq(header.into_iter().flat_map(u32::to_be_bytes))
        {
            return Err(Error::Terrain);
        }
        Ok(Self {
            side,
            samples: bytes[20..]
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect(),
        })
    }
    /// Native Z-up, 8 m per sample. See sc-map/native_height.rs.
    pub fn vertex(&self, x: usize, y: usize) -> Option<[f32; 3]> {
        if x >= self.side || y >= self.side {
            return None;
        }
        let z = f32::from(self.samples[y * self.side + x]) / 65535. * 2048. - 1024.;
        let half = self.side as f32 * 4.;
        Some([x as f32 * 8. - half, y as f32 * 8. - half, z])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "native-render")]
    #[test]
    fn regional_window_reads_only_intersections_and_preserves_axes() {
        let grid = std::array::from_fn(|y| std::array::from_fn(|x| (16 * y + x) as u32));
        let mut visited = vec![];
        let out = tile_window(&grid, 2, [3, 1], 3, |id| {
            visited.push(id);
            Ok(vec![id; 4])
        })
        .unwrap();
        assert_eq!(visited, [1, 2, 17, 18]);
        assert_eq!(out, [1, 2, 2, 17, 18, 18, 17, 18, 18]);
        assert!(tile_window(&grid, 2, [31, 0], 2, |_| Ok(vec![0; 4])).is_err());
        assert!(tile_window(&grid, 2, [0, 0], 2, |_| Ok(vec![0; 3])).is_err());
    }
    #[cfg(feature = "native-render")]
    #[test]
    #[ignore = "requires OPENSCP_STOCK_TERRAIN pointing to SimCity_RegionTerrain0.package"]
    fn regional_road_height_matches_full_map_across_four_tiles() {
        let map = Package::open(std::env::var_os("OPENSCP_STOCK_TERRAIN").unwrap()).unwrap();
        let group = 0xb12de348;
        let full = crate::properties::region_3d::assembled_height(&map, group).unwrap();
        let ground = RegionalGround::new(&map, group, [-1008, -4368]);
        let z = |i: usize, j: usize| full[j * 4096 + i] as f32 / 65535. * 2048. - 1024.;
        let expected = (z(2047, 2047) + z(2048, 2047) + z(2047, 2048) + z(2048, 2048)) / 4.;
        assert!((ground.height(1004., 4364.).unwrap() - expected).abs() < 0.0002);
        assert_eq!(ground.tiles.borrow().len(), 4);
        assert!(ground.height(f32::NAN, 100.).is_err());
        assert!(ground.height(32768., 100.).is_err());
    }
    #[cfg(feature = "native-render")]
    #[test]
    #[ignore = "requires OPENSCP_STOCK_TERRAIN pointing to SimCity_RegionTerrain0.package"]
    fn stock_tiles_keep_local_f0_and_match_region_outside() {
        let map = Package::open(std::env::var_os("OPENSCP_STOCK_TERRAIN").unwrap()).unwrap();
        let group = 0xb12de348;
        let full = crate::properties::region_3d::assembled_height(&map, group).unwrap();
        let id = ResourceId {
            type_id: 0x03e421f0,
            group: 0xf9130a08,
            instance: 0x8238c400,
        };
        let raw = map.read(map.entry(id).unwrap()).unwrap();
        let local = Terrain::decode_side(&raw, 256).unwrap();
        let center = [-3584, -2736];
        let terrain = local.with_surroundings(&map, group, center).unwrap();
        let n = terrain.side();
        let inset = (n - 256) / 2;
        let [left, top] = center.map(|m| (2048 + m / 8) as usize - n / 2);
        for (i, &height) in terrain.samples.iter().enumerate() {
            let (x, y) = (i % n, i / n);
            let inside = inset..inset + 256;
            if inside.contains(&x) && inside.contains(&y) {
                let j = 20 + 2 * ((y - inset) * 256 + x - inset);
                assert_eq!(height, u16::from_le_bytes([raw[j], raw[j + 1]]));
            } else {
                assert_eq!(height, full[(top + y) * 4096 + left + x]);
            }
        }
    }

    #[test]
    fn f0_header_is_big_endian_and_samples_little_endian() {
        let mut b = vec![0; 0x200014];
        for (chunk, value) in b[..20]
            .chunks_exact_mut(4)
            .zip([0u32, 1024, 1024, 7, 0x200000])
        {
            chunk.copy_from_slice(&value.to_be_bytes());
        }
        b[20..22].copy_from_slice(&0x1000u16.to_le_bytes());
        b[0x200012..].fill(255);
        let t = Terrain::decode(&b).unwrap();
        assert!((t.vertex(0, 0).unwrap()[2] + 896.).abs() < 0.01);
        assert_eq!(t.vertex(1023, 1023), Some([4088., 4088., 1024.]));
        assert!(t.vertex(1024, 0).is_none());
        b[7] = 1;
        assert!(Terrain::decode(&b).is_err());
        assert!(Terrain::decode(&b[..19]).is_err());
    }
}
