//! MapPackageProjectForm.vue and mapProject.ts::configTabs.
//! All tabs share the editor draft. Changing panels never writes the project.
use super::*;
use sc_map::procedural::landform::{Landform, Style};
#[path = "map_package_layers.rs"]
mod layer_fields;
use gpui::{Focusable, RenderOnce, Window};
use gpui_component::{
    Disableable,
    button::Button,
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu, PopupMenuItem},
    switch::Switch,
};

// Measure the available page after both navigation panes, not the window.
const TRACK: f32 = 288.;
const GUTTER: f32 = 12.;
const FORM_WIDTH: f32 = TRACK * 3. + GUTTER * 2.;
const CONTROL_HEIGHT: f32 = 28.;

fn columns(width: Pixels) -> u16 {
    if width >= px(672.) {
        3
    } else if width >= px(432.) {
        2
    } else {
        1
    }
}

fn field_grid(count: u16) -> Div {
    div()
        .grid()
        .grid_cols(count)
        .items_end()
        .min_w_0()
        .w_full()
        .flex_none()
        .gap(px(GUTTER))
}

fn field_group(p: Palette, label: impl Into<SharedString>) -> Div {
    stack().gap_1().flex_none().child(muted(p, label))
}

fn read_only(p: Palette) -> Div {
    row()
        .h(px(CONTROL_HEIGHT))
        .flex_none()
        .min_w_0()
        .px(px(10.))
        .bg(rgb(p.hover))
        .text_color(rgb(p.muted))
        .text_size(px(12.))
        .border_1()
        .border_color(rgb(p.line))
        .rounded(crate::ui::control_radius())
}

const TABS: [(&str, &str, &str, &str, Option<Tab>); 10] = [
    (
        "generation",
        "Mountain",
        "地形生成",
        "Terrain generation",
        Some(Tab::Generation),
    ),
    ("size", "Ruler", "地图尺寸", "Map size", Some(Tab::Region)),
    ("cities", "MapPin", "CityBox", "CityBox", Some(Tab::City(0))),
    (
        "layers",
        "Layers",
        "资源生成",
        "Resource generation",
        Some(Tab::Resources(0)),
    ),
    ("images", "Image", "地图图片", "Map images", None),
    (
        "basic",
        "FileText",
        "基础配置",
        "General",
        Some(Tab::Package),
    ),
    (
        "entries",
        "Globe",
        "词条",
        "Labels",
        Some(Tab::Entries("zh-CN")),
    ),
    (
        "dependencies",
        "Network",
        "游戏资源准备",
        "Game files",
        Some(Tab::Sources),
    ),
    (
        "overview",
        "ListChecks",
        "概览",
        "Overview",
        Some(Tab::Overview),
    ),
    (
        "advanced",
        "Braces",
        "高级（JSON）",
        "Advanced (JSON)",
        Some(Tab::Advanced),
    ),
];
fn selected(tab: Tab, images: bool) -> usize {
    if images {
        return 4;
    }
    match tab {
        Tab::City(_) => 2,
        Tab::Entries(_) => 6,
        Tab::Resources(_) => 3,
        _ => TABS.iter().position(|t| t.4 == Some(tab)).unwrap_or(0),
    }
}

