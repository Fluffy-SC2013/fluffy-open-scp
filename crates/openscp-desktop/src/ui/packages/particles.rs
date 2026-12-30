//! effectStage.ts and effects/{solver,renderer,frame}.ts. All texture decode
//! and compositing runs off the UI thread. Scene units are metres.
use super::*;
#[path = "lot_particles.rs"]
mod lot;
pub(in crate::ui::shell::packages) use lot::Effects;

use base64::Engine;
use glam::{Mat3, Vec4};
use image::{Frame, RgbaImage};
use sc_properties::swarm_particle::ParticleComponent;
type Sprite = (Vec3, f32, Vec4, f32, f32, (u32, u32, f32));
struct Particle {
    pos: Vec3,
    v: Vec3,
    age: f32,
    life: f32,
    offset: u32,
}
struct Solver {
    seed: u32,
    live: Vec<Particle>,
    time: f64,
    emit: f64,
    texture: Option<RgbaImage>,
}
pub(super) struct Stage {
    jobs: Vec<Solver>,
    bounds: Option<(Vec3, f32)>,
    remainder: f64,
}
fn curve(v: &[f32], t: f32, fallback: f32) -> f32 {
    if v.is_empty() {
        return fallback;
    }
    let a = t.clamp(0., 1.) * (v.len() - 1) as f32;
    let i = a as usize;
    v[i] + (v[(i + 1).min(v.len() - 1)] - v[i]) * a.fract()
}
fn rgba(p: &ParticleComponent, t: f32) -> Vec4 {
    let color = if p.color.is_empty() {
        Vec3::ONE
    } else {
        let at = t * (p.color.len() - 1) as f32;
        let idx = at as usize;
        Vec3::from_array(p.color[idx]).lerp(
            Vec3::from_array(p.color[(idx + 1).min(p.color.len() - 1)]),
            at.fract(),
        )
    };
    color.extend(curve(&p.alpha, t, 1.).clamp(0., 1.))
}
fn atlas(p: &ParticleComponent, s: &Particle) -> (u32, u32, f32) {
    let [x, y] = p.tile_count.map(|n| n.max(1) as u32);
    let period = if p.frame_count == 0 {
        x * y
    } else {
        p.frame_count as u32
    };
    let f = p.frame_speed.max(0.)
        * if p.frame_speed_by_life {
            s.age / s.life
        } else {
            s.age
        };
    let index = |i: u32| (p.frame_start as u32 + s.offset + i % period) % (x * y);
    (
        index(f as u32),
        index((f as u32).saturating_add(1)),
        f.fract(),
    )
}
impl Solver {
    fn rand(&mut self) -> f32 {
        self.seed = self.seed.wrapping_add(0x6d2b79f5);
        let mut v = (self.seed ^ (self.seed >> 15)).wrapping_mul(1 | self.seed);
        v ^= v.wrapping_add((v ^ (v >> 7)).wrapping_mul(61 | v));
        (v ^ (v >> 14)) as f32 / 4294967296.
    }
    fn range(&mut self, [a, b]: [f32; 2]) -> f32 {
        a + (b - a) * self.rand()
    }
    fn vec(&mut self, a: [f32; 3], b: [f32; 3]) -> Vec3 {
        Vec3::from_array(std::array::from_fn(|i| self.range([a[i], b[i]])))
    }
    fn step(&mut self, p: &ParticleComponent, s: &ParticleComponent, cap: usize) {
        let dt = 1. / 60.;
        self.time += dt;
        let phase = if s.rate_loop > 0. {
            (self.time % s.rate_loop as f64 / s.rate_loop as f64) as f32
        } else {
            0.
        };
        self.emit += curve(&s.rate, phase, 0.).clamp(0., 500.) as f64 * dt;
        let births = (self.emit as usize).min(cap.saturating_sub(self.live.len()));
        self.emit = self.emit.fract();
        for _ in 0..births {
            let v = self
                .vec(s.emit_direction_min, s.emit_direction_max)
                .normalize_or_zero()
                * self.range(s.emit_speed);
            let pos = self.vec(s.emit_volume_min, s.emit_volume_max);
            let life = self.range(p.life).max(0.05);
            let offset = if p.frame_random > 0 {
                (self.rand() * p.frame_random as f32) as u32 * p.frame_count.max(1) as u32
            } else {
                0
            };
            self.live.push(Particle {
                pos,
                v,
                age: 0.,
                life,
                offset,
            });
        }
        let dt = dt as f32;
        let drag = (-s.drag.max(0.) * dt).exp();
        for (i, a) in self.live.iter_mut().enumerate() {
            a.age += dt;
            let wind = s.wind_strength * (self.time as f32 * 0.7 + i as f32 * 0.31).sin();
            let force =
                Vec3::from_array(s.direction_force) + Vec3::new(wind, 0., -s.gravity_strength);
            a.v = (a.v + force * dt) * drag;
            a.pos += a.v * dt;
        }
        self.live.retain(|v| v.age < v.life)
    }
}
fn texture(png: &str) -> Option<RgbaImage> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(png).ok()?;
    let reader = image::ImageReader::with_format(
        std::io::Cursor::new(bytes.as_slice()),
        image::ImageFormat::Png,
    );
    let (w, h) = reader.into_dimensions().ok()?;
    if w.max(h) > 4096 {
        return None;
    }
    Some(
        image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .ok()?
            .into_rgba8(),
    )
}
impl Stage {
    fn cold(effect: &EffectDefinition) -> Self {
        let jobs = effect
            .emitters
            .iter()
            .enumerate()
            .map(|(i, e)| Solver {
                seed: effect.effect_id ^ ((i as u32 + 1).wrapping_mul(0x9e3779b1)),
                live: vec![],
                time: 0.,
                emit: 0.,
                texture: e.texture_png_base64.as_deref().and_then(texture),
            })
            .collect();
        Self {
            jobs,
            bounds: None,
            remainder: 0.,
        }
    }
    pub(super) fn new(effect: &EffectDefinition) -> Self {
        let mut stage = Self::cold(effect);
        for _ in 0..8 {
            stage.tick(effect, 0.1)
        }
        stage
    }
    fn tick(&mut self, e: &EffectDefinition, dt: f64) {
        self.advance(e, dt, 2048)
    }
    fn advance(&mut self, e: &EffectDefinition, dt: f64, capacity: usize) {
        self.remainder = (self.remainder + dt.clamp(0., 0.15)).min(0.15);
        while self.remainder >= 1. / 60. {
            let cap = (capacity / e.emitters.len().max(1)).max(1);
            for (job, item) in self.jobs.iter_mut().zip(&e.emitters) {
                job.step(
                    &item.particle,
                    item.emission.as_ref().unwrap_or(&item.particle),
                    cap,
                )
            }
            self.remainder -= 1. / 60.
        }
    }
    pub(super) fn paint(
        &mut self,
        e: &EffectDefinition,
        dt: f64,
        [w, h]: [u32; 2],
        orbit: Vec3,
        bg: u32,
    ) -> Arc<RenderImage> {
        self.tick(e, dt.min(0.1));
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        let mut sprites: Vec<(usize, Sprite)> = vec![];
        for (i, (job, item)) in self.jobs.iter().zip(&e.emitters).enumerate() {
            let p = &item.particle;
            let tr = &item.transform;
            let m = Mat3::from_cols_array(&tr.rotation);
            for a in &job.live {
                let t = a.age / a.life;
                let pos = m * a.pos * tr.scale + Vec3::from_array(tr.offset);
                let size = curve(&p.size, t, 1.).max(0.);
                if !pos.is_finite() || !size.is_finite() {
                    continue;
                }
                lo = lo.min(pos - size * 0.6);
                hi = hi.max(pos + size * 0.6);
                sprites.push((
                    i,
                    (
                        pos,
                        size,
                        rgba(p, t),
                        curve(&p.aspect, t, 1.).max(0.01),
                        curve(&p.rotation, t, 0.) * std::f32::consts::TAU,
                        atlas(p, a),
                    ),
                ));
            }
        }
        if self.bounds.is_none() && lo.is_finite() && hi.is_finite() {
            self.bounds = Some(((hi + lo) * 0.5, ((hi - lo).length() * 0.5).max(0.001)))
        }
        let (center, radius) = self.bounds.unwrap_or((Vec3::ZERO, 1.));
        let dist = radius * 3.2 / (w as f32 / h as f32).min(1.) * orbit.z;
        let direction = Vec3::new(0.35, -1., 0.38).normalize();
        let yaw = direction.y.atan2(direction.x) + orbit.x;
        let pitch = (direction.z.asin() + orbit.y).clamp(-1.56, 1.56);
        let eye = Vec3::new(
            yaw.cos() * pitch.cos(),
            yaw.sin() * pitch.cos(),
            pitch.sin(),
        );
        let right = Vec3::Z.cross(eye).normalize();
        let up = eye.cross(right);
        let proj = |v: Vec3| Vec2::new(v.dot(right), -v.dot(up));
        let focal = h as f32 / (2. * 21f32.to_radians().tan());
        let [_, r, g, b] = bg.to_be_bytes();
        let mut out = RgbaImage::from_pixel(w, h, image::Rgba([b, g, r, 255]));
        for (index, (pos, size, color, aspect, rot, frame)) in sprites {
            let v = pos - center;
            let z = dist - v.dot(eye);
            if z <= dist / 1000. || z > dist * 100. {
                continue;
            }
            let scale = focal / z;
            let mid = Vec2::new(w as f32, h as f32) * 0.5 + proj(v) * scale;
            let item = &e.emitters[index];
            let p = &item.particle;
            let (x, y) = if p.align_mode == 5 {
                let d =
                    Vec3::from_array(p.emit_direction_min) + Vec3::from_array(p.emit_direction_max);
                let x = d.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::X);
                let m = Mat3::from_cols_array(&item.transform.rotation);
                (
                    proj((m * x).normalize_or_zero()),
                    proj((m * Vec3::Z.cross(x)).normalize_or_zero()),
                )
            } else {
                (Vec2::X, -Vec2::Y)
            };
            let (s, c) = rot.sin_cos();
            let a = (c * x + s * y) * size * scale * aspect * 0.5;
            let b = (c * y - s * x) * size * scale * 0.5;
            let mat = glam::Mat2::from_cols(a, b);
            if mat.determinant().abs() < 0.0001 || !mat.is_finite() {
                continue;
            }
            let inv = mat.inverse();
            let span = a.abs() + b.abs();
            let min = (mid - span).floor().as_uvec2();
            let max = (mid + span).ceil().as_uvec2();
            let tex = self.jobs[index].texture.as_ref();
            let [u, v] = p.tile_count.map(|n| n.max(1) as u32);
            for y in min.y..max.y.min(h) {
                for x in min.x..max.x.min(w) {
                    let uv = inv * (Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - mid) * 0.5 + 0.5;
                    if uv.min_element() < 0. || uv.max_element() >= 1. {
                        continue;
                    }
                    let pixel = if let Some(image) = tex {
                        let sample = |frame: u32| {
                            let ix = ((frame % u) as f32 + uv.x) / u as f32;
                            let iy = 1. - ((frame / u) as f32 + uv.y) / v as f32;
                            let px = image.get_pixel(
                                ((ix * image.width() as f32) as u32).min(image.width() - 1),
                                ((iy * image.height() as f32) as u32).min(image.height() - 1),
                            );
                            Vec4::from_array(px.0.map(|c| c as f32 / 255.))
                        };
                        sample(frame.0).lerp(sample(frame.1), frame.2)
                    } else {
                        let d = (((uv - 0.5).length() - 0.42) / 0.08).clamp(0., 1.);
                        Vec3::ONE.extend(1. - d * d * (3. - 2. * d))
                    };
                    blend(
                        &mut out.get_pixel_mut(x, y).0,
                        color * pixel,
                        p.texture.draw_mode,
                    )
                }
            }
        }
        Arc::new(RenderImage::new(vec![Frame::new(out)]))
    }
}
fn blend(dst: &mut [u8; 4], src: Vec4, mode: u8) {
    let base = if matches!(mode, 4..=6) {
        1.
    } else {
        1. - src.w
    };
    for i in 0..3 {
        dst[i] = (dst[i] as f32 * base + src[2 - i] * src.w * 255.).round() as u8
    }
}
#[cfg(test)]
mod tests {
    use super::{Vec4, blend, curve};
    #[test]
    fn package_effect_curve_blends_adjacent_keys_and_swarm_texture_modes() {
        assert_eq!(curve(&[2., 4., 10.], 0.75, 0.), 7.);
        assert_eq!(curve(&[], 0.75, 1.), 1.);
        for mode in [0, 4, 5, 6] {
            let mut px = [40, 80, 200, 255];
            blend(&mut px, Vec4::new(1., 0., 0., 0.5), mode);
            assert_eq!(
                px,
                if mode == 0 {
                    [20, 40, 228, 255]
                } else {
                    [40, 80, 255, 255]
                }
            );
        }
    }

