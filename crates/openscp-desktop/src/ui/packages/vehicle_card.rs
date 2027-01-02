//! SemanticCard.vue, MeshPreview.vue and TransportDescription.vue.
use super::*;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
use gpui_component::{
    Sizable,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
    switch::Switch,
};

#[derive(Default)]
pub(super) struct Viewer {
    links: Arc<asset_scene::Siblings>,
    active: usize,
    textured: bool,
    light: Option<[Entity<SliderState>; 2]>,
}

impl State {
    pub(in super::super) fn model_sources(
        &self,
    ) -> (
        Option<Arc<asset_scene::Prepared>>,
        Arc<asset_scene::Siblings>,
    ) {
        (self.scene.clone(), self.vehicle.links.clone())
    }
    pub(in super::super) fn vehicle_open(&self) -> bool {
        self.vehicle.light.is_some()
    }
    pub(in super::super) fn vehicle_light(&self, cx: &App) -> Option<[f32; 2]> {
        let [a, b] = self.vehicle.light.as_ref()?;
        Some([a.read(cx).value().start(), b.read(cx).value().start()])
    }
}
impl model::Panel {
    pub(in super::super) fn init_mesh_light(&mut self, cx: &mut Context<Studio>) {
        self.mesh_light = Some([slider(0., 360., 45., cx), slider(5., 175., 55., cx)]);
    }
    pub(in super::super) fn mesh_light_controls(&self, p: Palette) -> Option<Div> {
        self.mesh_light
            .as_ref()
            .map(|sliders| light_controls(sliders, p).px_2().py_1())
    }
    pub(in super::super) fn mesh_light_angles(&self, cx: &App) -> Option<[f32; 2]> {
        let [a, b] = self.mesh_light.as_ref()?;
        Some([a.read(cx).value().start(), b.read(cx).value().start()])
    }
}

fn light_controls(sliders: &[Entity<SliderState>; 2], p: Palette) -> Div {
    let l = p.language;
    let mut body = stack().w_full().gap_1().flex_none();
    for (i, label) in [
        l.t("光源方位", "Light azimuth"),
        l.t("光源仰角", "Light elevation"),
    ]
    .into_iter()
    .enumerate()
    {
        body = body.child(
            row()
                .flex_none()
                .gap_2()
                .child(muted(p, label).flex_1())
                .child(
                    div()
                        .min_w(px(80.))
                        .max_w(px(160.))
                        .flex_1()
                        .child(Slider::new(&sliders[i])),
                ),
        );
    }

    body
}

fn slider(min: f32, max: f32, value: f32, cx: &mut Context<Studio>) -> Entity<SliderState> {
    let slider = cx.new(|_| {
        SliderState::new()
            .min(min)
            .max(max)
            .step(1.)
            .default_value(value)
    });
    cx.subscribe(
        &slider,
        |s, slider, SliderEvent::Change(_): &SliderEvent, cx| {
            if s.shell
                .browser
                .deck
                .prop
                .vehicle
                .light
                .as_ref()
                .is_some_and(|v| v.contains(&slider))
                || s.shell
                    .browser
                    .deck
                    .model
                    .as_ref()
                    .and_then(|m| m.mesh_light.as_ref())
                    .is_some_and(|v| v.contains(&slider))
            {
                s.package_camera(|_| {}, cx);
            }
        },
    )
    .detach();
    slider
}