impl Studio {
    pub(super) fn enter_map_package(&mut self, cx: &mut Context<Self>) {
        if self.shell.working || self.shell.flow.cropping_map() {
            return;
        }
        self.shell.project.map_scene.preview = None;
        if self.shell.flow.show_images {
            self.show_artwork(cx);
        }
        self.city_tab(Tab::Generation, false, cx);
        if self.failed.is_none() {
            active(self).configuring = true;
        }
    }
    fn select_config(&mut self, index: usize, cx: &mut Context<Self>) {
        #[cfg(all(feature = "shell-smoke", debug_assertions))]
        if self.smoke {
            eprintln!(
                "Map settings requested {} busy={}",
                TABS[index].0, self.shell.working
            );
        }
        if self.shell.working || self.shell.flow.cropping_map() {
            return;
        }
        let tab = active(self).tab;
        let cur = selected(tab, self.shell.flow.show_images);
        if index == cur {
            return;
        }
        if self.shell.flow.show_images {
            self.show_artwork(cx);
        }
        let Some(mut page) = TABS[index].4 else {
            let l = self.language;
            if let Err(e) = active(self).flush(cx, l) {
                self.failed = Some(e);
                cx.notify();
                return;
            }
            self.show_artwork(cx);
            return;
        };
        if index == 6
            && let Some(lang) = LANGS
                .into_iter()
                .find(|k| active(self).recipe["language"] == *k)
        {
            page = Tab::Entries(lang);
        }
        self.city_tab(page, false, cx);
        if page == Tab::Sources
            && active(self).tab == Tab::Sources
            && active(self).discovery.is_none()
        {
            self.scan_map_sources(None, cx)
        }
    }
    // MapProjectWorkbench.vue @close="file = null". Closing configuration
    // never publishes a project or waits for build-input validation.
    pub(in crate::ui::shell) fn leave_map_package(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shell.reading && self.shell.flow.cities.is_some() {
            self.leave_map_workspace();
        }
        if self.shell.working || self.shell.flow.cropping_map() || self.shell.flow.cities.is_none()
        {
            return;
        }
        if self.shell.flow.show_images {
            self.show_artwork(cx);
        }
        let l = self.language;
        let a = active(self);
        if let Err(error) = a.flush(cx, l) {
            self.failed = Some(error);
            cx.notify();
            return;
        }
        a.preview.cancel();
        a.configuring = false;
        a.welcome = a.draft["generation"]["mode"] == "empty";
        a.tab = Tab::Generation;
        a.form = Form::new(form_value(a.tab, &a.draft, &a.recipe, &a.metadata));
        let empty = a.welcome;
        let same = a
            .scene_source
            .as_ref()
            .is_some_and(|input| input.0 == a.draft && input.1 == a.recipe);
        self.failed = None;
        self.focus.focus(w);
        if empty {
            cx.notify();
        } else if same
            && self.project_terrain
            && self.editor.as_ref().is_some_and(|ed| {
                ed.map().is_some_and(|map| {
                    self.shell
                        .project
                        .selected
                        .as_ref()
                        .and_then(|p| p.folder_path.as_deref())
                        .is_some_and(|root| map.root() == std::path::Path::new(root))
                })
            })
        {
            self.navigate(Page::Editor, cx);
        } else {
            self.open_saved_terrain(cx);
        }
    }
    pub(super) fn draft_controls(&self, p: Palette, cx: &Context<Self>) -> Div {
        let a = self.shell.flow.cities.as_ref().unwrap();
        let mut nav = scroll("map-draft-tabs");
        for (key, zh, en, tab) in [
            ("size", "地图尺寸", "Map size", Tab::Region),
            (
                "layers",
                "资源生成",
                "Resource generation",
                Tab::Resources(0),
            ),
            ("components", "组件库", "Component library", Tab::Components),
            ("paint", "笔刷库", "Brush library", Tab::Brush(0)),
            ("exits", "高速公路出入口", "Highway exits", Tab::Exits),
            ("overview", "概览", "Overview", Tab::Overview),
        ] {
            nav = nav.child(
                item(
                    key,
                    std::mem::discriminant(&a.tab) == std::mem::discriminant(&tab),
                    cx,
                    move |s, _, cx| s.city_tab(tab, false, cx),
                )
                .debug_selector(move || format!("studio-map-{key}"))
                .child(p.language.t(zh, en)),
            );
        }
        stack().w(px(166.)).flex_none().p_2().child(nav).child(ctl(
            "enter-map",
            p.language.t("保存并进入场景", "Save and open scene"),
            true,
            cx,
            |s, w, cx| {
                if active(s).changed(cx) {
                    s.save_map_layout(true, cx)
                } else {
                    s.leave_map_package(w, cx)
                }
            },
        ))
    }
    pub(super) fn map_package(&self, p: Palette, cx: &Context<Self>) -> Div {
        let a = self.shell.flow.cities.as_ref().unwrap();
        let l = p.language;
        let index = selected(a.tab, self.shell.flow.show_images);
        #[cfg(all(feature = "shell-smoke", debug_assertions))]
        if self.smoke && std::env::var_os("OPENSCP_STUDIO_EXCLUSIVE").is_some() {
            eprintln!("Map settings visible {}", TABS[index].0);
        }
        let title = l.t("package.json 项目配置", "package.json project settings");
        let head = row()
            .flex_none()
            .gap_2()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(rgb(p.line))
            .child(Icon::default().path("lucide/FileJson.svg").size(px(15.)))
            .child(heading(title).min_w_0().flex_1().truncate())
            .child(
                ctl(
                    "map-return",
                    l.t("← 返回场景", "← Back to scene"),
                    false,
                    cx,
                    |s, w, cx| s.leave_map_package(w, cx),
                )
                .debug_selector(|| "studio-map-return".into())
                .text_size(px(12.))
                .font_weight(FontWeight::NORMAL),
            );
        let mut nav = scroll("package-navigation").p_2().gap_1();
        for (i, (id, icon, zh, en, _)) in TABS.into_iter().enumerate() {
            nav = nav.child(
                item(("config-tab", i), index == i, cx, move |s, _, cx| {
                    s.select_config(i, cx)
                })
                .focusable()
                .when(index == i, |d| d.tab_index(0))
                .on_key_down(cx.listener(move |s, e: &KeyDownEvent, _, cx| {
                    let n = TABS.len();
                    let next = match e.keystroke.key.as_str() {
                        "home" => 0,
                        "end" => n - 1,
                        "up" => (index + n - 1) % n,
                        "down" => (index + 1) % n,
                        _ => return,
                    };
                    cx.stop_propagation();
                    s.select_config(next, cx)
                }))
                .debug_selector(move || format!("studio-package-{id}"))
                .h(px(32.))
                .flex_none()
                .px_2()
                .gap_2()
                .text_size(px(12.))
                .child(
                    Icon::default()
                        .path(format!("lucide/{icon}.svg"))
                        .size(px(13.)),
                )
                .child(div().truncate().child(l.t(zh, en))),
            );
        }
        let nav = stack()
            .w(px(168.))
            .max_w(relative(0.35))
            .flex_none()
            .border_r_1()
            .border_color(rgb(p.line))
            .child(nav);
        let (_, _, zh, en, _) = TABS[index];
        let mut page = stack().flex_1().min_w_0().min_h_0().gap_3();
        if index != 9 {
            let km = a.draft["sideMeters"].as_f64().unwrap_or_default() / 1000.;
            let sea = a.draft["seaLevel"].as_f64().unwrap_or_default();
            page = page.px_4().py_3().child(
                row()
                    .flex_wrap()
                    .flex_none()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .pb_2()
                    .child(heading(l.t(zh, en)))
                    .child(muted(
                        p,
                        format!(
                            "{km:.1} km · {} {sea} · CityBox {}",
                            l.t("海平面（米）", "Sea level (m)"),
                            cities(&a.draft).len()
                        ),
                    )),
            );
        }
        let cols = a.package_columns;
        let body = if self.shell.flow.show_images {
            self.artwork_view(p, cx)
        } else if let Tab::Resources(i) = a.tab {
            layer_fields::render(self, a, i, p, cx)
        } else if matches!(a.tab, Tab::Sources | Tab::Overview | Tab::Advanced) {
            config::details(a, p, cx).border_0().p_0()
        } else {
            let mut fields = scroll("package-map-fields")
                .debug_selector(|| "package-form".into())
                .w_full()
                .max_w(px(if a.tab == Tab::Generation {
                    2. * TRACK + GUTTER
                } else {
                    FORM_WIDTH
                }))
                .gap(px(GUTTER));
            let one = |key: &str| self.config_field(p, cx, a, key, "", &a.form.value[key]);
            let fixed = |name: &'static str, value: String| {
                field_group(p, name)
                    .child(read_only(p).child(div().min_w_0().truncate().child(value)))
            };
            match a.tab {
                Tab::Entries(current) => {
                    let owner = cx.weak_entity();
                    let selected = LANGS
                        .into_iter()
                        .find(|v| a.recipe["language"] == *v)
                        .unwrap_or(current);
                    fields = fields.child(
                        field_grid(cols).child(
                            field_group(p, l.t("默认语言", "Default language")).child(
                                config_select("map-main-language", selected, p)
                                    .disabled(self.shell.working)
                                    .dropdown_menu(move |mut menu, _, _| {
                                        for lang in LANGS {
                                            let owner = owner.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(lang)
                                                    .checked(lang == selected)
                                                    .on_click(move |_, _, cx| {
                                                        let _ = owner.update(cx, |s, cx| {
                                                            if let Some(a) =
                                                                s.shell.flow.cities.as_mut()
                                                                && matches!(a.tab, Tab::Entries(_))
                                                                && !s.shell.working
                                                                && a.recipe["language"] != lang
                                                            {
                                                                a.recipe["language"] = json!(lang);
                                                                a.modified = true;
                                                                s.saved = false;
                                                                cx.notify()
                                                            }
                                                        });
                                                    }),
                                            );
                                        }
                                        menu
                                    }),
                            ),
                        ),
                    );
                    for lang in LANGS {
                        let required = lang != "zh-TW" || lang == selected;
                        let title = if required {
                            l.t("必填", "Required")
                        } else {
                            l.t("选填", "Optional")
                        };
                        let labels = entries(&a.recipe, lang);
                        let field = |key: &str| {
                            if lang == current {
                                one(key)
                            } else {
                                self.config_field(
                                    p,
                                    cx,
                                    a,
                                    key,
                                    &format!("/labels/{lang}"),
                                    &labels[key],
                                )
                            }
                        };
                        let mut controls = field_grid(cols);
                        for pair in FIELDS.chunks_exact(2) {
                            controls = controls
                                .child(field(pair[0]))
                                .child(field(pair[1]).col_span((cols - 1).max(1)));
                        }
                        fields = fields.child(
                            stack()
                                .gap_2()
                                .flex_none()
                                .child(row().child(heading(lang)).child(muted(p, title)))
                                .child(controls),
                        );
                    }
                }
                Tab::Package => {
                    fields = fields.child(
                        field_grid(cols)
                            .child(one("name"))
                            .child(one("version"))
                            .child(one("author"))
                            .child(biome_select(a, p, cx))
                            .child(one("description").col_span(if cols > 1 { 2 } else { 1 })),
                    )
                 .child(muted(p,l.t("切换原版地区地表材质、光照明暗与自然植被（含棕榈树、沙漠仙人掌等），并调整自动生成的地下水分布。","Switch regional terrain materials, lighting, vegetation and groundwater distribution.")))
                 .child(muted(p,l.t("package.json 中的项目名称、版本和作者为构建必填项。项目描述可留空，游戏内的地区和城市说明请在「词条」中填写。","Name, version and author in package.json are required to build. The description is optional. Use Labels for in-game descriptions.")));
                }
                Tab::Region => {
                    fields = fields.child(
                        field_grid(cols)
                            .child(fixed(l.t("边长（米）", "Side (m)"), "8192 × 8192 m".into()))
                            .child(one("seaLevel"))
                            .child(one("terrainOffset")),
                    )
                  .child(muted(p,l.t("当前仅支持单城。区域与唯一的 CityBox 均固定为 8192 × 8192 米。","Only a single city is supported. The region and its CityBox are fixed at 8192 × 8192 m.")))
                  .child(muted(p,l.t("当前为实验性 8192 × 8192 米单城扩城模式，需要支持扩城的游戏运行环境。","This experimental single-city region requires a runtime that supports 8192 × 8192 m cities.")))
                  .child(row().flex_none().justify_between().child(muted(p,l.t("自动拆除废弃的 RCI 建筑","Automatically clear abandoned RCI buildings"))).child(Switch::new("map-clear-abandoned").checked(false).disabled(true)))
                  .child(muted(p,l.t("此版本暂不可用。请使用游戏内的推土机手动拆除。","Unavailable in this version. Use the in-game bulldozer.")))
                  .child(muted(p,l.t("海平面只升降水面，不改变地形高度；调低会露出更多陆地，调到地形最低点以下就没有水面。船只航线（主航道、近岸水路）自动贴合新水面。","Sea level only moves the water. Lower it to expose land. Shipping lanes and nearshore routes follow the new water level.")))
                  .child(muted(p,l.t("把整张地形统一抬高或压低，海平面保持不动。灰度图整张偏低时，把这里和海平面同时加同一个值，可以整体抬高地图而不改变海岸线和相对山高，同时让地图四周的岩体更厚、可向下挖掘的空间更大。保存并继续绘制高程笔刷时，偏移会并入烘焙高度图并清零。","Raise or lower all terrain without changing sea level. Raise both values equally to keep the shoreline and increase digging depth. When you save and resume sculpting, the offset is baked into the heightmap and reset.")));
                }
                Tab::City(i) if i < cities(&a.draft).len() => {
                    let city = &cities(&a.draft)[i];
                    let names = cities(&a.draft)
                        .iter()
                        .map(|city| {
                            city[l.t("nameZh", "nameEn")]
                                .as_str()
                                .filter(|v| !v.is_empty())
                                .unwrap_or_else(|| city["uid"].as_str().unwrap_or_default())
                                .to_owned()
                        })
                        .collect::<Vec<_>>();
                    let owner = cx.weak_entity();
                    let select = config_select("package-city", names[i].clone(), p)
                        .disabled(self.shell.working)
                        .dropdown_menu(move |mut menu, _, _| {
                            for (n, name) in names.iter().enumerate() {
                                let owner = owner.clone();
                                menu = menu.item(
                                    PopupMenuItem::new(name.clone()).checked(n == i).on_click(
                                        move |_, _, cx| {
                                            let _ = owner.update(cx, |s, cx| {
                                                if s.shell.flow.cities.is_some() {
                                                    s.city_tab(Tab::City(n), false, cx)
                                                }
                                            });
                                        },
                                    ),
                                );
                            }
                            menu
                        });
                    let size = city["size"].as_f64().unwrap_or(8192.);
                    let side = format!(
                        "{} × {} m",
                        city["width"].as_f64().unwrap_or(size),
                        city["height"].as_f64().unwrap_or(size)
                    );
                    fields = fields
                        .child(
                            field_grid(cols)
                                .child(field_group(p, "CityBox").child(select))
                                .child(one("nameZh"))
                                .child(one("nameEn"))
                                .child(fixed(l.t("CityBox 边长（米）", "CityBox side (m)"), side))
                                .child(fixed(
                                    l.t("X 位置（米）", "X position (m)"),
                                    city["x"].as_f64().unwrap_or_default().to_string(),
                                ))
                                .child(fixed(
                                    l.t("Y 位置（米）", "Y position (m)"),
                                    city["y"].as_f64().unwrap_or_default().to_string(),
                                )),
                        ).child(muted(p,l.t("CityBox 占满整个 8K 区域，尺寸和中心位置固定。","The CityBox fills the entire 8K region. Its size and center are fixed.")));
                }
                Tab::City(_) if can_add(&a.draft) => {
                    fields = fields.child(ctl(
                        "add-city",
                        l.t("新增城市", "Add city"),
                        false,
                        cx,
                        |s, _, cx| s.city_tab(Tab::City(0), true, cx),
                    ));
                }
                Tab::Generation => {
                    let g = &a.draft["generation"];
                    let mode = g["mode"].as_str().unwrap_or_default();
                    let legacy = g["realistic"] != true && matches!(mode, "noise" | "coastal");
                    let advanced = a.advanced_terrain.unwrap_or(legacy);
                    let reuse = !matches!(mode, "grayscale" | "baked")
                        && g["asset"]
                            .as_str()
                            .is_some_and(|v| !v.is_empty() && v != "—");
                    fields = fields
                        .child(heading(l.t("生成方式", "Generation method")))
                        .child(
                            row()
                                .flex_none()
                                .child(
                                    ctl(
                                        "terrain-natural",
                                        l.t("真实地形", "Natural terrain"),
                                        g["realistic"] == true,
                                        cx,
                                        |s, _, cx| {
                                            s.mutate_map(cx, |a| {
                                                config::set_mode(&mut a.draft, "landscape")
                                            })
                                        },
                                    )
                                    .flex_1(),
                                )
                                .child(
                                    ctl(
                                        "terrain-import",
                                        if reuse {
                                            l.t("灰度图", "Grayscale")
                                        } else {
                                            l.t("导入灰度图", "Import heightmap")
                                        },
                                        g["mode"] == "grayscale",
                                        cx,
                                        move |s, _, cx| {
                                            if reuse {
                                                s.mutate_map(cx, |a| {
                                                    config::set_mode(&mut a.draft, "grayscale")
                                                })
                                            } else {
                                                s.import_graymap(cx)
                                            }
                                        },
                                    )
                                    .flex_1(),
                                ),
                        );
                    if mode == "empty" {
                        fields = fields.child(muted(p, l.t("选真实地形可直接生成峡谷、群岛、三角洲等地貌，也可导入灰度图。", "Choose natural terrain for canyons, islands, deltas and more, or import a heightmap.")));
                    }
                    if legacy {
                        fields = fields.child(muted(
                            p,
                            format!(
                                "{} · {}",
                                l.t("噪声算法", "Noise algorithm"),
                                terrain_label(g, l)
                            ),
                        ));
                    }
                    if g["mode"] == "baked" {
                        fields=fields.child(muted(p,l.t("当前高程已包含手绘和自动处理。调节强度会在此基础上继续处理。","This heightmap includes previous processing and brush edits. Adjustments apply on top.")));
                    }
                    if mode == "grayscale" && g["nativeHeights"] == true {
                        fields = self.config_fields(
                            fields,
                            p,
                            cx,
                            a,
                            "",
                            &json!({"grayView":a.form.value["grayView"]}),
                        );
                        fields = config::gray_controls(fields, a, p, cx);
                    }
                    if matches!(mode, "grayscale" | "baked")
                        && let Some(asset) =
                            g["asset"].as_str().filter(|x| !x.is_empty() && *x != "—")
                    {
                        fields = fields.child(
                            field_group(p, l.t("灰度图依赖", "Heightmap source")).child(
                                read_only(p).child(path_text(p, "map-package-heightmap", asset)),
                            ),
                        );
                    }
                    fields = fields.child(biome_select(a, p, cx).max_w(px(TRACK)));
                    if matches!(mode, "noise" | "coastal") || g["realistic"] == true {
                        let mut params = field_grid(2);
                        if matches!(mode, "noise" | "coastal") {
                            params = params.child(one("seed"));
                        }
                        if g["realistic"] == true {
                            params = params.child(one("amplitude"));
                        }
                        fields = fields.child(params);
                    }
                    if g["realistic"] == true {
                        fields = fields.child(landform_controls(a, p, cx));
                    }
                    let process = &a.form.value["processing"];
                    fields = fields.child(heading(l.t("自动地形处理", "Terrain processing")));
                    for (key, zh, en) in [
                        ("coast", "自动海岸高程", "Automatic coastal elevation"),
                        ("leveling", "近似平地归并", "Level plains"),
                        ("erosion", "水力侵蚀", "Hydraulic erosion"),
                    ] {
                        let value = process[key].as_f64().unwrap_or_default() as f32;
                        fields = fields.child(slider_row(key, l.t(zh, en), value, p, cx));
                    }
                    fields = fields
                        .child(muted(
                            p,
                            l.t(
                                "拖到 0% 可关闭单项处理。手绘笔刷最后生效。",
                                "Set a slider to 0% to disable that step. Brush edits apply last.",
                            ),
                        ))
                        .child(
                            item("terrain-advanced", false, cx, move |s, _, cx| {
                                let a = active(s);
                                a.advanced_terrain = Some(!advanced);
                                cx.notify()
                            })
                            .debug_selector(|| "studio-terrain-advanced".into())
                            .child(if advanced { "▾" } else { "▸" })
                            .child(l.t(
                                "高级参数与旧版算法",
                                "Advanced settings and legacy algorithms",
                            )),
                        );
                    if advanced {
                        fields = fields.child(terrain_select(g, p, cx).max_w(px(TRACK)));
                        let params = [
                            ("base", g["realistic"] == true),
                            ("reliefScale", process["coast"].as_f64() == Some(0.)),
                            ("frequency", legacy && mode == "noise"),
                        ];
                        if params.iter().any(|(_, show)| *show) {
                            fields = fields.child(
                                field_grid(2).children(
                                    params
                                        .into_iter()
                                        .filter(|(_, show)| *show)
                                        .map(|(k, _)| one(k)),
                                ),
                            );
                        }
                        fields = config::height_controls(fields, a, p, cx);
                        if g["nativeHeights"] == true
                            && matches!(mode, "empty" | "noise" | "grayscale")
                            && (mode != "grayscale" || g["grayView"]["coast"].is_null())
                            && a.form.value["maxElevation"].is_number()
                        {
                            fields = fields.child(one("maxElevation").max_w(px(TRACK)));
                        }
                        if mode == "noise" && a.form.value["noise"].is_object() {
                            fields = self.config_fields(
                                fields,
                                p,
                                cx,
                                a,
                                "/noise",
                                &a.form.value["noise"],
                            );
                        }
                    }
                }
                _ => fields = self.config_fields(fields, p, cx, a, "", &a.form.value),
            }
            if a.tab == Tab::Generation && cols == 3 {
                div()
                    .flex()
                    .flex_1()
                    .gap(px(GUTTER))
                    .min_h_0()
                    .min_w_0()
                    .child(fields)
                    .child(scroll("package-height-preview").child(a.plan.package_preview(a, p)))
            } else {
                if a.tab == Tab::Generation {
                    fields = fields.child(a.plan.package_preview(a, p));
                }
                stack().flex_1().child(fields)
            }
        };
        let owner = cx.weak_entity();
        let page = page
            .child(body)
            .on_children_prepainted(move |bounds, _, cx| {
                let Some(body) = bounds.last() else { return };
                let next = columns(body.size.width);
                if next != cols {
                    let owner = owner.clone();
                    cx.defer(move |cx| {
                        let _ = owner.update(cx, |s, cx| {
                            if let Some(a) = &mut s.shell.flow.cities
                                && a.package_columns != next
                            {
                                a.package_columns = next;
                                cx.notify();
                            }
                        });
                    });
                }
            });
        stack()
            .flex_1()
            .min_w_0()
            .bg(rgb(p.surface))
            .child(head)
            .child(div().flex().flex_1().min_h_0().child(nav).child(page))
    }
}

