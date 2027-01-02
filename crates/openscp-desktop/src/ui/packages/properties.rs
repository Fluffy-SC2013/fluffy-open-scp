//! PropertyPreview.vue switches between the same property data table,
//! semantic card, road appearance and decal atlas without losing selection.
use super::*;
use deck::{pair, title, toolbar};
use package::{
    PropertyPreviewData as Props, SemanticCardData as Card, SemanticKeyRef, SemanticTextRef,
};
use resource_preview::Preview;
use workspace::number;
#[path = "actors.rs"]
mod actors;
#[path = "road.rs"]
pub(super) mod road;
#[path = "semantic_card.rs"]
mod semantic_card;
#[path = "slots.rs"]
pub(super) mod slots;
#[path = "vehicle_card.rs"]
mod vehicle_card;
#[derive(Default)]
pub(super) struct State {
    actors: actors::Actors,
    vehicle: vehicle_card::Viewer,
    pub(super) specialized: bool,
    pub(super) models: Vec<(String, package::LodModelRef)>,
    probe: bool,
    pub(super) scene: Option<Arc<asset_scene::Prepared>>,
    pub(super) slots: Vec<package::LodModelRef>,
    pub(super) probing: Vec<package::LodModelRef>,
    pub(super) atlas: Option<Gallery>,
    icon: Option<Arc<RenderImage>>,
    parent_name: Option<String>,
    note: Option<String>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
}
#[path = "decal.rs"]
mod decal_gallery;
use decal_gallery::Gallery;
pub(in crate::ui::shell) use decal_gallery::ProjectGallery;
impl State {
    pub(super) fn release(&mut self, cx: &mut Context<Studio>) {
        if let Some(v) = self.atlas.take() {
            v.release(cx)
        }
        if let Some(img) = self.icon.take() {
            resource_preview::release_image(img, cx)
        }
    }
}
fn decal(group: u32) -> bool {
    sc_properties::is_decal_dictionary_group(group)
}
const ROAD: u32 = 0x09558B7E;
fn special(group: u32, has_card: bool) -> bool {
    decal(group) || group != ROAD && has_card
}
fn key_ref(k: &SemanticKeyRef) -> Tgi {
    Tgi {
        type_id: k.type_id,
        group: k.group_id,
        instance: k.instance_id,
    }
}
fn text_of(t: &SemanticTextRef) -> String {
    t.text
        .clone()
        .unwrap_or_else(|| format!("#{:X}:{:X}", t.table_id, t.instance_id))
}
fn text_ref(v: &[SemanticTextRef]) -> String {
    v.iter().map(text_of).collect::<Vec<_>>().join("\n")
}
fn linked_models(v: &Props, id: u64) -> Vec<(String, package::LodModelRef)> {
    let mut targets = Vec::new();
    let mut add = |tgi: Tgi| {
        if tgi.type_id == rows::RW4 {
            targets.push((
                format!("3D · {:08X}", tgi.instance),
                package::LodModelRef {
                    package_id: id,
                    tgi,
                },
            ))
        }
    };
    match &v.card {
        Some(Card::Vehicle { models, .. }) => {
            for m in models {
                add(key_ref(m))
            }
        }
        Some(Card::ResourceEntry { scene, .. }) => {
            for actor in &scene.actors {
                for k in &actor.models {
                    add(Tgi {
                        type_id: k.type_id,
                        group: k.group_id,
                        instance: k.instance_id,
                    })
                }
            }
        }
        _ => {}
    }
    targets
}
fn icon_ref(v: &Props) -> Option<Tgi> {
    match v.card.as_ref()? {
        Card::Alert { icon, .. } | Card::MapLayer { icon, .. } | Card::Menu { icon, .. } => {
            icon.as_ref().map(key_ref)
        }
        _ => None,
    }
}
pub(super) fn has_viewer(semantic: &str) -> bool {
    matches!(semantic, "unit" | "agent" | "agent-vehicle-model")
}