impl Studio {
    pub(super) fn close_vehicle_card(&mut self, cx: &mut Context<Self>) {
        let d = &mut self.shell.browser.deck;
        if d.prop.vehicle.light.take().is_none() {
            return;
        }
        d.prop.vehicle.links = Arc::default();
        d.loading = None;
        if let Some(m) = d.model.take() {
            m.release(cx);
        }
        cx.notify();
    }
    fn select_vehicle(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let b = &mut self.shell.browser;
        let Some((package_id, _)) = b.selected() else {
            return;
        };
        let Some(Card::Vehicle { models, .. }) = b.props.as_ref().and_then(|v| v.card.as_ref())
        else {
            return;
        };
        let Some(k) = models.get(i) else {
            return;
        };
        let tgi = key_ref(k);
        let target = b
            .deck
            .prop
            .models
            .iter()
            .find(|(_, m)| m.tgi.instance == tgi.instance && m.tgi.type_id == tgi.type_id)
            .map(|(_, m)| m.clone())
            .unwrap_or(package::LodModelRef { package_id, tgi });
        let name = format!("0x{:08X}", target.tgi.instance);
        let state = &mut b.deck.prop.vehicle;
        let links = state.links.clone();
        state.active = i;
        state
            .light
            .get_or_insert_with(|| [slider(0., 360., 45., cx), slider(5., 175., 55., cx)]);
        if let Some(old) = b.deck.model.take() {
            old.release(cx);
        }
        let gpu = self.gpu.clone();
        self.load_preview(
            false,
            None,
            cx,
            move |a| {
                let target = links.resolve(app, package_id, target);
                model::Panel::open(a, gpu, target, None, name).map_err(support::invalid)
            },
            |s, mut panel, _| {
                if s.gpu.is_none() {
                    s.gpu = panel.gpu();
                }
                let d = &mut s.shell.browser.deck;
                panel.white = !d.prop.vehicle.textured;
                d.model = Some(panel);
            },
        );
    }
}