impl Studio {
    fn config_fields(
        &self,
        mut list: Stateful<Div>,
        p: Palette,
        cx: &Context<Self>,
        a: &Layout,
        base: &str,
        v: &Value,
    ) -> Stateful<Div> {
        if let Some(obj) = v.as_object() {
            if base == "/noise" && obj.values().all(Value::is_number) {
                return list.child(
                    field_grid(2).children(
                        obj.iter()
                            .map(|(key, v)| self.config_field(p, cx, a, key, base, v)),
                    ),
                );
            }
            for (key, value) in obj {
                if key == "grayView" && value.is_object() {
                    let zoom = value["zoom"].as_f64().unwrap_or(1.);
                    let km = a.draft["sideMeters"].as_f64().unwrap_or(8192.) / 1000.;
                    list = list.child(field_grid(2)
                      .child(self.config_field(p,cx,a,"zoom","/grayView",&value["zoom"]))
                      .child(self.config_field(p,cx,a,"sourceWidth","/grayView",&json!((km*zoom*1e5).round()/1e5))))
                      .child(muted(p,p.language.t("填入原图实际宽度可按比例取景。1 倍显示全图，放大后只截取局部。道路、笔刷和地图边界保持原位。","Enter the image width to scale the terrain. At 1× the full image is used. Zoom crops the image without moving roads, brushes or map boundaries.")));
                    if zoom > 1. {
                        for axis in ["x", "y"] {
                            let v = value[axis].as_f64().unwrap_or(50.) as f32;
                            list = list.child(slider_row(
                                axis,
                                forms::label(axis, "/grayView", p.language),
                                v,
                                p,
                                cx,
                            ));
                        }
                    }
                    let calibration = ["relief", "threshold"]
                        .into_iter()
                        .filter(|&key| value[key].is_number())
                        .map(|key| self.config_field(p, cx, a, key, "/grayView", &value[key]))
                        .collect::<Vec<_>>();
                    if !calibration.is_empty() {
                        list = list.child(field_grid(2).children(calibration));
                    }
                } else if value.is_object() {
                    list = list.child(heading(forms::label(key, base, p.language)));
                    list = self.config_fields(list, p, cx, a, &format!("{base}/{key}"), value)
                } else if !value.is_null() {
                    list = list.child(
                        self.config_field(p, cx, a, key, base, value)
                            .max_w(px(TRACK)),
                    );
                }
            }
        }
        list
    }
    fn config_field(
        &self,
        p: Palette,
        cx: &Context<Self>,
        a: &Layout,
        key: &str,
        base: &str,
        v: &Value,
    ) -> Div {
        let path = format!("{base}/{key}");
        let l = p.language;
        let label = match key {
            "maxElevation" => l
                .t(
                    "最高高程（游戏坐标，米）",
                    "Maximum elevation (game coordinates, m)",
                )
                .into(),
            "relief" if base == "/grayView" => {
                l.t("原图高差（米）", "Source elevation range (m)").into()
            }
            "threshold" if base == "/grayView" => {
                l.t("水陆分界（米）", "Water threshold (m)").into()
            }
            "sourceWidth" => l.t("原图覆盖宽度（公里）", "Source width (km)").to_owned(),
            "terrainOffset" => l.t("地形整体升降（米）", "Terrain offset (m)").to_owned(),
            "seaLevel" => l.t("海平面（米）", "Sea level (m)").to_owned(),
            "octaves" => l.t("细节层数", "Octaves").into(),
            "persistence" => l.t("细节强度衰减", "Persistence").into(),
            "lacunarity" => l.t("细节频率倍率", "Lacunarity").into(),
            "warp" => l.t("域扭曲强度", "Warp").into(),
            "offset" if base == "/noise" => l.t("数值偏移", "Offset").into(),
            "seed" => l.t("随机种子", "Seed").into(),
            "frequency" => l.t("噪声频率", "Noise frequency").into(),
            "coverage" => l.t("分布阈值覆盖（%）", "Coverage (%)").to_owned(),
            "density" => l.t("最高浓度（%）", "Peak density (%)").to_owned(),
            "nameZh" => l.t("中文名称", "Chinese name").to_string(),
            "nameEn" => l.t("英文名称", "English name").to_string(),
            "name" => l.t("项目名称", "Project name").to_string(),
            _ => forms::label(key, base, l),
        };
        let required = a.tab == Tab::Package && key != "description";
        let label = if required {
            format!("{label} ({})", l.t("必填", "Required"))
        } else if key == "description" {
            format!("{label} ({})", l.t("选填", "Optional"))
        } else {
            label
        };
        let mut row = field_group(p, label);
        if let Some(value) = v.as_bool() {
            return row.child(
                Switch::new(SharedString::from(path.clone()))
                    .checked(value)
                    .on_click(cx.listener(move |s, on: &bool, _, cx| {
                        if !s.shell.working {
                            active(s).form.replace(&path, json!(on));
                            cx.notify()
                        }
                    })),
            );
        }
        let numeric = v.is_number();
        let percent = matches!(key, "density" | "coverage") && matches!(a.tab, Tab::Resources(_));
        let text = if percent {
            (v.as_f64().unwrap_or_default() * 100.).to_string()
        } else if let Some(value) = v.as_str() {
            value.to_string()
        } else {
            v.to_string()
        };
        row = row.child(ConfigInput {
            owner: cx.weak_entity(),
            project: a.project.clone(),
            tab: a.tab,
            path,
            text,
            numeric,
            percent,
            disabled: self.shell.working,
        });
        row
    }
}

