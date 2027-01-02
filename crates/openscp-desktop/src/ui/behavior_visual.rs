//! Opt-in smoke for real imported building states, isolated by Studio::smoke_shell.
use super::*;

impl Studio {
    pub(in crate::ui::shell) fn studio_asset_visual(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(page) = std::env::var("OPENSCP_ASSET_VISUAL") else {
            return;
        };
        assert!(self.smoke && self.shell_test);
        let b = self.shell.flow.behavior.as_mut().expect("asset editor");
        let project = b.project.clone();
        let mut data = b.draft.data.clone();
        let l = self.language;
        add(&mut data, INFO, l).unwrap();
        let key = add(&mut data, "park", l).unwrap();
        let sheet = (page == "leaf").then(|| fields::sheet::Leaf::open(&data, &key, w, cx, l));
        let base = b.base.clone();
        let effects = page == "effects";
        let file = PathBuf::from(
            std::env::var_os("OPENSCP_STUDIO_MODEL").expect("Select a .lotm fixture"),
        );
        self.service(
            cx,
            move |a| {
                let model = imports::imported(a, &project, Binding::Model(0), file, l)?;
                Binding::Model(0).apply(&mut data, Some(&model));
                parts::place(&mut data, parts::light("Spot"), [5., -1., 5.]);
                parts::place(&mut data, parts::light("Point"), [-5., -1., 5.]);
                if effects {
                    let dir=std::env::var("OPENSCP_GAME_DATA").unwrap_or_default();
                    let effect=studio_tools::scope::acquire(a,dir,false,|scope|{
                        let package=scope.packages.iter().find(|p|p.path.ends_with("SimCity_Game.package")).ok_or_else(||support::invalid("SimCity_Game.package"))?;
                        let request=serde_json::from_value(json!({"packageId":package.package_id,"tgi":{"typeId":sc_properties::PROPERTY_RESOURCE_TYPE,"group":0x40E1C000u32,"instance":0x94C243EBu32}})).map_err(support::invalid)?;
                        let session=a.block_on(service::package_service::read_asset_viewer_session(&a.state,request))?;
                        session.units.iter().find_map(|unit|if let sc_properties::LotUnit::Effect{effect_id:Some(key),..}=unit{Some(json!({"kind":"effect","effectId":{"typeId":key.type_id,"group":key.group,"instance":key.instance},"enabled":true,"fields":[]}))}else{None}).ok_or_else(||support::invalid("effectId"))
                    })?;
                    parts::place(&mut data,effect,[0.,-42.,24.]);
                }
                let path = paths::create(&mut data, "pedestrian");
                let edge = data["lotSize"][1].as_f64().unwrap_or(32.) as f32 * 0.5;
                for point in [[0., edge, 0.], [0., edge * 0.5, 0.], [0., 0., 0.]] {
                    paths::append(&mut data, path, point);
                }
                let (base, report) = workflow::check_behavior(a, &project, &base, data, true)
                    .map_err(support::invalid)?;
                let assets = Panel::load(a, &project, &base);
                Ok((base, report, assets))
            },
            move |s, (base, report, mut assets), cx| {
                let b = s.shell.flow.behavior.as_mut().unwrap();
                b.draft = Draft::new(base.authored.clone());
                b.base = base;
                b.report = Some(report);
                assets.editing_primary = true;
                if matches!(page.as_str(), "refined" | "night" | "effects" | "display") {
                    assets.render.refined = true;
                    assets.render.hour = if page == "night" { 22.5 } else { 12. };
                    assets.render.relief = true;
                    assets.render.neon = true;
                    assets.render.particles = true;
                }
                assets.section = match page.as_str() {
                    "behavior" | "leaf" => Section::Logic,
                    "building" => Section::Properties,
                    "lot" => Section::Model,
                    "material" => Section::Material,
                    "library" | "performance" => Section::Parts,
                    "schema" => Section::Schema,
                    "panel" => Section::Panels,
                    "menu" => Section::Menu,
                    _ => Section::Scene,
                };
                if page == "batch" {
                    assets.locked = false;
                    b.draft.data["lotSize"] = json!([86.,122.]);
                    assets.camera.zoom = 1.45;
                    assets.camera.pan = Vec2::new(0.34, 3.04);
                    for i in 0..6 {
                        parts::place(&mut b.draft.data, json!({"kind":"prop","resourceId":0x0ab4dfe2,"bin":0,"fields":[]}), [i as f32 * 8.-20., -36., 0.]);
                    }
                    b.assets = assets;
                    for i in 0..6 {
                        batch::choose(b, inspector::Unit::Pending(i), i>0, false, &[]);
                    }
                    b.assets.tools.mode=1;
                    s.scene_command("c",cx);
                    s.scene_command("v",cx);
                    // Show the two rows apart in the isolated visual fixture.
                    s.edit_behavior(cx, |b, _| {
                        b.mutate(|d| {
                            for i in 6..12 {
                                d.data["pendingScene"]["units"][i]["transform"]["matrix"][10] = json!(-51.);
                            }
                        })
                    });
                    return;
                }
                if page == "performance" {
                    assets.parts.kind = 3;
                    assets.parts.performance = 1;
                }
                assets.inspector.tab = match page.as_str() {
                    "transform" => 1,
                    "metadata" => 2,
                    "render" => 3,
                    _ => 0,
                };
                if effects {
                    assets.inspector.selected=Some(inspector::Unit::Saved(0));
                } else if page != "scene" {
                    assets.inspector.selected = Some(inspector::Unit::Light(0))
                }
                assets.sheet = sheet;
                if assets.section == Section::Logic {
                    b.draft.selected = nodes(&b.draft.data)
                        .iter()
                        .find(|n| n["kind"] == CORE)
                        .map(id)
                        .unwrap()
                        .into();
                }
                b.assets = assets;
                if page == "panel" {
                    panels::custom(s, cx);
                }
                if page == "render" {
                    inspector::telemetry::load(s, cx);
                }
            },
        )
    }
}
