//! Source setup and per-city resource coverage for the Studio resource editor.
use super::*;
use studio_tools::scope;

pub(super) fn terrain_sources(
    app: &Services,
    dir: Option<PathBuf>,
) -> Result<Vec<PathBuf>, CommandError> {
    let directory = match dir {
        Some(path) => path.display().to_string(),
        None => app
            .block_on(settings_get(&app.state))?
            .game_data_path
            .unwrap_or_default(),
    };
    if directory.is_empty() {
        return Ok(vec![]);
    }
    scope::acquire(app, directory, true, |scope| {
        Ok(scope
            .packages
            .iter()
            .map(|v| PathBuf::from(&v.path))
            .filter(|path| {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                name.strip_prefix("simcity_")
                    .unwrap_or(&name)
                    .starts_with("regionterrain")
                    && name.ends_with(".package")
            })
            .collect())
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
        self.service(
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
                f.regions = regions;
            },
        );
    }
}
impl Fields {
    pub(super) fn source_setup(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut card=panel(p).w(px(420.)).max_w_full().flex_none().gap_3()
       .child(Icon::default().path("lucide/Map.svg").size(px(26.)).text_color(rgb(p.brand)))
       .child(heading(l.t("选择地图资源来源","Select a map resource source")))
       .child(muted(p,if self.choosing {l.t("更换来源会替换当前项目的资源笔划。","Replacing the source replaces the current resource strokes.")}else{l.t("打开城市 EGB 快照，或在高级选项中选择地区地形包与区域存档。","Open a city EGB snapshot or choose a terrain package and region save under Advanced.")}))
       .child(row().child(ctl("resource-egb",l.t("选择 EGB 快照","Choose EGB snapshot"),true,cx,|s,_,cx|s.pick_field_path(2,cx))))
       .child(item("resource-advanced",false,cx,|s,_,cx|{
           let f=&mut s.shell.flow.fields;
           f.advanced=!f.advanced;cx.notify();
       }).child(if self.advanced{"⌄"}else{"›"}).child(l.t("高级来源","Advanced sources")));
        if self.advanced {
            card = card
                .child(scope::menu(
                    "terrain-loaded",
                    self.loaded
                        .iter()
                        .map(|v| {
                            v.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned()
                        })
                        .collect(),
                    None,
                    l.t("选择已加载的地形包", "Choose a loaded terrain package"),
                    cx,
                    |s, i, _, cx| {
                        if let Some(path) = s.shell.flow.fields.loaded.get(i).cloned() {
                            s.list_terrain(path, cx)
                        }
                    },
                ))
                .child(
                    row()
                        .flex_wrap()
                        .child(ctl(
                            "terrain-game-folder",
                            l.t("游戏目录", "Game directory"),
                            false,
                            cx,
                            |s, _, cx| s.pick_field_path(3, cx),
                        ))
                        .child(ctl(
                            "terrain-open",
                            l.t("选择地形包", "Choose package"),
                            false,
                            cx,
                            |s, _, cx| s.pick_field_path(0, cx),
                        ))
                        .child(ctl(
                            "terrain-save",
                            l.t("选择区域存档", "Choose region save"),
                            false,
                            cx,
                            |s, _, cx| s.pick_field_path(1, cx),
                        )),
                );
            if let Some(path) = &self.save_directory {
                card = card.child(muted(p, path.display().to_string())).child(ctl(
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
        }
        if self.choosing {
            card = card.child(ctl(
                "cancel-source",
                l.t("取消", "Cancel"),
                false,
                cx,
                |s, _, cx| {
                    if !s.shell.working {
                        let f = &mut s.shell.flow.fields;
                        f.choosing = false;
                        f.save_directory = None;
                        cx.notify()
                    }
                },
            ));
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
                .w(px(326.))
                .max_w_full()
                .gap_2()
                .flex_none()
                .child(
                    row()
                        .justify_between()
                        .child(heading(city_name(site, terrain, l)).truncate())
                        .child(
                            ctl(
                                ("open-city", i),
                                l.t("编辑", "Edit"),
                                false,
                                cx,
                                move |s, _, cx| {
                                    let f = &mut s.shell.flow.fields;
                                    let layer = f.layer;
                                    f.overview = None;
                                    s.choose_grid(i, layer, Mode::Inspect, cx);
                                },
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
                                format!("{:.0}, {:.0}", (x0 + x1) / 2., (y0 + y1) / 2.),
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
                let label = report
                    .map(|v| format!("{:.1}%", v.0))
                    .unwrap_or_else(|| l.t("不可用", "N/A").into());
                card = card.child(
                    row()
                        .flex_none()
                        .child(div().w(px(114.)).text_size(px(12.)).child(l.t(zh, en)))
                        .child(
                            div()
                                .flex_1()
                                .h(px(5.))
                                .rounded_full()
                                .bg(rgb(p.line))
                                .child(
                                    div()
                                        .w(relative(report.map(|v| v.0 / 100.).unwrap_or_default()))
                                        .h_full()
                                        .bg(rgb(color))
                                        .rounded_full(),
                                ),
                        )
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
                .child(row().child(ctl(
                    "resource-back",
                    l.t("返回地图", "Return to map"),
                    false,
                    cx,
                    |s, _, cx| {
                        s.shell.flow.fields.overview = None;
                        cx.notify()
                    },
                )))
                .child(header)
                .child(cards),
        )
    }
}