fn key_text(t: &Tgi) -> String {
    format!("0x{:08X}:0x{:08X}:0x{:08X}", t.type_id, t.group, t.instance)
}
fn model_text(l: Locale, i: usize, k: &SemanticKeyRef) -> String {
    format!(
        "{} {} · {}",
        l.t("模型", "Model"),
        i + 1,
        key_text(&key_ref(k))
    )
}
fn selector(studio: &Studio, models: &[SemanticKeyRef], p: Palette, cx: &Context<Studio>) -> Div {
    let d = &studio.shell.browser.deck;
    let active = d.prop.vehicle.active;
    let labels = models
        .iter()
        .enumerate()
        .map(|(i, k)| model_text(p.language, i, k))
        .collect::<Vec<_>>();
    let owner = cx.weak_entity();
    let generation = d.generation;
    let choose = Button::new("vehicle-model")
        .map(crate::ui::pressable)
        .small()
        .label(labels[active].clone())
        .dropdown_caret(true)
        .dropdown_menu(move |mut menu, _, _| {
            for (i, label) in labels.iter().enumerate() {
                let owner = owner.clone();
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(i == active)
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |s, cx| {
                                let d = &s.shell.browser.deck;
                                if d.generation == generation
                                    && d.prop.vehicle_open()
                                    && d.prop.vehicle.active != i
                                {
                                    s.select_vehicle(i, cx);
                                }
                            });
                        }),
                );
            }
            menu
        });
    row()
        .min_w_0()
        .flex_none()
        .debug_selector(|| "vehicle-selector".into())
        .child(choose)
}
fn controls(studio: &Studio, p: Palette, cx: &Context<Studio>) -> Div {
    let d = &studio.shell.browser.deck;
    let l = p.language;
    let open = d.prop.vehicle_open();
    let active = d.prop.vehicle.active;
    row()
        .flex_none()
        .flex_wrap()
        .gap_1()
        .child(
            ctl(
                "vehicle-list",
                l.t("列表", "List"),
                !open,
                cx,
                |s, _, cx| s.close_vehicle_card(cx),
            )
            .debug_selector(|| "vehicle-list".into()),
        )
        .child(
            ctl(
                "vehicle-3d",
                l.t("3D 预览", "3D preview"),
                open,
                cx,
                move |s, _, cx| {
                    let d = &s.shell.browser.deck;
                    if !d.prop.vehicle_open()
                        || d.loading.as_ref().is_some_and(|v| v.failed())
                        || d.model.is_none() && d.loading.is_none()
                    {
                        s.select_vehicle(active, cx);
                    }
                },
            )
            .debug_selector(|| "vehicle-3d".into()),
        )
        .child(
            row()
                .ml_1()
                .gap_2()
                .child(
                    div().debug_selector(|| "vehicle-texture".into()).child(
                        Switch::new("vehicle-texture")
                            .small()
                            .checked(d.prop.vehicle.textured)
                            .on_click(cx.listener(|s, value: &bool, _, cx| {
                                s.shell.browser.deck.prop.vehicle.textured = *value;
                                s.package_camera(|m| m.white = !*value, cx);
                                cx.notify();
                            })),
                    ),
                )
                .child(l.t("显示车辆贴图", "Show vehicle textures")),
        )
}
pub(super) fn view(studio: &Studio, card: &Card, p: Palette, cx: &Context<Studio>) -> Div {
    let Card::Vehicle {
        parent,
        name,
        models,
        light_count,
        light_names,
        details,
    } = card
    else {
        return stack();
    };
    let d = &studio.shell.browser.deck;
    let l = p.language;
    let mut body = scroll("vehicle-card")
        .px_3()
        .py_2()
        .gap_2()
        .text_size(px(12.));
    let key_of = |v: &sc_properties::vignette::Reference| Tgi {
        type_id: v.type_id,
        group: v.group_id,
        instance: v.instance_id,
    };
    if models.is_empty() {
        let links = details
            .graphics
            .iter()
            .map(key_of)
            .chain(parent.iter().map(key_ref))
            .collect::<Vec<_>>();
        let (heading, hint) = if !details.effects.is_empty() {
            (
                l.t("运输效果配置", "Transport effects"),
                l.t(
                    "此记录包含运输效果与触发配置，未声明可直接预览的模型。",
                    "This record defines transport effects and triggers without a direct model.",
                ),
            )
        } else {
            (
                l.t("未声明直接模型", "No direct model declared"),
                if links.is_empty() {
                    l.t(
                        "当前记录未提供直接模型引用。可在属性表查看模拟或行为参数。",
                        "Inspect the property table for simulation and behavior parameters.",
                    )
                } else {
                    l.t(
                        "模型可能由父级或图形包装引用提供。",
                        "The parent or graphics wrapper may provide a model for this record.",
                    )
                },
            )
        };
        body = body.child(title(p, heading)).child(muted(p, hint));
        if !links.is_empty() {
            body = body.child(actors::references(studio, links, p, cx));
        }
    } else {
        body = body.child(controls(studio, p, cx));
        if let Some(sliders) = &d.prop.vehicle.light {
            if let Some(m) = &d.model {
                body = body.child(light_controls(sliders, p));
                let mut frame = stack()
                    .debug_selector(|| "vehicle-canvas".into())
                    .flex_none()
                    .w_full()
                    .min_h(px(180.))
                    .max_h(px(320.))
                    .border_1()
                    .rounded(px(4.))
                    .border_color(rgb(p.line))
                    .overflow_hidden();
                frame.style().aspect_ratio = Some(16. / 9.);
                body = body
                    .child(frame.child(studio.package_stage(m, p, cx)))
                    .child(
                        row()
                            .flex_none()
                            .gap_1()
                            .child(ctl(
                                "vehicle-reset",
                                l.t("复位", "Reset"),
                                false,
                                cx,
                                |s, _, cx| s.package_camera(|m| m.camera = m.home, cx),
                            ))
                            .child(ctl(
                                "vehicle-expand",
                                l.t("全屏", "Fullscreen"),
                                false,
                                cx,
                                |s, w, cx| s.expand_package_model(w, cx),
                            )),
                    );
            } else if let Some(error) = d.loading.as_ref().and_then(|v| v.error()) {
                body = body.child(crate::ui::feedback::banner(p, error));
            } else if d.loading.is_some() {
                body = body.child(
                    stack()
                        .flex_none()
                        .h(px(180.))
                        .justify_center()
                        .items_center()
                        .child(model_loading::logo(p)),
                );
            } else {
                body = body
                    .child(title(p, l.t("载具模型不可用", "Vehicle model unavailable")))
                    .child(muted(
                        p,
                        l.t(
                            "该模型的网格资源不在当前包内，或无法解码",
                            "The mesh is missing from this package or could not be decoded.",
                        ),
                    ));
            }
            if models.len() > 1 {
                body = body.child(selector(studio, models, p, cx));
            }
            if let Some(parent) = parent {
                body = body.child(semantic_card::footer(studio, p, parent));
            }
            return stack().flex_1().child(body);
        }
    }
    if !name.is_empty() {
        body = body.child(title(p, text_ref(name).replace('\n', " ")));
    }
    if let Some(n) = light_count.filter(|n| *n > 0) {
        body = body.child(muted(
            p,
            if l.0 {
                format!("{n} lights")
            } else {
                format!("车灯 {n} 个")
            },
        ));
    }
    body = body.children(light_names.iter().cloned().map(|s| div().child(s)));
    if !models.is_empty() {
        body = body
            .child(title(p, l.t("模型引用", "Model references")))
            .children(
                models
                    .iter()
                    .enumerate()
                    .map(|(i, m)| div().child(model_text(l, i, m))),
            );
    }
    for (title_text, keys) in [
        (l.t("效果引用", "Effect references"), &details.effects),
        (l.t("效果触发槽位", "Effect trigger slots"), &details.sinks),
        (
            l.t("图形包装引用", "Graphics wrapper references"),
            &details.graphics,
        ),
    ] {
        if !keys.is_empty() {
            body = body.child(title(p, title_text)).children(
                keys.iter()
                    .map(|k| div().font_family("Consolas").child(key_text(&key_of(k)))),
            );
        }
    }
    if let Some(parent) = parent {
        body = body.child(semantic_card::footer(studio, p, parent));
    }
    stack().flex_1().child(body)
}

