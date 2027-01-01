//! Retain the building, ground, textures, prop instances and render targets
//! while editing Studio overlays. The package inspector always loads normally.
use super::*;

impl Source {
    pub(super) fn same_workbench(&self, next: &Self) -> bool {
        matches!((self, next), (Self::Building(a, ..), Self::Building(b, ..)) if a == b)
    }
}

fn changed(old: &Value, new: &Value, keys: &[&str]) -> bool {
    keys.iter().any(|&key| old[key] != new[key])
}

#[derive(Default, Debug, PartialEq)]
pub(super) struct Changes {
    pub model: bool,
    pub props: bool,
    ground: bool,
    pub decals: bool,
    effects: bool,
    pub guides: bool,
}

fn rows<'a>(scene: &'a Value, kind: &'static str) -> impl Iterator<Item = &'a Value> {
    scene["units"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(move |row| row["kind"] == kind)
}

fn prop_rows(scene: &Value) -> impl Iterator<Item = (Option<usize>, &Value)> {
    scene["units"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, row)| {
            if row["kind"] != "prop" {
                return None;
            }
            let implicit = row["index"].as_u64().or(row["slot"].as_u64()).is_none();
            Some((implicit.then_some(i), row))
        })
}

impl Changes {
    fn between(old: &Value, new: &Value) -> Self {
        let a = &old["editor"]["workbench"];
        let b = &new["editor"]["workbench"];
        Self {
            model: changed(
                a,
                b,
                &[
                    "assetPath",
                    "modelTransform",
                    "materialSlots",
                    "modelRemoved",
                    "nativeLotm",
                    "source",
                ],
            ),
            props: !prop_rows(old).eq(prop_rows(new)),
            ground: changed(a, b, &["lotStyle", "lotSize"]) || old["lot"] != new["lot"],
            decals: old["decalLight"] != new["decalLight"]
                || !rows(old, "decal").eq(rows(new, "decal")),
            effects: !rows(old, "effect").eq(rows(new, "effect")),
            guides: old["units"] != new["units"] || a["paths"] != b["paths"],
        }
    }
}

