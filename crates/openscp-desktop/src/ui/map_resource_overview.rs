//! Source setup and per-city resource coverage for the Studio resource editor.
use super::*;
use studio_tools::scope;

// MapResourceWorkbench.vue terrainPackages. Derive from the project scope
// at presentation and selection, never retain package handles between scans.
pub(super) fn terrain_sources(paths: &[String]) -> impl Iterator<Item = &str> {
    paths.iter().map(String::as_str).filter(|path| {
        let name = path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        name.strip_prefix("simcity_")
            .unwrap_or(&name)
            .starts_with("regionterrain")
            && name.ends_with(".package")
    })
}
pub(super) fn city_name(
    site: &resources::Site,
    terrain: Option<&studio_tools::region::ResourcePreview>,
    l: Locale,
) -> String {
    site.name
        .clone()
        .or_else(|| terrain.and_then(|scene| scene.city_title(&site.uid, l)))
        .unwrap_or_else(|| format!("{} {}", l.t("城市", "City"), site.uid))
}
fn group_name(doc: &Document, l: Locale) -> String {
    if let Some(name) = doc.sites.first().and_then(|site| site.name.clone()) {
        return name;
    }
    let group = doc.source["group"].as_str().unwrap_or_default();
    u32::from_str_radix(group, 16)
        .ok()
        .and_then(|id| region_map::region_display_name(id, !l.0))
        .unwrap_or(group)
        .to_owned()
}
impl Studio {
    pub(super) fn list_terrain(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        let l = self.language;
        self.read_service(
            cx,
            move |_| {
                let data = dbpf::Package::open(&file).map_err(support::invalid)?;
                let regions = region_map::list_regions(&data);
                if regions.is_empty() {
                    return Err(support::invalid(l.t("没有找到地区。", "No regions found.")));
                }
                Ok((file, regions))
            },
            |s, (file, regions), _| {
                let f = &mut s.shell.flow.fields;
                f.package = Some(file);
                f.selected_region = (regions.len() == 1).then_some(0);
                f.regions = regions;
            },
        );
    }
}
impl Fields {
    pub(super) fn source_setup(
        &self,
        packages: &[String],
        p: Palette,
        cx: &Context<Studio>,
    ) -> Div {
        let l = p.language;
        let mut card=panel(p).w(px(408.)).max_w_full().flex_none().gap(px(13.)).p(px(20.))
       .child(Icon::default().path("lucide/Map.svg").size(px(26.)).text_color(rgb(p.primary)))
       .child(heading(l.t("选择地图来源","Choose a map source")))
       .child(muted(p,if self.choosing {l.t("更换来源会清空当前编辑。","Replacing the source replaces the current resource strokes.")}else{l.t("选择城市的 EGB 文件即可编辑资源，无需先导入地形包。保存编辑后，在 Actions 中构建 EGB 副本。","Choose a city EGB to edit resources without a terrain package. Save edits, then build an EGB copy in Actions.")}))
       .child(row().child(ctl("resource-egb",l.t("导入 EGB 存档","Import EGB save"),true,cx,|s,_,cx|s.pick_field_path(2,cx)).flex_row_reverse().child(Icon::default().path("lucide/FolderOpen.svg").size(px(16.)))))
       .child(item("resource-advanced",false,cx,|s,_,cx|{
           let f=&mut s.shell.flow.fields;
           f.advanced=!f.advanced;cx.notify();
       }).debug_selector(||"studio-resource-advanced".into()).child(if self.advanced{"⌄"}else{"›"}).child(l.t("地形包与区域存档（原有入口）","Terrain package and region save (existing workflow)")));
        if self.advanced {
            if terrain_sources(packages).next().is_some() {
                card = card
                    .child(muted(p, l.t("已加载的地形包", "Loaded terrain packages")))
                    .child(scope::menu(
                        "terrain-loaded",
                        terrain_sources(packages)
                            .map(|v| {
                                std::path::Path::new(v)
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned()
                            })
                            .collect(),
                        terrain_sources(packages)
                            .position(|v| self.package.as_deref() == Some(std::path::Path::new(v))),
                        l.t("选择已加载的地形包", "Choose a loaded terrain package"),
                        cx,
                        |s, i, _, cx| {
                            let selection = terrain_sources(s.editor_packages())
                                .nth(i)
                                .map(PathBuf::from);
                            if let Some(path) = selection {
                                s.list_terrain(path, cx)
                            }
                        },
                    ));
            }
            card = card.child(
                row()
                    .flex_wrap()
                    .child(
                        ctl(
                            "terrain-open",
                            l.t("导入地形包", "Import terrain package"),
                            false,
                            cx,
                            |s, _, cx| s.pick_field_path(0, cx),
                        )
                        .debug_selector(|| "studio-resource-package".into()),
                    )
                    .child(ctl(
                        "terrain-save",
                        l.t("导入区域存档", "Import region save"),
                        false,
                        cx,
                        |s, _, cx| s.pick_field_path(1, cx),
                    )),
            );
            if let Some(path) = &self.save_directory {
                card = card
                    .child(
                        row().flex_none().min_w_0().child(
                            path_text(p, "resource-save-directory", &path.to_string_lossy())
                                .text_color(rgb(p.muted)),
                        ),
                    )
                    .child(ctl(
                        "remove-save",
                        l.t("移除存档", "Remove save"),
                        false,
                        cx,
                        |s, _, cx| {
                            s.shell.flow.fields.save_directory = None;
                            cx.notify()
                        },
                    ));
            }
            if let Some(file) = &self.package {
                card = card.child(
                    row().flex_none().min_w_0().child(
                        path_text_with(
                            p,
                            "resource-terrain-path",
                            &file.to_string_lossy(),
                            file.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                        )
                        .text_color(rgb(p.muted)),
                    ),
                );
            }
            if !self.regions.is_empty() {
                card = card
                    .child(muted(p, l.t("区域", "Region")))
                    .child(scope::menu(
                        "source-region",
                        self.regions
                            .iter()
                            .map(|r| {
                                let name = if l.0 {
                                    r.display_name_en.as_ref()
                                } else {
                                    r.display_name.as_ref()
                                };
                                name.or(r.display_name.as_ref())
                                    .or(r.display_name_en.as_ref())
                                    .unwrap_or(&r.numeric_id)
                                    .clone()
                            })
                            .collect(),
                        self.selected_region,
                        l.t("选择区域", "Select a region"),
                        cx,
                        |s, i, _, cx| {
                            let f = &mut s.shell.flow.fields;
                            f.selected_region = (i < f.regions.len()).then_some(i);
                            cx.notify()
                        },
                    ));
            }
        }
        let mut actions = row().justify_end();
        if self.choosing {
            actions = actions.child(ctl(
                "cancel-source",
                l.t("取消", "Cancel"),
                false,
                cx,
                |s, _, cx| {
                    if !s.shell.working {
                        let f = &mut s.shell.flow.fields;
                        f.choosing = false;
                        f.package = None;
                        f.selected_region = None;
                        f.regions.clear();
                        f.save_directory = None;
                        cx.notify()
                    }
                },
            ));
        }
        if self.package.is_some() {
            actions=actions.child(ctl("open-region",l.t("打开区域","Open region"), self.selected_region.is_some(),cx,|s,_,cx|{
                let f=&s.shell.flow.fields;
                let Some(region)=f.selected_region.and_then(|i|f.regions.get(i)) else{return;};
                let source=json!({"packagePath":f.package,"group":format!("{:08X}",region.group),"saveDirectory":f.save_directory});
                s.source_fields(source,cx);
            }).when(self.selected_region.is_none(),|d|d.opacity(0.48).cursor_default()).debug_selector(||"studio-resource-open-region".into()));
        }
        if self.package.is_some() || self.choosing {
            card = card.child(actions);
        }
        stack().flex_1().child(
            scroll("resource-setup")
                .items_center()
                .child(div().flex_1())
                .child(card)
                .child(div().flex_1()),
        )
    }
}