#[cfg(all(
    test,
    feature = "shell-smoke",
    feature = "overview-tests",
    debug_assertions
))]
mod tests {
    use super::{Card, Props, SemanticKeyRef, Tgi, model, package, px, rows};
    #[test]
    #[ignore = "requires OPENSCP_DESKTOP_GRAPHICS and SimCity_Game.package"]
    fn vehicle_card_sibling_survives_export_and_releases_afterwards() {
        let app = model::asset_pixels::services();
        let graphics =
            std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
        let source = app
            .block_on(package::open_package(
                &app.state,
                package::OpenPackageRequest {
                    path: graphics
                        .with_file_name("SimCity_Game.package")
                        .display()
                        .to_string(),
                },
            ))
            .unwrap()
            .package
            .package_id;
        let prop = super::State::default();
        let key = Tgi {
            type_id: rows::RW4,
            group: 0,
            instance: 0xCA265D8B,
        };
        let target = prop.vehicle.links.resolve(
            app.clone(),
            source,
            package::LodModelRef {
                package_id: source,
                tgi: key.clone(),
            },
        );
        assert_ne!(source, target.package_id);
        assert_eq!(target.tgi, key);
        assert_eq!(
            app.package(target.package_id)
                .unwrap()
                .path()
                .canonicalize()
                .unwrap(),
            graphics.canonicalize().unwrap()
        );
        let probe = prop.model_sources();
        drop(prop);
        use super::slots::vehicle_export::Slots;
        use crate::ui::shell::packages::mesh;
        use std::{fs, path::PathBuf};

        let slots = {
            let file = app.package(target.package_id).unwrap();
            let id: dbpf::ResourceId = target.tgi.clone().into();
            let i = file.entries().iter().position(|r| r.id == id).unwrap();
            let doc = crate::document::entry_with_state(&file, i, Some(&app.state)).unwrap();
            Slots::from_doc(&doc).unwrap()
        };
        assert!(slots.single_material());
        let lotm = app
            .block_on(package::read_lot_model_meshes(
                &app.state,
                package::LotModelMeshesRequest {
                    package_id: target.package_id,
                    tgi: target.tgi.clone(),
                },
            ))
            .unwrap();
        let png = slots.base_color_png().unwrap();
        let base = image::load_from_memory(&png).unwrap().into_rgba8();
        assert_eq!(base.get_pixel(45, 36).0, [0, 0, 0, 255]);
        assert_eq!(base.get_pixel(45, 54).0, [143, 168, 175, 255]);
        let glb = mesh::vehicle_glb(&lotm, &png).unwrap();
        let white = mesh::white_glb(&lotm).unwrap();
        assert!(glb.windows(png.len()).any(|bytes| bytes == png.as_slice()));
        assert!(white.len() < glb.len());
        let root = PathBuf::from(std::env::var_os("OPENSCP_VIEWER_TEST").unwrap())
            .join(format!("vehicle-export-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("ca265d8b.glb"), glb).unwrap();
        fs::write(root.join("ca265d8b-white.glb"), white).unwrap();
        slots.save(&root, "ca265d8b").unwrap();
        assert!(slots.save(&root, "ca265d8b").is_err());
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("ca265d8b-texture-slots.json")).unwrap())
                .unwrap();
        let rows = manifest["slots"].as_array().unwrap();
        assert_eq!(rows.len(), 6);
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row["slot"], i);
            assert_eq!(row["material"], 0);
            let image = image::open(root.join(row["file"].as_str().unwrap()))
                .unwrap()
                .into_rgba8();
            assert_eq!(
                image.dimensions(),
                [
                    (128, 128),
                    (128, 128),
                    (128, 128),
                    (128, 128),
                    (64, 64),
                    (8, 1)
                ][i]
            );
            if i == 0 {
                assert_eq!(image.get_pixel(45, 54)[3], 0);
            }
            if i == 3 {
                assert_eq!(image.get_pixel(45, 36)[2], 0);
                assert_eq!(image.get_pixel(45, 54)[2], 255);
            }
        }
        eprintln!(
            "vehicle six-slot PNGs + textured/white GLB at {}",
            root.display()
        );
        drop(probe);
        assert!(app.package(target.package_id).is_err());
        assert!(app.package(source).is_ok());
    }

    #[test]
    #[ignore = "requires DX12 and EP1 alongside OPENSCP_DESKTOP_GRAPHICS"]
    fn vehicle_card_ep1_property_preview() {
        let app = model::asset_pixels::services();
        let path = std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap())
            .with_file_name("SimCityDataEP1.package");
        let source = app
            .block_on(package::open_package(
                &app.state,
                package::OpenPackageRequest {
                    path: path.display().to_string(),
                },
            ))
            .unwrap();
        let mut test = gpui::TestAppContext::single();
        let (view, cx) = crate::ui::shell::packages::headless::fixture(&mut test);
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                s.shell.working = false;
                s.shell.services = Some(app);
                s.shell.browser.current = Some(source);
                s.inspect(
                    Tgi {
                        type_id: rows::PROP,
                        group: 0x61F0C600,
                        instance: 0xCAAC71D2,
                    },
                    0,
                    true,
                    cx,
                );
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                let b = &mut s.shell.browser;
                assert!(
                    matches!(
                        b.props.as_ref().and_then(|v| v.card.as_ref()),
                        Some(Card::Vehicle { .. })
                    ),
                    "{:?}",
                    s.failed
                );
                b.deck.prop.specialized = true;
                cx.notify();
            })
        });
        cx.run_until_parked();
        let rect = cx.debug_bounds("vehicle-3d").unwrap();
        cx.simulate_click(rect.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let d = &view.read(cx).shell.browser.deck;
            let panel = d.model.as_ref().expect("EP1 model");
            let frame = panel.test_frame_png();
            if let Some(dir) = std::env::var_os("OPENSCP_VIEWER_TEST") {
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(std::path::PathBuf::from(dir).join("ep1-vehicle.png"), frame)
                    .unwrap();
            }
            assert_eq!(panel.name, "0x0103AFE5");
            assert!(d.loading.is_none());
        });
        assert!(cx.debug_bounds("vehicle-canvas").is_some());
        // A decoder panic must be contained in the worker and leave the current
        // property available. Retry through the same 3D button.
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                if let Some(model) = s.shell.browser.deck.model.take() {
                    model.release(cx);
                }
                s.load_preview(
                    false,
                    None,
                    cx,
                    |_| panic!("broken mesh fixture"),
                    |_, _, _| panic!("failed preview was installed"),
                );
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let d = &view.read(cx).shell.browser.deck;
            let error = d.loading.as_ref().and_then(|l| l.error()).unwrap();
            assert!(
                error.contains("CAAC71D2") && error.contains("broken mesh fixture"),
                "{error}"
            );
            assert!(d.model.is_none());
        });
        let retry = cx.debug_bounds("vehicle-3d").unwrap().center();
        cx.simulate_click(retry, Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let d = &view.read(cx).shell.browser.deck;
            assert!(d.loading.is_none());
            assert!(d.model.as_ref().unwrap().test_frame_png().len() > 100);
            view.update(cx, |s, cx| {
                s.inspect(
                    Tgi {
                        type_id: rows::PROP,
                        group: 0x42E1C000,
                        instance: 0x2F0F5C2A,
                    },
                    0,
                    true,
                    cx,
                )
            });
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let browser = &view.read(cx).shell.browser;
            assert!(browser.props.is_some() && !browser.deck.busy);
            assert!(browser.deck.model.is_none() && browser.deck.loading.is_none());
        });
    }

    #[test]
    #[ignore = "requires DX12 and OPENSCP_DESKTOP_GRAPHICS; uses GPUI TestPlatform"]
    fn vehicle_card_load_switch_close_and_recover() {
        use gpui::{TestAppContext, VisualTestContext};
        let app = model::asset_pixels::services();
        let source = app
            .block_on(package::open_package(
                &app.state,
                package::OpenPackageRequest {
                    path: std::env::var("OPENSCP_DESKTOP_GRAPHICS").unwrap(),
                },
            ))
            .unwrap();
        let mut test = TestAppContext::single();
        let (view, cx) = crate::ui::shell::packages::headless::fixture(&mut test);
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                s.shell.working = false;
                s.shell.services = Some(app);
                let b = &mut s.shell.browser;
                b.current = Some(source);
                b.selected = Some(Tgi {
                    type_id: rows::PROP,
                    group: 0x40E1C000,
                    instance: 0x0AB4DFE2,
                });
                b.workspace.preview_mode = true;
                b.props = Some(Props {
                    claimed_count: 0,
                    entries: vec![],
                    semantic: None,
                    card: Some(Card::Vehicle {
                        parent: None,
                        name: vec![],
                        models: [0xCA265D8B, 0x821ADA65, 0xFFFFFFFF]
                            .into_iter()
                            .map(|instance_id| SemanticKeyRef {
                                type_id: rows::RW4,
                                group_id: 0,
                                instance_id,
                            })
                            .collect(),
                        light_count: Some(2),
                        light_names: vec!["L".into(), "R".into()],
                        details: sc_properties::vignette::TransportDetails {
                            effects: vec![],
                            sinks: vec![],
                            graphics: vec![],
                        },
                    }),
                });
                b.deck.prop.specialized = true;
                cx.notify();
            })
        });
        cx.run_until_parked();
        let click = |cx: &mut VisualTestContext, id: &'static str| {
            let rect = cx.debug_bounds(id).expect(id);
            cx.simulate_click(rect.center(), Default::default());
            cx.run_until_parked();
        };
        assert!(cx.debug_bounds("vehicle-canvas").is_none());
        click(cx, "vehicle-3d");
        let size = cx.debug_bounds("vehicle-canvas").unwrap().size;
        assert!(
            size.height >= px(180.) && size.height <= px(320.),
            "{size:?}"
        );
        assert!(cx.debug_bounds("vehicle-selector").is_some());
        cx.update(|_, cx| {
            let d = &view.read(cx).shell.browser.deck;
            assert!(d.model.as_ref().unwrap().white);
            assert_eq!(d.prop.vehicle_light(cx), Some([45., 55.]));
        });
        click(cx, "vehicle-texture");
        cx.update(|_, cx| {
            assert!(
                !view
                    .read(cx)
                    .shell
                    .browser
                    .deck
                    .model
                    .as_ref()
                    .unwrap()
                    .white
            );
            view.update(cx, |s, cx| s.select_vehicle(1, cx));
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let panel = view.read(cx).shell.browser.deck.model.as_ref().unwrap();
            assert_eq!(panel.name, "0x821ADA65");
            assert!(!panel.white);
            view.update(cx, |s, cx| s.select_vehicle(2, cx));
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert!(
                view.read(cx)
                    .shell
                    .browser
                    .deck
                    .loading
                    .as_ref()
                    .unwrap()
                    .failed()
            )
        });
        click(cx, "vehicle-list");
        // GPUI retains the last debug_bounds of detached elements. Check
        // live ownership and the next open/close race below instead.
        cx.update(|_, cx| {
            let d = &view.read(cx).shell.browser.deck;
            assert!(d.loading.is_none() && d.model.is_none() && !d.prop.vehicle_open());
            assert_eq!(
                view.read(cx)
                    .shell
                    .browser
                    .selected
                    .as_ref()
                    .unwrap()
                    .instance,
                0x0AB4DFE2
            );
            view.update(cx, |s, cx| {
                s.select_vehicle(0, cx);
                assert!(s.shell.browser.deck.loading.is_some());
                assert!(s.shell.browser.deck.prop.vehicle_open());
                s.close_vehicle_card(cx);
            });
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert!(view.read(cx).shell.browser.deck.model.is_none()));
    }
}