impl Renderer {
    pub(super) fn refresh_units(
        &mut self,
        app: &Arc<Services>,
        source: &Source,
    ) -> Result<Changes> {
        let Source::Building(root, revision, fields, _) = source else {
            unreachable!()
        };
        let mut next = crate::document::Document::workbench_scene(revision, fields)?;
        let doc = &mut self.scene.editor.doc;
        let Content::Scene {
            json,
            units,
            paths,
            props,
            building: model,
            floor,
            ..
        } = &mut doc.content
        else {
            unreachable!()
        };
        let Content::Scene {
            json: new_json,
            units: new_units,
            ..
        } = &next.content
        else {
            unreachable!()
        };
        let mut delta = Changes::between(json, new_json);
        delta.ground |=
            self.ground_revision != fields["groundRevision"].as_u64().unwrap_or_default();
        let dir = self.package_dir.as_deref();
        let game = dir.map(std::path::Path::new);
        if delta.model {
            *model = Some(crate::document::Document::replacement_model(
                new_json, root, game, doc.extent,
            )?);
            // Decals are clipped against the actual facade triangles.
            delta.decals |= rows(new_json, "decal").next().is_some();
        }
        if delta.props
            || (delta.guides
                && props
                    .as_mut()
                    .is_some_and(|p| !p.remap_units(units, new_units)))
        {
            *props =
                game.and_then(|dir| crate::document::scene_props::load(new_json, new_units, dir));
            delta.props = true;
        }
        if delta.ground {
            crate::scene_floor::attach(
                &mut next,
                root,
                Some(app),
                dir.unwrap_or_default(),
                &Default::default(),
            );
            self.ground_revision = fields["groundRevision"].as_u64().unwrap_or_default();
            doc.size = next.size;
            doc.lot_atlas = next.lot_atlas;
        }
        let Content::Scene {
            json: new_json,
            units: new_units,
            paths: new_paths,
            floor: new_floor,
            ..
        } = next.content
        else {
            unreachable!()
        };
        if delta.ground {
            *floor = new_floor;
            self.ground = floor.as_ref().map_or(0., |f| f.axes[2][2] / doc.extent);
        }
        let overlays = crate::gpu::OverlayChanges {
            grid: delta.model || delta.ground,
            paths: !rows(json, "pathPoint").eq(rows(&new_json, "pathPoint"))
                || json["editor"]["workbench"]["paths"] != new_json["editor"]["workbench"]["paths"],
            props: delta.props,
            lights: !rows(json, "light").eq(rows(&new_json, "light")),
            decals: delta.decals,
            effects: delta.effects,
            spawners: !rows(json, "spawner").eq(rows(&new_json, "spawner")),
        };
        *json = new_json;
        if delta.guides {
            *units = new_units;
            *paths = new_paths;
        }
        let gpu = &self.scene.gpu;
        let painter = &mut self.scene.painter;
        if delta.model {
            painter.refresh_model(gpu, doc)?;
            let bounds = Viewer::from_document(doc).bounds;
            self.span = bounds.map(|[a, b]| {
                let d = (b - a) * doc.extent;
                [d.x as f64, d.y as f64]
            });
            self.center = bounds.map_or(Vec3::ZERO, |[a, b]| (a + b) * 0.5);
            self.building_bounds = crate::gpu::preview_bounds(doc, bounds);
        }
        if delta.ground {
            painter.refresh_ground(gpu, doc)?;
        }
        if delta.props {
            painter.refresh_props(gpu, doc)?;
        }
        if delta.decals {
            building::attach_decals(app, doc);
            painter.refresh_decals(gpu, doc);
        }
        if delta.effects {
            self.scene.effects = None;
            self.playback = building::Playback::Off;
        }
        if overlays != Default::default() {
            painter.refresh_overlays(gpu, doc, self.building_bounds, overlays)?;
        }
        self.scene.editor.show_building = fields["previewHideModel"] != true;
        self.scene.editor.show_ground = fields["previewHideLot"] != true;
        Ok(delta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[::core::prelude::v1::test]
    fn studio_overlay_reuse_detects_package_model_ground_and_prop_changes() {
        let old = json!({"editor":{"workbench":{"assetPath":"tower.lotm"}},"units":[{"kind":"prop","index":1},{"kind":"light"}]});
        let mut next = old.clone();
        next["units"] =
            json!([{"kind":"light","length":2},{"kind":"prop","index":1},{"kind":"pathPoint"}]);
        next["editor"]["workbench"]["paths"] = json!([]);
        assert_eq!(
            Changes::between(&old, &next),
            Changes {
                guides: true,
                ..Default::default()
            }
        );
        for (key, value) in [
            ("assetPath", json!("other")),
            ("lotStyle", json!({})),
            ("modelTransform", json!([1])),
        ] {
            let mut changed = old.clone();
            changed["editor"]["workbench"][key] = value;
            assert_eq!(
                Changes::between(&old, &changed),
                Changes {
                    ground: key == "lotStyle",
                    model: key != "lotStyle",
                    ..Default::default()
                }
            );
        }
        next["units"][1]["scale"] = json!(2);
        assert_eq!(
            Changes::between(&old, &next),
            Changes {
                props: true,
                guides: true,
                ..Default::default()
            }
        );
        next = old.clone();
        next["units"][1] = json!({"kind":"decal"});
        assert_eq!(
            Changes::between(&old, &next),
            Changes {
                decals: true,
                guides: true,
                ..Default::default()
            }
        );
        next = old.clone();
        next["editor"]["workbench"]["writes"] = json!([]);
        assert_eq!(Changes::between(&old, &next), Changes::default());
    }

    #[::core::prelude::v1::test]
    #[ignore = "requires OPENSCP_LAYOUT_FIXTURE, OPENSCP_GAME_DATA, OPENSCP_PREVIEW_TEST_DIR and DX12"]
    fn studio_live_layers_keep_model_and_camera() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        use std::fs;
        let root = PathBuf::from(std::env::var_os("OPENSCP_LAYOUT_FIXTURE").unwrap());
        let tmp = PathBuf::from(std::env::var_os("OPENSCP_PREVIEW_TEST_DIR").unwrap())
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&tmp).unwrap();
        drop(sc_store::Store::open(tmp.join("openscp.db")).unwrap());
        let app = Arc::new(
            Services::open(service::Paths {
                local: tmp.clone(),
                roaming: tmp.clone(),
                resources: tmp,
            })
            .unwrap(),
        );
        let mut json: Value =
            serde_json::from_slice(&fs::read(root.join("asset.lot.json")).unwrap()).unwrap();
        let mut fields = json["editor"]["workbench"].clone();
        fields["gameDirectory"] = json!(std::env::var("OPENSCP_GAME_DATA").unwrap());
        let source = |json: &Value, fields: &Value| {
            Source::Building(
                root.clone(),
                Arc::new(serde_json::to_vec(json).unwrap()),
                fields.clone(),
                false,
            )
        };
        let mut renderer = Renderer::load(
            app.clone(),
            pollster::block_on(Gpu::new()).unwrap(),
            source(&json, &fields),
            &mut None,
        )
        .unwrap();
        let view = View {
            yaw: 0.27,
            zoom: 0.18,
            ..Default::default()
        };
        let paint = |renderer: &mut Renderer| {
            renderer.paint(view, [768, 512]).unwrap();
            renderer.scene.editor.camera.matrix(Vec2::new(768., 512.))
        };
        let camera = paint(&mut renderer);
        let resources = renderer.scene.painter.studio_resources();
        assert!(resources.0.len() > 1, "fixture needs resolved props");
        let uploaded = renderer.scene.painter.uploaded;
        let units = json["units"].as_array_mut().unwrap();
        units.push(json!({"kind":"light","lightType":"Point","transform":{"matrix":[1,0,0,0,1,0,0,0,1,1,2,3]}}));
        let patch = renderer
            .refresh_units(&app, &source(&json, &fields))
            .unwrap();
        assert_eq!(
            patch,
            Changes {
                guides: true,
                ..Default::default()
            }
        );
        assert_eq!(
            renderer.scene.painter.uploaded - uploaded,
            64,
            "only one light symbol"
        );
        assert_eq!(camera, paint(&mut renderer));
        assert_eq!(resources, renderer.scene.painter.studio_resources());
        json["units"].as_array_mut().unwrap().push(json!({"kind":"decal","decalId":{"instance":17},"category":0,
            "decalSource":{"packagePath":"project:decal","artwork":{"profile":"decal-sign","image":{"width":16,"height":16,"data":STANDARD.encode([255u8;1024])},
            "decal":{"colors":["#ffe7a6","#ff737d","#74e6dc","#a9b9ff"],"sign":{"effect":"marquee","speed":1.}}}},
            "scale":14.,"depth":0.5,"transform":{"matrix":[1,0,0,0,0,1,0,1,0,0,-46,110]}}));
        let patch = renderer
            .refresh_units(&app, &source(&json, &fields))
            .unwrap();
        assert_eq!(
            patch,
            Changes {
                guides: true,
                decals: true,
                ..Default::default()
            }
        );
        assert!(
            matches!(&renderer.scene.editor.doc.content,Content::Scene{decals,..} if !decals.is_empty())
        );
        assert_eq!(camera, paint(&mut renderer));
        assert_eq!(resources, renderer.scene.painter.studio_resources());
        fields["groundRevision"] = json!(1);
        let patch = renderer
            .refresh_units(&app, &source(&json, &fields))
            .unwrap();
        assert_eq!(
            patch,
            Changes {
                ground: true,
                ..Default::default()
            }
        );
        assert_eq!(camera, paint(&mut renderer));
        let ground = renderer.scene.painter.studio_resources();
        assert_eq!(resources.0, ground.0);
        assert_ne!(resources.1, ground.1);
        assert!(
            matches!(&renderer.scene.editor.doc.content,Content::Scene{floor:Some(_),decals,..} if !decals.is_empty())
        );
        json["units"]
            .as_array_mut()
            .unwrap()
            .retain(|u| u["kind"] != "prop");
        let patch = renderer
            .refresh_units(&app, &source(&json, &fields))
            .unwrap();
        assert_eq!(
            patch,
            Changes {
                guides: true,
                props: true,
                ..Default::default()
            }
        );
        assert_eq!(camera, paint(&mut renderer));
        assert_eq!(
            renderer.scene.painter.studio_resources(),
            (vec![resources.0[0].clone()], ground.1, ground.2)
        );
        let uploaded = renderer.scene.painter.uploaded;
        json["editor"]["workbench"]["writes"] = json!(["paths", "lights"]);
        assert_eq!(
            renderer
                .refresh_units(&app, &source(&json, &fields))
                .unwrap(),
            Changes::default()
        );
        assert_eq!(renderer.scene.painter.uploaded, uploaded);
    }
}
