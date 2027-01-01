use anyhow::{Result, anyhow, bail, ensure};
use glam::Vec3;
use image::{DynamicImage, ImageBuffer, ImageFormat};
use openscp_project::{MapProject, write_atomic};
use serde_json::{Value, json};
#[path = "scene_asset.rs"]
mod scene_asset;
#[path = "scene_authored.rs"]
mod scene_authored;
#[path = "scene_props.rs"]
pub(crate) mod scene_props;
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) const MAX_SCENE_UNITS: usize = 100_000;

/// A revision belongs to the document, not to the currently selected project.
/// Switching workbench tabs must never redirect an in-flight save.
pub struct SceneFile {
    path: PathBuf,
    revision: Arc<Vec<u8>>,
}
impl SceneFile {
    /// Synchronize only the exact file and snapshot edited in the workbench.
    /// Keep the viewport, unit transformations and undo history intact.
    pub(crate) fn rebase_behavior(
        &mut self,
        scene: &mut Value,
        before: &openscp_app::workflow::BehaviorSource,
        after: &openscp_app::workflow::BehaviorSource,
    ) -> bool {
        if self.path != before.path
            || self.path != after.path
            || self.revision != before.revision
            || openscp_app::workflow::merge_behavior(scene, &before.authored, &after.authored)
                .is_err()
        {
            return false;
        }
        self.revision = after.revision.clone();
        true
    }

    fn save(&mut self, value: &Value) -> Result<()> {
        let data = serde_json::to_vec_pretty(value)?;
        ensure!(data.len() <= 512 * 1024 * 1024, "input.size");
        let meta = fs::symlink_metadata(&self.path)?;
        ensure!(
            meta.is_file()
                && self.path.canonicalize()? == self.path
                && meta.len() == self.revision.len() as u64
                && fs::read(&self.path)? == *self.revision,
            "scene.changed"
        );
        write_atomic(&self.path, &data, true)?;
        self.revision = Arc::new(data);
        Ok(())
    }
}