fn back(p: Palette, cx: &Context<Studio>) -> Div {
    row().child(
        ctl(
            "resource-back",
            p.language.t("返回地图", "Return to map"),
            false,
            cx,
            |s, _, cx| {
                s.shell.flow.fields.overview = None;
                cx.notify()
            },
        )
        .border_0()
        .bg(rgb(p.bg))
        .flex_row_reverse()
        .child(Icon::default().path("lucide/ArrowLeft.svg").size(px(15.)))
        .debug_selector(|| "studio-resource-back".into()),
    )
}
pub(super) fn empty(p: Palette, cx: &Context<Studio>) -> Div {
    stack()
        .flex_1()
        .p_6()
        .gap_4()
        .child(back(p, cx))
        .child(muted(
            p,
            p.language.t(
                "打开区域后可查看城市与资源。",
                "Open a region to see cities and resources.",
            ),
        ))
}
#[derive(Default)]
pub(super) struct Summary(Vec<[Option<(f32, bool)>; 7]>);
impl Summary {
    pub(super) fn new(doc: &Document) -> Self {
        Self(
            (0..doc.sites.len())
                .map(|i| LAYERS.map(|(id, ..)| doc.layer_coverage(i, id)))
                .collect(),
        )
    }
    pub(super) fn show(
        &self,
        doc: &Document,
        terrain: Option<&studio_tools::region::ResourcePreview>,
        p: Palette,
        cx: &Context<Studio>,
    ) -> Div {
        let l = p.language;
        let snapshot = doc.source["egbFile"].is_string();
        let save = snapshot || doc.source["saveDirectory"].is_string();
        let mut cards = row().flex_wrap().gap_3().items_start().flex_none();
        for (i, site) in doc.sites.iter().enumerate() {
            let changed = self.0[i].iter().flatten().any(|v| v.1);
            let mut card = panel(p)
                .min_w(px(315.))
                .flex_grow()
                .flex_basis(px(315.))
                .max_w_full()
                .gap_2()
                .child(
                    row()
                        .justify_between()
                        .child(
                            stack()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(muted(
                                    p,
                                    if snapshot {
                                        l.t("EGB 存档", "EGB save").into()
                                    } else {
                                        format!("{} {}", l.t("槽位", "Slot"), site.uid)
                                    },
                                ))
                                .child(heading(city_name(site, terrain, l)).truncate()),
                        )
                        .child(
                            ctl(("open-city", i), "", false, cx, move |s, _, cx| {
                                let f = &mut s.shell.flow.fields;
                                let layer = f.layer;
                                f.overview = None;
                                s.choose_grid(i, layer, Mode::Inspect, cx);
                            })
                            .w(px(38.))
                            .child(
                                Icon::default()
                                    .path("lucide/ArrowUpRight.svg")
                                    .size(px(17.)),
                            )
                            .debug_selector(move || format!("studio-open-city-{i}").into()),
                        ),
                )
                .child(
                    row()
                        .justify_between()
                        .when(!snapshot, |d| {
                            let [x0, y0, x1, y1] = site.bounds;
                            d.child(muted(
                                p,
                                format!(
                                    "{} {:.0}, {:.0}",
                                    l.t("城市中心", "City center"),
                                    (x0 + x1) / 2.,
                                    (y0 + y1) / 2.
                                ),
                            ))
                        })
                        .child(muted(
                            p,
                            if changed {
                                l.t("已修改", "Modified")
                            } else {
                                l.t("未修改", "Unchanged")
                            },
                        )),
                )
                .child(heading(l.t("资源覆盖率", "Resource coverage")));
            for (j, (id, zh, en, color)) in LAYERS.iter().copied().enumerate() {
                if id == WIND || (id == POLLUTION && !save) {
                    continue;
                }
                let report = self.0[i][j];
                let (track, fill) = chart_bar(5., report.map(|v| v.0 / 100.).unwrap_or_default());
                let label = report
                    .map(|v| format!("{:.1}%", v.0))
                    .unwrap_or_else(|| l.t("无数据", "No data").into());
                card = card.child(
                    row()
                        .flex_none()
                        .child(
                            row()
                                .w(px(114.))
                                .gap_1()
                                .text_size(px(12.))
                                .child(div().size(px(6.)).rounded(gpui::px(2.)).bg(rgb(color)))
                                .child(l.t(zh, en)),
                        )
                        .child(track.bg(rgb(p.line)).child(fill.bg(rgb(color))))
                        .child(muted(p, label).w(px(52.)).text_right()),
                );
                if report.is_some_and(|v| v.1) {
                    card = card.child(muted(p, l.t("已修改", "Modified")).text_color(rgb(p.brand)));
                }
            }
            cards = cards.child(card);
        }
        let mut header = panel(p)
            .flex_none()
            .gap_2()
            .child(muted(
                p,
                if snapshot {
                    "EGB"
                } else {
                    l.t("地区", "Region")
                },
            ))
            .child(heading(group_name(doc, l)).text_size(px(20.)));
        if !snapshot {
            header = header.child(muted(
                p,
                format!(
                    "{}   ·   {} {}",
                    doc.source["group"].as_str().unwrap_or_default(),
                    doc.sites.len(),
                    l.t("座城市", "cities")
                ),
            ));
        }
        stack().flex_1().child(
            scroll("resource-summary")
                .gap_3()
                .p_5()
                .child(back(p, cx))
                .child(header)
                .child(cards),
        )
    }
}

#[::core::prelude::v1::test]
fn studio_map_resource_scope_sieves_terrain_only() {
    let paths = [
        r"D:\SimCityData\SimCity_RegionTerrain0.package",
        "D:/Data/RegionTerrainDLC.PACKAGE",
        "D:/Data/Graphics.package",
        "D:/Data/ModifiedRegionTerrain0.package",
        "D:/Data/RegionTerrain0.package.bak",
    ]
    .map(String::from);
    assert_eq!(terrain_sources(&paths).collect::<Vec<_>>(), &paths[..2]);
}
