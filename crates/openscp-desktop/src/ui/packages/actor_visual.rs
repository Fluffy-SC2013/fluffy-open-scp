//! ActorAppearancePreview.vue and actorLook.ts. A deterministic variant
//! samples inclusive ranges; authored appearance overrides are applied last.
use super::*;
use crate::document::{Diffuse, Document, Model, Part, Vertex};
use crate::ui::shell::packages::model::{
    Panel,
    actor_motion::{Mesh, Rig},
};
use anyhow::{Context as _, Result, ensure};
use glam::{Mat4, Vec3};
use sc_exporter::actor_assets::{NativePart, Pixels as PalettePixels};
use sc_properties::{actor_graphics::Parts, actor_model_chain::Resolution, vignette::Actor};
use std::sync::Arc;

#[derive(Clone, Default)]
pub(super) struct Look {
    body: usize,
    head: usize,
    outfit: usize,
    skin: usize,
    rig: Option<Arc<Rig>>,
}

impl Look {
    pub(super) fn label(&self, l: Locale) -> String {
        format!(
            "{} {} · {} {} · {} {} · {} {}",
            l.t("身体", "Body"),
            self.body,
            l.t("头部", "Head"),
            self.head,
            l.t("肤色", "Skin"),
            self.skin,
            l.t("服装", "Outfit"),
            self.outfit
        )
    }
    pub(super) fn attach(&self, panel: &mut Panel) {
        if let Some(rig) = &self.rig {
            panel.attach_actor(rig.clone());
        }
    }
}

fn select(parts: Option<&Parts>, actor: &Actor, variant: u32) -> Result<Look> {
    let seed = actor.id ^ variant.wrapping_add(1).wrapping_mul(0x9e37_79b9);
    let mut body = 0i64;
    let mut head = 0i64;
    let mut outfit = 0i64;
    let mut skin = i64::from(seed & 255);
    let range = |a: i64, b: Option<i32>| b.map(|v| (i64::from(v) - a + 1).max(1)).unwrap_or(1);
    let mut chosen = actor.appearances.first();
    if let Some(parts) = parts {
        let mut ranges = Vec::new();
        let mut count = 0i64;
        for (i, &b) in parts.bodies.iter().enumerate() {
            let b = i64::from(b);
            let h = i64::from(parts.heads.get(i).copied().unwrap_or_default());
            let o = i64::from(parts.outfits.get(i).copied().unwrap_or_default());
            let nb = range(b, parts.bodies_max.get(i).copied());
            let nh = range(h, parts.heads_max.get(i).copied());
            let no = range(o, parts.outfits_max.get(i).copied());
            let n = nb
                .checked_mul(nh)
                .and_then(|j| j.checked_mul(no))
                .context("actor.range")?;
            count = count.checked_add(n).context("actor.range")?;
            ranges.push((b, h, o, nb, nh, n));
        }
        ensure!((1..=9_007_199_254_740_991).contains(&count), "actor.range");
        let mut ix = i64::from(seed >> 12) % count;
        for (b, h, o, nb, nh, n) in ranges {
            if ix < n {
                body = b + ix % nb;
                head = h + (ix / nb) % nh;
                outfit = o + ix / nb / nh;
                break;
            }
            ix -= n;
        }
        chosen = actor
            .appearances
            .get((seed >> 8) as usize % actor.appearances.len().max(1));
    }
    if let Some(a) = chosen {
        let pick = |lo: Option<i32>, hi: Option<i32>, fallback| {
            lo.filter(|n| *n >= 0).map_or(fallback, |v| {
                i64::from(v) + i64::from(seed >> 16) % range(i64::from(v), hi)
            })
        };
        if parts.is_some() {
            body = pick(a.body, a.body, body);
        }
        outfit = pick(a.outfit, a.outfit_max, outfit);
        skin = pick(a.skin, a.skin_max, skin);
    }
    ensure!(
        (0..=2).contains(&body)
            && (0..=19).contains(&head)
            && (0..=255).contains(&skin)
            && (0..=255).contains(&outfit),
        "actor.range"
    );
    Ok(Look {
        body: body as usize,
        head: head as usize,
        skin: skin as usize,
        outfit: outfit as usize,
        rig: None,
    })
}

