//! MapViewer3D.vue textSprite and buildRuler. Keep glyphs on the child
//! swap chain so transparent pixels reveal the terrain, even during a drag.
use super::shell::text_mask;
use crate::{
    edit::{Editor, map_axes},
    gpu::Gpu,
};
use glam::{Vec2, Vec3};
use wgpu as w;

#[derive(PartialEq)]
struct Label {
    world: Vec3,
    text: String,
    city: bool,
}

fn labels(ed: &Editor, english: bool) -> Vec<Label> {
    let mut out = Vec::new();
    let span = ed.doc.extent;
    if ed.map_layers[0]
        && let Some(map) = ed.map()
    {
        for (i, &[x, y]) in map.great_works().iter().enumerate() {
            out.push(Label {
                world: Vec3::new(x, y, 440.),
                text: format!(
                    "{} {}",
                    if english {
                        "Great Work site"
                    } else {
                        "伟大工程位"
                    },
                    i + 1
                ),
                city: true,
            });
        }
        for (i, [x, y, _, _]) in map.city_boxes().enumerate() {
            let zh = map.city_names().nth(i);
            let en = map.city_names_en().nth(i);
            let (primary, fallback) = if english { (en, zh) } else { (zh, en) };
            if let Some(name) = primary
                .filter(|s| !s.is_empty())
                .or(fallback)
                .filter(|s| !s.is_empty())
            {
                out.push(Label {
                    world: Vec3::new(x, y, 214.),
                    text: name.replace(['\r', '\n'], " "),
                    city: true,
                });
            }
        }
    }
    if ed.camera.perspective {
        let count = (span / 2048.).floor() as u32;
        for (start, axis, tick) in map_axes(span) {
            for i in 0..=count {
                if i == count || i % 2 == 0 {
                    let d = 2048. * i as f32;
                    out.push(Label {
                        world: (start + axis * d + tick * 320.).extend(20.),
                        text: format!("{:.0}m", d - span / 2.),
                        city: false,
                    });
                }
            }
        }
    }
    out
}

// The shared lettering mask draws at 45% of its height. Crop to the
// original 12 px padding, then stroke 3 px around the ink (lineWidth 6).
fn sprite(text: &str, city: bool) -> Option<(u32, u32, Vec<u8>)> {
    let font = if city { 38 } else { 40 };
    let height = font + 24;
    let width = (text.chars().take(240).count() as u32 * (font + 6) + 24).min(4096);
    let source_h = (font * 100u32).div_ceil(45);
    let mask = text_mask([width, source_h], text)?;
    let (mut left, mut right) = (width, 0);
    for (i, &v) in mask.iter().enumerate() {
        if v != 0 {
            let x = (i as u32) % width;
            left = left.min(x);
            right = right.max(x + 1);
        }
    }
    if left >= right {
        return None;
    }
    let w = right - left + 24;
    let mut rgba = vec![0; (w * height * 4) as usize];
    let fg = if city {
        [255, 233, 168, 255]
    } else {
        [124, 188, 255, 255]
    };
    for y in 0..height {
        for x in left..right {
            let index = (y + (source_h - height) / 2) * width + x;
            if mask[index as usize] == 0 {
                continue;
            }
            let col = (x - left + 12) as i32;
            for dy in -3i32..=3 {
                let row = y as i32 + dy;
                if !(0..height as i32).contains(&row) {
                    continue;
                }
                for dx in -3i32..=3 {
                    if dx * dx + dy * dy > 9 {
                        continue;
                    }
                    let offset = ((row * w as i32 + col + dx) * 4) as usize;
                    let pixel = &mut rgba[offset..offset + 4];
                    if dx == 0 && dy == 0 {
                        pixel.copy_from_slice(&fg);
                    } else if pixel[3] == 0 {
                        pixel.copy_from_slice(&[7, 11, 19, 230]);
                    }
                }
            }
        }
    }
    Some((w, height, rgba))
}

