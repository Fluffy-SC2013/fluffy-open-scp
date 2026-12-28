//! GPU-resident geometry pass for restored cities. The host owns the device,
//! queue, render targets, presentation and profiling. No game hooks.
use crate::restoration::Overview;
mod actors;
mod ao_volume;
mod camera;
mod camera_motion;
pub use camera::PerspectiveCamera;
pub use camera_motion::CameraMotion;
mod biome;
mod glass;
mod sky_table;
pub use glass::VulkanGlass;
mod vulkan_frame;
pub use vulkan_frame::{FrameWork, TemporalInputs, VulkanFrame, VulkanScene};

// Reuse the same device across hardware tests instead of repeatedly
// creating and unloading the driver on different test runner threads.
#[cfg(test)]
fn test_gpu(backend: Backends) -> std::sync::MutexGuard<'static, (Device, Queue)> {
    use std::sync::{Mutex, OnceLock};
    static VK: OnceLock<Mutex<(Device, Queue)>> = OnceLock::new();
    static DX: OnceLock<Mutex<(Device, Queue)>> = OnceLock::new();
    let cell = if backend == Backends::VULKAN {
        &VK
    } else {
        &DX
    };
    cell.get_or_init(|| {
        let mut desc = InstanceDescriptor::new_without_display_handle();
        desc.backends = backend;
        let gpu = Instance::new(desc);
        let adapter = pollster::block_on(gpu.request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            ..Default::default()
        }))
        .unwrap();
        Mutex::new(
            pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap(),
        )
    })
    .lock()
    .unwrap_or_else(std::sync::PoisonError::into_inner)
}

mod sunlight;
mod tilt_shift;
pub use biome::TerrainMaterial;
pub use sunlight::{DaylightLook, Sunlight, light_target};
mod daylight;
pub use daylight::terrain_sea_level;
mod decal_projection;
mod decals;
mod embedded;
mod lot_albedo;
mod lot_material;
mod lot_props;
mod lots;
mod prop_bins;
mod roads;
pub use embedded::EmbeddedColors;
pub use lots::{DecalState, LotLayer};
mod forest;
mod ground_mask;
mod leaf_mips;
mod lot_clip;
mod saved_units;
pub use roads::{CacheOutcome as RoadCacheOutcome, RoadCache, RoadLayer};
pub use saved_units::{SavedBuildings, air_pollution};
mod delta;
mod effects;
mod terrain;
mod visibility;
mod water;
pub use delta::Changes;
pub use visibility::Submission;
pub use wgpu;
use wgpu::{util::DeviceExt, *};

/// One draw per mesh batch or daylight surface, plus terrain. Reuse across frames.
pub struct CityPass {
    reversed: bool,
    miniature: bool,
    shadow_side: u32,
    revision: std::sync::atomic::AtomicU64,
    pick: std::sync::OnceLock<(RenderPipeline, BindGroup)>,
    replay: Option<Device>,
    format: TextureFormat,
    pipeline: RenderPipeline,
    clock: Buffer,
    sprites: Option<effects::Sprites>,
    camera: Buffer,
    group: BindGroup,
    resident: delta::Resident,
    profile: sunlight::FilmProfile,
    pollution: f32,
    lot_faces: Option<TextureView>,
    lot_eco: Option<TextureView>,
    daylight: Option<daylight::Daylight>,
    colors: Option<embedded::Colors>,
    decals: Option<roads::GpuRoads>,
    props: Option<roads::GpuRoads>,
    lots: Option<roads::GpuRoads>,
    roads: Vec<roads::GpuRoads>,
    actors: Option<actors::Actors>,
    view: std::sync::Mutex<visibility::View>,
}

/// Pair an asynchronous ID readback with its originating scene and view.
pub struct PickFrame {
    camera: Buffer,
    revision: u64,
}
impl PickFrame {
    /// Returns the resident draw key, or None for terrain/background. Discard
    /// late results after a camera, scene, or instance change.
    pub fn resolve(&self, city: &CityPass, index: u32) -> Result<Option<u64>, &'static str> {
        if self.camera != city.camera
            || self.revision != city.revision.load(std::sync::atomic::Ordering::Relaxed)
        {
            return Err("stale pick frame");
        }
        if index == 0 {
            return Ok(None);
        }
        city.resident
            .key_for_index(index)
            .map(Some)
            .ok_or("unknown pick index")
    }
}

fn check_mesh(vertices: &[[f32; 3]], indices: &[u32]) -> Result<(), &'static str> {
    if indices.is_empty()
        || !indices.len().is_multiple_of(3)
        || indices.iter().any(|&i| i as usize >= vertices.len())
        || !vertices.iter().flatten().all(|v| v.is_finite())
    {
        return Err("invalid city triangle mesh");
    }
    Ok(())
}

