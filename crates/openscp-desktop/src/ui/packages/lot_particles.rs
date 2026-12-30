//! Property renderer counterpart to useEffectPreview and stageUnits.
//! The service resolves a single definition for repeated IDs. Identical
//! seeds and budgets allow all their placements to share one simulation.
use super::{EffectDefinition, Mat3, Stage, Vec3, atlas, curve, rgba, texture};
use crate::{
    edit::Editor,
    gpu::{Gpu, Painter, ParticleDraw},
    ui::shell::packages::{Services, package},
};
use openscp_app::effect_service::read_effect_preview;
use sc_properties::LotUnit;
use std::{collections::HashMap, sync::Arc, time::Instant};

struct Source {
    definition: EffectDefinition,
    stage: Stage,
    maps: Vec<usize>,
}
struct Placement {
    basis: Mat3,
    origin: Vec3,
    source: usize,
}
pub(in crate::ui::shell::packages) struct Effects {
    sources: Vec<Source>,
    placements: Vec<Placement>,
    pub(in crate::ui::shell::packages) resolved: Vec<bool>,
    textures: Vec<image::RgbaImage>,
    capacity: usize,
    last: Option<Instant>,
    pub(in crate::ui::shell::packages) limited: bool,
}
impl Effects {
    /// Run on the caller's loader thread, only after the toolbar is enabled.
    pub(in crate::ui::shell::packages) fn load(
        app: &Arc<Services>,
        package_id: u64,
        session: &package::LotEditorSession,
    ) -> Option<Self> {
        Self::load_units(app, package_id, &session.units)
    }
    pub(in crate::ui::shell::packages) fn load_units(
        app: &Arc<Services>,
        package_id: u64,
        units: &[LotUnit],
    ) -> Option<Self> {
        let mut requested = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for unit in units {
            if let LotUnit::Effect {
                effect_id: Some(id),
                ..
            } = unit
                && seen.insert(id.instance)
            {
                requested.push(id.instance);
            }
        }
        let mut all = Vec::new();
        let mut limited = false;
        for ids in requested.chunks(64) {
            let request =
                serde_json::from_value(serde_json::json!({"packageId":package_id,"effectIds":ids}))
                    .ok()?;
            let response = app
                .block_on(read_effect_preview(&app.state, request))
                .ok()?;
            #[cfg(test)]
            eprintln!(
                "Swarm definitions={} diagnostics={} blocks unavailable={} approximate emitters={}",
                response.effects.len(),
                response.diagnostics.len(),
                response
                    .effects
                    .iter()
                    .map(|definition| definition.unsupported_blocks)
                    .sum::<usize>(),
                response
                    .effects
                    .iter()
                    .flat_map(|definition| &definition.emitters)
                    .filter(|item| item.fallback)
                    .count()
            );
            limited |= !response.diagnostics.is_empty() || response.effects.len() < ids.len();
            all.extend(response.effects);
        }
        Self::assemble(units, all, limited)
    }
    fn assemble(
        units: &[LotUnit],
        definitions: Vec<EffectDefinition>,
        mut limited: bool,
    ) -> Option<Self> {
        let mut maps = HashMap::new();
        let mut textures = Vec::new();
        let mut sources = Vec::new();
        let mut indices = HashMap::new();
        for mut definition in definitions {
            limited |= definition.unsupported_blocks != 0;
            if definition.emitters.is_empty() {
                continue;
            }
            let mut slots = Vec::new();
            for emitter in &mut definition.emitters {
                let map = if let Some(encoded) = emitter.texture_png_base64.take() {
                    let slot = maps.entry(encoded).or_insert_with_key(|key| {
                        if let Some(image) = texture(key) {
                            textures.push(image);
                            textures.len()
                        } else {
                            0
                        }
                    });
                    limited |= *slot == 0;
                    *slot
                } else {
                    0
                };
                slots.push(map);
            }
            indices.insert(definition.effect_id, sources.len());
            sources.push(Source {
                stage: Stage::cold(&definition),
                definition,
                maps: slots,
            });
        }
        let mut resolved = Vec::new();
        let mut placements = Vec::new();
        for unit in units {
            // Document::scene filters rows without transforms. Keep the mask in
            // exactly the same order as the GPU's effect marker instances.
            let LotUnit::Effect {
                effect_id,
                transform: Some(transform),
                ..
            } = unit
            else {
                continue;
            };
            let source = effect_id.as_ref().and_then(|id| indices.get(&id.instance));
            resolved.push(source.is_some());
            if let Some(&source) = source {
                let matrix = &transform.matrix;
                placements.push(Placement {
                    source,
                    basis: Mat3::from_cols_slice(&matrix[..9]),
                    origin: Vec3::from_slice(&matrix[9..]),
                });
            }
        }
        if placements.is_empty() {
            return None;
        }
        let capacity = (2400 / resolved.len()).clamp(32, 320);
        limited |= placements.len() != resolved.len();
        Some(Self {
            sources,
            placements,
            resolved,
            textures,
            capacity,
            last: None,
            limited,
        })
    }