#[derive(IntoElement)]
struct ConfigInput {
    owner: WeakEntity<Studio>,
    project: String,
    tab: Tab,
    path: String,
    text: String,
    numeric: bool,
    percent: bool,
    disabled: bool,
}
impl RenderOnce for ConfigInput {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            owner,
            project,
            tab,
            path,
            text,
            numeric,
            percent,
            disabled,
        } = self;
        let key: SharedString = format!("map-package/{project}/{tab:?}{path}").into();
        let selector = format!("map-package-field{path}");
        let input = w
            .use_keyed_state(key, cx, |w, cx| {
                let field = cx.new(|cx| InputState::new(w, cx).default_value(text.clone()));
                cx.subscribe(
                    &field,
                    move |_: &mut Entity<InputState>, field, event: &InputEvent, cx| {
                        if !matches!(event, InputEvent::Change | InputEvent::Blur) {
                            return;
                        }
                        let text = field.read(cx).value();
                        let value = if numeric {
                            let Some(number) =
                                text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
                            else {
                                return;
                            };
                            if path == "/amplitude" && tab == Tab::Generation {
                                json!(number.clamp(1., 512.))
                            } else if percent {
                                json!(number / 100.)
                            } else {
                                serde_json::from_str::<Value>(text.trim())
                                    .ok()
                                    .filter(Value::is_number)
                                    .unwrap_or_else(|| json!(number))
                            }
                        } else {
                            json!(text.as_ref())
                        };
                        let _ = owner.update(cx, |s, cx| {
                            if s.shell.working {
                                return;
                            }
                            let Some(a) = &mut s.shell.flow.cities else {
                                return;
                            };
                            if a.project != project || a.tab != tab {
                                return;
                            }
                            if let Some((locale, key)) = path
                                .strip_prefix("/labels/")
                                .and_then(|rest| rest.split_once('/'))
                            {
                                if let Some(lang) = LANGS.into_iter().find(|v| *v == locale)
                                    && matches!(a.tab,Tab::Entries(current) if current!=lang)
                                    && FIELDS.contains(&key)
                                {
                                    let mut localized = entries(&a.recipe, lang);
                                    if localized[key] != value {
                                        localized[key] = value;
                                        update(
                                            Tab::Entries(lang),
                                            &localized,
                                            &mut a.draft,
                                            &mut a.recipe,
                                            &mut a.metadata,
                                        );
                                        a.modified = true;
                                        s.saved = false;
                                        cx.notify();
                                    }
                                }
                                return;
                            }
                            if matches!(path.as_str(), "/grayView/zoom" | "/grayView/sourceWidth") {
                                let km = a.draft["sideMeters"].as_f64().unwrap_or(8192.) / 1000.;
                                let zoom = value.as_f64().unwrap_or_default()
                                    / if path.ends_with("sourceWidth") {
                                        km
                                    } else {
                                        1.
                                    };
                                if (1.0..=64.0).contains(&zoom)
                                    && (a.form.value["grayView"]["zoom"].as_f64().unwrap_or(1.)
                                        - zoom)
                                        .abs()
                                        > 1e-5
                                {
                                    a.form.replace("/grayView/zoom", json!(zoom));
                                    s.saved = false;
                                }
                                cx.notify();
                                return;
                            }
                            if a.form.value.pointer(&path) == Some(&value) {
                                return;
                            }
                            if let Some(n)=value.as_f64() {
                                match config::elevation_input(&a.draft,&a.form.value,&path,n) {
                                    Ok(Some(threshold))=>a.form.replace("/grayView/threshold",json!(threshold)),
                                    Ok(None)=>{},
                                    Err(())=>{
                                        if matches!(event,InputEvent::Blur){
                                            if path=="/maxElevation"{
                                                s.failed=Some(s.language.t("最高高程须为 −1024～1024 米之间的数值。","Maximum elevation must be a number between −1024 and 1024 m.").into());
                                            }
                                            cx.notify();
                                        }
                                        return
                                    }
                                }
                            }
                            a.form.replace(&path, value);
                            s.saved = false;
                            cx.notify()
                        });
                    },
                )
                .detach();
                field
            })
            .read(cx)
            .clone();
        if !input.read(cx).focus_handle(cx).is_focused(w) && input.read(cx).value().as_ref() != text
        {
            input.update(cx, |v, cx| v.set_value(text, w, cx));
        }
        div().debug_selector(move || selector).min_w_0().child(
            // Input::h applies only to multiline editors.
            Styled::h(Input::new(&input).disabled(disabled), px(CONTROL_HEIGHT))
                .rounded(crate::ui::control_radius())
                .px(px(10.)),
        )
    }
}

