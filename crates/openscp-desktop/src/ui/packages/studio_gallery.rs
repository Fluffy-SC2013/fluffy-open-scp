//! AssetDecalLibrary.vue and decalLibraryGroups.ts. Group by the atlas TGI,
//! never by transient package handles. Only the visible compact rows ask for
//! pixels. A private Browser owns the same viewer as the package explorer.
use super::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone)]
struct Atlas {
    tgi: Tgi,
    path: String,
    count: usize,
}
impl Atlas {
    fn label(&self) -> String {
        format!(
            "{:08X}:{:08X}:{:08X}",
            self.tgi.type_id, self.tgi.group, self.tgi.instance
        )
    }
    fn alias(&self, scope: &studio_tools::scope::Scope) -> Result<u64, CommandError> {
        scope
            .packages
            .iter()
            .find(|v| v.path == self.path)
            .map(|v| v.package_id)
            .ok_or_else(|| support::invalid("decal.sourceMissing"))
    }
}
struct Compact {
    data: Dictionary,
    cache: HashMap<usize, Image>,
}
#[derive(Default)]
pub(in crate::ui::shell) struct ProjectGallery {
    groups: BTreeMap<u32, Vec<usize>>,
    atlases: Vec<Atlas>,
    dictionaries: HashMap<usize, Compact>,
    failed: HashMap<usize, String>,
    expanded: HashSet<u32>,
    viewer: Option<usize>,
    selected: Option<String>,
    loaded: bool,
    fetching: bool,
    cols: usize,
    generation: Arc<()>,
}
fn catalog(a: &Services, dir: Option<String>) -> Result<Vec<Value>, CommandError> {
    let dir = dir
        .or(a
            .block_on(service::settings::settings_get(&a.state))?
            .game_data_path)
        .unwrap_or_default();
    if dir.is_empty() {
        return Ok(vec![]);
    }
    studio_tools::scope::acquire(a, dir, false, |scope| {
        let data =
            serde_json::to_value(a.block_on(service::decal_library::list_decal_library(&a.state))?)
                .map_err(support::invalid)?;
        Ok(data
            .as_array()
            .into_iter()
            .flatten()
            .filter(|pkg| scope.packages.iter().any(|a| pkg["path"] == a.path))
            .cloned()
            .collect())
    })
}
impl ProjectGallery {
    fn new(mut packages: Vec<Value>, selected: Option<String>) -> Self {
        let mut out = Self {
            loaded: true,
            selected,
            ..Self::default()
        };
        let mut seen = HashSet::new();
        packages.sort_by_key(|p| p["packageId"].as_u64().unwrap_or(u64::MAX));
        for source in packages {
            let Some(path) = source["path"].as_str() else {
                continue;
            };
            for row in source["atlases"].as_array().into_iter().flatten() {
                let Ok(tgi) = serde_json::from_value::<Tgi>(row["tgi"].clone()) else {
                    continue;
                };
                if !seen.insert((tgi.type_id, tgi.group, tgi.instance)) {
                    continue;
                }
                out.groups
                    .entry(tgi.group)
                    .or_default()
                    .push(out.atlases.len());
                out.atlases.push(Atlas {
                    tgi,
                    path: path.to_owned(),
                    count: row["entryCount"].as_u64().unwrap_or(0) as usize,
                });
            }
        }
        out
    }
    #[cfg(test)]
    pub(in crate::ui::shell) fn is_collapsed(&self, group: u32) -> bool {
        !self.expanded.contains(&group)
    }
    #[cfg(any(test, all(feature = "shell-smoke", debug_assertions)))]
    pub(in crate::ui::shell) fn fixture_group(&self) -> (u32, usize) {
        let (i, atlas) = self
            .atlases
            .iter()
            .enumerate()
            .min_by_key(|(_, a)| a.count.abs_diff(190))
            .expect("catalog contains groups");
        (atlas.tgi.group, i)
    }
    #[cfg(any(test, all(feature = "shell-smoke", debug_assertions)))]
    pub(in crate::ui::shell) fn position(&self, expanded: bool) -> f32 {
        let (group, i) = self.fixture_group();
        let mut offset = 197. + self.groups.keys().take_while(|k| **k < group).count() as f32 * 35.;
        if expanded {
            for &prior in self.groups[&group].iter().take_while(|k| **k != i) {
                offset += self.atlases[prior].count.div_ceil(self.cols.max(4)) as f32 * 140. + 25.;
            }
        }
        offset
    }
    pub(in crate::ui::shell) fn needs(&self, dir: &Option<String>) -> bool {
        !self.loaded || self.selected.as_ref() != dir.as_ref()
    }
    pub(in crate::ui::shell) fn view(
        &self,
        p: Palette,
        cx: &Context<Studio>,
        placeable: bool,
    ) -> Div {
        let l = p.language;
        let mut body = stack().gap_2().flex_none();
        if self.groups.is_empty() {
            return body
                .child(muted(p, l.t("未找到贴花图集。", "No decal atlases found.")).text_center());
        }
        let cols = self.cols.max(4);
        let owner = cx.entity().downgrade();
        let generation = self.generation.clone();
        body = body.relative().child(
            canvas(
                |_, _, _| (),
                move |area, _, _, cx| {
                    let next = columns(f32::from(area.size.width));
                    if next != cols {
                        cx.defer(move |cx| {
                            let _ = owner.update(cx, |s, cx| {
                                if let Some(g) = s.studio_gallery_mut()
                                    && Arc::ptr_eq(&g.generation, &generation)
                                {
                                    g.cols = next;
                                    cx.notify();
                                }
                            });
                        });
                    }
                },
            )
            .absolute()
            .w_full()
            .h(px(1.)),
        );
        for (&group, atlases) in &self.groups {
            let expanded = self.expanded.contains(&group);
            let total: usize = atlases.iter().map(|&i| self.atlases[i].count).sum();
            body = body.child(
                row()
                    .id(("decal-group", group as usize))
                    .debug_selector(move || format!("decal-group-{group}"))
                    .h(px(27.))
                    .flex_none()
                    .px_2()
                    .rounded(px(4.))
                    .bg(rgb(p.bg))
                    .cursor_pointer().map(crate::ui::pressable)
                    .child(
                        Icon::new(if expanded {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(px(12.)),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .flex_1()
                            .child(format!("{} 0x{group:08X}", l.t("分组", "Group"))),
                    )
                    .child(
                        muted(p, total.to_string())
                            .px_2()
                            .rounded(gpui::px(2.))
                            .bg(rgb(p.hover)),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.toggle_decal_group(group, cx))),
            );
            if !expanded {
                continue;
            }
            for &i in atlases {
                let atlas = &self.atlases[i];
                let path = atlas.path.clone();
                let mut section = stack().id(("decal-atlas", i)).flex_none().gap_1().child(
                    muted(p, atlas.label())
                        .id(("studio-atlas-title", i))
                        .w_full()
                        .flex_none()
                        .h(px(17.))
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(path.clone()).rounded(crate::ui::control_radius()).build(w, cx)
                        })
                        .font_family("Consolas")
                        .text_size(px(10.))
                        .line_height(px(16.))
                        .whitespace_nowrap(),
                );
                if let Some(error) = self.failed.get(&i) {
                    body = body
                        .child(section.child(crate::ui::feedback::banner(p, &error)));
                    continue;
                }
                let Some(g) = self.dictionaries.get(&i) else {
                    body = body.child(
                        section.child(muted(p, l.t("正在读取图典…", "Loading dictionary…"))),
                    );
                    continue;
                };
                for (warn, message) in [
                    (
                        !g.data.uniform_arrays,
                        l.t(
                            "条目数组长度不一致，部分字段可能缺失",
                            "Array lengths differ. Some entry fields may be missing.",
                        ),
                    ),
                    (
                        g.data.array_lengths.iter().any(|a| a.length.is_none()),
                        l.t(
                            "部分条目字段（如 Color2–4）在字典中缺失",
                            "Some entry fields (such as Color2–4) are missing.",
                        ),
                    ),
                ] {
                    if warn {
                        section = section.child(muted(p, message).text_color(rgb(p.danger)))
                    }
                }
                if g.data.entries.is_empty() {
                    section = section.child(muted(
                        p,
                        l.t("此资源没有可显示的贴花条目", "No decal entries to show."),
                    ))
                }
                let category = match g.data.material.as_ref().map(|t| t.instance) {
                    Some(0x73684efc) => l.t("可悬空", "Can float"),
                    Some(0xe5390a98 | 0x4491de3a) => l.t("投影", "Projected"),
                    _ => l.t("待确认", "Unknown"),
                };
                for (j, entries) in g.data.entries.chunks(cols).enumerate() {
                    let mut line = row().gap_1().h(px(136.)).relative().flex_none();
                    let request = entries
                        .iter()
                        .any(|e| e.raster_status.decodable && !g.cache.contains_key(&e.index));
                    if request && !self.fetching && self.viewer.is_none() {
                        let owner = cx.entity().downgrade();
                        line = line.child(
                            canvas(
                                |_, _, _| (),
                                move |area, _, w, cx| {
                                    if w.content_mask().bounds.intersects(&area) {
                                        cx.defer(move |cx| {
                                            let _ = owner.update(cx, |s, cx| {
                                                s.fetch_studio_tiles(i, j * cols, cx)
                                            });
                                        });
                                    }
                                },
                            )
                            .absolute()
                            .size_full(),
                        );
                    }
                    for (col, e) in entries.iter().enumerate() {
                        let pos = j * cols + col;
                        let status = &e.raster_status;
                        let image = g.cache.get(&e.index);
                        let mut thumb =
                            row().justify_center().w_full().h(px(84.)).overflow_hidden();
                        let mut dims = String::from("—");
                        if let Some(Ok(Preview::Image { image, size, .. })) = image {
                            dims = format!("{}×{}", size[0], size[1]);
                            thumb = thumb.child(
                                gpui::img(image.clone())
                                    .size_full()
                                    .object_fit(ObjectFit::Contain),
                            );
                        } else {
                            thumb = thumb.child(Icon::default().size(px(15.)).path(
                                if !status.decodable || matches!(image, Some(Err(_))) {
                                    "lucide/TriangleAlert.svg"
                                } else {
                                    "lucide/Image.svg"
                                },
                            ))
                        }
                        let hint = if matches!(image, Some(Err(_))) || !status.decodable {
                            l.t("贴花预览不可用", "Decal preview unavailable")
                                .to_owned()
                        } else if placeable {
                            l.t(
                                "点击预览，或拖到场景中放置",
                                "Click to preview or drag into the scene",
                            )
                            .to_owned()
                        } else {
                            hex(e.id.as_ref().map(|k| k.instance))
                        };
                        let mut tile = stack()
                            .id(("studio-decal", pos))
                            .debug_selector(move || format!("studio-decal-{i}-{pos}"))
                            .tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(hint.clone()).rounded(crate::ui::control_radius()).build(w, cx)
                            })
                            .flex_1()
                            .h_full()
                            .min_w_0()
                            .items_center()
                            .overflow_hidden()
                            .border_1()
                            .rounded(px(4.))
                            .border_color(rgb(p.line))
                            .cursor_pointer().map(crate::ui::pressable)
                            .hover(move |d| d.bg(rgb(p.hover)))
                            .text_size(px(10.))
                            .relative()
                            .child(thumb)
                            .child(
                                muted(p, category)
                                    .absolute()
                                    .top(px(4.))
                                    .right(px(4.))
                                    .bg(rgb(p.surface))
                                    .border_1()
                                    .border_color(rgb(p.line))
                                    .rounded(px(3.))
                                    .px_1()
                                    .text_size(px(10.))
                                    .truncate(),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .max_w_full()
                                    .font_family("Consolas")
                                    .child(hex(e.id.as_ref().map(|k| k.instance))),
                            )
                            .child(muted(p, dims).text_size(px(10.)))
                            .child(swatches(e, 8.))
                            .on_click(
                                cx.listener(move |s, _, w, cx| s.open_studio_tile(i, pos, w, cx)),
                            );
                        if placeable
                            && status.decodable
                            && let Some(tgi) = e.id.as_ref().filter(|k| k.instance != 0)
                        {
                            let request = json!({"source":{"packagePath":atlas.path,"atlas":atlas.tgi},"id":tgi,"placement":true});
                            tile = Studio::project_decal_drag(
                                tile.cursor(CursorStyle::OpenHand),
                                json!({"_decal":request}),
                                cx,
                            );
                        }
                        line = line.child(tile);
                    }
                    for _ in entries.len()..cols {
                        line = line.child(div().flex_1());
                    }
                    section = section.child(line);
                }
                body = body.child(section);
            }
        }
        body
    }
}
impl Studio {
    pub(in crate::ui::shell) fn refresh_project_decals(&mut self, cx: &mut Context<Self>) {
        if let Some(g) = self.studio_gallery_mut()
            && g.loaded
        {
            g.loaded = false;
            self.project_list_decals(cx, self.editor_directory());
        }
    }
    pub(in crate::ui::shell) fn project_list_decals(
        &mut self,
        cx: &mut Context<Self>,
        dir: Option<String>,
    ) {
        let Some(active) = self.studio_gallery() else {
            return;
        };
        if !active.needs(&dir) {
            return;
        }
        let stamp = active.generation.clone();
        self.read_service(
            cx,
            move |a| catalog(a, dir.clone()).map(|list| ProjectGallery::new(list, dir)),
            move |s, mut gallery, cx| {
                if let Some(active) = s.studio_gallery_mut()
                    && Arc::ptr_eq(&stamp, &active.generation)
                {
                    for (_, g) in active.dictionaries.drain() {
                        for (_, img) in g.cache {
                            drop_tile(img, cx)
                        }
                    }
                    std::mem::swap(active, &mut gallery);
                    cx.notify();
                }
            },
        );
    }
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub(in crate::ui::shell) fn smoke_decal_step(
        &mut self,
        step: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let state = self.studio_gallery().unwrap();
        let (group, i) = state.fixture_group();
        match step {
            4 => self.toggle_decal_group(group, cx),
            5 => self
                .shell
                .tools
                .decal_scroll
                .set_offset(point(px(0.), px(-state.position(true)))),
            _ => {
                if state.fetching {
                    return false;
                }
                self.open_studio_tile(i, 0, w, cx);
            }
        }
        true
    }
    fn toggle_decal_group(&mut self, group: u32, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let Some(state) = self.studio_gallery_mut() else {
            return;
        };
        if !state.expanded.insert(group) {
            state.expanded.remove(&group);
            cx.notify();
            return;
        }
        let work = state
            .groups
            .get(&group)
            .into_iter()
            .flatten()
            .filter(|i| !state.dictionaries.contains_key(i))
            .map(|&i| (i, state.atlases[i].clone()))
            .collect::<Vec<_>>();
        cx.notify();
        if work.is_empty() {
            return;
        }
        let dir = state
            .selected
            .clone()
            .or_else(|| {
                state.atlases.first().and_then(|v| {
                    std::path::Path::new(&v.path)
                        .parent()
                        .map(|p| p.display().to_string())
                })
            })
            .unwrap_or_default();
        let stamp = state.generation.clone();
        self.read_service(
            cx,
            move |a| {
                studio_tools::scope::acquire(a, dir, false, |scope| {
                    Ok(work
                        .into_iter()
                        .map(|(i, atlas)| {
                            let result = atlas.alias(scope).and_then(|id| {
                                a.block_on(package::read_decal_dictionary(
                                    &a.state,
                                    package::DecalDictionaryRequest {
                                        package_id: id,
                                        tgi: atlas.tgi,
                                        metadata_only: true,
                                    },
                                ))
                            });
                            (i, result)
                        })
                        .collect::<Vec<_>>())
                })
            },
            move |s, rows, cx| {
                if let Some(state) = s.studio_gallery_mut()
                    && Arc::ptr_eq(&stamp, &state.generation)
                {
                    for (i, result) in rows {
                        match result {
                            Ok(data) => {
                                state.failed.remove(&i);
                                state.dictionaries.insert(
                                    i,
                                    Compact {
                                        data,
                                        cache: Default::default(),
                                    },
                                );
                            }
                            Err(e) => {
                                state.failed.insert(i, error_text(e));
                            }
                        }
                    }
                    cx.notify();
                }
            },
        );
    }
    fn fetch_studio_tiles(&mut self, i: usize, start: usize, cx: &mut Context<Self>) {
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let Some(state) = self.studio_gallery() else {
            return;
        };
        if state.fetching {
            return;
        }
        let Some(g) = state.dictionaries.get(&i) else {
            return;
        };
        let Some(atlas) = state.atlases.get(i).cloned() else {
            return;
        };
        let cache = if state.viewer == Some(i) {
            self.shell
                .tools
                .studio_viewer
                .as_ref()
                .and_then(|b| b.deck.prop.atlas.as_ref())
                .map(|g| &g.cache)
                .unwrap_or(&g.cache)
        } else {
            &g.cache
        };
        let ids = g
            .data
            .entries
            .iter()
            .skip(start)
            .take(BATCH)
            .filter(|e| !cache.contains_key(&e.index) && e.raster_status.decodable)
            .map(|e| e.index)
            .collect::<Vec<_>>();
        if ids.is_empty() {
            return;
        }
        let dir = state
            .selected
            .clone()
            .or_else(|| {
                state.atlases.first().and_then(|v| {
                    std::path::Path::new(&v.path)
                        .parent()
                        .map(|p| p.display().to_string())
                })
            })
            .unwrap_or_default();
        let stamp = state.generation.clone();
        self.studio_gallery_mut().unwrap().fetching = true;
        let task = cx.background_executor().spawn(async move {
            let result = studio_tools::scope::acquire(&app, dir, false, |scope| {
                let id = atlas.alias(scope)?;
                Ok(read_images(&app, id, atlas.tgi, ids.clone()))
            });
            match result {
                Ok(tiles) => tiles,
                Err(e) => {
                    let text = error_text(e);
                    ids.into_iter().map(|k| (k, Err(text.clone()))).collect()
                }
            }
        });
        cx.spawn(async move |this, cx| {
            let tiles = task.await;
            let _ = this.update(cx, |s, cx| {
                let Some(state) = s
                    .studio_gallery_mut()
                    .filter(|state| Arc::ptr_eq(&stamp, &state.generation))
                else {
                    return;
                };
                state.fetching = false;
                let next = state.viewer;
                if next == Some(i)
                    && let Some(g) = s
                        .shell
                        .tools
                        .studio_viewer
                        .as_mut()
                        .and_then(|b| b.deck.prop.atlas.as_mut())
                {
                    g.cache.extend(tiles);
                } else if let Some(g) = s
                    .studio_gallery_mut()
                    .and_then(|a| a.dictionaries.get_mut(&i))
                {
                    g.cache.extend(tiles)
                }
                if let Some(idx) = next
                    && let Some(pos) = s
                        .shell
                        .tools
                        .studio_viewer
                        .as_ref()
                        .and_then(|b| b.deck.prop.atlas.as_ref()?.selected)
                {
                    s.fetch_studio_tiles(idx, pos, cx)
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn open_studio_tile(&mut self, i: usize, pos: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.studio_gallery_mut() else {
            return;
        };
        let Some(g) = state.dictionaries.get_mut(&i) else {
            return;
        };
        if pos >= g.data.entries.len() || state.viewer.is_some() {
            return;
        }
        let mut gallery = Gallery::from_data(g.data.clone());
        gallery.cache = std::mem::take(&mut g.cache);
        state.viewer = Some(i);
        let mut viewer = Browser::new(w, cx);
        viewer.deck.prop.atlas = Some(gallery);
        self.shell.tools.studio_viewer = Some(Box::new(viewer));
        self.studio_decal_open(Some(pos), cx);
    }
    pub(super) fn studio_decal_open(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let Some(idx) = self.studio_gallery().and_then(|state| state.viewer) else {
            return;
        };
        let Some(b) = self.shell.tools.studio_viewer.as_mut() else {
            return;
        };
        let Some(g) = b.deck.prop.atlas.as_mut() else {
            return;
        };
        if index.is_some_and(|i| i >= g.data.entries.len()) {
            return;
        }
        g.selected = index;
        b.deck.reset_image(cx);
        if let Some(pos) = index {
            self.fetch_studio_tiles(idx, pos, cx)
        } else if let Some(mut b) = self.shell.tools.studio_viewer.take()
            && let Some(g) = b.deck.prop.atlas.take()
        {
            let state = self.studio_gallery_mut().unwrap();
            state.viewer = None;
            if let Some(row) = state.dictionaries.get_mut(&idx) {
                row.cache = g.cache
            }
        }
        cx.notify();
    }
    pub(in crate::ui::shell::packages) fn project_decal_viewer(&self) -> Option<&Browser> {
        if self.shell.page != Page::Develop {
            return None;
        }
        self.studio_gallery()?.viewer?;
        self.shell.tools.studio_viewer.as_deref()
    }
    pub(in crate::ui::shell::packages) fn active_image_browser(&mut self) -> &mut Browser {
        if self.project_decal_viewer().is_some() {
            return self.shell.tools.studio_viewer.as_deref_mut().unwrap();
        }
        &mut self.shell.browser
    }
}

#[cfg(test)]
impl Studio {
    pub(in crate::ui::shell) fn check_studio_decal(&self, pos: usize, transformed: bool) {
        let b = self.project_decal_viewer().expect("project sheet");
        let g = b.deck.prop.atlas.as_ref().unwrap();
        assert_eq!(g.selected, Some(pos));
        assert!(matches!(
            g.cache.get(&g.id().unwrap()),
            Some(Ok(Preview::Image { .. }))
        ));
        assert!(self.shell.browser.deck.prop.atlas.is_none());
        assert_eq!(b.deck.is_rotated(), transformed);
        assert_eq!(b.deck.zoom.is_some(), transformed);
    }
}
#[cfg(test)]
mod tests {
    use super::{ProjectGallery, json};
    #[test]
    fn studio_atlas_groups_respect_precedence_and_include_distinct_dictionaries() {
        let a = json!({"tgi":{"typeId":1,"group":77,"instance":1},"entryCount":13});
        let b = json!({"tgi":{"typeId":1,"group":77,"instance":2},"entryCount":15});
        let c = json!({"tgi":{"typeId":1,"group":88,"instance":1},"entryCount":23});
        let groups = ProjectGallery::new(
            vec![
                json!({"path":"b","packageId":2,"atlases":[a,b,c]}),
                json!({"path":"a","packageId":1,"atlases":[a]}),
            ],
            None,
        );
        assert_eq!(groups.atlases.len(), 3);
        assert_eq!(groups.atlases[0].path, "a");
        assert_eq!(groups.groups[&77], vec![0, 1]);
        assert_eq!(groups.groups[&88], vec![2]);
    }
}