    pub(super) fn test_definition() -> super::EffectDefinition {
        use super::{EffectDefinition, Mat3, ParticleComponent};
        use base64::Engine;
        use openscp_app::effect_service::EffectEmitter;
        use sc_properties::{swarm::BlockTransform, swarm_particle::TextureRef};
        let mut file = std::io::Cursor::new(vec![]);
        let image = image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        image.write_to(&mut file, image::ImageFormat::Png).unwrap();
        let png = base64::engine::general_purpose::STANDARD.encode(file.into_inner());
        let particle = ParticleComponent {
            index: 0,
            type_code: 1,
            flags: 0,
            life: [3.; 2],
            emit_direction_min: [0., 1., 0.],
            emit_direction_max: [0., 1., 0.],
            emit_speed: [0.; 2],
            emit_volume_min: [0.; 3],
            emit_volume_max: [0.; 3],
            rate: vec![10.],
            rate_loop: 1.,
            size: vec![1.],
            aspect: vec![1.],
            rotation: vec![0.],
            alpha: vec![1.],
            color: vec![[1.; 3]],
            texture: TextureRef {
                group: 0,
                instance: 0,
                draw_mode: 0,
            },
            tile_count: [2, 1],
            align_mode: 5,
            frame_start: 0,
            frame_count: 2,
            frame_random: 0,
            frame_speed: 1.,
            frame_speed_by_life: false,
            direction_force: [0.; 3],
            wind_strength: 0.,
            gravity_strength: 0.,
            drag: 0.,
        };
        EffectDefinition {
            effect_id: 17,
            unsupported_blocks: 0,
            emitters: vec![EffectEmitter {
                transform: BlockTransform {
                    scale: 1.,
                    rotation: Mat3::IDENTITY.to_cols_array(),
                    offset: [1., 2., 3.],
                },
                particle,
                emission: None,
                texture_png_base64: Some(png),
                fallback: false,
            }],
        }
    }