pub(in crate::ui) fn config_select(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    p: Palette,
) -> Button {
    let text = text.into();
    let id = id.into();
    let label_id = id.clone();
    let mut button = Button::new(id.clone()).map(crate::ui::pressable)
        .debug_selector(move || format!("map-select-{id}"))
        .w_full()
        .min_w_0()
        .h(px(CONTROL_HEIGHT))
        .px(px(10.))
        .flex_col()
        .bg(rgb(if p.dark { p.bg } else { p.surface }))
        .border_1()
        .border_color(rgb(p.line))
        .rounded(crate::ui::control_radius())
        .tooltip(text.clone())
        .child(
            div()
                .debug_selector(move || format!("map-select-text-{label_id}"))
                .min_w_0()
                .flex_1()
                .text_size(px(12.))
                .text_color(rgb(p.ink))
                .truncate()
                .child(text),
        )
        .dropdown_caret(true);
    // Stretch Button's internal label row so the caret stays at the far edge.
    button.style().align_items = Some(gpui::AlignItems::Stretch);
    button
}
// MapGenerationPanel.vue uses a single select for the legacy algorithms.
fn terrain_options(l: Locale) -> impl Iterator<Item = (&'static str, &'static str)> {
    [
        ("coastal", "半水湾已验证配方", "Verified Half Coast recipe"),
        ("legacy", "旧版值噪声（兼容）", "Legacy value noise"),
    ]
    .into_iter()
    .chain(config::ALGORITHMS)
    .map(move |(key, zh, en)| (key, l.t(zh, en)))
}
fn terrain_label(g: &Value, l: Locale) -> &'static str {
    let key = match g["mode"].as_str() {
        Some("coastal") => "coastal",
        Some("noise") if g["realistic"] != true => {
            g["noise"]["algorithm"].as_str().unwrap_or("legacy")
        }
        _ => "",
    };
    terrain_options(l)
        .find(|v| v.0 == key)
        .map_or(l.t("噪声算法", "Noise algorithm"), |v| v.1)
}
fn terrain_select(g: &Value, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let label = terrain_label(g, l);
    let owner = cx.weak_entity();
    field_group(p, l.t("噪声算法", "Noise algorithm")).child(
        config_select("terrain-algorithm", label, p).dropdown_menu(move |mut menu, _, _| {
            for (key, name) in terrain_options(l) {
                let owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(name).checked(name == label).on_click(
                    move |_, _, cx| {
                        let _ = owner.update(cx, |s, cx| {
                            s.mutate_map(cx, |a| config::set_mode(&mut a.draft, key))
                        });
                    },
                ));
            }
            menu
        }),
    )
}
fn biome_select(a: &Layout, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let choices = biome_names(l);
    let selected = BIOMES
        .iter()
        .position(|b| a.draft["biome"] == b.0)
        .unwrap_or_default();
    let owner = cx.weak_entity();
    render_biomes(p, l, choices, selected, owner)
}
pub(super) fn biome_names(l: Locale) -> [&'static str; BIOMES.len()] {
    [
        l.t(
            "普通温带陆地（森林与草地）",
            "Temperate land (forest & grassland)",
        ),
        l.t(
            "温带海湾生态（暗礁与海滩）",
            "Coastal bay (dark cliffs & beaches)",
        ),
        l.t(
            "热带滨海生态（金色沙滩与棕榈林）",
            "Tropical coast (golden sand & palm jungle)",
        ),
        l.t(
            "荒漠沙地生态（红岩峡谷与仙人掌）",
            "Desert (red canyon rock & cacti)",
        ),
        l.t(
            "金秋三角洲生态（花岗岩与河口草甸）",
            "Autumn delta (granite rock & river meadow)",
        ),
        l.t("雪地苔原生态（积雪与岩壁）", "Snowy tundra (snow & cliffs)"),
    ]
}
fn render_biomes(
    p: Palette,
    l: Locale,
    choices: [&'static str; BIOMES.len()],
    selected: usize,
    owner: WeakEntity<Studio>,
) -> Div {
    field_group(p, l.t("生态地貌", "Biome")).child(
        config_select("config-biome", choices[selected], p).dropdown_menu(move |mut menu, _, _| {
            for (i, label) in choices.iter().enumerate() {
                let owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(*label).checked(i == selected).on_click(
                    move |_, _, cx| {
                        let _ = owner.update(cx, |s, cx| {
                            s.mutate_map(cx, |a| set_biome(&mut a.draft, BIOMES[i].0))
                        });
                    },
                ))
            }
            menu
        }),
    )
}
fn slider_row(
    key: &'static str,
    label: impl Into<SharedString>,
    value: f32,
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let percent = if matches!(key, "x" | "y") {
        format!("{value:.1}%")
    } else {
        format!("{value:.0}%")
    };
    row()
        .flex_none()
        .gap_2()
        .min_h(px(24.))
        .child(
            muted(p, label)
                .w(px(if p.language.0 { 158. } else { 105. }))
                .max_w(relative(0.4)),
        )
        .child(div().flex_1().min_w_0().child(ProcessSlider {
            owner: cx.weak_entity(),
            key,
            value,
        }))
        .child(muted(p, percent).w(px(48.)).flex_none().text_right())
}

