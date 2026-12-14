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
impl Terrain {
    fn decode(bytes: &[u8]) -> Result<Self, Error> {
        Self::decode_side(bytes, 1024)
    }
    #[cfg(feature = "save-visualization")]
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