impl CityPass {
    /// Configure the next static sunlight bake. Three 8192² D32 maps
    /// require 768 MiB, plus a shared temporary scene-colour attachment.
    pub fn set_shadow_resolution(
        &mut self,
        device: &Device,
        side: u32,
    ) -> Result<(), &'static str> {
        if !matches!(side, 2048 | 4096 | 8192) || side > device.limits().max_texture_dimension_2d {
            return Err("unsupported shadow map size");
        }
        self.shadow_side = side;
        Ok(())
    }

    /// Select the scene attachment and material variants before uploading layers.
    pub fn upload_daylight(
        device: &Device,
        look: DaylightLook,
        scene: &Overview,
        reversed: bool,
    ) -> Result<Self, &'static str> {
        let mut city = Self::upload_depth(device, look.scene_format(), scene, reversed)?;
        city.miniature = look == DaylightLook::TiltShift;
        Ok(city)
    }
    /// Single-sampled target with Depth32Float depth (clear to 1).
    pub fn upload(
        device: &Device,
        format: TextureFormat,
        scene: &Overview,
    ) -> Result<Self, &'static str> {
        Self::upload_depth(device, format, scene, false)
    }
    /// For reversed perspective shots clear depth to zero and use a reversed matrix.
    pub fn upload_depth(
        device: &Device,
        format: TextureFormat,
        scene: &Overview,
        reversed: bool,
    ) -> Result<Self, &'static str> {
        let (resident, _) = delta::Resident::prepare(device, scene, None)?;
        let camera = device.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("OpenSCP camera"),
            contents: &[0; 64],
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        });
        let (pipeline, group) = Self::geometry_pipeline(device, &camera, format, "fs", reversed);
        Ok(Self {
            reversed,
            miniature: false,
            shadow_side: 4096.min(device.limits().max_texture_dimension_2d),
            profile: Default::default(),
            clock: device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("snapshot seconds"),
                contents: &[0; 16],
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            }),
            sprites: None,
            pollution: 0.,
            lot_faces: None,
            lot_eco: None,
            daylight: None,
            colors: None,
            decals: None,
            props: None,
            lots: None,
            roads: Vec::new(),
            actors: None,
            revision: Default::default(),
            pick: Default::default(),
            replay: None,
            format,
            pipeline,
            camera,
            group,
            resident,
            view: Default::default(),
        })
    }
    fn geometry_pipeline(
        device: &Device,
        camera: &Buffer,
        format: TextureFormat,
        fragment: &str,
        reversed: bool,
    ) -> (RenderPipeline, BindGroup) {
        let pipeline = Self::make_pipeline(device, format, fragment, reversed, false);
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            }],
        });
        (pipeline, group)
    }
    fn make_pipeline(
        device: &Device,
        format: TextureFormat,
        fragment: &str,
        reversed: bool,
        miniature: bool,
    ) -> RenderPipeline {
        let shader = device.create_shader_module(match fragment {
            "refined" | "building_normals" => Self::material_shader(
                "refined",
                concat!(
                    include_str!("native_render/sky.wgsl"),
                    include_str!("native_render/refined.wgsl")
                ),
                miniature,
            ),
            "water" => Self::material_shader(
                "water",
                concat!(
                    include_str!("native_render/sky.wgsl"),
                    include_str!("native_render/water.wgsl")
                ),
                miniature,
            ),
            "region" | "terrain" | "facade" => Self::material_shader(
                "daylight",
                include_str!("native_render/daylight.wgsl"),
                miniature,
            ),
            _ => include_wgsl!("city.wgsl"),
        });
        let pipeline=device.create_render_pipeline(&RenderPipelineDescriptor{
 label:Some("OpenSCP geometry"),layout:None,
 vertex:VertexState{module:&shader,entry_point:Some(match fragment {"diffuse"=>"vs_uv","facade"|"refined"|"building_normals"=>"building","terrain"=>"ground","water"=>"water_vertex","region"=>"region_ground",_=>"vs"}),compilation_options:Default::default(),
 buffers:&[
 VertexBufferLayout{array_stride:12,step_mode:VertexStepMode::Vertex,attributes:&vertex_attr_array![0=>Float32x3]},
 VertexBufferLayout{array_stride:64,step_mode:VertexStepMode::Instance,attributes:&vertex_attr_array![1=>Float32x4,2=>Float32x4,3=>Float32x4,4=>Float32x4]}
 ]},
 fragment:Some(FragmentState{module:&shader,entry_point:Some(fragment),compilation_options:Default::default(),targets:&[Some(if fragment=="water" {
     ColorTargetState {format,blend:Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),write_mask:ColorWrites::ALL}
 } else {format.into()})]}),
 primitive:Default::default(),multisample:Default::default(),
 depth_stencil:Some(DepthStencilState{format:TextureFormat::Depth32Float,depth_write_enabled:Some(true),depth_compare:Some(if reversed{CompareFunction::Greater}else{CompareFunction::Less}),stencil:Default::default(),bias:Default::default()}),
 multiview_mask:None,cache:None
 });
        pipeline
    }

    fn material_shader(
        label: &'static str,
        source: &str,
        miniature: bool,
    ) -> ShaderModuleDescriptor<'static> {
        ShaderModuleDescriptor {
            label: Some(label),
            source: ShaderSource::Wgsl(format!("const miniature = {miniature};\n{source}").into()),
        }
    }

    /// Optional ID pass, with the same viewport and transforms as the color
    /// pass. Supply R32Uint cleared to zero and Depth32Float cleared to one
    /// for standard depth or zero for reversed depth.
    /// A one-pixel scissor is valid. Submit before writing new camera data.
    pub fn draw_pick(&self, device: &Device, pass: &mut RenderPass<'_>) -> PickFrame {
        let (pipeline, group) = self.pick.get_or_init(|| {
            Self::geometry_pipeline(
                device,
                &self.camera,
                TextureFormat::R32Uint,
                "pick",
                self.reversed,
            )
        });
        let mut view = self.view.lock().unwrap();
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        self.resident.draw(pass, &mut view, None, delta::Layer::All);
        // Visual actors have no resident pick IDs and use the color pipeline.
        PickFrame {
            camera: self.camera.clone(),
            revision: self.revision.load(std::sync::atomic::Ordering::Relaxed),
        }
    }
    /// Column-major world-to-clip transform. Write before submitting the frame.
    pub fn set_camera(&self, queue: &Queue, matrix: &[f32; 16]) {
        self.set_raster_camera(queue, matrix, matrix);
    }
    fn set_raster_camera(&self, queue: &Queue, matrix: &[f32; 16], culling: &[f32; 16]) {
        let mut view = self.view.lock().unwrap();
        if view.camera != Some(*culling) {
            self.revision
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            view.camera = Some(*culling);
            view.plan = None;
            view.bundle = None;
        }
        queue.write_buffer(&self.camera, 0, bytemuck::bytes_of(matrix));
    }
    fn invalidate(&mut self) {
        self.revision
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let view = self.view.get_mut().unwrap();
        view.plan = None;
        view.bundle = None;
    }
    /// Enabled by default. Disable for reference renders.
    pub fn set_culling(&mut self, enabled: bool) {
        self.view.get_mut().unwrap().disabled = !enabled;
        self.invalidate();
    }
    /// Independently opt out of terrain trimming while building culling is active.
    pub fn set_terrain_culling(&mut self, enabled: bool) {
        self.view.get_mut().unwrap().terrain_disabled = !enabled;
        self.invalidate();
    }
    /// Actual submitted work, including conservative overlaps.
    pub fn submission(&self) -> Submission {
        self.resident.plan(&mut self.view.lock().unwrap()).1
    }
    /// Total resident draw batches, independent of visibility.
    pub fn draw_count(&self) -> usize {
        self.resident.len()
    }
    /// Opt into reusing recorded commands from the second draw of a stable view.
    /// Supply the upload device. Pass None to restore direct encoding.
    /// Bundle execution clears render pass bindings, so rebind before other draws.
    pub fn set_command_replay(&mut self, device: Option<&Device>) {
        self.replay = device.cloned();
        self.view.get_mut().unwrap().bundle = None;
    }

    pub fn draw(&self, pass: &mut RenderPass<'_>) {
        self.draw_layer(pass, delta::Layer::All);
        self.draw_water(pass);
        self.draw_opaque_roads(pass, self.surface_camera(), None);
        self.finish_city(pass);
    }
    fn surface_camera(&self) -> Option<[f32; 16]> {
        let view = self.view.lock().unwrap();
        if view.disabled { None } else { view.camera }
    }
    fn finish_city(&self, pass: &mut RenderPass<'_>) {
        if let Some(d) = &self.decals {
            d.draw(pass, self.surface_camera());
        }
        self.draw_actors(pass);
    }
    fn draw_layer(&self, pass: &mut RenderPass<'_>, layer: delta::Layer) {
        let mut view = self.view.lock().unwrap();
        if matches!(layer, delta::Layer::All | delta::Layer::Buildings)
            && let Some(device) = &self.replay
            && let Some((runs, _)) = &view.plan
        {
            if view.bundle.is_none() {
                let mut encoder =
                    device.create_render_bundle_encoder(&RenderBundleEncoderDescriptor {
                        label: Some("OpenSCP city draws"),
                        color_formats: &[Some(self.format)],
                        depth_stencil: Some(RenderBundleDepthStencil {
                            format: TextureFormat::Depth32Float,
                            depth_read_only: false,
                            stencil_read_only: true,
                        }),
                        sample_count: 1,
                        multiview: None,
                    });
                encoder.set_pipeline(&self.pipeline);
                encoder.set_bind_group(0, &self.group, &[]);
                let start = runs.partition_point(|run| !layer.includes(run.id));
                self.resident.record(&mut encoder, &runs[start..], self);
                view.bundle = Some(encoder.finish(&Default::default()));
            }
            pass.execute_bundles(view.bundle.iter());
        } else {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            self.resident.draw(pass, &mut view, Some(self), layer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_bad_geometry_before_upload() {
        let v = [[0.; 3]; 3];
        assert!(check_mesh(&v, &[0, 1, 2]).is_ok());
        assert!(check_mesh(&v, &[0, 1, 3]).is_err());
        assert!(check_mesh(&v, &[0, 1]).is_err());
        assert!(check_mesh(&[[f32::NAN; 3]; 3], &[0, 1, 2]).is_err());
    }
}

pub mod presentation;
pub mod stream;