fn style_name(style: Option<Style>, l: Locale) -> &'static str {
    match style {
        None => l.t("旧版海岸", "Classic coast"),
        Some(Style::Random) => l.t("随机地貌", "Random terrain"),
        Some(Style::Plains) => l.t("河畔平原", "River plains"),
        Some(Style::Canyon) => l.t("峡谷台地", "Canyon mesas"),
        Some(Style::Hills) => l.t("丘陵湖泊", "Rolling hills"),
        Some(Style::River) => l.t("河流交汇", "Confluence"),
        Some(Style::Delta) => l.t("河口三角洲", "River delta"),
        Some(Style::Islands) => l.t("群岛", "Archipelago"),
        Some(Style::Lake) => l.t("内陆湖", "Inland lake"),
        Some(Style::Bay) => l.t("海湾半岛", "Bay and headlands"),
        Some(Style::Atoll) => l.t("环礁泻湖", "Atoll lagoon"),
    }
}

fn select_style(d: &mut Value, style: Option<Style>) {
    if let Some(style) = style {
        config::set_mode(d, "landscape");
        d["generation"]["landform"]["style"] = json!(style);
    } else if let Some(g) = d["generation"].as_object_mut() {
        g.remove("landform");
    }
}

fn next_landform(d: &mut Value) {
    config::set_mode(d, "landscape");
    let g = &mut d["generation"];
    let seed = g["seed"].as_u64().unwrap_or_default() as u32;
    g["seed"] = json!(seed.wrapping_add(1));
}