pub enum Content {
    Height {
        data: Vec<u16>,
        project: Option<Box<MapProject>>,
        // Optional 2048² region ecology in the game's soil, forest, groundwater order.
        ground: Option<Vec<u8>>,
    },
    Texture(Vec<u8>),
    Scene {
        source: Option<SceneFile>,
        building: Option<Box<Model>>,
        props: Option<Box<scene_props::Props>>,
        floor: Option<Box<crate::scene_floor::Floor>>,
        /// Endpoint pairs index the filtered unit list, not the raw property rows.
        paths: Vec<[usize; 2]>,
        decals: Vec<crate::asset_surface::Decal>,
        json: Value,
        units: Vec<Unit>,
    },
    Mesh(Model),
}
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
}
pub struct Model {
    pub radius: f32,
    pub vertices: Vec<Vertex>,
    pub parts: Vec<Part>,
    pub colored: usize,
}
pub struct Part {
    pub range: std::ops::Range<u32>,
    pub texture: Option<Diffuse>,
    pub facade: Option<openscp_app::package_service::native_render::Facade>,
}
pub struct Diffuse {
    pub vehicle: Option<Arc<openscp_app::package_service::native_render::Vehicle>>,
    pub image: std::sync::Arc<image::RgbaImage>,
    pub uv: Vec<[f32; 2]>,
}
impl std::ops::Deref for Model {
    type Target = [Vertex];
    fn deref(&self) -> &Self::Target {
        &self.vertices
    }
}
pub struct Unit {
    pub basis: [f32; 9],
    pub index: usize,
    pub family: String,
    pub position: Vec3,
}
pub struct Document {
    pub name: String,
    pub size: [u32; 2],
    pub content: Content,
    pub extent: f32,
    pub sea: f32,
    pub limit: u16,
    pub scale: f32,
    pub lot_atlas: Option<Arc<crate::lot_preview::Atlas>>,
    pub lot: Option<Box<openscp_project::lot::Ground>>,
    pub raster_id: Option<dbpf::ResourceId>,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Open {
    Auto,
    Height,
    Texture,
}
pub struct Package {
    pub file: Arc<dbpf::Package>,
    pub name: String,
}
pub enum Loaded {
    Doc(Document),
    Package(Package),
}
pub(crate) fn open_project(root: &Path, fields: bool) -> Result<Document> {
    let (mut project, data) = MapProject::open(root).map_err(|e| anyhow!(e))?;
    if fields {
        project.load_fields(&data).map_err(|e| anyhow!(e))?;
    }
    Ok(map_document(root, project, data))
}
pub(crate) fn map_document(root: &Path, project: MapProject, data: Vec<u16>) -> Document {
    let n = project.side() as u32;
    Document {
        name: root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        size: [n, n],
        extent: project.meters() as f32,
        sea: project.water() as f32,
        limit: project.maximum(),
        lot_atlas: None,
        lot: None,
        raster_id: None,
        scale: project.raw_per_meter() as f32,
        content: Content::Height {
            data,
            project: Some(Box::new(project)),
            ground: None,
        },
    }
}
pub fn open(path: &Path, mode: Open) -> Result<Loaded> {
    open_with_game_data(path, mode, None)
}
pub fn open_with_game_data(path: &Path, mode: Open, game_data: Option<&Path>) -> Result<Loaded> {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    if path.is_dir() || name.eq_ignore_ascii_case("package.json") {
        let root = if path.is_dir() {
            path
        } else {
            path.parent().unwrap()
        };
        return open_project(root, true).map(Loaded::Doc);
    }
    if name.to_ascii_lowercase().ends_with(".package") {
        return Ok(Loaded::Package(Package {
            file: Arc::new(dbpf::Package::open(path)?),
            name,
        }));
    }
    ensure!(fs::metadata(path)?.len() <= 512 * 1024 * 1024, "input.size");
    let bytes = fs::read(path)?;
    let mut doc = Document::decode(name, &bytes, mode)?;
    if doc.name.eq_ignore_ascii_case("asset.lot.json")
        && let Content::Scene {
            source,
            json,
            building,
            props,
            units,
            ..
        } = &mut doc.content
        && fs::symlink_metadata(path)?.is_file()
        && path.with_file_name("package.json").is_file()
    {
        *source = Some(SceneFile {
            path: path.canonicalize()?,
            revision: Arc::new(bytes),
        });
        if let Some((model, extent)) =
            scene_authored::load(json, path.parent().unwrap(), doc.extent)
                .or_else(|| game_data.and_then(|dir| scene_asset::load(json, dir, doc.extent)))
        {
            *building = Some(model);
            doc.extent = extent;
        }
        if let Some(directory) = game_data {
            *props = scene_props::load(json, units, directory);
        }
    }
    Ok(Loaded::Doc(doc))
}
pub fn entry(file: &dbpf::Package, index: usize) -> Result<Document> {
    entry_with_state(file, index, None)
}
pub fn entry_with_state(
    file: &dbpf::Package,
    index: usize,
    state: Option<&openscp_app::activity::AppState>,
) -> Result<Document> {
    let row = file
        .entries()
        .get(index)
        .ok_or_else(|| anyhow!("entry.index"))?;
    ensure!(row.decompressed_size <= 512 * 1024 * 1024, "input.size");
    let mut doc = Document::decode_resource(
        row.id.to_string(),
        &file.read(row)?,
        Open::Auto,
        Some((file, state)),
        None,
    )?;
    if row.id.type_id == 0x2f4e681c {
        doc.raster_id = Some(row.id)
    }
    Ok(doc)
}
fn bounds(w: u32, h: u32) -> Result<()> {
    ensure!(
        (1..=8192).contains(&w) && (1..=8192).contains(&h),
        "input.size"
    );
    Ok(())
}
impl Document {
    pub fn has_models(&self) -> bool {
        matches!(
            self.content,
            Content::Mesh(_)
                | Content::Scene {
                    building: Some(_),
                    ..
                }
                | Content::Scene { props: Some(_), .. }
        )
    }

