//! Native city and regional labels inspector. Use the same draft, validation,
//! recipe synchronization and immutable save as the original map editor.
use super::*;
#[path = "map_city_plan.rs"]
mod plan;
use forms::Form;
use serde_json::{Value, json};

const FIELDS: [&str; 4] = [
    "regionName",
    "regionDescription",
    "cityName",
    "cityDescription",
];
const LANGS: [&str; 3] = ["zh-CN", "en-US", "zh-TW"];
const NAMES: [(&str, &str); 2] = [("zh-CN", "nameZh"), ("en-US", "nameEn")];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    City(usize),
    Package,
    Region,
    Entries(&'static str),
}
const BIOMES: [(&str, &str, &str); 5] = [
    ("temperate", "温带", "Temperate"),
    ("coastal", "海岸", "Coastal"),
    ("tropical", "热带", "Tropical"),
    ("desert", "沙漠", "Desert"),
    ("delta", "三角洲", "Delta"),
];
fn set_biome(d: &mut Value, k: &str) {
    if k == "temperate" {
        if let Some(d) = d.as_object_mut() {
            d.remove("biome");
        }
    } else if BIOMES.iter().any(|(id, _, _)| *id == k) {
        d["biome"] = json!(k)
    }
}
// mapProject.ts setSeaLevel: water routes float seven metres above the
// surface. Changing terrain offset alone must never touch route coordinates.
fn set_surface(d: &mut Value, fields: &Value) {
    d["generation"]["offset"] = fields["terrainOffset"].clone();
    if d["seaLevel"].as_f64() == fields["seaLevel"].as_f64() {
        return;
    }
    let Some(level) = fields["seaLevel"].as_f64() else {
        return;
    };
    d["seaLevel"] = json!(level);
    if let Some(routes) = d["routes"].as_array_mut() {
        for r in routes {
            if matches!(r["kind"].as_str(), Some("shipping" | "shore"))
                && let Some(vertices) = r["vertices"].as_array_mut()
            {
                for v in vertices {
                    v[2] = json!(level + 7.);
                }
            }
        }
    }
}

