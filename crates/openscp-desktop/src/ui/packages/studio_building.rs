//! ModAssetWorkbench.vue:159–188, 1042–1119 and useEffectPreview.ts.
//! Keep playback out of persisted geometry and reuse the package GPU streams.
use super::*;
use sc_properties::{LotUnit, UnitKey, UnitTransform};
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuildingDisplay {
    pub refined: bool,
    pub hour: f32,
    pub powered: bool,
    pub relief: bool,
    pub neon: bool,
    pub particles: bool,
}
impl Default for BuildingDisplay {
    fn default() -> Self {
        Self {
            refined: false,
            hour: 12.,
            powered: true,
            relief: false,
            neon: false,
            particles: false,
        }
    }
}
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Playback {
    #[default]
    Off,
    Loading,
    Ready,
    Limited,
    Unavailable,
}
fn transform(row: &Value) -> Option<UnitTransform> {
    let matrix: [f32; 12] = serde_json::from_value(row["transform"]["matrix"].clone()).ok()?;
    Some(UnitTransform { matrix })
}

pub(super) fn attach_decals(app: &Services, doc: &mut crate::document::Document) {
    let Content::Scene {
        json,
        building,
        decals,
        ..
    } = &mut doc.content
    else {
        return;
    };
    let mut rows = Vec::new();
    let mut textures = Vec::new();
    let mut cache = std::collections::HashMap::new();
    for (index, row) in json["units"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|u| u["kind"] == "decal")
        .enumerate()
    {
        let (Some(matrix), Some(scale)) = (transform(row), row["scale"].as_f64()) else {
            continue;
        };
        let request = json!({"source":row["decalSource"],"id":row["decalId"],"placement":false});
        let key = request.to_string();
        let resolved = cache.entry(key).or_insert_with(|| {
            if !row["decalSource"]["artwork"].is_null() {
                return artwork(row);
            }
            let req = serde_json::from_value(request).ok()?;
            app.block_on(service::decal_library::resolve_workbench_decal(
                &app.state, req,
            ))
            .ok()
            .map(|d| d.into_texture())
        });
        let Some(mut tex) = resolved.clone() else {
            continue;
        };
        let category = row["category"].as_u64().unwrap_or(0) as usize;
        tex.category = category as u32;
        tex.index = index as u32;
        textures.push(tex);
        rows.push(LotUnit::Decal {
            category,
            index,
            transform: Some(matrix),
            scale: Some(scale as f32),
            depth: row["depth"].as_f64().map(|v| v as f32),
            material_data: serde_json::from_value(row["materialData"].clone()).ok(),
            fields: vec![],
        });
    }
    let vertices = building.as_ref().map_or(&[][..], |m| m.vertices.as_slice());
    let light = serde_json::from_value(json["decalLight"].clone()).ok();
    *decals = crate::asset_surface::project_decals(&rows, &textures, light, vertices, doc.extent);
}

