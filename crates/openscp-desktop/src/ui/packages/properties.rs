//! PropertyPreview.vue switches between the same property data table,
//! semantic card, road appearance and decal atlas without losing selection.
use super::*;
use deck::{pair, title, toolbar};
use package::{
    PropertyPreviewData as Props, SemanticCardData as Card, SemanticKeyRef, SemanticTextRef,
};
use resource_preview::Preview;
use workspace::number;
#[path = "road.rs"]
mod road;
#[path = "slots.rs"]
mod slots;
#[derive(Default)]
pub(super) struct State {
    pub(super) specialized: bool,
    pub(super) models: Vec<(String, package::LodModelRef)>,
    probe: bool,
    pub(super) scene: Option<Arc<asset_scene::Prepared>>,
    pub(super) slots: Option<package::LodModelRef>,
    tools: bool,
    atlas: Option<Gallery>,
    icon: Option<Arc<RenderImage>>,
    note: Option<String>,
    selected: Option<usize>,
    scroll: UniformListScrollHandle,
}
struct Gallery {
    count: usize,
    offset: usize,
    images: Vec<(usize, Result<Arc<RenderImage>, String>)>,
}
impl Gallery {
    fn read(a: &Services, package_id: u64, tgi: Tgi, offset: usize) -> Result<Self, CommandError> {
        let v = a.block_on(package::read_decal_dictionary(
            &a.state,
            package::DecalDictionaryRequest {
                package_id,
                tgi: tgi.clone(),
                metadata_only: true,
            },
        ))?;
        let count = v.entries.len();
        let end = (offset + 12).min(count);
        let tiles = if end > offset {
            a.block_on(package::read_decal_images(
                &a.state,
                package::DecalImagesRequest {
                    package_id,
                    tgi,
                    indices: (offset..end).collect(),
                },
            ))?
        } else {
            vec![]
        };
        let images = tiles
            .into_iter()
            .map(|v| {
                let image = match v.png_base64.as_deref().map(resource_preview::png) {
                    Some(Ok(Preview::Image { image, .. })) => Ok(image),
                    Some(Err(e)) => Err(error_text(e)),
                    _ => Err(v.error.unwrap_or_default()),
                };
                (v.index, image)
            })
            .collect();
        Ok(Self {
            count,
            offset,
            images,
        })
    }
    fn release(self, cx: &mut Context<Studio>) {
        for (_, img) in self.images {
            if let Ok(img) = img {
                resource_preview::release_image(img, cx)
            }
        }
    }
    fn view(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let offset = self.offset;
        stack()
            .flex_1()
            .child(
                toolbar(p)
                    .when(offset > 0, |d| {
                        d.child(ctl("decal-prev", "‹", false, cx, move |s, _, cx| {
                            s.package_gallery(offset.saturating_sub(12), cx)
                        }))
                    })
                    .child(muted(
                        p,
                        format!(
                            "{} · {} / {}",
                            l.t("贴花图集", "Decals"),
                            (offset + 12).min(self.count),
                            self.count
                        ),
                    ))
                    .when(offset + 12 < self.count, |d| {
                        d.child(ctl("decal-next", "›", false, cx, move |s, _, cx| {
                            s.package_gallery(offset + 12, cx)
                        }))
                    }),
            )
            .child(
                scroll("decal-tiles")
                    .p_2()
                    .child(
                        row()
                            .flex_wrap()
                            .gap_0()
                            .flex_none()
                            .children(self.images.iter().map(|(i, result)| {
                                let tile = stack()
                                    .w(relative(0.5))
                                    .p_1()
                                    .gap_1()
                                    .child(muted(p, format!("#{i}")));
                                match result {
                                    Ok(frame) => tile.child(
                                        img(frame.clone())
                                            .w_full()
                                            .h(px(116.))
                                            .object_fit(ObjectFit::Contain),
                                    ),
                                    Err(e) => tile.child(
                                        muted(
                                            p,
                                            if e.is_empty() {
                                                l.t("缺少贴图", "Missing texture").to_string()
                                            } else {
                                                e.clone()
                                            },
                                        )
                                        .text_color(rgb(p.danger)),
                                    ),
                                }
                            })),
                    ),
            )
    }
}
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
    matches!(group & 0xffff, 0xb185 | 0x1651 | 0x1652)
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
fn text_ref(v: &[SemanticTextRef]) -> String {
    v.iter()
        .map(|t| {
            t.text
                .clone()
                .unwrap_or_else(|| format!("0x{:08X} · 0x{:08X}", t.table_id, t.instance_id))
        })
        .collect::<Vec<_>>()
        .join("\n")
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
fn has_viewer(semantic: &str) -> bool {
    matches!(semantic, "unit" | "agent" | "agent-vehicle-model")
}

impl Studio {
    pub(super) fn property_viewer(&mut self, requested: Option<usize>, cx: &mut Context<Self>) {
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
    fn probe_export_slots(&self, model: package::LodModelRef, token: u64, cx: &mut Context<Self>) {
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let task = cx
            .background_executor()
            .spawn(async move { slots::probe(&app, &model).then_some(model) });
        cx.spawn(async move |this, cx| {
            let slots = task.await;
            let _ = this.update(cx, |s, cx| {
                let deck = &mut s.shell.browser.deck;
                if deck.generation == token {
                    deck.prop.slots = slots;
                    cx.notify();
                }
            });
        })
        .detach();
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
        b.props = Some(v);
        if !viewer && !decal(t.group) && icon.is_none() {
            return;
        }
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let task = cx.background_executor().spawn(async move {
            let atlas = decal(t.group).then(|| Gallery::read(&app, id, t.clone(), 0));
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
            let scene = viewer.then(|| asset_scene::read(app, id, t, &linked));
            (atlas, icon, scene)
        });
        cx.spawn(async move |this, cx| {
            let (gallery, icon, scene) = task.await;
            let _ = this.update(cx, |s, cx| {
                let d = &mut s.shell.browser.deck;
                if token != d.generation {
                    return;
                }
                let state = &mut d.prop;
                state.probe = false;
                let mut probe = None;
                match scene {
                    Some(Ok(prepared)) => {
                        let lods = prepared
                            .session
                            .model_lods
                            .iter()
                            .enumerate()
                            .filter_map(|(i, m)| m.clone().map(|m| (format!("LOD{}", i + 1), m)))
                            .collect::<Vec<_>>();
                        if unit {
                            probe = lods.first().map(|(_, m)| m.clone());
                        }
                        if !lods.is_empty() {
                            state.models = lods;
                        }
                        state.scene = Some(Arc::new(prepared));
                    }
                    Some(Err(error)) => state.note = Some(error_text(error)),
                    None => {}
                }
                state.icon = icon;
                match gallery {
                    Some(Ok(v)) => state.atlas = Some(v),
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
                if let Some(model) = probe {
                    s.probe_export_slots(model, token, cx);
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn package_gallery(&mut self, offset: usize, cx: &mut Context<Self>) {
        let Some((id, t)) = self.shell.browser.selected() else {
            return;
        };
        self.service(
            cx,
            move |a| Gallery::read(a, id, t, offset),
            |s, g, cx| {
                if let Some(old) = s.shell.browser.deck.prop.atlas.replace(g) {
                    old.release(cx)
                }
            },
        )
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
                v.entries
                    .iter()
                    .any(|e| !e.value.is_empty() || e.array_len.is_some_and(|n| n > 0)),
                |d| {
                    d.child(
                        ctl("pkg-edit", l.t("编辑", "Edit"), false, cx, |s, w, cx| {
                            s.edit_properties(w, cx)
                        })
                        .debug_selector(|| "pkg-edit".into()),
                    )
                },
            )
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
                        .tab_index(0)
                        .focus(|d| d.border_color(rgb(p.brand)))
                        .flex_row_reverse()
                        .child(Icon::default().path("lucide/SquarePen.svg").size(px(13.))),
                    )
                },
            )
            .when(state.slots.is_some(), |d| {
                d.child(
                    ctl(
                        "prop-tools",
                        l.t("工具", "Tools"),
                        state.tools,
                        cx,
                        |s, _, cx| {
                            let state = &mut s.shell.browser.deck.prop;
                            state.tools = !state.tools;
                            cx.notify();
                        },
                    )
                    .debug_selector(|| "prop-tools".into()),
                )
            })
            .when(road, |d| {
                d.child(ctl(
                    "road-3d",
                    l.t("三维外观", "3D appearance"),
                    false,
                    cx,
                    |s, _, cx| s.preview_road(cx),
                ))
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
                                l.t("贴花图集", "Gallery")
                            } else {
                                l.t("预览卡", "Card")
                            },
                            false,
                            cx,
                            |s, _, cx| {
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
        if state.tools && state.slots.is_some() {
            panel = panel.child(
                toolbar(p)
                    .child(ctl(
                        "slot-export",
                        l.t("导出建筑贴图", "Export building textures"),
                        false,
                        cx,
                        |s, _, cx| s.export_materials(false, cx),
                    ))
                    .child(ctl(
                        "blend-export",
                        l.t("导出 Blend", "Export Blend"),
                        false,
                        cx,
                        |s, _, cx| s.export_materials(true, cx),
                    )),
            );
        }
        if !state.models.is_empty() {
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
            panel = panel.child(muted(p, msg.clone()).text_color(rgb(p.danger)).p_2())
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
                return panel.child(card_body(card, p, state.icon.clone()));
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
                                    .cursor_pointer()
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
                                        gpui_component::tooltip::Tooltip::new(tip.clone())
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
fn card_body(card: &Card, p: Palette, icon: Option<Arc<RenderImage>>) -> Div {
    let l = p.language;
    let flag = |v: bool| {
        if v {
            l.t("是", "Yes")
        } else {
            l.t("否", "No")
        }
    };
    let mut body = scroll("semantic-card")
        .px_3()
        .py_2()
        .gap_2()
        .when_some(icon, |d, icon| {
            d.child(img(icon).size(px(56.)).object_fit(ObjectFit::Contain))
        });
    macro_rules! refs {
        ($name:expr,$v:expr) => {
            if let Some(k) = $v {
                body = body.child(pair(p, $name, key(&key_ref(k))))
            }
        };
    }
    macro_rules! texts {
        ($name:expr,$v:expr) => {
            if !$v.is_empty() {
                body = body.child(pair(p, $name, text_ref($v)))
            }
        };
    }
    let parent_label = l.t("父资源", "Parent");
    match card {
        Card::Alert {
            parent,
            icon,
            texts,
            duration_seconds,
        } => {
            texts!(l.t("警报", "Alert"), texts);
            if let Some(sec) = duration_seconds {
                body = body.child(pair(p, l.t("持续时间", "Duration"), format!("{sec} s")))
            }
            refs!(l.t("图标", "Icon"), icon);
            refs!(parent_label, parent);
        }
        Card::SimAction {
            parent,
            titles,
            failed_titles,
        } => {
            texts!(l.t("行动", "Action"), titles);
            texts!(l.t("失败提示", "Failure"), failed_titles);
            refs!(parent_label, parent);
        }
        Card::MapLayer {
            name,
            icon,
            bar_colors,
            legend,
        } => {
            texts!(l.t("图层", "Layer"), name);
            if !bar_colors.is_empty() {
                body = body.child(row().gap_0().h(px(20.)).flex_none().children(
                    bar_colors.iter().map(|color| {
                        let rgba = color.iter().fold(0u32, |a, &v| {
                            (a << 8) | (v.clamp(0., 1.) * 255.).round() as u32
                        });
                        div().flex_1().h_full().bg(gpui::rgba(rgba))
                    }),
                ))
            }
            refs!(l.t("图标", "Icon"), icon);
            refs!(l.t("图例", "Legend"), legend);
        }
        Card::Vehicle {
            parent,
            name,
            models,
            light_count,
            light_names,
            details,
        } => {
            texts!(l.t("名称", "Name"), name);
            for k in models {
                body = body.child(pair(p, l.t("模型", "Model"), key(&key_ref(k))))
            }
            if let Some(n) = light_count {
                body = body.child(pair(p, l.t("车灯", "Lights"), n))
            }
            if !light_names.is_empty() {
                body = body.child(muted(p, light_names.join("\n")))
            }
            for (name, values) in [
                (l.t("特效", "Effects"), &details.effects),
                (l.t("接收端", "Sinks"), &details.sinks),
                (l.t("图形", "Graphics"), &details.graphics),
            ] {
                for value in values {
                    body = body.child(pair(p, name, format!("0x{:08X}", value.instance_id)))
                }
            }
            refs!(parent_label, parent);
        }
        Card::Road {
            path_title,
            appearance,
            ghost_appearance,
            flatten_terrain,
            path_width,
        } => {
            texts!(l.t("道路", "Road"), path_title);
            if let Some(v) = path_width {
                body = body.child(pair(p, l.t("宽度", "Width"), format!("{v} m")))
            }
            if let Some(v) = flatten_terrain {
                body = body.child(pair(p, l.t("压平地形", "Flatten terrain"), flag(*v)))
            }
            refs!(l.t("外观", "Appearance"), appearance);
            refs!(l.t("幽灵外观", "Ghost appearance"), ghost_appearance);
        }
        Card::Menu {
            title,
            description,
            icon,
            parent_menu,
            order,
        } => {
            texts!(l.t("标题", "Title"), title);
            texts!(l.t("描述", "Description"), description);
            if let Some(v) = order {
                body = body.child(pair(p, l.t("排序", "Order"), v))
            }
            refs!(l.t("图标", "Icon"), icon);
            refs!(l.t("所属菜单", "Parent menu"), parent_menu);
        }
        Card::ResourceDef {
            parent,
            resource_name,
        } => {
            texts!(l.t("资源", "Resource"), resource_name);
            refs!(parent_label, parent);
        }
        Card::ResourceEntry {
            parent,
            slots,
            scene,
            float_a,
            float_b,
            enabled,
        } => {
            refs!(parent_label, parent);
            if let Some(v) = enabled {
                body = body.child(pair(p, l.t("已启用", "Enabled"), flag(*v)))
            }
            for (k, v) in [("A", float_a), ("B", float_b)] {
                if let Some(v) = v {
                    body = body.child(pair(p, k, v))
                }
            }
            for slot in slots {
                let values = slot
                    .values
                    .iter()
                    .map(|v| v.map(|n| n.to_string()).unwrap_or_else(|| "—".into()))
                    .collect::<Vec<_>>()
                    .join("  ·  ");
                body = body
                    .child(title(p, key(&key_ref(&slot.resource))))
                    .child(muted(p, values))
            }
            for actor in &scene.actors {
                body = body.child(title(
                    p,
                    format!("{} 0x{:08X}", l.t("角色", "Actor"), actor.id),
                ));
                for v in &actor.models {
                    body = body.child(pair(
                        p,
                        l.t("模型", "Model"),
                        format!("0x{:08X}", v.instance_id),
                    ))
                }
                if let Some(v) = actor.speed {
                    body = body.child(pair(p, l.t("速度", "Speed"), v))
                }
                if let Some(v) = actor.scale {
                    body = body.child(pair(p, l.t("比例", "Scale"), v))
                }
            }
        }
    }
    stack().flex_1().child(body)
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
