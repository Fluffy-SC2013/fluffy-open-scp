//! Static snapshot of cGraphicsUnitInteriors and cGraphicsUnitVandalism.
//! No elapsed time or beat stream in an EGB. Evaluate the settled target.
use super::{DecalState, Overview, lots::Sources};
use crate::{
    package::Package,
    properties::{PropertyFile, Value, region_state::visit_unit_resources},
};
use std::collections::HashMap;

pub(super) fn value(f: &PropertyFile, h: u32) -> Option<&Value> {
    let p = f.get(h)?;
    p.scalar().or_else(|| p.array()?.first())
}
pub(super) fn number(f: &PropertyFile, h: u32) -> Option<f32> {
    let n = match value(f, h)? {
        Value::Float(v) => *v,
        Value::Int32(v) => *v as f32,
        Value::UInt32(v) => *v as f32,
        _ => return None,
    };
    n.is_finite().then_some(n)
}
#[derive(Default, Clone, Copy)]
struct Unit {
    flags: u64,
    workers: Option<u32>,
    residents: Option<u32>,
    vandalism: Option<u32>,
}
#[derive(Default)]
pub struct SavedBuildings {
    pub wind: [f32; 2],
    pub(super) active: std::collections::HashSet<u64>,
    pub(super) bins: HashMap<u64, HashMap<u32, i32>>,
    pub(super) ao: HashMap<u64, ([f32; 3], [f32; 3])>,
    /// None follows the shipped AO-only materials. Some explicitly opts into
    /// the unused writeBounceLight variant with linear tintParams RGB.
    pub bounce_tint: Option<[f32; 3]>,
    pub(super) reflection: Option<super::biome::Reflection>,
    pub(super) glass_mask: bool,
    pub(super) profile: super::sunlight::FilmProfile,
    pub(super) decals: HashMap<u64, DecalState>,
    pub(super) lights: HashMap<u64, [f32; 2]>,
    /// Normalized city air pollution, zero when unavailable.
    pub air_pollution: f32,
    pub occupancy: usize,
    pub active_driven: usize,
    pub unresolved: usize,
    pub vacant: usize,
    pub damaged: usize,
    pub suppressed: usize,
}
fn ratio(amount: Option<u32>, capacity: Option<f32>) -> Option<f32> {
    let c = capacity? as u32;
    (c > 0).then_some(amount?.min(c) as f32 / c as f32)
}
fn settled(flags: u64, occupancy: Option<f32>, driven: bool, all_lit: bool) -> [f32; 2] {
    let active = flags & 0x20000000 != 0;
    if flags & 0x8801 != 0 {
        return [0., 0.];
    }
    let mut p = if driven {
        if active { 0.85 } else { 0. }
    } else {
        occupancy.map_or(1., |r| 0.15 + r * 0.70000005)
    };
    if all_lit && active && p > 0. {
        p = 0.85;
    }
    [p, 1.]
}
impl SavedBuildings {
    /// Before attaching daylight, opt into the VulkanGlass HDR alpha contract.
    /// Only masked building4 windows in the lit color pass can write negative alpha.
    pub fn set_glass_mask(&mut self, enabled: bool) {
        self.glass_mask = enabled;
    }
    /// Profile texture, face width and mip count, if the source is available.
    pub fn reflection_cube(&self) -> Option<(u32, u32, u32)> {
        self.reflection.as_ref().map(|m| (m.id, m.side, m.levels))
    }
    pub fn read(bytes: &[u8], view: &Overview, packs: &[Package]) -> Result<Self, String> {
        Self::read_with_units(bytes, view, packs, &HashMap::new())
    }
    /// Use the saved Unit IID for capacity queries when a graphics link
    /// redirects to a different lot. Keys are the snapshot's Unit::key().
    pub fn read_with_units(
        bytes: &[u8],
        view: &Overview,
        packs: &[Package],
        unit_ids: &HashMap<u64, u32>,
    ) -> Result<Self, String> {
        let mut resources = HashMap::new();
        let mut units = HashMap::new();
        visit_unit_resources(bytes, 100000, 200000, |id, flags, bins| {
            resources.insert(
                (u64::from(id.uid) << 32) | u64::from(id.slot),
                bins.iter().copied().collect(),
            );
            let amount = |h| bins.iter().find(|v| v.0 == h).map(|v| v.1.max(0) as u32);
            units.insert(
                (u64::from(id.uid) << 32) | u64::from(id.slot),
                Unit {
                    flags,
                    workers: amount(0x5378d6f9),
                    residents: amount(0x0439ad84),
                    vandalism: amount(0xec74175e),
                },
            );
        })?;
        let src = Sources(packs);
        // All five shipped quality tiers share the same build settings.
        let quality = (0x40470100..=0x40470104)
            .rev()
            .find_map(|group| {
                let bytes = src.read(crate::ResourceId {
                    type_id: 0xb1b104,
                    group,
                    instance: 0x046170a6,
                })?;
                PropertyFile::parse(&bytes).ok()
            })
            .unwrap_or_default();
        let global: [f32; 3] = std::array::from_fn(|k| {
            number(&quality, 0xcaad8ca + k as u32).unwrap_or([0.1, 1., 64.][k])
        });
        let mut cache = HashMap::new();
        use crate::properties::region_state::wind::{read_wind_direction, read_wind_speed};
        let mut out = Self {
            wind: super::effects::wind(
                read_wind_direction(bytes).ok().flatten(),
                read_wind_speed(bytes).ok().flatten(),
            ),
            active: units
                .iter()
                .filter(|(_, u)| u.flags & 0x20008801 == 0x20000000)
                .map(|(&k, _)| k)
                .collect(),
            bins: resources,
            reflection: super::biome::Reflection::read(packs),
            profile: super::sunlight::FilmProfile::read(packs),
            ..Self::default()
        };
        for i in view.batches.iter().flat_map(|b| &b.instances) {
            let Some(u) = units.get(&i.key) else {
                return Err("snapshot unit identity mismatch".into());
            };
            let root = i.binding.root;
            let unit_id = unit_ids.get(&i.key).copied().unwrap_or(root.instance);
            let (workers, residents, damage, driven, all_lit, ao) =
                *cache.entry((root, unit_id)).or_insert_with(|| {
                    // Master scripts use the corresponding C000 unit group, while
                    // RCI appearance variants share their base Unit definition.
                    let preferred = if root.group & 0xffff == 0xc000 {
                        root.group.saturating_sub(0x10000)
                    } else {
                        0x40e0c000
                    };
                    let unit = [preferred, 0x40e0c000]
                        .into_iter()
                        .find_map(|group| {
                            src.document(crate::ResourceId {
                                group,
                                instance: unit_id,
                                ..root
                            })
                        })
                        .or_else(|| {
                            src.document(crate::ResourceId {
                                group: preferred,
                                ..root
                            })
                        })
                        .map(|d| d.properties)
                        .unwrap_or_default();
                    let gfx = src.document(root).map(|d| d.properties).unwrap_or_default();
                    let flag = |h| matches!(value(&gfx, h), Some(Value::Bool(true)));
                    // Retail 40E0C700 bundle columns 0A6FE749/4A map resource IDs to
                    // Unit capacities. Vandalism bundles also declare 5 in 07E0AD24.
                    (
                        number(&unit, 0xa7917c8),
                        number(&unit, 0xa7917cb),
                        number(&unit, 0xd07032d).unwrap_or(5.) as u32,
                        flag(0xf169c46),
                        flag(0xe0be186),
                        // cBuildVolumeData and cVolumeDecalManager, 859480 / 864735.
                        (
                            std::array::from_fn(|k| {
                                number(&gfx, 0xcaad8ca + k as u32).unwrap_or(global[k])
                            }),
                            std::array::from_fn(|k| {
                                number(&unit, 229075461 + k as u32)
                                    .or_else(|| number(&gfx, 229075461 + k as u32))
                                    .unwrap_or([1., 1., 2.][k])
                            }),
                        ),
                    )
                });
            if ao != ([0.1, 1., 64.], [1., 1., 2.]) {
                out.ao.insert(i.key, ao);
            }
            let fraction = if u.residents.is_some() {
                ratio(u.residents, residents)
            } else {
                ratio(u.workers, workers)
            };
            if driven {
                out.active_driven += 1;
            } else if fraction.is_some() {
                out.occupancy += 1;
            } else if u.residents.is_some() || u.workers.is_some() {
                out.unresolved += 1;
            }
            let unknown =
                !driven && fraction.is_none() && (u.residents.is_some() || u.workers.is_some());
            let light = settled(
                u.flags,
                if unknown { Some(0.5) } else { fraction },
                driven,
                all_lit,
            );
            out.suppressed += usize::from(light[1] == 0.);
            out.lights.insert(i.key, light);
            let vacant = u.flags & 0x400000 != 0;
            out.vacant += usize::from(vacant);
            out.damaged += usize::from(u.vandalism.unwrap_or(0) > 0);
            out.decals.insert(
                i.key,
                DecalState {
                    vacant,
                    vandalism: u.vandalism.map(|v| (v.min(damage), damage)),
                },
            );
        }
        Ok(out)
    }
    pub fn decal(&self, key: u64) -> DecalState {
        self.decals.get(&key).copied().unwrap_or_default()
    }
}
#[test]
fn settled_controls() {
    assert_eq!(ratio(Some(10), Some(4.)), Some(1.));
    assert_eq!(ratio(Some(2), Some(0.)), None);
    assert_eq!(settled(0x20000001, None, true, true), [0., 0.]);
    assert_eq!(settled(0x8000, Some(1.), false, false), [0., 0.]);
    assert_eq!(settled(0, None, true, false), [0., 1.]);
    assert_eq!(settled(0x20000000, Some(0.), false, true), [0.85, 1.]);
    assert_eq!(settled(0, Some(0.), false, false), [0.15, 1.]);
}