pub(super) fn landform_controls(a: &Layout, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let form = &a.form.value;
    let style = serde_json::from_value::<Landform>(form["landform"].clone())
        .ok()
        .map(|s| s.style);
    let name = style_name(style, l);
    let seed = form["seed"].as_u64().unwrap_or_default() as u32;
    let title = if style == Some(Style::Random) {
        format!(
            "{} · {}",
            l.t("随机", "Random"),
            style_name(Some(Style::Random.resolve(seed)), l)
        )
    } else {
        name.to_owned()
    };
    let owner = cx.weak_entity();
    let select = config_select("map-landform", title, p).dropdown_menu(move |mut menu, _, _| {
        for choice in std::iter::once(Style::Random)
            .chain(Style::PRESETS)
            .map(Some)
            .chain([None])
        {
            let owner = owner.clone();
            menu = menu.item(
                PopupMenuItem::new(style_name(choice, l))
                    .checked(style == choice)
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |s, cx| {
                            s.mutate_map(cx, |a| select_style(&mut a.draft, choice))
                        });
                    }),
            );
        }
        menu
    });
    let mut out = stack().flex_none().gap_2().child(
        row()
            .flex_none()
            .child(div().flex_1().min_w_0().max_w(px(TRACK)).child(select))
            .child(
                ctl(
                    "map-next-landform",
                    l.t("换一张", "Next seed"),
                    false,
                    cx,
                    |s, _, cx| s.mutate_map(cx, |a| next_landform(&mut a.draft)),
                )
                .debug_selector(|| "studio-next-landform".into()),
            ),
    );
    if style.is_some() {
        for (key, zh, en) in [
            ("water", "水域大小", "Water extent"),
            ("plains", "平地倾向", "More plains"),
            ("variation", "曲折程度", "Meanders"),
        ] {
            let value = form["landform"][key].as_f64().unwrap_or_default() as f32;
            out = out.child(slider_row(key, l.t(zh, en), value, p, cx));
        }
    }
    out
}

#[derive(IntoElement)]
struct ProcessSlider {
    owner: WeakEntity<Studio>,
    key: &'static str,
    value: f32,
}
impl RenderOnce for ProcessSlider {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
        let Self { owner, key, value } = self;
        let field = w.use_keyed_state(
            SharedString::from(format!("processing-{key}")),
            cx,
            |_, cx| {
                let state = cx.new(|_| {
                    SliderState::new()
                        .min(0.)
                        .max(100.)
                        .step(if matches!(key, "x" | "y") { 0.1 } else { 1. })
                        .default_value(value)
                });
                cx.subscribe(
                    &state,
                    move |_: &mut Entity<SliderState>,
                          _,
                          SliderEvent::Change(v): &SliderEvent,
                          cx| {
                        let _ = owner.update(cx, |s, cx| {
                            if !s.shell.working
                                && let Some(a) = &mut s.shell.flow.cities
                                && a.tab == Tab::Generation
                            {
                                if matches!(key, "x" | "y") {
                                    a.form.replace(
                                        &format!("/grayView/{key}"),
                                        json!((v.start() as f64 * 10.).round() / 10.),
                                    );
                                } else {
                                    let group = if matches!(key, "water" | "plains" | "variation") {
                                        "landform"
                                    } else {
                                        "processing"
                                    };
                                    a.form.replace(
                                        &format!("/{group}/{key}"),
                                        json!(v.start() as u32),
                                    );
                                }
                                s.saved = false;
                                cx.notify()
                            }
                        });
                    },
                )
                .detach();
                state
            },
        );
        let state = field.read(cx).clone();
        if state.read(cx).value().start() != value {
            state.update(cx, |s, cx| s.sync_value(value, cx));
        }
        Slider::new(&state)
    }
}

#[derive(IntoElement)]
pub(super) struct ManifestView(pub String);
impl RenderOnce for ManifestView {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = w.use_keyed_state("map-advanced-json", cx, |w, cx| {
            InputState::new(w, cx)
                .code_editor("json")
                .line_number(true)
                .soft_wrap(false)
                .default_value(self.0.clone())
        });
        if state.read(cx).value().as_ref() != self.0 {
            state.update(cx, |s, cx| s.set_value(self.0, w, cx));
        }
        Input::new(&state).disabled(true).h_full().w_full()
    }
}

