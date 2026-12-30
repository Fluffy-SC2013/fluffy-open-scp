//! Native RW4 inputs. Keep the same cross-package lookup, slot ordering and
//! facade projection as the GLB path, without creating a GLB or encoding PNGs.
use super::{
    AppState, Arc, HashMap, Package, PackageManager, RASTER_IMAGE_TYPE, RW4_MODEL_TYPE, facade_uv4,
    find_resource_across_packages_named, mesh_uv_kind, resolve_slot_texture,
};
use image::RgbaImage;

pub enum Paint {
    Diffuse(Arc<RgbaImage>),
    Vehicle(Arc<Vehicle>),
    Facade(Facade),
}

// Shader-def (the material's 0x2D record), shared across the parked vehicle
// tiers. An RGBA alpha channel alone does not identify a vehicle or its glass.
const VEHICLE_SHADER: u32 = 0x3886_9BDA;

pub struct Vehicle {
    pub diffuse: Arc<RgbaImage>,
    pub normal: Option<Arc<RgbaImage>>,
    pub specular: Option<Arc<RgbaImage>>,
    pub control: Option<Arc<RgbaImage>>,
    pub cabin: Option<Arc<RgbaImage>>,
    pub palette: Option<Arc<RgbaImage>>,
}

impl Vehicle {
    pub fn auxiliary_bytes(&self) -> usize {
        [
            &self.normal,
            &self.specular,
            &self.control,
            &self.cabin,
            &self.palette,
        ]
        .into_iter()
        .flatten()
        .map(|t| t.len())
        .sum()
    }
}

pub struct Facade {
    pub maps: Arc<Maps>,
    /// Projected FLOAT4, material column + 0.5, interior seed, TANGENT0.
    pub vertices: Vec<[f32; 9]>,
}

#[derive(Clone)]
pub struct Maps {
    pub params: Vec<[f32; 4]>,
    pub columns: u32,
    pub tint: Arc<RgbaImage>,
    pub normal: Option<Arc<RgbaImage>>,
    pub shader: Option<Arc<RgbaImage>>,
    pub palette: Arc<RgbaImage>,
    pub interior: Option<Arc<RgbaImage>>,
}

#[derive(Clone)]
enum Material {
    Diffuse(Arc<RgbaImage>),
    Vehicle(Arc<Vehicle>),
    Facade(Arc<Maps>),
}

/// Scoped to a single model: section numbers and the local package's priority
/// can differ between successive documents. Cache identical references once.
#[derive(Default)]
pub struct Resolver {
    sections: HashMap<u32, Option<Material>>,
    textures: HashMap<u32, Option<Arc<RgbaImage>>>,
    embedded: Option<Arc<RgbaImage>>,
    companion: std::sync::OnceLock<Option<Package>>,
    bytes: usize,
}

impl Resolver {
    pub fn texture_bytes(&self) -> usize {
        self.bytes
    }

    pub fn resolve(
        &mut self,
        state: Option<&AppState>,
        package: &Package,
        file: &rw4::Rw4File,
        data: &[u8],
        section: u32,
        mesh: &rw4::DecodedMesh,
    ) -> Option<Paint> {
        if !self.sections.contains_key(&section) {
            let local;
            let manager = if let Some(state) = state {
                state.packages.as_ref()
            } else {
                local = PackageManager::new();
                &local
            };
            let material = self.material(package, manager, file, data, section);
            self.sections.insert(section, material);
        }
        match self.sections.get(&section)?.as_ref()? {
            Material::Diffuse(image) => Some(Paint::Diffuse(image.clone())),
            Material::Vehicle(maps) => Some(Paint::Vehicle(maps.clone())),
            Material::Facade(maps) => {
                if mesh_uv_kind(mesh) != 2 {
                    return None;
                }
                // Same attributes as sc-exporter::gltf::export_glb_with_colors
                // TEXCOORD_1, TEXCOORD_2 and TEXCOORD_3. Expand in draw order.
                // sc-exporter emits a tangent stream only when every vertex
                // provides it. Zero denotes the derivative fallback in WGSL.
                let has_tangents = mesh
                    .vertices
                    .iter()
                    .all(|v| v.tangent().is_some_and(|t| t.iter().all(|c| c.is_finite())));
                let projected = mesh
                    .vertices
                    .iter()
                    .map(|v| {
                        let uv = facade_uv4(v)?;
                        if !uv.iter().all(|x| x.is_finite()) {
                            return None;
                        }
                        let column = f32::from(v.d3d_color_g().unwrap_or_default());
                        let seed = v
                            .components
                            .iter()
                            .find_map(|(_, value)| match value {
                                rw4::ComponentValue::D3DColor { b, .. } => {
                                    Some(f32::from(*b) / 255.0)
                                }
                                _ => None,
                            })
                            .unwrap_or_default();
                        let [x, y, z] = if has_tangents {
                            let t = v.tangent()?;
                            let len = t.iter().map(|a| a * a).sum::<f32>().sqrt();
                            if len > 1e-6 {
                                t.map(|a| a / len)
                            } else {
                                [1., 0., 0.]
                            }
                        } else {
                            [0.; 3]
                        };
                        Some([uv[0], uv[1], uv[2], uv[3], column + 0.5, seed, x, y, z])
                    })
                    .collect::<Option<Vec<_>>>()?;
                let vertices = mesh
                    .triangles
                    .iter()
                    .flatten()
                    .map(|&i| projected.get(i as usize).copied())
                    .collect::<Option<Vec<_>>>()?;
                Some(Paint::Facade(Facade {
                    maps: maps.clone(),
                    vertices,
                }))
            }
        }
    }

