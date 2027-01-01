use super::*;
#[path = "road_fields.rs"]
mod fields;
use gpui_component::{Disableable, switch::Switch};
use packages::studio_scene::{Source, Stage, View};
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Tab {
    #[default]
    Assets,
    Editor,
    Info,
    Pack,
}
#[derive(Default)]
pub struct Workbench {
    pub tab: Tab,
    next_density: usize,
    inputs: fields::Editors,
    pub legacy: bool,
    pub pair: bool,
    pub view: &'static str,
    future: bool,
    undo: Vec<(Value, usize)>,
    redo: Vec<(Value, usize)>,
    preview: Stage,
    cards: [Stage; 3],
    menu: bool,
    dependencies: Option<bool>,
    pub(super) art_dirty: bool,
    images: std::collections::HashMap<String, Arc<gpui::Image>>,
    orbit: View,
    drag: Option<Point<Pixels>>,
}
impl Workbench {
    pub fn new(legacy: bool) -> Self {
        Self {
            legacy,
            view: "ground",
            ..Default::default()
        }
    }
    pub fn reset_fields(&mut self) {
        self.inputs = fields::Editors::default();
    }
    pub fn field_error(&self, l: Locale) -> Option<&'static str> {
        self.inputs.error(l)
    }
    pub fn change_member(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.view = "ground";
        self.tab = Tab::Editor;
        self.orbit = View::default();
    }
    pub(super) fn snapshot(s: &Value) -> Value {
        json!({"section": s["section"], "recipe": s["recipe"], "baseRecipe": s["baseRecipe"], "composition": s["composition"], "streetlights": s["streetlights"]})
    }
    pub fn remember(&mut self, v: Value, i: usize) {
        self.undo.push((v, i));
        self.redo.clear();
    }
    pub fn history(&mut self, s: &mut Value, i: &mut usize, back: bool) {
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        if let Some((parts, n)) = from.pop() {
            to.push((Self::snapshot(s), *i));
            for (key, value) in parts.as_object().unwrap() {
                if value.is_null() {
                    s.as_object_mut().unwrap().remove(key);
                } else {
                    s[key] = value.clone();
                }
            }
            *i = n;
        }
    }
}
pub(super) fn can_preview(s: &Value, view: &str) -> bool {
    let rules = &s["structures"];
    view == "ground"
        || (rules["enabled"] == true
            && rules[if view == "tunnel" { "tunnel" } else { "bridge" }] == true
            && !(view == "ornate" && s["recipe"] == "dirt"))
}
impl Desk {
    pub(in crate::ui::shell::special) fn road_thumbnails(&mut self, a: &Services, l: Locale) {
        let m = &self.data["manifest"];
        let mut files = vec![(None, &m["avatar"])];
        for entry in array(&m["gallery"]) {
            files.push((None, &entry["path"]));
        }
        for card in array(&self.data["schema"]["assets"]) {
            for (kind, key) in [("icon", "iconPng"), ("marquee", "marqueePng")] {
                files.push((Some(kind), &card["schema"]["menu"][key]));
            }
        }
        for (kind, asset) in files {
            let Some(asset) = asset.as_str().filter(|asset| !asset.is_empty()) else {
                continue;
            };
            if self.road.images.contains_key(asset) {
                continue;
            }
            let request = if let Some(kind) = kind {
                call(
                    a,
                    &self.project,
                    "read-menu-image",
                    json!({"kind":kind,"asset":asset}),
                    l,
                )
            } else {
                call(
                    a,
                    &self.project,
                    "read-mod-image",
                    json!({"asset":asset}),
                    l,
                )
            };
            if let Ok(result) = request
                && let Some(thumb) = image(&result)
            {
                self.road.images.insert(asset.to_owned(), thumb);
            }
        }
    }
    pub(in crate::ui::shell::special) fn road_payload(&self) -> Value {
        let schema = if self.road.legacy {
            self.member()
        } else {
            &self.data["schema"]
        };
        let mut payload = json!({"manifestRevision":self.data["manifestRevision"],"schemaRevision":self.data["schemaRevision"],"schema":schema,"metadata":self.form.value["metadata"]});
        if self.road.art_dirty {
            let m = &self.data["manifest"];
            payload["presentation"] = json!({"avatar":m["avatar"],"gallery":array(&m["gallery"])});
        }
        payload
    }
    pub(in crate::ui::shell::special) fn road_view(
        &self,
        p: Palette,
        cx: &Context<Studio>,
        busy: bool,
    ) -> Div {
        let l = p.language;
        let mut nav = row()
            .bg(rgb(p.surface))
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(rgb(p.line))
            .flex_wrap();
        for (i, (tab, label)) in [
            (Tab::Assets, l.t("道路资产", "Road assets")),
            (Tab::Info, l.t("SCMod 信息", "SCMod info")),
            (Tab::Pack, l.t("打包", "Package")),
        ]
        .into_iter()
        .enumerate()
        {
            let active = self.road.tab == tab || tab == Tab::Assets && self.road.tab == Tab::Editor;
            nav = nav.child(
                ctl(("road-tab", i), label, false, cx, move |s, _, cx| {
                    s.save_special_then(cx, Some(tab))
                })
                .px_3()
                .when(active, |v| {
                    v.text_color(rgb(p.primary))
                        .border_1()
                        .border_color(rgb(p.primary))
                })
                .debug_selector(move || format!("road-tab-{i}")),
            );
        }
        let body = match self.road.tab {
            Tab::Assets => self.cards_view(p, cx),
            Tab::Pack => self.series_package(p, cx, busy),
            Tab::Editor if !self.cards().is_empty() => self.section_editor(p, cx, busy),
            Tab::Info => self.series_info(p, cx, busy),
            _ => self.cards_view(p, cx),
        };
        stack().flex_1().gap_2().child(nav).child(body)
    }
}
fn preview_source(project: &str, s: &Value, view: &str, future: bool) -> Source {
    let recipe = s
        .get("baseRecipe")
        .filter(|v| v.is_string())
        .unwrap_or(&s["recipe"]);
    Source::Road(
        project.into(),
        json!({"gamePackage":s["gamePackage"],"scriptsPackage":s["scriptsPackage"],
        "recipe":recipe,"future":future && recipe!="dirt","streetlights":s["streetlights"].as_str().unwrap_or("original"),"composition":s["composition"],
        "structure":(view!="ground").then_some(view),"draft":(view=="ground").then_some(&s["section"])}),
    )
}
fn issue(s: &Value, l: Locale) -> Option<&'static str> {
    let parts = s["section"].as_array()?;
    let count = |kind: &str| parts.iter().filter(|v| v["kind"] == kind).count();
    let (a, b) = (count("forward"), count("backward"));
    if parts.is_empty() {
        Some(l.t("请先添加断面条带。", "Add strips to the cross section."))
    } else if a + b == 0 {
        Some(l.t(
            "纯步行或轨道断面仅可保存草稿。",
            "Pedestrian or rail-only sections are drafts.",
        ))
    } else if a == 0 || (b == 0 && a > 4) {
        Some(l.t(
            "单行道需要 1 至 4 条正向车道。",
            "One-way roads need 1–4 forward lanes.",
        ))
    } else if b > 0 && a != b {
        Some(l.t(
            "双向车道数量需要一致。",
            "Match the forward and backward lane counts.",
        ))
    } else {
        None
    }
}
impl Desk {
    fn series_info(&self, p: Palette, cx: &Context<Studio>, busy: bool) -> Div {
        let l = p.language;
        let mut form = panel(p)
            .w_full()
            .max_w(px(560.))
            .gap_4()
            .flex_none()
            .gap_3()
            .child(heading(l.t("SCMod 信息", "SCMod info")).text_size(px(13.)));
        for (path, label) in [
            ("/metadata/name", l.t("模组名称", "Mod name")),
            ("/metadata/author", l.t("作者", "Author")),
            ("/metadata/version", l.t("版本", "Version")),
            ("/metadata/description", l.t("简介", "Description")),
        ] {
            form = form.child(
                stack()
                    .flex_none()
                    .gap_1()
                    .child(div().child(label))
                    .child(self.road_input(path, busy)),
            );
        }
        let dependencies = self.road.dependencies.unwrap_or_else(|| {
            ["gamePackage", "scriptsPackage"]
                .iter()
                .any(|key| text(&self.form.value[*key]).is_empty())
        });
        let disabled = busy || !self.changed(cx);
        form = form
            .child(self.series_presentation(p, cx, busy))
            .child(row().child(ctl(
                "road-dependencies",
                format!(
                    "{} {}",
                    if dependencies { "▾" } else { "▸" },
                    l.t("依赖与资源", "Dependencies")
                ),
                false,
                cx,
                move |s, _, cx| {
                    current(s).road.dependencies = Some(!dependencies);
                    cx.notify()
                },
            )))
            .when(dependencies, |v| v.child(self.sources(p, cx)))
            .child(
                row().child(
                    ctl(
                        "road-save-info",
                        l.t("保存", "Save"),
                        false,
                        cx,
                        move |s, _, cx| {
                            if !disabled {
                                s.save_special(cx)
                            }
                        },
                    )
                    .when(disabled, |v| v.opacity(0.45))
                    .debug_selector(|| "road-save-info".into()),
                ),
            );
        stack()
            .flex_1()
            .child(scroll("road-project-info").items_center().p_4().child(form))
    }
    fn series_package(&self, p: Palette, cx: &Context<Studio>, busy: bool) -> Div {
        let l = p.language;
        let scmod = &self.data["manifest"]["distribution"]["scmod"];
        let disabled = matches!(scmod, Value::Bool(false)) || scmod == "disabled";
        let mut summary = panel(p)
            .w_full()
            .max_w(px(560.))
            .gap_4()
            .flex_none()
            .child(heading(l.t("打包", "Package")).text_size(px(13.)))
            .when(disabled, |v| {
                v.child(muted(
                    p,
                    l.t(
                        "请在项目发布设置中启用 SCMod 后打包。",
                        "Enable SCMod in project publishing settings to package.",
                    ),
                ))
            })
            .when(self.cards().is_empty(), |v| {
                v.child(muted(
                    p,
                    l.t("创建第一个道路资产", "Create your first road asset"),
                ))
            });
        for asset in self.cards() {
            let schema = &asset["schema"];
            let parts = schema["section"]
                .as_array()
                .cloned()
                .unwrap_or_else(|| section(text(&schema["recipe"])));
            let total: f64 = parts.iter().filter_map(|s| s["width"].as_f64()).sum();
            let lanes = parts
                .iter()
                .filter(|s| s["kind"] == "forward" || s["kind"] == "backward")
                .count();
            let title = text(&schema["title"]);
            let density = DENSITIES
                .into_iter()
                .find_map(|(id, _, zh, en)| (asset["density"] == id).then(|| l.t(zh, en)))
                .unwrap_or_default();
            summary = summary.child(div().child(if l.0 {
                format!("{title} · {density} · {total} m · {lanes} lanes")
            } else {
                format!("{title} · {density} · {total} 米 · {lanes} 条车道")
            }));
        }
        let blocked = busy || disabled || self.cards().is_empty();
        summary = summary.child(
            row().child(
                ctl(
                    "road-build",
                    l.t("打包 SCMod", "Package SCMod"),
                    true,
                    cx,
                    move |s, _, cx| {
                        if !blocked && !s.shell.working {
                            s.navigate(Page::Actions, cx);
                            s.build_project(cx)
                        }
                    },
                )
                .when(blocked, |v| v.opacity(0.45))
                .debug_selector(|| "road-build".into()),
            ),
        );
        stack()
            .flex_1()
            .child(scroll("road-pack").items_center().p_4().child(summary))
    }
    fn cards_view(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut cards = div().flex().flex_wrap().gap_3().p_3().items_start();
        let mut available = Vec::new();
        for (i, (id, _, zh, en)) in DENSITIES.into_iter().enumerate() {
            let mut tile = panel(p)
                .w(relative(0.238))
                .min_w(px(210.))
                .flex_none()
                .gap_2()
                .p_3();
            if let Some(index) = self.cards().iter().position(|c| c["density"] == id) {
                let schema = &self.cards()[index]["schema"];
                let defaults = if !schema["section"].is_array()
                    && RECIPES.iter().any(|v| v.0 == schema["recipe"])
                {
                    section(text(&schema["recipe"]))
                } else {
                    vec![]
                };
                let parts = schema["section"].as_array().unwrap_or(&defaults);
                let total: f64 = parts.iter().filter_map(|v| v["width"].as_f64()).sum();
                let count = |k: &str| parts.iter().filter(|s| s["kind"] == k).count();
                let (a, b) = (count("forward"), count("backward"));
                let direction = match (a, b) {
                    (0, 0) if count("rail") > 0 => l.t("轨道", "Rail"),
                    (0, 0) => l.t("步行", "Pedestrian"),
                    (0, _) => l.t("反向单行", "Reverse"),
                    (_, 0) => l.t("正向单行", "One-way"),
                    _ => l.t("双向通行", "Two-way"),
                };
                tile = tile
                    .when(!text(&schema["gamePackage"]).is_empty(), |v| {
                        v.child(
                            div()
                                .id(("road-card-preview", i))
                                .w_full()
                                .h(px(118.))
                                .child(self.road.cards[i].show(
                                    preview_source(&self.project, schema, "ground", false),
                                    View::default(),
                                    p,
                                    cx,
                                )),
                        )
                    })
                    .child(heading(text(&schema["title"]).to_owned()).truncate())
                    .child(muted(p, l.t(zh, en)))
                    .child(muted(
                        p,
                        if l.0 {
                            format!("{total} m · {} lanes", a + b)
                        } else {
                            format!("{total} 米 · {} 条车道", a + b)
                        },
                    ))
                    .child(muted(p, direction))
                    .when_some(issue(schema, l), |d, reason| {
                        d.child(muted(p, reason).text_color(rgb(p.danger)))
                    });
                {
                    tile = tile.child(
                        row()
                            .flex_wrap()
                            .child(
                                ctl(
                                    ("road-edit", i),
                                    l.t("编辑", "Edit"),
                                    true,
                                    cx,
                                    move |s, _, cx| {
                                        s.road(Select(index), cx);
                                        current(s).road.menu = false;
                                    },
                                )
                                .debug_selector(move || format!("road-edit-{i}")),
                            )
                            .child(ctl(
                                ("road-menu", i),
                                l.t("游戏菜单", "Game menu"),
                                false,
                                cx,
                                move |s, _, cx| {
                                    s.road(Select(index), cx);
                                    current(s).road.menu = true;
                                },
                            ))
                            .when(self.cards().len() > 1, |d| {
                                d.child(ctl(
                                    ("road-remove", i),
                                    l.t("删除", "Remove"),
                                    false,
                                    cx,
                                    move |s, w, cx| {
                                        s.road(Select(index), cx);
                                        current(s).road.tab = Tab::Assets;
                                        s.remove_member(w, cx)
                                    },
                                ))
                            }),
                    );
                }
            } else {
                available.push(i);
                continue;
            }
            cards = cards.child(tile);
        }
        if !available.is_empty() {
            let choice = self.road.next_density.min(available.len() - 1);
            let i = available[choice];
            let duplicate = !self.cards().is_empty();
            let slot = stack()
                .w(relative(0.238))
                .min_w(px(210.))
                .h(px(278.))
                .relative()
                .child(
                    div()
                        .id(("new-road", i))
                        .size_full()
                        .bg(rgb(p.surface))
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(rgb(p.line))
                        .rounded(crate::ui::control_radius())
                        .text_size(px(30.))
                        .text_color(rgb(p.muted))
                        .cursor_pointer().map(crate::ui::pressable)
                        .hover(move |v| v.border_color(rgb(p.primary)).bg(rgb(p.hover)))
                        .child("＋")
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.change_road_series(Create(i, duplicate), cx)
                        }))
                        .debug_selector(move || format!("road-create-{i}")),
                )
                .when(available.len() > 1, |v| {
                    v.child(
                        div().absolute().right(px(6.)).bottom(px(6.)).child(
                            studio_tools::scope::menu(
                                "road-density",
                                available
                                    .iter()
                                    .map(|&i| l.t(DENSITIES[i].2, DENSITIES[i].3).into())
                                    .collect(),
                                Some(choice),
                                l.t("道路密度", "Road density"),
                                cx,
                                |s, i, _, cx| {
                                    current(s).road.next_density = i;
                                    cx.notify()
                                },
                            ),
                        ),
                    )
                });
            cards = cards.child(slot);
        }
        let list = scroll("road-assets").gap_3().child(cards);
        stack().flex_1().child(list)
    }

    fn section_editor(&self, p: Palette, cx: &Context<Studio>, busy: bool) -> Div {
        let l = p.language;
        let s = self.member();
        let save = ctl("road-save", l.t("保存", "Save"), true, cx, |s, _, cx| {
            s.save_special(cx)
        })
        .when(!self.changed(cx) || busy, |v| v.opacity(0.45));
        if self.road.menu {
            let density = self
                .cards()
                .get(self.row)
                .and_then(|card| {
                    DENSITIES
                        .into_iter()
                        .find_map(|(id, _, zh, en)| (card["density"] == id).then(|| l.t(zh, en)))
                })
                .unwrap_or_default();
            return stack()
                .px_3()
                .flex_1()
                .min_h_0()
                .gap_2()
                .child(
                    row()
                        .child(ctl(
                            "road-back",
                            l.t("← 道路资产", "← Road assets"),
                            false,
                            cx,
                            |s, _, cx| s.save_special_then(cx, Some(Tab::Assets)),
                        ))
                        .child(save)
                        .child(ctl(
                            "road-menu",
                            l.t("横断面", "Cross section"),
                            false,
                            cx,
                            |s, _, cx| {
                                current(s).road.menu = false;
                                cx.notify()
                            },
                        )),
                )
                .child(
                    scroll("road-menu-page").items_center().py_2().child(
                        stack()
                            .flex_none()
                            .gap_2()
                            .w_full()
                            .max_w(px(808.))
                            .child(div().child(format!("{} · {density}", text(&s["title"]))))
                            .child(self.menu_fields(p, busy))
                            .child(self.menu_pictures(p, cx)),
                    ),
                );
        }
        let mut left = stack().px_3().gap_2().flex_1().child(
            row()
                .flex_wrap()
                .child(ctl(
                    "road-back",
                    l.t("← 道路资产", "← Road assets"),
                    false,
                    cx,
                    |s, _, cx| s.save_special_then(cx, Some(Tab::Assets)),
                ))
                .child(self.road_input("/title", busy).w(px(190.)))
                .child(save)
                .child(
                    ctl("road-undo", l.t("撤销", "Undo"), false, cx, |s, _, cx| {
                        s.road(Undo, cx)
                    })
                    .when(self.road.undo.is_empty(), |d| d.opacity(0.45))
                    .debug_selector(|| "road-undo".into()),
                )
                .child(
                    ctl("road-redo", l.t("重做", "Redo"), false, cx, |s, _, cx| {
                        s.road(Redo, cx)
                    })
                    .when(self.road.redo.is_empty(), |d| d.opacity(0.45)),
                )
                .child(
                    ctl(
                        "road-menu",
                        l.t("游戏菜单", "Game menu"),
                        self.road.menu,
                        cx,
                        |s, _, cx| {
                            let r = &mut current(s).road;
                            r.menu = !r.menu;
                            cx.notify()
                        },
                    )
                    .debug_selector(|| "road-menu".into()),
                ),
        );
        let mut settings = row().flex_wrap();
        for (key, label) in [
            ("bridge", l.t("可修桥", "Allow bridges")),
            ("tunnel", l.t("可修隧道", "Allow tunnels")),
            ("bridgeSnap", l.t("桥面吸附", "Snap to bridge deck")),
        ] {
            let on = s["structures"][key]
                .as_bool()
                .unwrap_or(matches!(key, "bridge" | "tunnel"));
            let disabled = busy
                || key != "enabled"
                    && (s["structures"]["enabled"] != true
                        || key == "bridgeSnap" && s["structures"]["bridge"] != true);
            settings = settings.child(
                Switch::new(key)
                    .label(label)
                    .checked(on)
                    .disabled(disabled)
                    .on_click(cx.listener(move |s, on: &bool, _, cx| s.road(Toggle(key, *on), cx))),
            );
        }
        left = left.child(
            panel(p)
                .p_2()
                .gap_1()
                .flex_none()
                .child(
                    row()
                        .justify_between()
                        .child(heading(l.t("桥梁与隧道", "Bridges and tunnels")))
                        .child(
                            Switch::new("enabled")
                                .checked(s["structures"]["enabled"] == true)
                                .disabled(busy)
                                .on_click(cx.listener(|s, on: &bool, _, cx| {
                                    s.road(Toggle("enabled", *on), cx)
                                })),
                        ),
                )
                .child(settings),
        );
        let mut views = row().flex_wrap();
        for (view, label) in [
            ("ground", l.t("直路", "Ground")),
            ("bridge", l.t("普通桥", "Standard bridge")),
            ("ornate", l.t("美化桥", "Ornate bridge")),
            ("tunnel", l.t("隧道", "Tunnel")),
        ] {
            let allowed = can_preview(s, view);
            views = views.child(
                ctl(view, label, false, cx, move |s, _, cx| {
                    if allowed {
                        current(s).road.view = view;
                        cx.notify()
                    }
                })
                .px_3()
                .when(self.road.view == view, |v| {
                    v.border_1()
                        .border_color(rgb(p.primary))
                        .text_color(rgb(p.primary))
                })
                .when(!allowed, |v| v.opacity(0.4)),
            );
        }
        if matches!(self.road.view, "ornate" | "bridge") {
            let ornate = self.road.view == "ornate";
            views = views.child(ctl(
                "road-apply-bridge",
                l.t("应用桥型", "Apply bridge"),
                false,
                cx,
                move |s, _, cx| s.road(ApplyBridge(ornate), cx),
            ));
        }
        left = left.child(views);
        let has_source = !text(&s["gamePackage"]).is_empty();
        if !has_source || text(&s["scriptsPackage"]).is_empty() {
            left = left.child(self.sources(p, cx));
        }
        let supports_future = s
            .get("baseRecipe")
            .filter(|v| v.is_string())
            .unwrap_or(&s["recipe"])
            != "dirt";
        let style = row()
            .absolute()
            .top(px(8.))
            .right(px(10.))
            .child(ctl(
                "road-original",
                l.t("普通", "Original"),
                !self.road.future,
                cx,
                |s, _, cx| {
                    current(s).road.future = false;
                    cx.notify();
                },
            ))
            .child(ctl(
                "road-future",
                l.t("未来化", "Futurized"),
                self.road.future,
                cx,
                |s, _, cx| {
                    current(s).road.future = true;
                    cx.notify();
                },
            ));
        let stage = div()
            .id("road-stage")
            .relative()
            .debug_selector(|| "road-stage".into())
            .flex_1()
            .min_h(px(250.))
            .min_w_0()
            .when(!has_source, |v| {
                v.child(muted(
                    p,
                    l.t("请选择游戏资源包。", "Choose the game package."),
                ))
            })
            .when(has_source, |v| {
                v.child(self.road.preview.show(
                    preview_source(&self.project, s, self.road.view, self.road.future),
                    self.road.orbit,
                    p,
                    cx,
                ))
            })
            .when(has_source && supports_future, |v| v.child(style))
            .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                let orbit = &mut current(s).road.orbit;
                orbit.zoom = (orbit.zoom + f32::from(e.delta.pixel_delta(px(28.)).y) * 0.003)
                    .clamp(-1.25, 3.);
                cx.stop_propagation();
                cx.notify()
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, _| current(s).road.drag = Some(e.position)),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button != Some(MouseButton::Left) {
                    return;
                }
                let r = &mut current(s).road;
                if let Some(last) = r.drag.replace(e.position) {
                    r.orbit.yaw += f32::from(e.position.x - last.x) * 0.008;
                    r.orbit.pitch =
                        (r.orbit.pitch + f32::from(e.position.y - last.y) * 0.008).clamp(-0.9, 0.6);
                    cx.notify()
                }
            }));
        let mut aside = row().flex_wrap().flex_none().child(
            Switch::new("road-frontage")
                .checked(s["frontageEnabled"] != false)
                .disabled(busy)
                .label(l.t(
                    "允许划区和建筑贴路",
                    "Allow zoning and buildings along this road",
                ))
                .on_click(
                    cx.listener(|s, on: &bool, _, cx| s.road(Toggle("frontageEnabled", *on), cx)),
                ),
        );
        {
            if self.road.legacy {
                aside = aside.child(studio_tools::scope::menu(
                    "road-recipe",
                    RECIPES.iter().map(|r| l.t(r.1, r.2).into()).collect(),
                    RECIPES.iter().position(|r| s["recipe"] == r.0),
                    l.t("配方", "Recipe"),
                    cx,
                    |s, i, _, cx| s.road(Recipe(i), cx),
                ));
            }
            if s["baseRecipe"].is_string() && s["baseRecipe"] != "streetcar" {
                const LIGHTS: [(&str, &str, &str); 5] = [
                    ("original", "默认", "Default"),
                    ("both", "双侧", "Both"),
                    ("left", "左侧", "Left"),
                    ("right", "右侧", "Right"),
                    ("none", "无", "None"),
                ];
                aside = aside.child(
                    row()
                        .child(muted(p, l.t("地面道路路灯", "Ground streetlights")))
                        .child(studio_tools::scope::menu(
                            "road-lights",
                            LIGHTS.iter().map(|r| l.t(r.1, r.2).into()).collect(),
                            LIGHTS
                                .iter()
                                .position(|r| r.0 == s["streetlights"])
                                .or(Some(0)),
                            "",
                            cx,
                            |s, i, _, cx| s.road(Lights(LIGHTS[i].0), cx),
                        )),
                );
            }
        }
        left = left
            .child(stage)
            .child(aside)
            .when_some(issue(s, l), |d, label| {
                d.child(muted(p, label).text_color(rgb(p.danger)))
            })
            .child(self.cross_section(p, cx, busy));
        stack().flex_1().child(
            left.id("road-editor")
                .debug_selector(|| "road-editor".into())
                .overflow_y_scroll(),
        )
    }

    fn cross_section(&self, p: Palette, cx: &Context<Studio>, busy: bool) -> Div {
        let l = p.language;
        let s = self.member();
        let defaults = if !s["section"].is_array() && RECIPES.iter().any(|v| v.0 == s["recipe"]) {
            section(text(&s["recipe"]))
        } else {
            vec![]
        };
        let parts = s["section"].as_array().unwrap_or(&defaults);
        let total: f64 = parts.iter().filter_map(|v| v["width"].as_f64()).sum();
        let title = row()
            .flex_wrap()
            .child(heading(l.t("横断面", "Cross section")))
            .child(muted(
                p,
                if l.0 {
                    format!("Total width {total} m")
                } else {
                    format!("总宽 {total} 米")
                },
            ))
            .child(div().flex_1())
            .child(studio_tools::scope::menu(
                "road-presets",
                vec![
                    l.t("低密度街道", "Low street").into(),
                    l.t("中密度街道", "Medium street").into(),
                    l.t("单行道", "One way").into(),
                ],
                None,
                l.t("断面预设", "Section presets"),
                cx,
                |s, i, _, cx| s.road(if i == 2 { OneWay } else { Preset(i + 1) }, cx),
            ))
            .when(parts.len() > 1, |d| {
                d.child(studio_tools::scope::menu(
                    "road-mirrors",
                    vec![
                        l.t("由左到右", "Left to right").into(),
                        l.t("由右到左", "Right to left").into(),
                    ],
                    None,
                    l.t("镜像", "Mirror"),
                    cx,
                    |s, i, _, cx| s.road(Mirror(i == 0), cx),
                ))
            });
        let strips = strip_row(parts, self.strip, total, p, cx);
        let mut tools = row().flex_wrap();
        if let Some((_, zh, en, ..)) = parts
            .get(self.strip)
            .and_then(|part| STRIPS.iter().find(|v| part["kind"] == v.0))
        {
            tools = tools.child(heading(l.t(zh, en)));
        }
        if self.form.value.get("width").is_some() {
            tools = tools
                .child(muted(p, l.t("宽度 (m)", "Width (m)")))
                .child(self.road_input("/width", busy).w(px(78.)));
        }
        for (i, (label, op)) in [
            ("←", Move(-1)),
            ("→", Move(1)),
            ("− 0.1", Width(-0.1)),
            ("+ 0.1", Width(0.1)),
            (l.t("反向", "Reverse"), Reverse),
            (l.t("复制", "Copy"), Duplicate),
            (l.t("删除", "Remove"), Delete),
        ]
        .into_iter()
        .enumerate()
        {
            tools = tools.child(
                ctl(("road-operation", i), label, false, cx, move |s, _, cx| {
                    s.road(op, cx)
                })
                .debug_selector(move || format!("road-op-{i}")),
            );
        }
        tools = tools.child(
            Switch::new("paired")
                .checked(self.road.pair)
                .label(l.t("同步宽度", "Pair widths"))
                .on_click(cx.listener(|s, value: &bool, _, cx| {
                    current(s).road.pair = *value;
                    cx.notify()
                })),
        );
        let mut add = row()
            .flex_wrap()
            .child(muted(p, l.t("组件库", "Strip library")));
        for (i, &(_, zh, en, _, color, mark)) in STRIPS.iter().enumerate() {
            let label = l.t(zh, en);
            add = add.child(
                ctl(
                    ("insert", i),
                    format!("{mark} {label}"),
                    false,
                    cx,
                    move |s, _, cx| s.road(Insert(i), cx),
                )
                .debug_selector(move || format!("road-library-{i}"))
                .on_drag(
                    StripDrag {
                        origin: Origin::Library(i),
                        label,
                        color,
                    },
                    drag_chip,
                ),
            );
        }
        stack()
            .p_3()
            .bg(rgb(p.surface))
            .flex_none()
            .gap_2()
            .child(title)
            .child(strips)
            .when(!parts.is_empty(), |d| d.child(tools))
            .child(add)
    }
}
#[path = "road_strips.rs"]
mod strip_ui;
use strip_ui::*;
impl Desk {
    fn sources(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        row()
            .flex_wrap()
            .child(ctl(
                "road-game",
                l.t("选择游戏资源包", "Choose game package"),
                false,
                cx,
                |s, _, cx| s.road_pick("gamePackage", cx),
            ))
            .child(ctl(
                "road-scripts",
                l.t("选择脚本包", "Choose scripts package"),
                false,
                cx,
                |s, _, cx| s.road_pick("scriptsPackage", cx),
            ))
    }
    fn menu_pictures(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut images = row().items_start().gap_2().flex_none();
        for (key, kind, label) in [
            (
                "iconPng",
                "icon",
                l.t("菜单图标（项目内 PNG）", "Menu icon (project PNG)"),
            ),
            (
                "marqueePng",
                "marquee",
                l.t(
                    "菜单背景图（项目内图片）",
                    "Menu background (project image)",
                ),
            ),
        ] {
            let path = text(&self.member()["menu"][key]);
            let mut card = panel(p)
                .bg(rgb(p.hover))
                .flex_1()
                .p_3()
                .gap_2()
                .child(heading(label).text_size(px(13.)));
            if let Some(im) = self.road.images.get(path) {
                card = card.child(
                    img(im.clone())
                        .h(px(90.))
                        .max_w_full()
                        .object_fit(ObjectFit::Contain),
                );
            }
            let has = !path.is_empty();
            if has {
                card = card.child(
                    row().flex_none().min_w_0().child(
                        path_text(
                            p,
                            SharedString::from(format!("road-image-path-{key}")),
                            path,
                        )
                        .font_family("Consolas")
                        .text_color(rgb(p.muted)),
                    ),
                );
            } else {
                card = card.child(muted(
                    p,
                    l.t("使用原版道路设置", "Use original road settings"),
                ));
            }
            card = card.child(
                row()
                    .flex_wrap()
                    .child(ctl(
                        kind,
                        l.t("选择替换图片", "Choose replacement image"),
                        false,
                        cx,
                        move |s, _, cx| s.road_pick(kind, cx),
                    ))
                    .when(has, |v| {
                        v.child(ctl(
                            key,
                            l.t("移除", "Remove"),
                            false,
                            cx,
                            move |s, _, cx| {
                                s.edit_special(cx, |d, _| {
                                    d.data["schema"]["assets"][d.row]["schema"]["menu"][key] =
                                        json!("");
                                    d.modified = true;
                                    Ok(())
                                })
                            },
                        ))
                    }),
            );
            images = images.child(card.image_drop(
                if kind == "icon" { ImageSlot::Png } else { ImageSlot::PngJpeg },
                cx, move |s, files, _, cx| s.road_files(kind, Some(files), cx),
            ));
        }
        images
    }
    fn series_presentation(&self, p: Palette, cx: &Context<Studio>, busy: bool) -> Div {
        let l = p.language;
        let m = &self.data["manifest"];
        let gallery = array(&m["gallery"]);
        let name = |path: &str| path.rsplit('/').next().unwrap_or(path).to_owned();
        let tile = |path: &str| {
            let preview = row()
                .w(px(100.))
                .h(px(66.))
                .bg(rgb(p.bg))
                .justify_center()
                .rounded(px(4.))
                .flex_none();
            if let Some(pic) = self.road.images.get(path) {
                preview.child(img(pic.clone()).size_full().object_fit(ObjectFit::Contain))
            } else {
                preview.child(muted(p, l.t("不可用", "Unavailable")))
            }
        };
        let avatar = m["avatar"]
            .as_str()
            .filter(|path| !path.is_empty())
            .map(|path| (name(path), tile(path)));
        let upload = row()
            .flex_wrap()
            .child(ctl(
                "road-avatar",
                l.t("上传图标", "Upload icon"),
                false,
                cx,
                |s, _, cx| s.road_pick("avatar", cx),
            ))
            .when(avatar.is_some(), |v| {
                v.child(ctl(
                    "road-remove-avatar",
                    l.t("移除图标", "Remove icon"),
                    false,
                    cx,
                    |s, _, cx| {
                        s.edit_special(cx, |d, _| {
                            d.data["manifest"]["avatar"] = Value::Null;
                            d.road.art_dirty = true;
                            d.modified = true;
                            Ok(())
                        })
                    },
                ))
            });
        let full = gallery.len() >= 32;
        let add = ctl(
            "road-gallery",
            l.t("添加图库图片", "Add gallery images"),
            false,
            cx,
            move |s, _, cx| {
                if !full {
                    s.road_pick("gallery", cx)
                }
            },
        )
        .flex_row_reverse()
        .child("+");
        let mut slides = vec![];
        for (index, pic) in gallery.iter().enumerate() {
            let path = text(&pic["path"]);
            let mut tools = row().flex_none().child(
                muted(p, format!("{} · {}", index + 1, name(path)))
                    .flex_1()
                    .truncate(),
            );
            for (delta, label) in [(-1isize, "↑"), (1, "↓")] {
                let dest = index.saturating_add_signed(delta);
                if dest == index || dest >= gallery.len() {
                    continue;
                }
                tools = tools.child(ctl(
                    (if delta < 0 { "up" } else { "down" }, index),
                    label,
                    false,
                    cx,
                    move |s, _, cx| {
                        s.edit_special(cx, |d, _| {
                            if let Some(g) = d.data["manifest"]["gallery"].as_array_mut()
                                && index < g.len()
                                && dest < g.len()
                            {
                                g.swap(dest, index);
                                d.road.art_dirty = true;
                                d.modified = true;
                            }
                            Ok(())
                        })
                    },
                ));
            }
            tools = tools.child(ctl(
                ("remove-image", index),
                l.t("移除", "Remove"),
                false,
                cx,
                move |s, _, cx| {
                    s.edit_special(cx, |d, _| {
                        if let Some(g) = d.data["manifest"]["gallery"].as_array_mut()
                            && index < g.len()
                        {
                            g.remove(index);
                            d.road.art_dirty = true;
                            d.modified = true;
                        }
                        Ok(())
                    })
                },
            ));
            let mut captions = stack().flex_1().gap_1();
            for (language, label) in [("zh-CN", "ZH"), ("en-US", "EN")] {
                captions = captions.child(
                    row().child(muted(p, label)).child(
                        self.road_input(&format!("/gallery/{index}/{language}"), busy)
                            .flex_1(),
                    ),
                );
            }
            slides.push(
                stack()
                    .gap_1()
                    .flex_none()
                    .child(tools)
                    .child(row().child(tile(path)).child(captions)),
            );
        }
        Studio::presentation_layout(true, p, busy, avatar, upload, add, slides, cx,
            |s, avatar, files, _, cx| s.road_files(if avatar { "avatar" } else { "gallery" }, Some(files), cx))
    }
}
fn image(data: &Value) -> Option<Arc<gpui::Image>> {
    use base64::Engine;
    let data = data["data"].as_str()?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.split_once(',').map_or(data, |v| v.1))
        .ok()?;
    let decoded = image::load_from_memory(&bytes).ok()?.thumbnail(160, 112);
    let mut out = std::io::Cursor::new(vec![]);
    decoded.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        out.into_inner(),
    )))
}
impl Studio {
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub(in crate::ui::shell) fn studio_road_state(&mut self, state: &str, cx: &mut Context<Self>) {
        match state {
            "road-menu" => current(self).road.menu = true,
            "road-list" => self.save_special_then(cx, Some(Tab::Assets)),
            "road-pack" => self.save_special_then(cx, Some(Tab::Pack)),
            "road-info" => self.save_special_then(cx, Some(Tab::Info)),
            _ => unreachable!(),
        }
        cx.notify();
    }
    fn road_pick(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        self.road_files(kind, None, cx)
    }
    fn road_files(
        &mut self,
        kind: &'static str,
        dropped: Option<Vec<std::path::PathBuf>>,
        cx: &mut Context<Self>,
    ) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let d = current(self);
        let project = d.project.clone();
        let row = d.row;
        let picker = crate::ui::path_dialog::pick_or_drop(
            cx,
            dropped,
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: kind == "gallery",
                prompt: Some(l.t("选择文件", "Choose file").into()),
            },
            &[],
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(files))) = picker.await
                && !files.is_empty()
            {
                let _ = this.update(cx, |s, cx| {
                    if s.shell.working
                        || !s
                            .shell
                            .flow
                            .special
                            .as_ref()
                            .is_some_and(|d| d.project == project && d.row == row)
                    {
                        return;
                    }
                    if matches!(kind, "gamePackage" | "scriptsPackage") {
                        let path = &files[0];
                        s.edit_special(cx, |d, _| {
                            let doc = &mut d.data["schema"];
                            doc["template"][kind] = json!(path);
                            for card in doc["assets"].as_array_mut().unwrap() {
                                card["schema"][kind] = json!(path);
                            }
                            d.modified = true;
                            Ok(())
                        });
                        return;
                    }
                    if kind == "gallery"
                        && files.len() + array(&current(s).data["manifest"]["gallery"]).len() > 32
                    {
                        s.failed = Some(
                            l.t(
                                "图库最多可添加 32 张图片。",
                                "The gallery holds up to 32 images.",
                            )
                            .into(),
                        );
                        cx.notify();
                        return;
                    }
                    let menu = matches!(kind, "icon" | "marquee");
                    s.service(
                        cx,
                        move |a| {
                            files
                                .into_iter()
                                .map(|path| {
                                    let result = call(
                                        a,
                                        &project,
                                        if menu {
                                            "import-menu-image"
                                        } else {
                                            "import-mod-image"
                                        },
                                        if menu {
                                            json!({"kind":kind,"path":path,"contentAddressed":true})
                                        } else {
                                            json!({"path":path})
                                        },
                                        l,
                                    )?;
                                    let asset = result["asset"]
                                        .as_str()
                                        .ok_or_else(|| support::invalid("image.path"))?
                                        .to_string();
                                    let pic = if menu {
                                        call(
                                            a,
                                            &project,
                                            "read-menu-image",
                                            json!({"kind":kind,"asset":asset}),
                                            l,
                                        )?
                                    } else {
                                        result
                                    };
                                    Ok((asset, image(&pic)))
                                })
                                .collect::<Result<Vec<_>, CommandError>>()
                        },
                        move |s, images, cx| {
                            s.edit_special(cx, move |d, _| {
                                for (asset, thumb) in images {
                                    if let Some(thumb) = thumb {
                                        d.road.images.insert(asset.clone(), thumb);
                                    }
                                    if menu {
                                        d.data["schema"]["assets"][row]["schema"]["menu"]
                                            [format!("{kind}Png")] = json!(asset);
                                    } else {
                                        d.road.art_dirty = true;
                                        let m = &mut d.data["manifest"];
                                        if kind == "avatar" {
                                            m["avatar"] = json!(asset);
                                        } else {
                                            if !m["gallery"].is_array() {
                                                m["gallery"] = json!([]);
                                            }
                                            let gallery = m["gallery"].as_array_mut().unwrap();
                                            if !gallery.iter().any(|g| g["path"] == asset) {
                                                gallery.push(json!({"path":asset,"caption":{}}));
                                            }
                                        }
                                    }
                                }
                                d.modified = true;
                                Ok(())
                            })
                        },
                    );
                });
            }
        })
        .detach();
    }
}
