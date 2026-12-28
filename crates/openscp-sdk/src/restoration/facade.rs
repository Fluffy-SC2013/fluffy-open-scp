//! Daytime building4 inputs. Unsupported surfaces keep their geometry.
use super::{Catalog, City, HashMap, Overview, Package, Packages, ResourceId, visual};
use crate::rw4::{
    ComponentValue, DeclarationUsage, DecodedVertex, RasterImage, Rw4File, SectionType,
};

pub enum Pixels {
    Params(Vec<[f32; 4]>),
    Rgba(Vec<u8>),
}
pub struct Texture {
    pub id: ResourceId,
    pub package_index: usize,
    pub width: usize,
    pub height: usize,
    pub pixels: Pixels,
}
pub struct Surface {
    pub first_index: usize,
    pub index_count: usize,
    /// Optional linear RGB tangent-space normal atlas (slot 2).
    pub normal_map: Option<usize>,
    /// Slot 3 linear window mask and slot 5 sRGB rooms with linear emission alpha.
    pub interiors: Option<[usize; 2]>,
    /// Atlas indices for parameter, tint and palette maps, or geometry only.
    pub maps: Option<[usize; 3]>,
}
#[derive(Default)]
pub struct Model {
    /// Parallel to Batch::vertices. Base UV, facade UV and interpolated
    /// zero-based material column (round to nearest in the fragment shader).
    pub attributes: Vec<[f32; 5]>,
    /// D3DCOLOR blue, parallel to attributes when interiors are requested.
    pub seeds: Vec<u8>,
    /// Local normal and tangent pairs, parallel to attributes when requested.
    pub frames: Vec<[[f32; 3]; 2]>,
    pub surfaces: Vec<Surface>,
}
#[derive(Default)]
pub struct Atlas {
    pub models: HashMap<ResourceId, Model>,
    pub textures: Vec<Texture>,
    rooms_enabled: bool,
    room_bytes: usize,
    frames_enabled: bool,
    normal_bytes: usize,
    cache: HashMap<(ResourceId, u8), Option<usize>>,
    remaining: usize,
}

/// Same geometry as restoration::inspection. Byte budget covers decoded top
/// mips and parameter tables shared across all batches, excluding vertex data.
pub fn inspection(
    city: &City,
    map: &Package,
    list: &[Package],
    budget: u32,
    texture_bytes: usize,
) -> Result<(Overview, Atlas), visual::city::Error> {
    inspection_with_normals(city, map, list, budget, texture_bytes, 0)
}
/// Reserve an independent budget for slot 2. Zero preserves color-only decoding.
pub fn inspection_with_normals(
    city: &City,
    map: &Package,
    list: &[Package],
    budget: u32,
    texture_bytes: usize,
    normal_bytes: usize,
) -> Result<(Overview, Atlas), visual::city::Error> {
    inspection_with_interiors(city, map, list, budget, texture_bytes, normal_bytes, 0)
}
/// Separate budget for window masks and room atlases. Missing pairs preserve
/// the facade. Room light and power state are controlled by the renderer.
pub fn inspection_with_interiors(
    city: &City,
    map: &Package,
    list: &[Package],
    budget: u32,
    texture_bytes: usize,
    normal_bytes: usize,
    room_bytes: usize,
) -> Result<(Overview, Atlas), visual::city::Error> {
    let mut atlas = Atlas {
        rooms_enabled: room_bytes != 0,
        room_bytes,
        normal_bytes,
        frames_enabled: normal_bytes != 0,
        remaining: texture_bytes,
        ..Default::default()
    };
    let view = super::build(city, map, list, budget, true, Some(&mut atlas))?;
    Ok((view, atlas))
}
fn attribute(v: &DecodedVertex) -> Option<[f32; 5]> {
    let [u, v0, s, t] = v.components.iter().find_map(|(e, c)| match c {
        ComponentValue::Float4(a)
            if e.usage == DeclarationUsage::TexCoord
                && e.index == 0
                && a.iter().all(|v| v.is_finite()) =>
        {
            Some(*a)
        }
        _ => None,
    })?;
    Some([u, v0, s, t, v.d3d_color_g()? as f32])
}
fn size(w: usize, h: usize, params: bool, remaining: usize) -> Option<usize> {
    if w == 0 || h == 0 || w > 4096 || h > 4096 || params && (h != 4 || w > 256) {
        return None;
    }
    let n = w * h * if params { 16 } else { 4 };
    (n <= remaining).then_some(n)
}
/// Read a stock 2 km snapshot with its exact, possibly compressed, city F0.
/// Keep the authored 8 km entry point strict and reuse the decoded height field.
#[cfg(feature = "native-render")]
pub fn inspection_stock(
    city: &City,
    map: &Package,
    region: u32,
    center_m: [i32; 2],
    sources: &[Package],
    geometry_budget: u32,
    texture_bytes: [usize; 3],
) -> Result<(Overview, Atlas), visual::city::Error> {
    let terrain = visual::city::Terrain::for_grid(city, map, 128)?
        .with_surroundings(map, region, center_m)?;
    let mut atlas = Atlas::with_budgets(texture_bytes);
    let mut view = super::build_models(city, sources, geometry_budget, true, Some(&mut atlas))?;
    view.full_ground(&terrain)?;
    Ok((view, atlas))
}