// actorVisualAssets.ts: source red is AO, green is the palette row and
// clothes alpha mixes the two palettes. Precompute the 256 possible rows.
fn bake(
    src: &PalettePixels,
    body: &PalettePixels,
    clothes: &PalettePixels,
    look: &Look,
) -> Result<image::RgbaImage> {
    for palette in [body, clothes] {
        ensure!(
            (palette.width, palette.height, palette.rgba.len()) == (256, 32, 256 * 32 * 4),
            "actor.palette"
        );
    }
    let sample = |p: &PalettePixels, x: usize, v: usize, c: usize| {
        let y = (v as f64 / 255. * 32. - 0.5).clamp(0., 31.);
        let lo = y.floor() as usize;
        let read = |r: usize| f64::from(p.rgba[(r * 256 + x) * 4 + c]);
        (read(lo) * (1. - y.fract()) + read((lo + 1).min(31)) * y.fract()) / 255.
    };
    let table: [[f64; 3]; 256] = std::array::from_fn(|v| {
        let mask = sample(clothes, look.outfit, v, 3);
        std::array::from_fn(|c| {
            sample(body, look.skin, v, c) * (1. - mask) + sample(clothes, look.outfit, v, c) * mask
        })
    });
    let mut data = src.rgba.clone();
    for pixel in data.chunks_exact_mut(4) {
        let ao = f64::from(pixel[0]);
        let colors = table[pixel[1] as usize];
        for c in 0..3 {
            pixel[c] = (ao * colors[c]).round() as u8;
        }
    }
    image::RgbaImage::from_raw(src.width, src.height, data).context("actor.texture")
}

fn add_part(
    model: &mut Model,
    rig: &mut Rig,
    part: &NativePart,
    texture: image::RgbaImage,
    is_head: bool,
) -> Result<()> {
    let image = Arc::new(texture);
    for mesh in &part.meshes {
        ensure!(
            mesh.triangles.len() * 3 + model.vertices.len() <= 6_000_000,
            "input.size"
        );
        let start = model.vertices.len() as u32;
        let mut uv = Vec::new();
        let skin = part
            .skeleton
            .as_ref()
            .and_then(|s| sc_exporter::extract_skin(mesh, s, &part.animations));
        if let Some(s) = &skin {
            for (index, clip) in s.clips.iter().enumerate() {
                let duration = clip
                    .tracks
                    .iter()
                    .flat_map(|t| &t.times)
                    .copied()
                    .filter(|v| v.is_finite())
                    .fold(0., f32::max);
                if index >= rig.durations.len() {
                    rig.durations.resize(index + 1, 0.);
                }
                rig.durations[index] = rig.durations[index].max(duration);
            }
        }
        // GLB negates V and Three's actor texture uses flipY. Read native
        // coordinates directly, matching the package tree/prop renderer.
        let indices: Vec<_> = mesh.triangles.iter().flatten().copied().collect();
        for &index in &indices {
            let v = mesh.vertices.get(index as usize).context("mesh.index")?;
            let mut pos = Vec3::from(v.position().context("mesh.position")?);
            if is_head {
                pos += rig.head_bind;
            }
            ensure!(pos.is_finite(), "mesh.position");
            uv.push(v.uv().context("actor.uv")?);
            model.vertices.push(Vertex {
                pos: pos.into(),
                normal: v.normal().unwrap_or([0., 0., 1.]),
                color: [0.92; 3],
            });
        }
        model.parts.push(Part {
            range: start..model.vertices.len() as u32,
            texture: Some(Diffuse {
                image: image.clone(),
                vehicle: None,
                uv,
            }),
            facade: None,
        });
        rig.meshes.push(Mesh {
            indices,
            skin,
            is_head,
        });
    }
    Ok(())
}

pub(super) fn load(
    a: &Services,
    package_id: u64,
    actor: &Actor,
    resolution: &Resolution,
    index: usize,
    variant: u32,
) -> Result<(Document, Look)> {
    let parts = resolution.steps.iter().find_map(|s| s.parts.as_ref());
    let mut look = select(parts, actor, variant)?;
    let target = resolution.models.get(index).map(|m| package::TgiDto {
        type_id: m.tgi.type_id,
        group: m.tgi.group,
        instance: m.tgi.instance,
    });
    let payload = openscp_app::actor_visuals::read_native(
        &a.state,
        package_id,
        target,
        parts.map(|_| (look.body, look.head)),
    )
    .map_err(|_| anyhow::anyhow!("actor.visuals"))?;
    let texture = |part: &NativePart| {
        bake(
            part.source.as_ref().context("actor.texture")?,
            &payload.body_palette,
            &payload.clothes_palette,
            &look,
        )
    };
    let mut rig = Rig::default();
    let mut model = Model {
        radius: 0.,
        vertices: Vec::new(),
        parts: Vec::new(),
        colored: 0,
    };
    add_part(
        &mut model,
        &mut rig,
        &payload.body,
        texture(&payload.body)?,
        false,
    )?;
    if let Some(head) = &payload.head {
        let joint = payload.body.head_joint.context("actor.head")?;
        let skin = rig
            .meshes
            .iter()
            .find_map(|m| m.skin.as_ref())
            .context("actor.skin")?;
        let matrix = skin
            .inverse_bind
            .get(joint * 16..joint * 16 + 16)
            .context("actor.joint")?;
        rig.head_bind = Mat4::from_cols_slice(matrix)
            .inverse()
            .transform_point3(Vec3::ZERO);
        rig.joint = Some(joint);
        add_part(&mut model, &mut rig, head, texture(head)?, true)?;
    }
    let radius = model
        .vertices
        .iter()
        .map(|v| Vec3::from(v.pos).length())
        .fold(0., f32::max);
    ensure!(radius > 0. && radius.is_finite(), "mesh.position");
    rig.extent = radius * 2.6;
    model.radius = radius / rig.extent;
    for v in &mut model.vertices {
        v.pos = (Vec3::from(v.pos) / rig.extent).into();
    }
    let mut doc = Document::scene(
        format!("0x{:08X}", actor.id),
        serde_json::json!({
            "$schema":"openscp.lot-asset/1", "packagePreview":true, "actorPreview":true,
            "model":{"lods":[{"instance":actor.id}]}, "units":[],
        }),
    )?;
    doc.extent = rig.extent
        * actor
            .scale
            .filter(|s| s.is_finite() && *s > 0.)
            .unwrap_or(1.);
    if let crate::document::Content::Scene { building, .. } = &mut doc.content {
        *building = Some(Box::new(model));
    }
    if rig.durations.iter().any(|d| *d > 0.) {
        look.rig = Some(Arc::new(rig));
    }
    Ok((doc, look))
}