    fn material(
        &mut self,
        package: &Package,
        manager: &PackageManager,
        file: &rw4::Rw4File,
        data: &[u8],
        section: u32,
    ) -> Option<Material> {
        let mut slots = [None; 6];
        let mut vehicle = false;
        if let rw4::MaterialSection::Decoded(decoded) = file.decode_material(data, section).ok()? {
            vehicle = decoded
                .texture_refs
                .first()
                .is_some_and(|r| r.texture_instance == VEHICLE_SHADER);
            for slot in decoded.texture_slots() {
                if let Some(value) = slots.get_mut(usize::from(slot.slot_byte())) {
                    value.get_or_insert(slot.texture_instance);
                }
            }
        }
        // Some props carry embedded textures and no references. Never let a
        // vehicle's embedded placeholder override a non-empty slot list.
        if slots.iter().all(Option::is_none) {
            if self.embedded.is_none() {
                let image = file
                    .sections_of_type(rw4::SectionType::TEXTURE)
                    .find_map(|sec| {
                        let tex = file.decode_texture(data, sec.number).ok()?;
                        RgbaImage::from_raw(
                            tex.width.into(),
                            tex.height.into(),
                            tex.decode_top_mip_rgba().ok()?,
                        )
                    })?;
                self.bytes += image.len();
                self.embedded = Some(Arc::new(image));
            }
            return Some(Material::Diffuse(self.embedded.clone()?));
        }
        let slot = |index: usize| slots[index].filter(|i| *i != 0);
        // The native package browser closes the previous tab on open. A model
        // in Game may nevertheless reference the sibling Graphics package.
        // Resolve lazily without registering or replacing any user tab.
        let find = |instance, types: &[u32]| {
            find_resource_across_packages_named(package, manager, instance, types).or_else(|| {
                let companion = self
                    .companion
                    .get_or_init(|| {
                        let name = package.path().file_name()?.to_str()?;
                        let other = if name.eq_ignore_ascii_case("SimCity_Game.package") {
                            "SimCity_Graphics.package"
                        } else if name.eq_ignore_ascii_case("SimCity_Graphics.package") {
                            "SimCity_Game.package"
                        } else {
                            return None;
                        };
                        Package::open(package.path().with_file_name(other)).ok()
                    })
                    .as_ref()?;
                find_resource_across_packages_named(companion, manager, instance, types)
            })
        };
        let mut pixels = |index| {
            let instance = slot(index)?;
            self.textures
                .entry(instance)
                .or_insert_with(|| {
                    let (bytes, ty, name) = find(instance, &[RASTER_IMAGE_TYPE, RW4_MODEL_TYPE])?;
                    let (rgba, w, h, _) = resolve_slot_texture(&bytes, ty, instance, &name)?;
                    let image = RgbaImage::from_raw(w, h, rgba)?;
                    if w == 0 || h == 0 || w > 8192 || h > 8192 {
                        return None;
                    }
                    self.bytes += image.len();
                    Some(Arc::new(image))
                })
                .clone()
        };

        // These channels have different meanings from building4. Keep them in
        // their own material, including when inspecting a standalone RW4.
        if vehicle {
            return Some(Material::Vehicle(Arc::new(Vehicle {
                diffuse: pixels(0)?,
                normal: pixels(1),
                specular: pixels(2),
                control: pixels(3),
                cabin: pixels(4),
                palette: pixels(5),
            })));
        }
        // Slot zero is a float table on building4, colored diffuse on vehicles.
        let Some((params, columns)) = slot(0).and_then(|instance| {
            let (bytes, _, _) = find(instance, &[RW4_MODEL_TYPE])?;
            let tex_file = rw4::Rw4File::parse(&bytes).ok()?;
            let number = tex_file
                .sections_of_type(rw4::SectionType::TEXTURE)
                .next()?
                .number;
            let tex = tex_file.decode_texture(&bytes, number).ok()?;
            Some((tex.decode_palette_f32().ok()?, u32::from(tex.width)))
        }) else {
            return pixels(0).or_else(|| pixels(1)).map(Material::Diffuse);
        };
        if !(1..=8192).contains(&columns)
            || params.len() != columns as usize * 4
            || !params.iter().flatten().all(|v| v.is_finite())
        {
            return None;
        }
        let maps = Maps {
            params,
            columns,
            tint: pixels(1)?,
            palette: pixels(4)?,
            normal: pixels(2),
            shader: pixels(3),
            interior: pixels(5),
        };
        self.bytes += maps.params.len() * 16;
        Some(Material::Facade(Arc::new(maps)))
    }
}