    pub fn decode(name: String, bytes: &[u8], mode: Open) -> Result<Self> {
        Self::decode_resource(name, bytes, mode, None, None)
    }
    pub(crate) fn decode_resource(
        name: String,
        bytes: &[u8],
        mode: Open,
        source: Option<(&dbpf::Package, Option<&openscp_app::activity::AppState>)>,
        scene_extent: Option<f32>,
    ) -> Result<Self> {
        if name.to_ascii_lowercase().ends_with(".json") {
            return Self::scene(name, serde_json::from_slice(bytes)?);
        }
        if let Ok(format) = image::guess_format(bytes) {
            let (w, h) =
                image::ImageReader::with_format(Cursor::new(bytes), format).into_dimensions()?;
            bounds(w, h)?;
            let im = image::load_from_memory_with_format(bytes, format)?;
            if mode == Open::Height
                || (mode == Open::Auto && matches!(im, DynamicImage::ImageLuma16(_)) && w == h)
            {
                ensure!(w == h && w >= 2, "map.terrain.invalidImageDimensions");
                let mut field = im.into_luma16();
                image::imageops::flip_vertical_in_place(&mut field);
                return Ok(Self::height(name, w, field.into_raw()));
            }
            return Self::texture(name, w, h, im.into_rgba8().into_raw());
        }
        if let Ok(file) = rw4::Rw4File::parse(bytes) {
            use openscp_app::package_service::native_render::{Paint, Resolver};
            use openscp_app::package_service::{MeshPaint, mesh_paint};
            let mut materials = Resolver::default();
            let mut vertices = Vec::new();
            let mut parts = Vec::new();
            let mut colored = 0;
            let bindings = file.decode_mesh_material_bindings(bytes);
            let mut texture_bytes = 0usize;
            for s in file.sections_of_type(rw4::SectionType::MESH) {
                let mesh = file.decode_mesh(bytes, s.number)?;
                if !mesh.is_exportable() {
                    continue;
                }
                ensure!(
                    vertices.len() + mesh.triangles.len() * 3 <= 6_000_000,
                    "input.size"
                );
                let start = vertices.len() as u32;
                let binding = bindings.iter().find(|b| b.mesh_section == s.number);
                let native = source.and_then(|(pkg, state)| {
                    materials.resolve(state, pkg, &file, bytes, binding?.material_section, &mesh)
                });
                let paint = source
                    .filter(|_| native.is_none())
                    .and_then(|(pkg, state)| {
                        mesh_paint(state, pkg, &file, bytes, binding?.material_section, &mesh)
                    });
                let mut colors = None;
                let fallback = match paint {
                    Some(MeshPaint::Palette(values)) => {
                        colors = Some(values);
                        colored += 1;
                        None
                    }
                    Some(MeshPaint::Diffuse(png)) => {
                        image::load_from_memory_with_format(&png, ImageFormat::Png)
                            .ok()
                            .map(|v| v.into_rgba8())
                    }
                    None if binding.is_none() || source.is_none() => file
                        .sections_of_type(rw4::SectionType::TEXTURE)
                        .next()
                        .and_then(|v| {
                            let tex = file.decode_texture(bytes, v.number).ok()?;
                            let (w, h) = (u32::from(tex.width), u32::from(tex.height));
                            bounds(w, h).ok()?;
                            image::RgbaImage::from_raw(w, h, tex.decode_top_mip_rgba().ok()?)
                        }),
                    None => None,
                };
                if let Some(img) = &fallback {
                    texture_bytes += img.len();
                }
                ensure!(
                    texture_bytes + materials.texture_bytes() <= 512 * 1024 * 1024,
                    "input.size"
                );
                let mut vehicle = None;
                let (image, facade) = match native {
                    Some(Paint::Vehicle(maps)) => {
                        let image = maps.diffuse.clone();
                        vehicle = Some(maps);
                        (Some(image), None)
                    }
                    Some(Paint::Facade(facade)) => {
                        colored += 1;
                        (None, Some(facade))
                    }
                    Some(Paint::Diffuse(image)) => (Some(image), None),
                    None => (fallback.map(std::sync::Arc::new), None),
                };
                let mut uv = Vec::new();
                if let Some(img) = &image {
                    bounds(img.width(), img.height())?;
                }
                for tri in mesh.triangles {
                    for i in tri {
                        let v = mesh
                            .vertices
                            .get(i as usize)
                            .ok_or_else(|| anyhow!("mesh.index"))?;
                        let pos = v.position().ok_or_else(|| anyhow!("mesh.position"))?;
                        ensure!(Vec3::from(pos).is_finite(), "mesh.position");
                        if image.is_some()
                            && let Some(coord) = v.uv().filter(|v| v.iter().all(|f| f.is_finite()))
                        {
                            uv.push(coord)
                        }
                        vertices.push(Vertex {
                            pos,
                            normal: v.normal().unwrap_or([0., 0., 1.]),
                            color: colors
                                .as_ref()
                                .and_then(|c| c.get(i as usize))
                                .copied()
                                .unwrap_or([0.52, 0.68, 0.72]),
                        });
                    }
                }
                let end = vertices.len() as u32;
                if start < end {
                    let texture = image
                        .filter(|_| uv.len() == (end - start) as usize)
                        .map(|image| Diffuse { image, vehicle, uv });
                    parts.push(Part {
                        range: start..end,
                        texture,
                        facade,
                    })
                }
            }
            if !vertices.is_empty() {
                let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
                for v in &vertices {
                    lo = lo.min(v.pos.into());
                    hi = hi.max(v.pos.into())
                }
                // Native Lots and their units share the authored Z-up origin.
                // As in executeModel, placement inverse belongs to the ground.
                let (origin, extent) = if let Some(scene) = scene_extent {
                    let radius = lo.abs().max(hi.abs()).max_element();
                    (Vec3::ZERO, scene.max(radius * 2.6))
                } else {
                    ((hi + lo) * 0.5, (hi - lo).max_element().max(0.01) * 1.45)
                };
                ensure!(extent.is_finite(), "mesh.position");
                // Compute the orbit bound in the decode pass. The UI never
                // walks high-detail vertices to fit or switch projections.
                let mut radius_squared = 0.0f32;
                for v in &mut vertices {
                    let p = (Vec3::from(v.pos) - origin) / extent;
                    radius_squared = radius_squared.max(p.length_squared());
                    v.pos = p.into()
                }
                return Ok(Self {
                    name,
                    size: [1, 1],
                    content: Content::Mesh(Model {
                        radius: radius_squared.sqrt(),
                        vertices,
                        parts,
                        colored,
                    }),
                    extent,
                    sea: 0.,
                    limit: 0,
                    lot_atlas: None,
                    lot: None,
                    raster_id: None,
                    scale: 1.,
                });
            }
            if let Some(s) = file.sections_of_type(rw4::SectionType::TEXTURE).next() {
                let tex = file.decode_texture(bytes, s.number)?;
                bounds(tex.width.into(), tex.height.into())?;
                return Self::texture(
                    name,
                    tex.width.into(),
                    tex.height.into(),
                    tex.decode_top_mip_rgba()?,
                );
            }
        }
        if let Ok(tex) = rw4::raster::RasterImage::parse(bytes) {
            bounds(tex.width, tex.height)?;
            return Self::texture(name, tex.width, tex.height, tex.decode_top_mip_rgba()?);
        }
        bail!("input.unsupported")
    }
    pub fn height(name: String, side: u32, data: Vec<u16>) -> Self {
        Self {
            name,
            size: [side, side],
            content: Content::Height {
                data,
                project: None,
                ground: None,
            },
            extent: 8192.,
            sea: -870.,
            limit: 65535,
            lot_atlas: None,
            lot: None,
            raster_id: None,
            scale: sc_map::native_height::RAW_PER_METER as f32,
        }
    }
    /// Match sc_properties::region_3d::region_3d before its downsampling
    /// and PNG encoding. Keep all 4096² F0 samples for editing and export.
    pub fn region(file: &dbpf::Package, group: u32, name: String) -> Result<Self> {
        use sc_properties::{region_3d, region_map};
        let data =
            region_3d::assembled_height(file, group).ok_or_else(|| anyhow!("region.height"))?;
        let mut doc = Self::height(name, 4096, data);
        doc.extent = 4096. * 8.;
        doc.scale = 32.;
        doc.sea = region_map::region_water_level(file, group).unwrap_or(region_map::WATER_LEVEL)
            as f32
            / doc.scale
            - 1024.;
        if let Some((water, forest, soil)) = region_3d::assembled_ed(file, group)
            && let Content::Height { ground, .. } = &mut doc.content
        {
            let mut pixels = Vec::with_capacity(water.len() * 4);
            for ((r, g), b) in soil.into_iter().zip(forest).zip(water) {
                pixels.extend_from_slice(&[r, g, b, 255])
            }
            *ground = Some(pixels);
        }
        Ok(doc)
    }
    pub fn texture(name: String, w: u32, h: u32, rgba: Vec<u8>) -> Result<Self> {
        bounds(w, h)?;
        ensure!(rgba.len() == w as usize * h as usize * 4, "texture.size");
        Ok(Self {
            name,
            size: [w, h],
            content: Content::Texture(rgba),
            extent: w.max(h) as f32,
            sea: 0.,
            limit: 0,
            lot_atlas: None,
            lot: None,
            raster_id: None,
            scale: 1.,
        })
    }
    pub(crate) fn workbench_preview(
        root: &Path,
        revision: &[u8],
        fields: &Value,
        game: Option<&Path>,
    ) -> Result<Self> {
        let mut doc = Self::workbench_scene(revision, fields)?;
        if let Content::Scene {
            json,
            building,
            props,
            units,
            ..
        } = &mut doc.content
        {
            let (model, extent) = scene_authored::load(json, root, doc.extent)
                .or_else(|| game.and_then(|dir| scene_asset::load(json, dir, doc.extent)))
                .ok_or_else(|| anyhow!("mesh.missing"))?;
            *building = Some(model);
            doc.extent = extent;
            if let Some(dir) = game {
                *props = scene_props::load(json, units, dir);
            }
        }
        Ok(doc)
    }
    /// Normalize replacement geometry into the live viewport's coordinate
    /// system. Prop matrices, camera pivot and overlays keep their world scale.
    pub(crate) fn replacement_model(
        json: &Value,
        root: &Path,
        game: Option<&Path>,
        extent: f32,
    ) -> Result<Box<Model>> {
        let (mut model, scale) = scene_authored::load(json, root, extent)
            .or_else(|| game.and_then(|dir| scene_asset::load(json, dir, extent)))
            .ok_or_else(|| anyhow!("mesh.missing"))?;
        if scale != extent {
            for vertex in &mut model.vertices {
                vertex.pos = (Vec3::from(vertex.pos) * (scale / extent)).into();
            }
            model.radius *= scale / extent;
        }
        Ok(model)
    }
    /// Parse the workbench's transient unit projection without reading model,
    /// texture or package files. Shared by first load and overlay updates.
    pub(crate) fn workbench_scene(revision: &[u8], fields: &Value) -> Result<Self> {
        let mut json: Value = if revision.is_empty() {
            serde_json::json!({"$schema":"openscp.lot-asset/1","units":[]})
        } else {
            serde_json::from_slice(revision)?
        };
        for key in [
            "assetPath",
            "modelTransform",
            "nativeLotm",
            "lotSize",
            "source",
            "materialSlots",
            "modelRemoved",
            "paths",
        ] {
            json["editor"]["workbench"][key] = fields[key].clone();
        }
        if fields["lotSize"].is_array() {
            json["lot"]["size"] = fields["lotSize"].clone();
        }
        if let Some(rows) = json["units"].as_array_mut() {
            rows.retain(|u| u["kind"] != "pathPoint");
            rows.extend(
                fields["pathPointUnits"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .cloned(),
            );
        }
        Self::scene("asset.lot.json".into(), json)
    }
    pub fn scene(name: String, json: Value) -> Result<Self> {
        let model = json
            .pointer("/model/lods")
            .and_then(Value::as_array)
            .is_some_and(|v| !v.is_empty());
        let lot_size = serde_json::from_value::<[f32; 2]>(json["lot"]["size"].clone())
            .ok()
            .filter(|size| size.iter().all(|n| n.is_finite() && *n > 0.));
        let has_surface = json["$schema"] == "openscp.lot-asset/1" && (model || lot_size.is_some());
        let rows: &[Value] = match json.get("units") {
            Some(Value::Array(v)) => v,
            None if has_surface => &[],
            _ => bail!("scene.units"),
        };
        ensure!(rows.len() <= MAX_SCENE_UNITS, "input.size");
        ensure!(
            json["editor"].is_null() || json["editor"].is_object(),
            "scene.writes"
        );
        ensure!(
            json["editor"]["workbench"].is_null() || json["editor"]["workbench"].is_object(),
            "scene.writes"
        );
        let mut units = Vec::new();
        let mut extent = 32f32;
        for (index, u) in rows.iter().enumerate() {
            let family = match u["kind"].as_str() {
                Some("prop") => {
                    let bin = if u["bin"].is_null() {
                        0
                    } else {
                        u["bin"].as_u64().ok_or_else(|| anyhow!("scene.bin"))?
                    };
                    ensure!(bin < sc_properties::lot_unit::PROP_BINS as u64, "scene.bin");
                    format!("props:{bin}")
                }
                Some("pathPoint") if u["point"].is_array() => "paths".into(),
                Some("light") => "lights".into(),
                Some("effect") => "effects".into(),
                Some("decal") => "decals".into(),
                Some("spawner") => "spawners".into(),
                _ => continue,
            };
            let (basis, position) = if family == "paths" {
                let xyz: [f32; 3] = serde_json::from_value(u["point"].clone())?;
                (glam::Mat3::IDENTITY.to_cols_array(), Vec3::from_array(xyz))
            } else {
                let Some(m) = u.pointer("/transform/matrix") else {
                    continue;
                };
                let matrix: [f32; 12] = serde_json::from_value(m.clone())?;
                (
                    std::array::from_fn(|j| matrix[j]),
                    Vec3::from_slice(&matrix[9..]),
                )
            };
            ensure!(
                position.is_finite() && basis.iter().all(|v| v.is_finite()),
                "scene.matrix"
            );
            extent = extent.max(position.abs().max_element() * 2.6);
            units.push(Unit {
                basis,
                index,
                position,
                family,
            });
        }
        if units.is_empty() {
            ensure!(has_surface, "scene.empty");
            if let Some([w, h]) = lot_size {
                extent = extent.max(w.max(h) * 1.45);
            }
        }
        ensure!(extent.is_finite(), "scene.matrix");
        Ok(Self {
            name,
            size: [1, 1],
            content: Content::Scene {
                source: None,
                building: None,
                props: None,
                floor: None,
                paths: scene_authored::segments(&json, &units),
                decals: Vec::new(),
                json,
                units,
            },
            extent,
            sea: 0.,
            limit: 0,
            lot_atlas: None,
            lot: None,
            raster_id: None,
            scale: 1.,
        })
    }
    pub fn painted_lot(root: &Path, size: [f64; 2]) -> Result<Self> {
        let (lot, [w, h], mask) =
            openscp_project::lot::Ground::open(root, size).map_err(|e| anyhow!(e))?;
        let mut doc = Self::texture(
            root.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            w,
            h,
            mask,
        )?;
        doc.lot = Some(Box::new(lot));
        Ok(doc)
    }
    pub fn project(&self) -> bool {
        if self.lot.is_some() {
            return true;
        }
        matches!(
            &self.content,
            Content::Height {
                project: Some(_),
                ..
            } | Content::Scene {
                source: Some(_),
                ..
            }
        )
    }
    pub fn save(&mut self, path: Option<PathBuf>) -> Result<()> {
        if path.is_none() {
            if let (Some(lot), Content::Texture(data)) = (&mut self.lot, &self.content) {
                return lot.save(data).map_err(|e| anyhow!(e));
            }
            if let Content::Height {
                project: Some(p),
                data,
                ..
            } = &mut self.content
            {
                return p.save(data).map_err(|e| anyhow!(e));
            }
            if let Content::Scene {
                source: Some(source),
                json,
                units,
                ..
            } = &mut self.content
            {
                let (value, dirty) = scene_changes(json, units)?;
                if dirty {
                    source.save(&value)?;
                    *json = value;
                }
                return Ok(());
            }
            bail!("output.path")
        }
        let path = path.unwrap();
        let ext = if matches!(self.content, Content::Scene { .. }) {
            "json"
        } else {
            "png"
        };
        ensure!(
            path.extension()
                .is_some_and(|v| v.eq_ignore_ascii_case(ext)),
            "output.type"
        );
        let [w, h] = self.size;
        let mut out = Cursor::new(Vec::new());
        match &self.content {
            Content::Height { data, .. } => {
                let mut gray = ImageBuffer::from_raw(w, h, data.clone()).unwrap();
                image::imageops::flip_vertical_in_place(&mut gray);
                DynamicImage::ImageLuma16(gray).write_to(&mut out, ImageFormat::Png)?;
            }
            Content::Texture(pixels) => {
                use image::ImageEncoder;
                image::codecs::png::PngEncoder::new(&mut out).write_image(
                    pixels,
                    w,
                    h,
                    image::ExtendedColorType::Rgba8,
                )?;
            }
            Content::Scene { json, units, .. } => {
                let (value, _) = scene_changes(json, units)?;
                serde_json::to_writer_pretty(&mut out, &value)?;
            }
            Content::Mesh(_) => bail!("mesh.readOnly"),
        }
        write_atomic(&path, &out.into_inner(), false)?;
        Ok(())
    }
}

fn scene_changes(json: &Value, units: &[Unit]) -> Result<(Value, bool)> {
    let mut value = json.clone();
    let mut dirty = false;
    for unit in units {
        ensure!(unit.position.is_finite(), "scene.matrix");
        let mut changed = false;
        let row = &mut value["units"][unit.index];
        let (m, offset) = if unit.family == "paths" {
            (&mut row["point"], 0)
        } else {
            (&mut row["transform"]["matrix"], 9)
        };
        // Preserve untouched f64 fields even when the viewport's f32 values
        // have fewer significant digits than the persisted source.
        for (i, v) in unit
            .basis
            .iter()
            .copied()
            .take(offset)
            .chain(unit.position.to_array())
            .enumerate()
        {
            ensure!(v.is_finite(), "scene.matrix");
            if m[i].as_f64().map(|n| n as f32) != Some(v) {
                m[i] = json!(v);
                changed = true;
            }
        }
        if changed {
            dirty = true;
            let writes = &mut value["editor"]["workbench"]["writes"];
            if writes.is_null() {
                *writes = json!([])
            }
            let writes = writes
                .as_array_mut()
                .ok_or_else(|| anyhow!("scene.writes"))?;
            if !writes.contains(&json!(unit.family)) {
                writes.push(json!(unit.family))
            }
        }
    }

    Ok((value, dirty))
}