impl Studio {
    pub(super) fn property_viewer(&mut self, requested: Option<usize>, cx: &mut Context<Self>) {
        if self.shell.browser.deck.prop.vehicle_open() {
            self.close_vehicle_card(cx);
        }
        if self.shell.browser.deck.prop.actor_open() {
            self.close_actor(cx);
        }

        let b = &mut self.shell.browser;
        let state = &mut b.deck.prop;
        if let Some(scene) = &state.scene {
            let session = scene.session.clone();
            let lod = requested.unwrap_or_else(|| asset_scene::first_lod(&session));
            let name = session
                .asset_name
                .clone()
                .unwrap_or_else(|| format!("{:08X}", session.tgi.instance));
            if requested.is_some() {
                self.embed_package_scene(session, lod, name, cx);
            } else {
                self.show_package_scene(session, lod, name, cx);
            }
        } else if state.probe || b.props.is_some() {
            b.deck.loading = Some(model_loading::Loading::resolving(requested));
            if !state.probe
                && let Some(v) = b.props.take()
            {
                state.note = None;
                self.present_property(v, cx);
            }
            cx.notify();
        }
    }
    pub(super) fn present_property(&mut self, v: Props, cx: &mut Context<Self>) {
        let b = &mut self.shell.browser;
        let Some((id, t)) = b.selected() else { return };
        let token = b.deck.generation;
        let unit = v.semantic.as_ref().is_some_and(|tag| tag.id == "unit");
        let viewer = v.semantic.as_ref().is_some_and(|tag| has_viewer(&tag.id));
        b.workspace.unit = unit;
        b.deck.prop.specialized = special(t.group, v.card.is_some());
        b.deck.prop.models = linked_models(&v, id);
        let linked = b.deck.prop.models.clone();
        b.deck.prop.probe = viewer;
        let icon = icon_ref(&v);
        let parent = v.card.as_ref().and_then(semantic_card::parent).map(key_ref);
        b.props = Some(v);
        b.guided_previewed();
        b.guided_selected();
        if !viewer && !decal(t.group) && icon.is_none() && parent.is_none() {
            return;
        }
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let task = preview_job::spawn(cx, preview_job::READ, b.selected.as_ref(), move || {
            let atlas = decal(t.group).then(|| Gallery::read(&app, id, t.clone()));
            let icon = icon.and_then(|k| {
                let package = app.package(id).ok()?;
                let row = package.entry(k.into())?;
                if u64::from(row.decompressed_size) > package::RESOURCE_DATA_MAX {
                    return None;
                }
                let data = package.read(row).ok()?;
                let Preview::Image { image, .. } =
                    resource_preview::preview_image(&data, None).ok()?
                else {
                    return None;
                };
                Some(image)
            });
            let parent_name = parent.and_then(|k| {
                app.block_on(package::resolve_names(
                    &app.state,
                    package::ResolveNamesRequest {
                        package_id: id,
                        tgis: vec![k],
                    },
                ))
                .ok()?
                .into_iter()
                .next()?
                .display_name
            });
            let scene = viewer.then(|| asset_scene::read(app, id, t, &linked));
            Ok((atlas, icon, scene, parent_name))
        });
        cx.spawn(async move |this, cx| {
            let (gallery, icon, scene, parent_name) = task.await.unwrap_or_else(|error| {
                (None, None, Some(Err(error)), None)
            });
            let _ = this.update(cx, |s, cx| {
                let d = &mut s.shell.browser.deck;
                if token != d.generation {
                    return;
                }
                let state = &mut d.prop;
                state.probe = false;
                match scene {
                    Some(Ok(prepared)) => {
                        let lods = prepared
                            .session
                            .model_lods
                            .iter()
                            .enumerate()
                            .filter_map(|(i, m)| m.clone().map(|m| (format!("LOD{}", i + 1), m)))
                            .collect::<Vec<_>>();
                        if !lods.is_empty() {
                            state.models = lods;
                        }
                        state.scene = Some(Arc::new(prepared));
                    }
                    Some(Err(error)) => {
                        state.note = Some(error_text(error));
                        if state.atlas.is_none() && gallery.is_none() && !viewer {
                            state.specialized = false;
                        }
                    }
                    None => {}
                }
                state.icon = icon;
                state.parent_name = parent_name;
                match gallery {
                    Some(Ok(v)) => state.atlas = Some(Gallery::from_data(v)),
                    Some(Err(e)) => {
                        state.note = Some(error_text(e));
                        state.specialized = false
                    }
                    None => {}
                }
                if let Some(loading) = &mut d.loading
                    && let Some(lod) = loading.waiting()
                {
                    if s.shell.page != Page::Packages {
                        d.loading = None;
                    } else if state.scene.is_some() {
                        s.property_viewer(lod, cx);
                    } else {
                        loading.fail(
                            state.note.clone().unwrap_or_else(|| {
                                s.language.t("模型缺失", "Model missing").into()
                            }),
                        );
                    }
                }
                // LOTM is an export-specific probe. Do not block opening the
                // native viewport on a second, encoded copy of the model.
                s.probe_model_export(cx);
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn property_summary(&self, v: &Props, p: Palette, cx: &Context<Self>) -> Div {
        let b = &self.shell.browser;
        let state = &b.deck.prop;
        let l = p.language;
        let Some((_, t)) = b.selected() else {
            return stack();
        };
        let road = t.group == ROAD;
        let gallery = decal(t.group);
        let table = state.specialized;
        let mut tools = toolbar(p)
            .when(
                v.semantic.as_ref().is_some_and(|tag| has_viewer(&tag.id)),
                |d| {
                    d.child(
                        ctl(
                            "property-viewer",
                            l.t("资产预览器", "Asset Viewer"),
                            false,
                            cx,
                            |s, _, cx| s.property_viewer(None, cx),
                        )
                        .debug_selector(|| "property-viewer".into())
                        .map(|d| b.mark(guide::Spot::AssetViewer, d))
                        .tab_index(0)
                        .flex_row_reverse()
                        .child(Icon::default().path("lucide/Box.svg").size(px(13.))),
                    )
                },
            )
            .when(road, |d| {
                d.child(ctl(
                    "road-3d",
                    l.t("三维外观", "3D appearance"),
                    false,
                    cx,
                    |s, _, cx| s.preview_road(cx),
                ).debug_selector(|| "road-3d".into()))
            })
            .when(
                !road
                    && (if gallery {
                        state.atlas.is_some()
                    } else {
                        v.card.is_some()
                    }),
                |d| {
                    d.child(
                        ctl(
                            "prop-switch",
                            if table {
                                l.t("属性表", "Table")
                            } else if gallery {
                                l.t("贴花相册", "Decal gallery")
                            } else {
                                l.t("预览卡", "Card")
                            },
                            false,
                            cx,
                            |s, _, cx| {
                                s.close_actor(cx);
                                if s.shell.browser.deck.prop.vehicle_open() {
                                    s.close_vehicle_card(cx);
                                }
                                let prop = &mut s.shell.browser.deck.prop;
                                prop.specialized = !prop.specialized;
                                cx.notify()
                            },
                        )
                        .debug_selector(|| "prop-switch".into()),
                    )
                },
            );
        if let Some(tag) = &v.semantic {
            tools = tools.child(
                muted(
                    p,
                    if l.0 {
                        tag.label_en.clone()
                    } else {
                        tag.label_zh.clone()
                    },
                )
                .text_color(rgb(p.brand)),
            )
        }
        let mut panel = stack().flex_1().child(tools);
        let nested = state.specialized
            && matches!(
                &v.card,
                Some(Card::Vehicle { .. } | Card::ResourceEntry { .. })
            );
        if !nested && !state.models.is_empty() {
            panel = panel.child(toolbar(p).child(muted(p, l.t("模型", "Model"))).children(
                state.models.iter().enumerate().map(|(i, (name, target))| {
                    let lod = state.scene.as_ref().and_then(|scene| {
                        scene.session.model_lods.iter().position(|entry| {
                            entry.as_ref().is_some_and(|m| {
                                m.package_id == target.package_id && m.tgi == target.tgi
                            })
                        })
                    });
                    let target = target.clone();
                    let name = name.clone();
                    ctl(
                        ("property-3d", i),
                        name.clone(),
                        false,
                        cx,
                        move |s, _, cx| {
                            if let Some(lod) = lod {
                                s.property_viewer(Some(lod), cx)
                            } else {
                                s.show_package_model(target.clone(), None, name.clone(), cx)
                            }
                        },
                    )
                    .debug_selector(move || format!("property-3d-{i}").into())
                }),
            ))
        } else if state.probe {
            panel = panel.child(muted(p, l.t("正在解析模型…", "Resolving models…")).px_2())
        }
        if let Some(msg) = &state.note {
            panel = panel.child(crate::ui::feedback::banner(p, msg))
        }
        if state.specialized {
            if gallery {
                return panel.child(if let Some(g) = &state.atlas {
                    g.view(p, cx)
                } else {
                    explorer::blank(p, "", l.t("正在读取…", "Loading…"))
                });
            }
            if let Some(card) = &v.card {
                return panel.child(semantic_card::view(self, card, p, state.icon.clone(), cx));
            }
        }
        if let Some(i) = state.selected
            && let Some(e) = v.entries.get(i)
        {
            let (name, ty) = entry_labels(e);
            return panel
                .child(
                    toolbar(p)
                        .child(ctl(
                            "prop-back",
                            l.t("返回列表", "Back to list"),
                            false,
                            cx,
                            |s, _, cx| {
                                s.shell.browser.deck.prop.selected = None;
                                cx.notify()
                            },
                        ))
                        .child(ctl(
                            "prop-copy",
                            l.t("复制值", "Copy value"),
                            false,
                            cx,
                            move |s, _, cx| {
                                if let Some(e) = s
                                    .shell
                                    .browser
                                    .props
                                    .as_ref()
                                    .and_then(|v| v.entries.get(i))
                                {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        e.value.clone(),
                                    ))
                                }
                            },
                        )),
                )
                .child(
                    scroll("prop-detail")
                        .px_3()
                        .py_2()
                        .overflow_x_scroll()
                        .child(title(p, name))
                        .child(muted(p, format!("0x{:08X} · {ty}", e.hash)))
                        .child(
                            div()
                                .flex_none()
                                .font_family("Consolas")
                                .whitespace_nowrap()
                                .child(e.value.clone()),
                        ),
                );
        }
        let owner = cx.weak_entity();
        panel
            .child(
                row()
                    .gap_0()
                    .px_2()
                    .h(px(30.))
                    .flex_none()
                    .bg(rgb(p.surface))
                    .child(
                        muted(
                            p,
                            format!(
                                "{} · {}",
                                l.t("属性", "Property"),
                                number(v.claimed_count as usize)
                            ),
                        )
                        .w(relative(0.52)),
                    )
                    .child(muted(p, l.t("值", "Value")).flex_1()),
            )
            .when(v.entries.is_empty(), |d| {
                d.child(explorer::blank(
                    p,
                    "",
                    l.t("暂无可用的属性。", "No property entries."),
                ))
            })
            .child(
                uniform_list("pkg-properties", v.entries.len(), move |range, _, cx| {
                    let Some(entity) = owner.upgrade() else {
                        return vec![];
                    };
                    let Some(v) = &entity.read(cx).shell.browser.props else {
                        return vec![];
                    };
                    range
                        .filter_map(|i| {
                            let e = v.entries.get(i)?;
                            let (name, ty) = entry_labels(e);
                            let tip = format!("{name}\n0x{:08X} · {ty}", e.hash);
                            let value = if e.value.is_empty() && e.array_len.is_none() {
                                "—".into()
                            } else {
                                e.value.clone()
                            };
                            let owner = owner.clone();
                            Some(
                                row()
                                    .gap_0()
                                    .px_2()
                                    .id(("pkg-prop", i))
                                    .w_full()
                                    .h(px(49.))
                                    .line_height(px(18.))
                                    .border_b_1()
                                    .border_color(rgb(p.line))
                                    .cursor_pointer().map(crate::ui::pressable)
                                    .hover(move |d| d.bg(rgb(p.hover)))
                                    .child(
                                        stack()
                                            .w(relative(0.52))
                                            .flex_none()
                                            .pr_2()
                                            .child(div().truncate().child(name))
                                            .child(muted(p, ty).text_size(px(11.)).truncate()),
                                    )
                                    .child(
                                        div()
                                            .font_family("Consolas")
                                            .min_w_0()
                                            .flex_1()
                                            .truncate()
                                            .child(value),
                                    )
                                    .tooltip(move |w, cx| {
                                        gpui_component::tooltip::Tooltip::new(tip.clone()).rounded(crate::ui::control_radius())
                                            .build(w, cx)
                                    })
                                    .on_click(move |_, _, cx| {
                                        let _ = owner.update(cx, |s, cx| {
                                            s.shell.browser.deck.prop.selected = Some(i);
                                            cx.notify()
                                        });
                                    }),
                            )
                        })
                        .collect()
                })
                .w_full()
                .min_h_0()
                .flex_1()
                .track_scroll(state.scroll.clone()),
            )
    }
}
fn entry_labels(e: &package::PropertyPreviewEntry) -> (String, String) {
    let name = e
        .name
        .clone()
        .unwrap_or_else(|| format!("0x{:08X}", e.hash));
    let ty = if let Some(n) = e.array_len {
        format!("{}[{n}]", e.type_name)
    } else {
        e.type_name.clone()
    };
    (name, ty)
}
#[cfg(test)]
mod tests {
    use super::{ROAD, entry_labels, package, special};
    #[test]
    fn property_viewer_follows_original_semantic_families() {
        for id in ["unit", "agent", "agent-vehicle-model"] {
            assert!(super::has_viewer(id));
        }
        for id in ["action", "resource-entry", "task", "unknown"] {
            assert!(!super::has_viewer(id));
        }
    }
    #[test]
    fn property_views_keep_subtypes_and_raw_unknown_fields() {
        for group in [0xb185, 0x00001651, 0xff001652] {
            assert!(special(group, false))
        }
        assert!(!special(ROAD, true));
        assert!(special(1, true));
        assert!(!special(1, false));
        let e = package::PropertyPreviewEntry {
            hash: 0xdeadbeef,
            name: None,
            type_name: "Uint32".into(),
            value: String::new(),
            array_len: Some(0),
        };
        assert_eq!(entry_labels(&e), ("0xDEADBEEF".into(), "Uint32[0]".into()));
    }
}