impl Atlas {
    #[cfg(any(feature = "save-visualization", feature = "native-render"))]
    pub(crate) fn with_budgets([color, normals, rooms]: [usize; 3]) -> Self {
        Self {
            rooms_enabled: rooms != 0,
            room_bytes: rooms,
            normal_bytes: normals,
            frames_enabled: normals != 0,
            remaining: color,
            ..Default::default()
        }
    }
    fn load(&mut self, host: &Packages, id: ResourceId, slot: u8) -> Option<usize> {
        let params = slot == 0;
        let remaining = if matches!(slot, 3 | 5) {
            &mut self.room_bytes
        } else if slot == 2 {
            &mut self.normal_bytes
        } else {
            &mut self.remaining
        };
        let raw = host.read(&host.source(id)?).ok()?;
        let (width, height, pixels, n) = if id.type_id == visual::RASTER {
            if params {
                return None;
            }
            let r = RasterImage::parse(&raw).ok()?;
            let (w, h) = (r.width as usize, r.height as usize);
            let n = size(w, h, false, *remaining)?;
            (w, h, Pixels::Rgba(r.decode_top_mip_rgba().ok()?), n)
        } else {
            let f = Rw4File::parse(&raw).ok()?;
            let mut sections = f.sections_of_type(SectionType::TEXTURE);
            let section = sections.next()?.number;
            if sections.next().is_some() {
                return None;
            }
            let t = f.decode_texture(&raw, section).ok()?;
            let (w, h) = (t.width as usize, t.height as usize);
            let n = size(w, h, params, *remaining)?;
            let pixels = if params {
                let values = t.decode_palette_f32().ok()?;
                if !values.iter().flatten().all(|x| x.is_finite()) {
                    return None;
                }
                Pixels::Params(values)
            } else {
                Pixels::Rgba(t.decode_top_mip_rgba().ok()?)
            };
            (w, h, pixels, n)
        };
        *remaining -= n;
        self.textures.push(Texture {
            id,
            package_index: host.index[&id],
            width,
            height,
            pixels,
        });
        Some(self.textures.len() - 1)
    }
    fn texture(&mut self, host: &Packages, instance: u32, slot: u8) -> Option<usize> {
        let mut ids = [visual::RW4, visual::RASTER]
            .into_iter()
            .map(|type_id| ResourceId {
                type_id,
                group: 0,
                instance,
            })
            .filter(|id| host.index.contains_key(id));
        let id = ids.next()?;
        if ids.next().is_some() {
            return None;
        }

        let key = (id, slot);
        let ix = if let Some(hit) = self.cache.get(&key) {
            (*hit)?
        } else {
            let hit = self.load(host, id, slot);
            self.cache.insert(key, hit);
            hit?
        };

        Some(ix)
    }
    fn resolve(
        &mut self,
        host: &Packages,
        material: &visual::Material,
        max_column: usize,
    ) -> Option<[usize; 3]> {
        let visual::Material::Known {
            shader: 0x259e950f,
            slots,
        } = material
        else {
            return None;
        };
        let mut keys = [None; 6];
        for s in slots {
            if keys.get_mut(s.slot as usize)?.replace(s.instance).is_some() {
                return None;
            }
        }
        if keys.contains(&None) {
            return None;
        }
        let mut maps = [0; 3];
        for (i, slot) in [0, 1, 4].into_iter().enumerate() {
            let instance = keys[slot]?;
            let ix = self.texture(host, instance, slot as u8)?;
            if slot == 0 && max_column >= self.textures[ix].width {
                return None;
            }
            maps[i] = ix;
        }
        Some(maps)
    }
    pub(super) fn add(&mut self, host: &Packages, scene: &visual::Scene) {
        let mut model = Model::default();
        let mut first_index = 0;
        for (entry, mesh) in scene.manifest.iter().zip(&scene.meshes) {
            let mut frame_valid = self.frames_enabled;
            let mut valid = true;
            let mut max_column = 0;
            for v in &mesh.vertices {
                if self.rooms_enabled {
                    model.seeds.push(
                        v.components
                            .iter()
                            .find_map(|(_, c)| match c {
                                ComponentValue::D3DColor { b, .. } => Some(*b),
                                _ => None,
                            })
                            .unwrap_or_default(),
                    );
                }
                if self.frames_enabled {
                    let frame = v
                        .normal()
                        .zip(v.tangent())
                        .map(|(n, t)| [n, t])
                        .filter(|f| f.iter().flatten().all(|x| x.is_finite()));
                    frame_valid &= frame.is_some();
                    model.frames.push(frame.unwrap_or_default());
                }
                let a = attribute(v).unwrap_or_else(|| {
                    valid = false;
                    [0.; 5]
                });
                max_column = max_column.max(a[4] as usize);
                model.attributes.push(a);
            }
            let maps = if valid {
                self.resolve(host, &entry.data, max_column)
            } else {
                None
            };
            let normal_map = match &entry.data {
                visual::Material::Known { slots, .. } if frame_valid && maps.is_some() => slots
                    .iter()
                    .find(|s| s.slot == 2)
                    .and_then(|s| self.texture(host, s.instance, 2)),
                _ => None,
            };
            let interiors = match &entry.data {
                visual::Material::Known { slots, .. } if self.rooms_enabled && maps.is_some() => {
                    let mut lookup = |slot| {
                        self.texture(host, slots.iter().find(|s| s.slot == slot)?.instance, slot)
                    };
                    lookup(3).and_then(|mask| Some([mask, lookup(5)?]))
                }
                _ => None,
            };
            let index_count = mesh.triangles.len() * 3;
            model.surfaces.push(Surface {
                interiors,
                normal_map,
                first_index,
                index_count,
                maps,
            });
            first_index += index_count;
        }
        self.models.insert(scene.model.id, model);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn top_mips_and_four_row_controls_are_bounded() {
        assert_eq!(size(512, 16, false, 32768), Some(32768));
        assert_eq!(size(512, 16, false, 32767), None);
        assert_eq!(size(2, 4, true, 128), Some(128));
        assert_eq!(size(2, 3, true, 128), None);
        assert_eq!(size(usize::MAX, 1, false, usize::MAX), None);
    }
}