#[cfg(test)]
mod tests {
    use super::{
        Actor, Look, PalettePixels, Panel, Parts, Resolution, bake, load, package, select,
    };
    use sc_properties::{
        actor_model_chain::{ModelKey, Step},
        vignette::Appearance,
    };

    fn sample() -> (Actor, Parts) {
        (
            Actor {
                id: 0x9e37_79b9 ^ (7 << 12),
                models: vec![],
                templates: vec![],
                appearances: vec![Appearance {
                    body: None,
                    skin: Some(-1),
                    skin_max: None,
                    outfit: Some(-1),
                    outfit_max: None,
                }],
                speed: Some(5.),
                scale: Some(1.),
                animation: None,
                spawn: None,
                destroy: None,
                resource_bind: None,
            },
            Parts {
                bodies: vec![0],
                bodies_max: vec![1],
                heads: vec![2],
                heads_max: vec![3],
                outfits: vec![64],
                outfits_max: vec![65],
            },
        )
    }

    #[test]
    fn actor_visual_inclusive_ranges_and_overrides() {
        let (mut a, p) = sample();
        let l = select(Some(&p), &a, 0).unwrap();
        assert_eq!((l.body, l.head, l.outfit), (1, 3, 65));
        a.appearances[0] = Appearance {
            body: Some(2),
            skin: Some(4),
            skin_max: Some(7),
            outfit: Some(80),
            outfit_max: Some(95),
        };
        let l = select(Some(&p), &a, 2).unwrap();
        assert_eq!(l.body, 2);
        assert!((4..=7).contains(&l.skin) && (80..=95).contains(&l.outfit));
    }

    #[test]
    fn actor_visual_uses_source_ao_and_palette_mask() {
        let source = PalettePixels {
            width: 1,
            height: 1,
            rgba: vec![128, 128, 0, 200],
        };
        let palette = |color: [u8; 4]| PalettePixels {
            width: 256,
            height: 32,
            rgba: color.repeat(256 * 32),
        };
        let body = palette([200, 100, 50, 255]);
        for (alpha, expected) in [(255, [10, 20, 40, 200]), (0, [100, 50, 25, 200])] {
            let pixels = bake(
                &source,
                &body,
                &palette([20, 40, 80, alpha]),
                &Look::default(),
            )
            .unwrap();
            assert_eq!(pixels.as_raw(), &expected);
        }
    }

    #[test]
    #[ignore = "requires DX12 and OPENSCP_DESKTOP_GRAPHICS next to App and Game packages"]
    fn actor_visual_native_body_and_head_loop() {
        use crate::ui::shell::packages::model::asset_pixels::{actor_frames, services};
        let app = services();
        let id = app
            .block_on(package::open_package(
                &app.state,
                package::OpenPackageRequest {
                    path: std::env::var("OPENSCP_DESKTOP_GRAPHICS").unwrap(),
                },
            ))
            .unwrap()
            .package
            .package_id;
        let (a, p) = sample();
        let resolution = Resolution {
            models: vec![],
            steps: vec![Step {
                tgi: ModelKey {
                    type_id: 0x00B1B104,
                    group: 0x40002D00,
                    instance: 0x22706EFA,
                },
                via: String::new(),
                status: String::new(),
                parts: Some(p),
            }],
        };
        let gpu = pollster::block_on(crate::gpu::Gpu::new()).unwrap();
        let view = |variant| {
            let (doc, look) = load(&app, id, &a, &resolution, 0, variant).unwrap();
            let mut panel = Panel::from_doc(Some(gpu.clone()), doc, "Actor".into()).unwrap();
            look.attach(&mut panel);
            assert!(
                look.rig
                    .as_ref()
                    .is_some_and(|r| r.meshes.iter().any(|m| m.is_head)
                        && r.head_bind.is_finite()
                        && r.head_bind.z > 0.)
            );
            actor_frames(&mut panel, variant)
        };
        assert!(view(0) != view(1));
    }
}