// MapProjectOverview.vue keeps all five sections expanded by default.
pub(super) fn overview(a: &Layout, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let g = &a.draft["generation"];
    let text = |v: &Value| match v {
        Value::String(s) if !s.is_empty() => s.clone(),
        Value::Number(n) => n
            .as_f64()
            .map(|v| v.to_string())
            .unwrap_or_else(|| n.to_string()),
        _ => "—".to_owned(),
    };
    let mut list = scroll("package-summary").gap_3();
    for (id, name) in [
        l.t("地形生成", "Terrain generation"),
        l.t("基础配置", "General"),
        "CityBox",
        l.t("词条", "Labels"),
        l.t("游戏资源准备", "Game files"),
    ]
    .into_iter()
    .enumerate()
    {
        let closed = a.collapsed_sections[id];
        let mut card = panel(p).flex_none().p_3().gap_1().child(
            item(("map-summary", id), false, cx, move |s, _, cx| {
                let a = active(s);
                a.collapsed_sections[id] = !a.collapsed_sections[id];
                cx.notify();
            })
            .debug_selector(move || format!("map-summary-{id}"))
            .px_0()
            .child(if closed { "▸" } else { "▾" })
            .child(heading(name)),
        );
        if !closed {
            let mut rows: Vec<(String, String)> = Vec::new();
            let mut heightmap_row = None;
            match id {
                0 => {
                    let mode = if g["realistic"] == true {
                        l.t("真实地形", "Natural terrain")
                    } else {
                        match g["mode"].as_str() {
                            Some("baked") => l.t("已烘焙地形", "Baked terrain"),
                            Some("grayscale") => l.t("导入灰度图", "Heightmap"),
                            Some("coastal") => l.t("半水湾海岸", "Half Coast"),
                            Some("noise") => l.t("噪声生成", "Noise"),
                            _ => l.t("空白地形", "Empty terrain"),
                        }
                    };
                    rows.push((l.t("生成方式", "Generation method").into(), mode.into()));
                    if let Ok(settings) = serde_json::from_value::<Landform>(g["landform"].clone())
                    {
                        let seed = g["seed"].as_u64().unwrap_or_default() as u32;
                        rows.push((
                            l.t("地貌", "Landform").into(),
                            style_name(Some(settings.style.resolve(seed)), l).into(),
                        ));
                    }
                    rows.push((
                        l.t("生态地貌", "Biome").into(),
                        biome_names(l)[BIOMES
                            .iter()
                            .position(|b| a.draft["biome"] == b.0)
                            .unwrap_or_default()]
                        .into(),
                    ));
                    if g["mode"] != "coastal" {
                        if g["nativeHeights"] == true {
                            rows.push((
                                l.t("高程计算", "Elevation").into(),
                                l.t("游戏原生自动高程", "Native automatic elevation").into(),
                            ));
                            if !g["maxElevation"].is_null() {
                                rows.push((
                                    l.t("最高海拔（米）", "Maximum elevation (m)").into(),
                                    text(&g["maxElevation"]),
                                ));
                            }
                        }
                        if g["nativeHeights"] != true || g["realistic"] == true {
                            for key in ["base", "amplitude"] {
                                rows.push((forms::label(key, "", l), text(&g[key])));
                            }
                        }
                    }
                    rows.push((l.t("随机种子", "Seed").into(), text(&g["seed"])));
                    rows.push((
                        l.t("边长（米）", "Side (m)").into(),
                        text(&a.draft["sideMeters"]),
                    ));
                    rows.push((
                        l.t("海平面（米）", "Sea level (m)").into(),
                        text(&a.draft["seaLevel"]),
                    ));
                    if g["mode"] == "grayscale" {
                        heightmap_row = Some(rows.len());
                        rows.push((
                            l.t("灰度图依赖", "Heightmap source").into(),
                            text(&g["asset"]),
                        ));
                    }
                }
                1 => {
                    for key in ["name", "version", "author", "description"] {
                        rows.push((forms::label(key, "", l), text(&a.metadata[key])));
                    }
                    rows.push(("mod_type".into(), "map".into()));
                    let manifest = &a.state["manifest"];
                    let origin = if manifest["map_editor"].is_object() {
                        l.t("地图编辑器", "Map editor").to_owned()
                    } else if manifest["workflow"] == "half-coast" {
                        l.t("半水湾海岸", "Half Coast").to_owned()
                    } else {
                        text(&manifest["workflow"])
                    };
                    rows.push((l.t("项目类型", "Project type").into(), origin));
                }
                2 => {
                    for city in cities(&a.draft) {
                        let title = ["nameZh", "nameEn", "uid"]
                            .iter()
                            .filter_map(|key| city[*key].as_str())
                            .find(|v| !v.is_empty())
                            .unwrap_or("—");
                        rows.push((String::new(), title.to_owned()));
                        for (key, label) in [
                            ("nameZh", l.t("中文名称", "Chinese name")),
                            ("nameEn", l.t("英文名称", "English name")),
                            ("x", l.t("X 位置（米）", "X position (m)")),
                            ("y", l.t("Y 位置（米）", "Y position (m)")),
                            ("size", l.t("CityBox 边长（米）", "CityBox side (m)")),
                        ] {
                            rows.push((label.into(), text(&city[key])));
                        }
                    }
                }
                3 => {
                    for (locale, labels) in a.recipe["labels"].as_object().into_iter().flatten() {
                        rows.push((String::new(), locale.clone()));
                        for (key, value) in
                            FIELDS.iter().zip(labels.as_array().into_iter().flatten())
                        {
                            rows.push((forms::label(key, "", l), text(value)));
                        }
                    }
                }
                _ => {
                    for group in ["sources", "shared_sources"] {
                        for (key, path) in a.recipe[group].as_object().into_iter().flatten() {
                            rows.push((config::source_label(key, l).into(), text(path)));
                        }
                    }
                }
            }
            for (index, (label, v)) in rows.into_iter().enumerate() {
                if label.is_empty() {
                    card = card.child(heading(v));
                } else {
                    let line = row()
                        .items_start()
                        .min_w_0()
                        .flex_none()
                        .child(muted(p, label).w(px(144.)).max_w(relative(0.45)));
                    card = card.child(if id == 4 {
                        line.child(path_text(p, ("map-summary-source", index), &v))
                    } else if heightmap_row == Some(index) {
                        line.child(path_text(p, "map-summary-heightmap", &v))
                    } else {
                        line.child(div().flex_1().min_w_0().child(v))
                    });
                }
            }
        }
        list = list.child(card);
    }
    stack().flex_1().min_w_0().min_h_0().child(list)
}

#[cfg(test)]
mod landform_tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn studio_landform_switches_keep_old_drafts_and_controls() {
        let mut draft = json!({"seaLevel":-850.,"generation":{"mode":"noise","nativeHeights":true,
            "realistic":true,"base":-870.,"amplitude":170.,"offset":20.,"seed":4294967295u32}});
        let before = draft.clone();
        let form = config::fields(&draft);
        config::update(&mut draft, &form);
        assert_eq!(before, draft);
        select_style(&mut draft, Some(Style::River));
        let mut form = config::fields(&draft);
        form["landform"]["water"] = json!(71);
        config::update(&mut draft, &form);
        next_landform(&mut draft);
        assert_eq!(draft["generation"]["seed"], 0);
        assert_eq!(draft["generation"]["landform"]["style"], "river");
        assert_eq!(draft["generation"]["landform"]["water"], 71);
        assert_eq!(draft["generation"]["amplitude"], 170.);
        assert_eq!(draft["generation"]["base"], -870.);
        for style in Style::PRESETS {
            assert_ne!(
                style_name(Some(style), Locale(true)),
                style_name(Some(style), Locale(false))
            );
        }
        select_style(&mut draft, None);
        assert!(draft["generation"].get("landform").is_none());
        assert_eq!(draft["generation"]["realistic"], true);
        for mode in ["coastal", "legacy", "grayscale", "perlin"] {
            config::set_mode(&mut draft, "landscape");
            config::set_mode(&mut draft, mode);
            assert!(draft["generation"].get("landform").is_none());
        }
    }
}