pub(super) struct Layout {
    project: String,
    state: Value,
    draft: Value,
    recipe: Value,
    metadata: Value,
    tab: Tab,
    pub form: Form,
    plan: plan::Plan,
    modified: bool,
}
fn active(s: &mut Studio) -> &mut Layout {
    s.shell.flow.cities.as_mut().unwrap()
}
fn entries(recipe: &Value, lang: &str) -> Value {
    let mut out = json!({});
    for (i, key) in FIELDS.iter().enumerate() {
        out[*key] = json!(recipe["labels"][lang][i].as_str().unwrap_or_default());
    }
    out
}
fn cities(d: &Value) -> &[Value] {
    d["cities"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}
fn can_add(d: &Value) -> bool {
    cities(d).is_empty() && d["sideMeters"].as_f64() == Some(8192.)
}
fn add(d: &mut Value) {
    if can_add(d) {
        d["cities"] = json!([{"uid":"1026","x":0.,"y":0.,"size":8192.,"nameZh":"","nameEn":""}]);
    }
}
fn metadata(manifest: &Value) -> Value {
    let mut out = json!({});
    for k in ["name", "version", "author", "description"] {
        out[k] = json!(manifest[k].as_str().unwrap_or_default());
    }
    out
}
fn form_value(tab: Tab, d: &Value, r: &Value, m: &Value) -> Value {
    match tab {
        Tab::City(i) if i < cities(d).len() => {
            let c = &d["cities"][i];
            json!({"nameZh":c["nameZh"],"nameEn":c["nameEn"]})
        }
        Tab::City(_) => json!({}),
        Tab::Entries(lang) => entries(r, lang),
        Tab::Package => m.clone(),
        Tab::Region => {
            json!({"seaLevel":d["seaLevel"].as_f64().unwrap_or_default(),"terrainOffset":d["generation"]["offset"].as_f64().unwrap_or_default()})
        }
    }
}
fn update(tab: Tab, fields: &Value, d: &mut Value, r: &mut Value, m: &mut Value) {
    let single = cities(d).len() == 1;
    match tab {
        Tab::City(i) if i < cities(d).len() => {
            for (lang, k) in NAMES {
                let v = &fields[k];
                if v != &d["cities"][i][k] {
                    d["cities"][i][k] = v.clone();
                    if single
                        && v.as_str().is_some_and(|s| !s.trim().is_empty())
                        && r["labels"][lang].get(2).is_some()
                    {
                        r["labels"][lang][2] = v.clone()
                    }
                }
            }
        }
        Tab::City(_) => {}
        Tab::Region => set_surface(d, fields),
        Tab::Package => *m = fields.clone(),
        Tab::Entries(lang) => {
            let before = entries(r, lang);
            if single
                && before["cityName"] != fields["cityName"]
                && let Some((_, key)) = NAMES.iter().find(|(tag, _)| *tag == lang)
            {
                d["cities"][0][*key] = fields["cityName"].clone()
            }
            r["labels"][lang] = Value::Array(FIELDS.iter().map(|k| fields[*k].clone()).collect());
        }
    }
}
// Keep these advisories aligned with mapBuildLimits.ts and the workbench.
// Legacy documents must remain editable even if they cannot be built.
fn issues(d: &Value, r: &Value, m: &Value, l: Locale) -> Vec<String> {
    let mut out = Vec::new();
    let empty = |v: &Value| v.as_str().is_none_or(|s| s.trim().is_empty());
    if ["name", "version", "author"].iter().any(|k| empty(&m[*k])) {
        out.push(
            l.t(
                "请填写项目名称、版本和作者。",
                "Fill in name, version and author.",
            )
            .into(),
        )
    }
    let plots = cities(d);
    if d["sideMeters"].as_f64() != Some(8192.) {
        out.push(
            l.t("区域边长须为 8192 米。", "Region side must be 8192 m.")
                .into(),
        )
    } else if plots.is_empty() {
        out.push(l.t("请添加城市。", "Add a city.").into())
    } else if plots.len() != 1
        || ["width", "height"]
            .iter()
            .any(|k| plots[0][*k].as_f64().or_else(|| plots[0]["size"].as_f64()) != Some(8192.))
    {
        out.push(
            l.t(
                "仅可构建一座 8192 米城市。",
                "Only one 8192 m city can be built.",
            )
            .into(),
        )
    }
    if d["generation"]["mode"] == "empty" {
        out.push(l.t("请先生成地形。", "Generate terrain.").into())
    }
    if !d["routes"].as_array().into_iter().flatten().any(|route| {
        route["kind"] == "highway" && route["vertices"].as_array().is_some_and(|v| v.len() >= 2)
    }) {
        out.push(
            l.t(
                "需要至少两个高速公路控制点。",
                "Add at least two highway control points.",
            )
            .into(),
        )
    }
    for lang in LANGS {
        if (lang != "zh-TW" || r["language"] == lang)
            && (0..4).any(|i: usize| empty(&r["labels"][lang][i]))
        {
            out.push(format!(
                "{lang} · {}",
                l.t("请补全条目。", "Complete the entries.")
            ))
        }
    }
    out
}
impl Layout {
    fn new(project: String, state: Value, tab: Tab) -> Self {
        let draft = state["draft"].clone();
        let recipe = state["recipe"].clone();
        let metadata = metadata(&state["manifest"]);
        let form = Form::new(form_value(tab, &draft, &recipe, &metadata));
        Self {
            plan: plan::Plan::new(&draft),
            modified: false,
            project,
            state,
            draft,
            recipe,
            metadata,
            tab,
            form,
        }
    }
    pub fn release(&mut self, cx: &mut Context<Studio>) {
        self.plan.release(cx)
    }
    pub fn changed(&self, cx: &App) -> bool {
        self.form.changed(cx) || self.modified
    }
    fn flush(&mut self, cx: &App, l: Locale) -> Result<(), String> {
        self.form.flush(cx, l)?;
        if self.form.changed(cx) {
            self.modified = true;
            update(
                self.tab,
                &self.form.value,
                &mut self.draft,
                &mut self.recipe,
                &mut self.metadata,
            )
        }
        Ok(())
    }
}
fn command(
    a: &Services,
    project: &str,
    action: &str,
    payload: Value,
    l: Locale,
) -> Result<Value, CommandError> {
    a.block_on(code_flow(
        &a.state,
        FlowRequest {
            project: project.into(),
            action: action.into(),
            payload,
        },
    ))
    .map_err(|err| {
        support::invalid(format!(
            "{} · {}",
            l.t(
                "无法读取或保存地图项目",
                "Could not read or save the map project"
            ),
            err.message
        ))
    })
}
fn persist(
    a: &Services,
    project: &str,
    old: &Value,
    payload: Value,
    l: Locale,
) -> Result<Value, CommandError> {
    let stale = || {
        support::invalid(
            l.t(
                "地图项目已在别处更改。请重新打开后再保存。",
                "The map changed externally. Reopen it before saving.",
            )
            .to_string(),
        )
    };
    // Inspect first: map-editor-open would initialize a replaced manifest.
    if service::workflow::load(a, project)
        .map_err(support::invalid)?
        .graph
        .revision
        != old["revision"]
    {
        return Err(stale());
    }
    // The workflow revision does not include external edits to editor-*.json.
    let fresh = command(a, project, "map-editor-open", json!({}), l)?;
    if fresh["draft"] != old["draft"] || fresh["revision"] != old["revision"] {
        return Err(stale());
    }
    let expected_cities = payload["draft"]["cities"].clone();
    let lang = payload["recipe"]["language"].clone();
    let meta = payload["metadata"].clone();
    let mut labels = payload["recipe"]["labels"].clone();
    // The original writer indexes the third element for a named single
    // city. Reject short or missing arrays before it tries to do so.
    if cities(&payload["draft"]).len() == 1 {
        for (lang, key) in NAMES {
            let name = &expected_cities[0][key];
            if name.as_str().is_some_and(|s| !s.trim().is_empty()) {
                if labels[lang].get(2).is_none() {
                    return Err(support::invalid(format!(
                        "{lang} · {}",
                        l.t("请补全地区条目。", "Complete the district entries.")
                    )));
                }
                labels[lang][2] = name.clone();
            }
        }
    }
    let state = command(a, project, "map-editor-save", payload, l)?;
    if state["draft"]["cities"] != expected_cities
        || state["recipe"]["language"] != lang
        || state["recipe"]["labels"] != labels
        || (meta.is_object() && metadata(&state["manifest"]) != meta)
    {
        return Err(support::invalid(
            l.t(
                "地图写入回读与预期不符。请重新打开项目。",
                "Map readback differs from the expected data. Reopen the project.",
            )
            .to_string(),
        ));
    }
    Ok(state)
}
impl Studio {
    fn install_cities(&mut self, project: String, state: Value, tab: Tab, cx: &mut Context<Self>) {
        self.shell.flow.clear(cx);
        let mut layout = Layout::new(project, state, tab);
        if layout.state["manifest"]["map_editor"]["schema"].is_string()
            && layout.draft["generation"]["mode"] != "empty"
            && let Some(root) = self
                .shell
                .project
                .selected
                .as_ref()
                .and_then(|p| p.folder_path.as_ref())
        {
            layout.plan.load(PathBuf::from(root), cx)
        }
        self.shell.flow.cities = Some(layout);
    }
    pub(super) fn open_cities(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.shell.working || self.flow_guard(cx) {
            return;
        }
        let Some(project) = self
            .shell
            .project
            .selected
            .as_ref()
            .map(|p| p.rel_path.clone())
        else {
            return;
        };
        let l = self.language;
        self.service(
            cx,
            move |a| {
                let state = command(a, &project, "map-editor-open", json!({}), l)?;
                if !state["recipe"].is_object()
                    || !(state["recipe"]["labels"].is_object()
                        || state["recipe"]["labels"].is_null())
                {
                    return Err(support::invalid(
                        l.t(
                            "地图条目格式无效，请检查配方。",
                            "Malformed map entries. Check the recipe.",
                        )
                        .to_string(),
                    ));
                }
                Ok((project, state))
            },
            |s, (project, state), cx| {
                s.install_cities(project, state, Tab::City(0), cx);
            },
        )
    }
    fn city_tab(&mut self, tab: Tab, insert: bool, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let layout = active(self);
        if let Err(e) = layout.flush(cx, l) {
            self.failed = Some(e)
        } else {
            if insert {
                add(&mut layout.draft);
                layout.plan.add_plot(&layout.draft);
                layout.modified = true
            }
            layout.tab = tab;
            layout.form = Form::new(form_value(
                tab,
                &layout.draft,
                &layout.recipe,
                &layout.metadata,
            ));
            self.failed = None;
        }
        cx.notify()
    }
    pub(super) fn save_cities(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.shell.working {
            return;
        }
        let l = self.language;
        if self.changed() || self.shell.text_changed(cx) {
            self.failed = Some(
                l.t(
                    "请先保存视图或文件中的编辑。",
                    "Save the viewport or file edits first.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        let layout = active(self);
        if let Err(e) = layout.flush(cx, l) {
            self.failed = Some(e);
            cx.notify();
            return;
        }
        if !layout.changed(cx) {
            return;
        }
        let tab = layout.tab;
        let project = layout.project.clone();
        let old = layout.state.clone();
        let mut payload =
            json!({"revision":old["revision"],"draft":layout.draft,"recipe":layout.recipe});
        if layout.metadata != metadata(&old["manifest"]) {
            payload["metadata"] = layout.metadata.clone();
        }
        self.service(
            cx,
            move |a| {
                let state = persist(a, &project, &old, payload, l)?;
                Ok((project, state))
            },
            move |s, (project, state), cx| {
                s.install_cities(project, state, tab, cx);
                s.saved = true
            },
        )
    }
    pub(super) fn cities_view(&self, p: Palette, cx: &Context<Self>, top: Div) -> Div {
        let l = p.language;
        let a = self.shell.flow.cities.as_ref().unwrap();
        let top = top
            .child(ctl(
                "flow-back",
                l.t("返回工作流", "Back to workflow"),
                false,
                cx,
                |s, w, cx| s.discard_flow(w, cx),
            ))
            .when(a.changed(cx), |d| {
                d.child(ctl(
                    "save-city",
                    l.t("保存", "Save"),
                    true,
                    cx,
                    |s, _, cx| s.save_cities(cx),
                ))
            });
        let mut nav = scroll("cities")
            .child(
                item("package-details", a.tab == Tab::Package, cx, |s, _, cx| {
                    s.city_tab(Tab::Package, false, cx)
                })
                .child(l.t("项目基本信息", "Package details")),
            )
            .child(
                item("region", a.tab == Tab::Region, cx, |s, _, cx| {
                    s.city_tab(Tab::Region, false, cx)
                })
                .child(l.t("区域设置", "Region settings")),
            )
            .child(heading(l.t("城市布局", "City layout")).mt_3());
        for (i, c) in cities(&a.draft).iter().enumerate() {
            let title = c[l.t("nameZh", "nameEn")]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| c["uid"].as_str().unwrap_or_default());
            let tab = Tab::City(i);
            nav = nav.child(
                item(("city", i), a.tab == tab, cx, move |s, _, cx| {
                    s.city_tab(tab, false, cx)
                })
                .child(div().truncate().child(format!("{}  {title}", i + 1))),
            );
        }
        if can_add(&a.draft) {
            nav = nav.child(ctl(
                "add-city",
                l.t("新增城市", "Add city"),
                false,
                cx,
                |s, _, cx| s.city_tab(Tab::City(0), true, cx),
            ));
        }
        nav = nav.child(heading(l.t("本地化条目", "Localized entries")).mt_3());
        for lang in LANGS {
            let tab = Tab::Entries(lang);
            nav = nav.child(
                item(lang, a.tab == tab, cx, move |s, _, cx| {
                    s.city_tab(tab, false, cx)
                })
                .child(lang)
                .child(muted(
                    p,
                    if lang != "zh-TW" || a.recipe["language"] == lang {
                        l.t("必填", "Required")
                    } else {
                        l.t("选填", "Optional")
                    },
                )),
            );
        }
        let warnings = issues(&a.draft, &a.recipe, &a.metadata, l);
        if !warnings.is_empty() {
            nav = nav.child(heading(l.t("构建前检查", "Before building")).mt_3());
            for warning in warnings {
                nav = nav.child(muted(p, warning).flex_none())
            }
        }
        let mut info = panel(p).w(px(310.)).flex_none();
        match a.tab {
            Tab::City(i) => {
                if let Some(c) = cities(&a.draft).get(i) {
                    let n = |k: &str| {
                        c[k].as_f64()
                            .or_else(|| c["size"].as_f64())
                            .unwrap_or_default()
                    };
                    info = info
                        .child(heading(format!(
                            "{} · {}",
                            l.t("城市", "City"),
                            c["uid"].as_str().unwrap_or_default()
                        )))
                        .child(muted(
                            p,
                            format!(
                                "{} × {} m    X {}    Y {}",
                                n("width"),
                                n("height"),
                                n("x"),
                                n("y")
                            ),
                        ));
                }
                info=info.child(muted(p,l.t("仅支持居中的 8192 × 8192 米城市，尺寸与位置固定。","Only a centered 8192 × 8192 m city is supported. Size and position are fixed.")));
            }
            Tab::Package => {
                info = info
                    .child(heading(l.t("项目基本信息", "Package details")))
                    .child(muted(
                        p,
                        l.t(
                            "构建时需要名称、版本和作者。",
                            "Name, version and author are required for builds.",
                        ),
                    ));
            }
            Tab::Region => {
                let current = a.draft["biome"].as_str().unwrap_or("temperate");
                let mut choices = row().flex_wrap().flex_none();
                for (id, zh, en) in BIOMES {
                    choices =
                        choices.child(ctl(id, l.t(zh, en), current == id, cx, move |s, _, cx| {
                            if !s.shell.working {
                                let layout = active(s);
                                if layout.draft["biome"].as_str().unwrap_or("temperate") != id {
                                    set_biome(&mut layout.draft, id);
                                    layout.modified = true;
                                    cx.notify();
                                }
                            }
                        }));
                }
                info=info.child(heading(l.t("生态环境","Biome"))).child(choices)
                    .child(muted(p,l.t("调整海平面会同步航道和岸线高度。地形偏移只移动地表。保存后更新底图。","Sea level moves shipping and shore routes. Terrain offset moves only the ground. Save to update the terrain.")));
            }
            Tab::Entries(lang) => {
                info = info.child(heading(format!(
                    "{} · {lang}",
                    l.t("地区信息", "District details")
                )));
                if a.recipe["language"] != lang {
                    info = info.child(ctl(
                        "language",
                        l.t("设为默认语言", "Set default language"),
                        false,
                        cx,
                        move |s, _, cx| {
                            if !s.shell.working {
                                active(s).recipe["language"] = json!(lang);
                                active(s).modified = true;
                                cx.notify()
                            }
                        },
                    ));
                } else {
                    info = info.child(muted(p, l.t("默认语言", "Default language")))
                }
            }
        }
        info = info.child(
            a.form
                .show(p, cx, |s| &mut active(s).form, self.shell.working),
        );
        stack().size_full().gap_3().child(top).child(
            div()
                .flex()
                .gap_2()
                .flex_1()
                .min_h_0()
                .child(panel(p).w(px(192.)).flex_none().child(nav))
                .child(a.plan.show(a, p, cx))
                .child(info),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{
        Locale, Tab, add, can_add, command, entries, form_value, persist, set_biome, update,
    };
    use openscp_app::{Application, Paths, mod_project::*};
    use serde_json::json;
    use std::{fs, path::PathBuf};

    #[test]
    fn city_creation_and_names_keep_the_registration_and_unrelated_assets() {
        let mut d = json!({"sideMeters":4096,"cities":[]});
        add(&mut d);
        assert_eq!(d["cities"], json!([]));
        d["sideMeters"] = json!(8192);
        assert!(can_add(&d));
        add(&mut d);
        add(&mut d);
        assert_eq!(
            d["cities"],
            json!([{"uid":"1026","x":0.,"y":0.,"size":8192.,"nameZh":"","nameEn":""}])
        );
        let mut r = json!({"images":{"thumb":"assets/card.png"},"labels":{"zh-CN":["区域","介绍","东岸","地区介绍"],"en-US":["Area","Details","East","District"]}});
        let mut fields = form_value(Tab::City(0), &d, &r, &json!({}));
        fields["nameZh"] = json!("南岸");
        update(Tab::City(0), &fields, &mut d, &mut r, &mut json!({}));
        assert_eq!(
            r["labels"]["zh-CN"],
            json!(["区域", "介绍", "南岸", "地区介绍"])
        );
        let mut fields = entries(&r, "en-US");
        fields["cityName"] = json!("South");
        update(
            Tab::Entries("en-US"),
            &fields,
            &mut d,
            &mut r,
            &mut json!({}),
        );
        assert_eq!(d["cities"][0]["nameEn"], "South");
        fields["cityName"] = json!("南岸地區");
        update(
            Tab::Entries("zh-TW"),
            &fields,
            &mut d,
            &mut r,
            &mut json!({}),
        );
        assert_eq!(d["cities"][0]["nameZh"], "南岸");
        assert_eq!(r["labels"]["zh-TW"][2], "南岸地區");
        assert_eq!(r["images"]["thumb"], "assets/card.png");
    }

    #[test]
    fn legacy_plots_keep_their_rectangles_and_independent_names() {
        let mut d = json!({"sideMeters":16384,"cities":[
            {"uid":"1","x":-2048,"y":0,"size":2048,"nameZh":"东","nameEn":"East"},
            {"uid":"2","x":2048,"y":0,"size":2048,"width":4096,"height":1024,"nameZh":"西","nameEn":"West"}
        ]});
        let mut r = json!({"labels":{"zh-CN":["区域","介绍","地区","地区介绍"]}});
        let mut expected = d.clone();
        expected["cities"][1]["nameZh"] = json!("西区");
        let mut fields = form_value(Tab::City(1), &d, &r, &json!({}));
        fields["nameZh"] = json!("西区");
        update(Tab::City(1), &fields, &mut d, &mut r, &mut json!({}));
        assert_eq!(r["labels"]["zh-CN"][2], "地区");
        let mut fields = entries(&r, "zh-CN");
        fields["cityName"] = json!("新地区");
        update(
            Tab::Entries("zh-CN"),
            &fields,
            &mut d,
            &mut r,
            &mut json!({}),
        );
        assert_eq!(d, expected);
    }

    #[test]
    fn sea_level_moves_only_shipping_and_shore_routes_and_biome_is_canonical() {
        let mut d = json!({"seaLevel":-870.,"generation":{"offset":3.},"routes":[
            {"kind":"shipping","vertices":[[1.,2.,-863.],[2.,3.,-863.]]},
            {"kind":"shore","vertices":[[10.,0.,-863.]]},
            {"kind":"highway","vertices":[[1.,1.,23.]]}
        ]});
        let mut recipe = json!({});
        let old = d["routes"].clone();
        update(
            Tab::Region,
            &json!({"seaLevel":-870,"terrainOffset":6}),
            &mut d,
            &mut recipe,
            &mut json!({}),
        );
        assert_eq!(d["routes"], old);
        assert_eq!(d["generation"]["offset"], 6);
        update(
            Tab::Region,
            &json!({"seaLevel":-860.25,"terrainOffset":7}),
            &mut d,
            &mut recipe,
            &mut json!({}),
        );
        assert_eq!(
            d["routes"][0]["vertices"],
            json!([[1., 2., -853.25], [2., 3., -853.25]])
        );
        assert_eq!(d["routes"][1]["vertices"][0][2], -853.25);
        assert_eq!(d["routes"][2], old[2]);
        set_biome(&mut d, "delta");
        assert_eq!(d["biome"], "delta");
        set_biome(&mut d, "temperate");
        assert!(d.get("biome").is_none());
    }

    #[test]
    fn missing_terrain_highway_city_and_selected_locale_are_reported() {
        let d = json!({"sideMeters":8192,"cities":[],"generation":{"mode":"empty"},"routes":[]});
        let mut r = json!({"language":"zh-TW","labels":{"zh-CN":["图","图","城","城"],"en-US":["A","B","C","D"]}});
        let m = json!({"name":"Map","version":"1","author":"Artist"});
        assert_eq!(super::issues(&d, &r, &m, Locale(true)).len(), 4);
        r["language"] = json!("en-US");
        assert_eq!(super::issues(&d, &r, &m, Locale(false)).len(), 3);
    }
    #[test]
    fn saved_map_reopens_with_region_and_labels_but_rejects_external_edits() {
        // Prime the isolated workspace before opening Application, as in native.rs.
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp")
            .join(format!("map-cities-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(root.join("workspace")).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let store = sc_store::Store::open(root.join("openscp.db")).unwrap();
        store
            .set_workspace_config(&root.join("workspace").to_string_lossy())
            .unwrap();
        drop(store);
        let app = Application::open(Paths {
            local: root.clone(),
            roaming: root.clone(),
            resources: root.clone(),
        })
        .unwrap();
        let project = app
            .block_on(mod_project_create(
                &app.state,
                ModProjectCreateRequest {
                    name: "Native region".into(),
                    author: Some("Test".into()),
                    description: Some("Test".into()),
                    mod_type: Some("map".into()),
                    group_id: None,
                },
            ))
            .unwrap();
        let name = &project.rel_path;
        let l = Locale(false);
        command(
            &app,
            name,
            "initialize",
            json!({"mod_type":"map","workflow":"half-coast","author":"Test","description":"Test"}),
            l,
        )
        .unwrap();
        let load = || command(&app, name, "map-editor-open", json!({}), l).unwrap();
        let previous = load();
        let mut payload = json!({"revision":previous["revision"],"draft":previous["draft"],"recipe":previous["recipe"]});
        payload["draft"]["cities"][0]["nameZh"] = json!("试验城");
        payload["draft"]["biome"] = json!("coastal");
        payload["recipe"]["language"] = json!("zh-TW");
        let mut invalid = payload.clone();
        invalid["recipe"]["labels"]["zh-CN"] = json!([]);
        assert!(persist(&app, name, &previous, invalid, l).is_err());
        payload["metadata"] = super::metadata(&previous["manifest"]);
        payload["metadata"]["author"] = json!("地图作者");
        let saved = persist(&app, name, &previous, payload.clone(), l).unwrap();
        assert_eq!(load()["manifest"]["author"], "地图作者");
        assert_ne!(previous["revision"], saved["revision"]);
        assert_eq!(load()["draft"]["cities"][0]["nameZh"], "试验城");
        assert_eq!(load()["recipe"]["labels"]["zh-CN"][2], "试验城");
        assert_eq!(load()["recipe"]["language"], "zh-TW");
        assert_eq!(load()["draft"]["biome"], "coastal");
        assert!(persist(&app, name, &previous, payload.clone(), l).is_err());
        let path = PathBuf::from(project.folder_path.unwrap())
            .join(saved["manifest"]["map_editor"]["schema"].as_str().unwrap());
        assert!(path.canonicalize().unwrap().starts_with(&root));
        let mut external = saved["draft"].clone();
        external["cities"][0]["nameZh"] = json!("另一名称");
        fs::write(&path, serde_json::to_vec(&external).unwrap()).unwrap();
        payload["revision"] = saved["revision"].clone();
        assert!(persist(&app, name, &saved, payload, l).is_err());
        assert_eq!(load()["draft"]["cities"][0]["nameZh"], "另一名称");
    }
}