// projectDecals.ts::resolveArtwork and decalAppearance.ts. The four
// channels are independent masks, including the PNG alpha channel.
fn artwork(row: &Value) -> Option<package::DecalUnitTextureDto> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use image::ImageEncoder;
    let src = &row["decalSource"];
    let schema = &src["artwork"];
    let sign = match schema["profile"].as_str()? {
        "decal-sign" => true,
        "decal-graffiti" => false,
        _ => return None,
    };
    let dim = |name: &str| {
        schema["image"][name]
            .as_u64()
            .filter(|v| (1..=1024).contains(v))
            .map(|n| n as u32)
    };
    let (w, h) = (dim("width")?, dim("height")?);
    let data = schema["image"]["data"]
        .as_str()
        .filter(|v| v.len() <= 5592408)?;
    let mut rows = STANDARD.decode(data).ok()?;
    if rows.len() != w as usize * h as usize * 4 {
        return None;
    }
    let settings = &schema["decal"];
    let axis = if sign && settings["sign"]["effect"] == "marquee" {
        if settings["sign"]["axis"] == "vertical" {
            -1.
        } else {
            1.
        }
    } else {
        0.
    };
    let mut colors = Vec::with_capacity(4);
    for i in 0..4 {
        if settings["layers"][i]["visible"] == false {
            for pixel in rows.chunks_exact_mut(4) {
                pixel[i] = 0;
            }
        }
        let code = settings["colors"][i]
            .as_str()
            .filter(|v| v.is_ascii() && v.starts_with('#') && v.len() == 7)?;
        let mut rgba = vec![0f32; 4];
        for j in 0..3 {
            let c = u8::from_str_radix(&code[1 + j * 2..3 + j * 2], 16).ok()? as f32 / 255.;
            rgba[j] = if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            };
        }
        rgba[3] = 2. * axis * (60. + 0.3 * i as f32);
        colors.push(rgba);
    }
    if !rows.iter().any(|v| *v != 0) {
        return None;
    }
    let mut png = vec![];
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&rows, w, h, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(package::DecalUnitTextureDto {
        colors: Some(colors),
        blend: None,
        category: if sign { 0 } else { 1 },
        index: 0,
        id_instance: row["decalId"]["instance"].as_u64()? as u32,
        atlas_instance: src["atlas"]["instance"].as_u64().map(|x| x as u32),
        width: Some(w),
        height: Some(h),
        aspect_ratio: Some(w as f32 / h as f32),
        png: Some(STANDARD.encode(png)),
        error: None,
        material_instance: Some(if sign { 0x73684efc } else { 0xe5390a98 }),
        shader_def_instance: None,
        variant: None,
        quantized: false,
    })
}
fn effect_units(json: &Value) -> Vec<LotUnit> {
    json["units"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|u| u["kind"] == "effect")
        .enumerate()
        .filter_map(|(index, u)| {
            let transform = transform(u)?;
            let key = &u["effectId"];
            let effect_id = key["instance"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .map(|instance| UnitKey {
                    instance,
                    group: key["group"].as_u64().unwrap_or(0) as u32,
                    type_id: key["typeId"].as_u64().unwrap_or(0) as u32,
                });
            Some(LotUnit::Effect {
                index,
                transform: Some(transform),
                effect_id,
                external_id: None,
                enabled: u["enabled"].as_bool(),
                fields: vec![],
            })
        })
        .collect()
}
impl Renderer {
    pub(super) fn apply_display(&mut self, app: &Arc<Services>, display: BuildingDisplay) {
        let scene = &mut self.scene;
        let ed = &mut scene.editor;
        ed.white_model = !display.refined;
        ed.time_of_day = if display.refined {
            display.hour.clamp(0., 24.)
        } else {
            12.
        };
        ed.powered = !display.refined || display.powered;
        ed.relief = display.refined && display.relief;
        ed.neon_anim = false;
        ed.effect_playback = false;
        let Content::Scene { json, decals, .. } = &ed.doc.content else {
            return;
        };
        ed.neon_anim = display.refined
            && display.neon
            && ed.show_decals
            && decals
                .iter()
                .any(|d| matches!(d.material[4][3] as u8, 1 | 4));
        if !display.refined || !display.particles || !ed.show_effects {
            self.playback = Playback::Off;
            return;
        }
        if scene.effects.is_none() && self.playback != Playback::Unavailable {
            let units = effect_units(json);
            if !units.iter().any(|u| {
                matches!(
                    u,
                    LotUnit::Effect {
                        effect_id: Some(_),
                        ..
                    }
                )
            }) {
                self.playback = if units.is_empty() {
                    Playback::Off
                } else {
                    Playback::Unavailable
                };
                return;
            }
            scene.effects = self.package_dir.as_ref().and_then(|dir| {
                studio_tools::scope::acquire(app, dir.clone(), false, |scope| {
                    Ok(scope
                        .packages
                        .first()
                        .and_then(|p| asset_scene::Effects::load_units(app, p.package_id, &units)))
                })
                .ok()
                .flatten()
            });
        }
        self.playback = match &scene.effects {
            Some(e) if e.limited => Playback::Limited,
            Some(_) => Playback::Ready,
            None => Playback::Unavailable,
        };
        ed.effect_playback = scene.effects.is_some();
    }
}
impl Stage {
    pub fn particle_status(&self, l: Locale) -> Option<&'static str> {
        match self.0.lock().ok()?.playback {
            Playback::Loading => Some(l.t("正在加载粒子效果数据", "Loading particles…")),
            Playback::Unavailable => Some(l.t(
                "效果定义不可用，保留标记",
                "Effects unavailable. Showing markers.",
            )),
            Playback::Limited => {
                Some(l.t("部分效果仅可近似预览", "Some effects are approximated."))
            }
            Playback::Ready => Some(l.t("粒子效果播放中", "Playing particles")),
            Playback::Off => None,
        }
    }
    pub fn render_stats(&self) -> (u64, f64) {
        let state = self.0.lock().unwrap();
        (state.frames, state.elapsed_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Arc, BuildingDisplay, Content, Gpu, PathBuf, Renderer, Services, Source, View, service,
    };
    fn frame(
        stage: &mut Renderer,
        config: BuildingDisplay,
        app: &Arc<Services>,
        label: &str,
    ) -> Vec<u8> {
        stage.apply_display(app, config);
        let image = stage.paint(View::default(), [864, 640]).unwrap();
        let mut rgba = image.as_bytes(0).unwrap().to_vec();
        for pixel in rgba.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        if let Some(dir) = std::env::var_os("OPENSCP_BUILDING_SHOTS") {
            image::save_buffer(
                PathBuf::from(dir).join(format!("{label}.png")),
                &rgba,
                864,
                640,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        rgba
    }
    fn changed(a: &[u8], b: &[u8]) -> usize {
        a.chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count()
    }
    #[test]
    #[ignore = "requires original game packages + DX12"]
    fn studio_building_animated_signs_effects_and_power() {
        let data = PathBuf::from(std::env::var_os("OPENSCP_GAME_DATA").unwrap());
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp/studio-recheck-20261231/assets")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        drop(sc_store::Store::open(root.join("openscp.db")).unwrap());
        let app = Arc::new(
            Services::open(service::Paths {
                local: root.clone(),
                roaming: root.clone(),
                resources: root.clone(),
            })
            .unwrap(),
        );
        let gpu = pollster::block_on(Gpu::new()).unwrap();
        let open = |instance| {
            Renderer::load(
                app.clone(),
                gpu.clone(),
                Source::Property(
                    data.join("SimCity_Game.package"),
                    [sc_properties::PROPERTY_RESOURCE_TYPE, 0x40E1C000, instance],
                    false,
                ),
                &mut None,
            )
            .unwrap()
        };
        let mut power = open(0x94C243EB);
        let white = frame(&mut power, BuildingDisplay::default(), &app, "default");
        let default_stats = power.scene.painter.frame_stats;
        let mut d = BuildingDisplay {
            refined: true,
            ..Default::default()
        };
        let day = frame(&mut power, d, &app, "day");
        let visible = power.scene.painter.frame_stats;
        assert!(visible.calls > 0 && visible.triangles > 0 && visible.programs() > 0);
        assert!(visible.geometries > 0 && visible.textures > 0);
        d.hour = 22.5;
        let night = frame(&mut power, d, &app, "night");
        d.powered = false;
        let off = frame(&mut power, d, &app, "power-off");
        eprintln!(
            "default/refined={} day/night={} power={}",
            changed(&white, &day),
            changed(&day, &night),
            changed(&night, &off)
        );
        assert!(changed(&white, &day) > 0);
        assert!(changed(&day, &night) > 0);
        assert!(changed(&night, &off) > 0);
        d.powered = true;
        d.particles = true;
        // update() transfers the decoded PNGs to GPU-owned texture views on
        // the first paint. Count source maps before that ownership transfer.
        power.apply_display(&app, d);
        let (resolved, maps, _, _) = power.scene.effects.as_mut().unwrap().sample(0);
        let first = frame(&mut power, d, &app, "particles-start");
        assert!(power.scene.editor.effect_playback);
        let (_, _, live, _) = power.scene.effects.as_mut().unwrap().sample(8);
        let later = frame(&mut power, d, &app, "particles-later");
        eprintln!(
            "resolved={resolved} maps={maps} live={live} changed={}",
            changed(&first, &later)
        );
        assert!(resolved > 0 && maps > 0 && live > 0 && changed(&first, &later) > 0);
        let animated = power.scene.painter.frame_stats;
        eprintln!(
            "Colour pass: visible={visible:?} animated={animated:?} pipelines={}/{}",
            visible.programs(),
            animated.programs()
        );
        assert!(animated.calls > visible.calls && animated.programs() > visible.programs());
        let restored = frame(
            &mut power,
            BuildingDisplay::default(),
            &app,
            "default-restored",
        );
        assert!(!power.scene.editor.effect_playback && !power.scene.editor.neon_anim);
        assert_eq!(changed(&white, &restored), 0);
        assert_ne!(default_stats, visible);
        assert_eq!(power.scene.painter.frame_stats, default_stats);
        drop(power);
        let mut sign = open(0x457EA9DB);
        d.particles = false;
        d.neon = true;
        let _ = frame(&mut sign, d, &app, "casino");
        assert!(sign.scene.editor.neon_anim);
        if let Content::Scene { json, decals, .. } = &sign.scene.editor.doc.content {
            assert!(!decals.is_empty());
            assert!(
                json["units"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|u| u["kind"] == "spawner")
            );
        } else {
            panic!();
        }
        // A native SDF material may be steady (materialData.y = 0).
        // Use an authored marquee whose four independent channels all
        // contain real mask data and whose speed is explicitly nonzero.
        drop(sign);
        let model = PathBuf::from(std::env::var_os("OPENSCP_STUDIO_MODEL").unwrap());
        std::fs::copy(model, root.join("sign.lotm")).unwrap();
        use base64::{Engine, engine::general_purpose::STANDARD};
        use serde_json::json;
        let mut mask = vec![0u8; 64 * 32 * 4];
        for (i, pixel) in mask.chunks_exact_mut(4).enumerate() {
            pixel[(i / 64) / 8] = 255;
        }
        let schema = json!({"profile":"decal-sign","image":{"width":64,"height":32,"data":STANDARD.encode(mask)},"decal":{"colors":["#ffe7a6","#ff737d","#74e6dc","#a9b9ff"],"sign":{"axis":"horizontal","speed":1.0,"effect":"marquee"}}});
        let doc = json!({"$schema":"openscp.lot-asset/1","units":[{
            "kind":"decal","decalSource":{"packagePath":"project:decal","atlas":{"instance":17},"artwork":schema},
            "decalId":{"typeId":0,"group":0,"instance":17},"category":0,"scale":14.0,"depth":0.5,
            "materialData":[0.4,1.,0.1],"transform":{"matrix":[1,0,0,0,0,1,0,1,0,0,-46,110]}
        }]});
        let fields = json!({"source":"lotm","assetPath":"sign.lotm","lotSize":[73,72]});
        let source = Source::Building(
            root,
            Arc::new(serde_json::to_vec(&doc).unwrap()),
            fields,
            false,
        );
        let mut studio = Renderer::load(app.clone(), gpu, source, &mut None).unwrap();
        let start = frame(&mut studio, d, &app, "sign-start");
        assert!(studio.scene.editor.neon_anim);
        let ed = &studio.scene.editor;
        let Content::Scene { decals, .. } = &ed.doc.content else {
            panic!()
        };
        let selection = super::hit::Picking::collect(&ed.doc).unwrap();
        let camera = ed.camera.matrix(glam::Vec2::new(864., 640.));
        let centroid = decals[0].vertices[..3]
            .iter()
            .map(|v| glam::Vec3::from(v.position))
            .sum::<glam::Vec3>()
            / (3. * ed.doc.extent);
        let pointer = camera.project_point3(centroid).truncate();
        let (found, _) = selection
            .nearest(
                camera,
                pointer,
                ed.white_model,
                &[],
                glam::Vec2::new(864., 640.),
            )
            .unwrap();
        assert_eq!(found, ("decal".into(), 0));
        eprintln!("Animated authored sign projection hit {found:?} at {pointer:?}");
        let mut n = 0;
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_millis(73));
            let later = frame(&mut studio, d, &app, "sign-later");
            n = changed(&start, &later);
            if n > 0 {
                break;
            }
        }
        eprintln!("Authored marquee changed={n}");
        assert!(n > 0);
        d.neon = false;
        let still = frame(&mut studio, d, &app, "sign-steady");
        assert!(!studio.scene.editor.neon_anim);
        assert_eq!(
            changed(&still, &frame(&mut studio, d, &app, "sign-steady-later")),
            0
        );
    }
}