pub(crate) struct Layer {
    pipeline: w::RenderPipeline,
    sampler: w::Sampler,
    labels: Vec<Label>,
    sprites: Vec<(usize, f32, w::BindGroup)>,
    rects: Option<w::Buffer>,
}
impl Layer {
    pub(crate) fn new(gpu: &Gpu, format: w::TextureFormat) -> Self {
        let shader = gpu
            .device
            .create_shader_module(w::include_wgsl!("map_labels.wgsl"));
        let pipeline = gpu
            .device
            .create_render_pipeline(&w::RenderPipelineDescriptor {
                label: Some("Map text sprites"),
                layout: None,
                vertex: w::VertexState {
                    module: &shader,
                    entry_point: Some("sprite"),
                    compilation_options: Default::default(),
                    buffers: &[w::VertexBufferLayout {
                        array_stride: 16,
                        step_mode: w::VertexStepMode::Instance,
                        attributes: &w::vertex_attr_array![0=>Float32x4],
                    }],
                },
                primitive: w::PrimitiveState {
                    topology: w::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                multisample: Default::default(),
                depth_stencil: None,
                fragment: Some(w::FragmentState {
                    module: &shader,
                    entry_point: Some("paint"),
                    compilation_options: Default::default(),
                    targets: &[Some(w::ColorTargetState {
                        format,
                        blend: Some(w::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: w::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        let sampler = gpu.device.create_sampler(&w::SamplerDescriptor {
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            mipmap_filter: w::MipmapFilterMode::Linear,
            ..Default::default()
        });
        Self {
            pipeline,
            sampler,
            labels: Vec::new(),
            sprites: Vec::new(),
            rects: None,
        }
    }
    pub(crate) fn update(&mut self, gpu: &Gpu, ed: &Editor, english: bool) -> bool {
        let next = labels(ed, english);
        if next == self.labels {
            return false;
        }
        self.labels = next;
        self.sprites.clear();
        let layout = self.pipeline.get_bind_group_layout(0);
        for (i, label) in self.labels.iter().enumerate() {
            let Some((w, h, image)) = sprite(&label.text, label.city) else {
                continue;
            };
            let texture = gpu.color_mips((w, h), &image);
            let binding = gpu.device.create_bind_group(&w::BindGroupDescriptor {
                label: None,
                layout: &layout,
                entries: &[
                    w::BindGroupEntry {
                        binding: 0,
                        resource: w::BindingResource::TextureView(&texture),
                    },
                    w::BindGroupEntry {
                        binding: 1,
                        resource: w::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            self.sprites.push((i, w as f32 / h as f32, binding));
        }
        self.rects = (!self.sprites.is_empty()).then(|| {
            gpu.device.create_buffer(&w::BufferDescriptor {
                label: Some("Map label bounds"),
                size: 16 * self.sprites.len() as u64,
                usage: w::BufferUsages::VERTEX | w::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        true
    }
    pub(crate) fn paint(&self, gpu: &Gpu, target: &w::TextureView, ed: &Editor, dims: [u32; 2]) {
        let Some(buffer) = &self.rects else { return };
        let size = Vec2::from_array(dims.map(|v| v as f32));
        let span = ed.doc.extent;
        let proj = ed.camera.matrix(size);
        // Remove lens shift before deriving the projected height of a 260 m sprite.
        let scale = (proj.row(1) - ed.camera.pan.y * proj.row(3))
            .truncate()
            .length()
            * 130.
            / span;
        let mut rects = Vec::<[f32; 4]>::new();
        let mut visible = Vec::new();
        for (index, aspect, binding) in &self.sprites {
            let p = proj * (self.labels[*index].world / span).extend(1.);
            if p.w <= 0. || p.z < 0. || p.z > p.w {
                continue;
            }
            let center = p.truncate().truncate() / p.w;
            let half = Vec2::new(*aspect * size.y / size.x, 1.) * (scale / p.w);
            if (center.abs() - half).max_element() > 1. {
                continue;
            }
            if rects.iter().any(|[x, y, w, h]| {
                (center.x - x).abs() < half.x + w && (center.y - y).abs() < half.y + h
            }) {
                continue;
            }
            rects.push([center.x, center.y, half.x, half.y]);
            visible.push(binding);
        }
        if visible.is_empty() {
            return;
        }
        gpu.queue
            .write_buffer(buffer, 0, bytemuck::cast_slice(&rects));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("Map labels"),
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: w::Operations {
                        load: w::LoadOp::Load,
                        store: w::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, buffer.slice(..));
            for (i, binding) in visible.into_iter().enumerate() {
                pass.set_bind_group(0, binding, &[]);
                pass.draw(0..4, i as u32..i as u32 + 1);
            }
        }
        gpu.queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn studio_map_label_ink_and_stroke_have_transparent_surrounds() {
        for (text, city) in [("Lanzhou", true), ("-4096m", false)] {
            let (w, h, pixels) = sprite(text, city).unwrap();
            assert_eq!(pixels.len(), (w * h * 4) as usize);
            for alpha in [0, 230, 255] {
                assert!(pixels.chunks_exact(4).any(|p| p[3] == alpha));
            }
            assert!(
                pixels
                    .chunks_exact(w as usize * 4)
                    .all(|line| line[3] == 0 && line[line.len() - 1] == 0)
            );
        }
    }
}