    #[test]
    fn package_effect_decodes_png_projects_emitter_plane_and_blends_atlas_frames() {
        use super::{Particle, Stage, Vec3, atlas};
        let effect = test_definition();
        let particle = &effect.emitters[0].particle;
        let sample = Particle {
            pos: Vec3::ZERO,
            v: Vec3::ZERO,
            age: 1.5,
            life: 3.,
            offset: 0,
        };
        assert_eq!(atlas(particle, &sample), (1, 0, 0.5));
        let mut stage = Stage::new(&effect);
        assert!(!stage.jobs[0].live.is_empty());
        for p in &mut stage.jobs[0].live {
            p.age = 1.5
        }
        let frame = stage.paint(&effect, 0., [96, 64], Vec3::Z, 0);
        let i = 4 * (32 * 96 + 48);
        assert_eq!(&frame.as_bytes(0).unwrap()[i..i + 4], &[128, 0, 128, 255]);
        let turned = stage.paint(&effect, 0., [96, 64], Vec3::new(0.5, 0.7, 1.), 0);
        assert_ne!(frame.as_bytes(0), turned.as_bytes(0));
        let paused = stage.paint(&effect, 0., [96, 64], Vec3::Z, 0);
        assert_eq!(frame.as_bytes(0), paused.as_bytes(0));
    }
}