// Pollution map update, SimCity-dev-ida.c:756725 and 764566.
pub fn air_pollution(snapshot: &crate::save::Snapshot<'_>, packs: &[Package]) -> Option<f32> {
    let id = crate::ResourceId {
        type_id: 0xb1b104,
        group: 0x40e0c200,
        instance: 0x5f384bd7,
    };
    let map = snapshot.maps.iter().find(|m| m.id == id.instance)?;
    let bytes = Sources(packs).read(id)?;
    let props = PropertyFile::parse(&bytes).ok()?;
    let Value::Float(limit) = props.get(0x0cecd086)?.scalar()? else {
        return None;
    };
    normalized_air(map.values(), *limit)
}
fn normalized_air(values: impl Iterator<Item = i32>, limit: f32) -> Option<f32> {
    (limit.is_finite() && limit > 0.)
        .then(|| (values.map(i64::from).sum::<i64>() as f32 / limit).clamp(0., 1.))
}
#[test]
fn map_sum_and_sky_limits() {
    let air = |v: [i32; 2], cap| normalized_air(v.into_iter(), cap);
    assert_eq!(air([975330838, 0], 1e9), Some(975330838f32 / 1e9));
    assert_eq!(air([i32::MAX, 1], 1e9), Some(1.));
    assert_eq!(air([-10, 1], 1e9), Some(0.));
    assert_eq!(air([1, 0], 0.), None);
}