    pub(in crate::ui::shell::packages) fn update(
        &mut self,
        ed: &Editor,
        gpu: &Gpu,
        painter: &mut Painter,
    ) {
        if !ed.effect_playback || ed.white_model || !ed.show_effects {
            self.last = None;
            return;
        }
        if painter.particles.is_none() {
            painter.particles = Some(ParticleDraw::new(
                gpu,
                painter,
                self.resolved.clone(),
                std::mem::take(&mut self.textures),
            ));
        }
        let now = Instant::now();
        let dt = self
            .last
            .replace(now)
            .map_or(1. / 60., |last| (now - last).as_secs_f64());
        self.advance(dt);
        let draw = painter.particles.as_mut().unwrap();
        self.fill(draw, ed);
        draw.upload(gpu);
    }
    fn advance(&mut self, dt: f64) {
        for source in &mut self.sources {
            source.stage.advance(&source.definition, dt, self.capacity);
        }
    }

    fn fill(&self, draw: &mut ParticleDraw, ed: &Editor) {
        let inv = ed.doc.extent.recip();
        // projection.rs maps world to view using Rx(-pitch) * Rz(yaw).
        let camera = Mat3::from_rotation_z(-ed.camera.yaw) * Mat3::from_rotation_x(ed.camera.pitch);
        draw.begin();
        for placement in &self.placements {
            let src = &self.sources[placement.source];
            for ((item, solver), &map) in src
                .definition
                .emitters
                .iter()
                .zip(&src.stage.jobs)
                .zip(&src.maps)
            {
                if solver.live.is_empty() {
                    continue;
                }
                let p = &item.particle;
                let tr = &item.transform;
                let basis = placement.basis * Mat3::from_cols_array(&tr.rotation) * tr.scale;
                let origin = placement.origin + placement.basis * Vec3::from_array(tr.offset);
                let (right, up) = if p.align_mode == 5 {
                    let d = (Vec3::from_array(p.emit_direction_min)
                        + Vec3::from_array(p.emit_direction_max))
                        * 0.5;
                    let xy = d.cross(Vec3::Z);
                    let x = if xy.length() > 0.0001 {
                        xy.normalize()
                    } else {
                        Vec3::X
                    };
                    (
                        (basis * x).normalize_or_zero(),
                        (basis * Vec3::Z.cross(x)).normalize_or_zero(),
                    )
                } else {
                    (camera.x_axis, camera.y_axis)
                };
                let [u, v] = p.tile_count.map(|n| n.max(1) as f32);
                let add = if matches!(p.texture.draw_mode, 4..=6) {
                    1.
                } else {
                    0.
                };
                for a in &solver.live {
                    let t = a.age / a.life;
                    let size = curve(&p.size, t, 1.).max(0.) * 0.5 * inv;
                    let pos = (origin + basis * a.pos) * inv;
                    let color = rgba(p, t);
                    if color.w <= 0. || size <= 0. || !pos.is_finite() {
                        continue;
                    }
                    let (sin, cos) = (curve(&p.rotation, t, 0.) * std::f32::consts::TAU).sin_cos();
                    let x = (cos * right + sin * up) * size * curve(&p.aspect, t, 1.).max(0.01);
                    let y = (cos * up - sin * right) * size;
                    let (current, next, mix) = atlas(p, a);
                    draw.push(
                        map,
                        [
                            pos.extend(if map == 0 { 0. } else { 1. }).to_array(),
                            x.extend(u).to_array(),
                            y.extend(v).to_array(),
                            color.to_array(),
                            [current as f32, next as f32, mix, add],
                        ],
                    );
                }
            }
        }
    }
}

#[cfg(test)]
impl Effects {
    pub(in crate::ui::shell::packages) fn sample(
        &mut self,
        steps: u32,
    ) -> (usize, usize, usize, u64) {
        for _ in 0..steps {
            self.advance(0.1);
        }
        let live = self
            .sources
            .iter()
            .flat_map(|s| &s.stage.jobs)
            .map(|j| j.live.len())
            .sum();
        let elapsed = self
            .sources
            .iter()
            .flat_map(|s| &s.stage.jobs)
            .map(|j| (j.time * 60.).round() as u64)
            .sum();
        (self.placements.len(), self.textures.len(), live, elapsed)
    }
}

#[cfg(test)]
#[test]
fn package_effect_placement_mask_skips_only_resolved_markers() {
    use sc_properties::{UnitKey, UnitTransform};
    let make = |index: usize, instance: u32, located: bool| LotUnit::Effect {
        index,
        transform: located.then_some(UnitTransform {
            matrix: [1., 0., 0., 0., 1., 0., 0., 0., 1., index as f32, 0., 1.],
        }),
        effect_id: Some(UnitKey {
            type_id: 0,
            group: 0,
            instance,
        }),
        external_id: None,
        enabled: None,
        fields: vec![],
    };
    let units = [
        make(3, 17, true),
        make(4, 17, false),
        make(5, 999, true),
        make(7, 17, true),
    ];
    assert!(Effects::assemble(&units, vec![], false).is_none());
    let mut program =
        Effects::assemble(&units, vec![super::tests::test_definition()], false).unwrap();
    assert_eq!(program.resolved, [true, false, true]);
    assert!(program.limited);
    assert_eq!(program.sources.len(), 1);
    assert_eq!(program.textures.len(), 1);
    assert_eq!(program.placements.len(), 2);
    assert_eq!(program.placements[1].origin, Vec3::new(7., 0., 1.));
    assert_eq!(program.capacity, 320);
    let mut split =
        Effects::assemble(&units, vec![super::tests::test_definition()], false).unwrap();
    for _ in 0..10 {
        program.advance(0.1);
        split.advance(0.05);
        split.advance(0.05);
    }
    assert_eq!(program.sample(0), split.sample(0));
    assert!(program.sample(0).2 > 0);
}
