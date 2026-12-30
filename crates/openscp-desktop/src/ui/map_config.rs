//! MapPackageProjectForm, MapGenerationPanel, MapGrayView and MapSourceSetup.
use super::*;
use gpui_component::switch::Switch;

pub(in crate::ui::shell) fn field_name(key: &str, l: Locale) -> Option<&'static str> {
    let (zh, en) = match key {
        "amplitude" => ("起伏幅度 (m)", "Amplitude (m)"),
        "base" => ("基准海拔 (m)", "Base elevation (m)"),
        "noise" => ("噪声参数", "Noise settings"),
        "octaves" => ("倍频层数", "Octaves"),
        "persistence" => ("持续度", "Persistence"),
        "lacunarity" => ("频率倍数", "Lacunarity"),
        "frequency" => ("频率", "Frequency"),
        "warp" => ("扭曲", "Warp"),
        "offset" => ("偏移", "Offset"),
        "coverage" => ("覆盖率 (0–1)", "Coverage (0–1)"),
        "density" => ("密度 (0–1)", "Density (0–1)"),
        "processing" => ("地形处理", "Terrain treatment"),
        "coast" => ("沿海水深", "Coastal depth"),
        "leveling" => ("平原平整 (%)", "Level plains (%)"),
        "erosion" => ("侵蚀 (%)", "Erosion (%)"),
        "reliefScale" => ("水下深度倍率", "Underwater depth scale"),
        "maxElevation" => ("最高海拔 (m)", "Maximum elevation (m)"),
        "grayView" => ("灰度图取景", "Grayscale viewport"),
        "zoom" => ("缩放倍数", "Zoom"),
        "x" => ("横向位置 (%)", "Horizontal position (%)"),
        "y" => ("纵向位置 (%)", "Vertical position (%)"),
        "relief" => ("高差 (m)", "Relief (m)"),
        "threshold" => ("湖面阈值 (m)", "Lake threshold (m)"),
        "ep1" => ("未来之城扩展包", "Cities of Tomorrow"),
        "air" => ("航空（机场门户）", "Air travel (Air Portal)"),
        "autoShore" => ("自动近岸航线", "Automatic nearshore routes"),
        _ => return None,
    };
    Some(l.t(zh, en))
}

pub(super) const ALGORITHMS: [(&str, &str, &str); 7] = [
    ("value", "值噪声", "Value"),
    ("perlin", "柏林噪声", "Perlin"),
    ("fbm", "分形", "fBm"),
    ("ridged", "山脊", "Ridged"),
    ("cellular", "细胞", "Cellular"),
    ("eroded", "侵蚀", "Eroded"),
    ("coastal_eroded", "海岸侵蚀", "Coastal erosion"),
];
fn processing() -> Value {
    json!({"coast":100,"leveling":85,"erosion":40})
}
fn strip(v: &mut Value, keys: &[&str]) {
    if let Some(map) = v.as_object_mut() {
        for key in keys {
            map.remove(*key);
        }
    }
}
pub(super) fn set_mode(d: &mut Value, mode: &str) {
    let g = &mut d["generation"];
    if g["processing"].is_null() {
        g["processing"] = processing();
    }
    if mode == "landscape" && g["realistic"] != true {
        g["amplitude"] = json!(140.);
    }
    strip(g, &["realistic"]);
    if mode == "coastal" {
        g["mode"] = json!(mode);
        strip(g, &["maxElevation", "noise"]);
        return;
    }
    g["mode"] = json!(if mode == "grayscale" {
        "grayscale"
    } else {
        "noise"
    });
    g["nativeHeights"] = json!(true);
    if matches!(mode, "legacy" | "landscape" | "grayscale") {
        strip(g, &["noise"]);
        if mode == "landscape" {
            g["realistic"] = json!(true);
        }
    } else {
        if !g["noise"].is_object() {
            g["noise"] = json!(sc_map::procedural::NoiseSettings::default());
        }
        g["noise"]["algorithm"] = json!(mode);
    }
}
fn calibrate(d: &mut Value, relief: f64, cutoff: Option<f64>) {
    let level = d["seaLevel"].clone();
    let g = &mut d["generation"];
    g["offset"] = json!(0.);
    strip(g, &["maxElevation"]);
    if g["processing"].is_null() {
        g["processing"] = processing();
    }
    let view = &mut g["grayView"];
    if !view.is_object() {
        *view = json!({"zoom":1.,"x":50.,"y":50.});
    }
    if let Some(c) = cutoff.filter(|v| *v > 0. && *v < 1.) {
        view["lake"] = json!({"relief":relief,"threshold":(c*relief*10.).round()/10.});
    }
    view["coast"] = if let Some(threshold) = view["lake"]["threshold"].as_f64() {
        json!({"relief":view["lake"]["relief"],"threshold":threshold,"relative":true,"datum":level})
    } else {
        json!({"relief":relief,"threshold":(relief/10.).min(1.),"datum":level})
    };
}
fn relief_hint(path: &str) -> Option<f64> {
    let lower = path.to_ascii_lowercase();
    let (_, name) = lower.rsplit_once("heightmaps_")?;
    let n = name
        .strip_suffix("m.png")?
        .rsplit_once('_')?
        .1
        .parse::<f64>()
        .ok()?;
    (1.0..=10000.).contains(&n).then_some(n)
}
pub(super) fn imported(d: &mut Value, path: &str, result: &Value) {
    set_mode(d, "grayscale");
    let g = &mut d["generation"];
    g["asset"] = result["asset"].clone();
    g["reliefScale"] = json!(1.);
    strip(g, &["grayView"]);
    let lake = result["lakeCutoff"].as_f64();
    if let Some(relief) =
        relief_hint(path).filter(|_| result["blackCoast"] == true || lake.is_some())
    {
        calibrate(d, relief, lake);
    } else if let Some(peak) = result["peakMeters"].as_f64() {
        let prev = g["offset"].as_f64().unwrap_or_default();
        let offset = (200. - peak).round().max(0.);
        let sea = d["seaLevel"].as_f64().unwrap_or_default() + offset - prev;
        set_surface(d, &json!({"terrainOffset":offset,"seaLevel":sea}));
    }
}
pub(super) fn fields(d: &Value) -> Value {
    let g = &d["generation"];
    let mut f = json!({});
    for key in [
        "seed",
        "base",
        "amplitude",
        "frequency",
        "reliefScale",
        "maxElevation",
        "noise",
        "processing",
    ] {
        if !g[key].is_null() {
            f[key] = g[key].clone();
        }
    }
    if f["processing"].is_null() {
        f["processing"] = json!({"coast":if g["autoWaterDepth"]==false{0}else{100},
      "leveling":if g["flattenPlains"]==true || g["mode"]=="noise" || g["mode"]=="grayscale" {100}else{0},
      "erosion":if matches!(g["noise"]["algorithm"].as_str(),Some("eroded"|"coastal_eroded")) {100}else{0}});
    }
    if let Some(settings) = f.get_mut("noise") {
        strip(settings, &["algorithm"]);
    }
    if g["mode"] == "grayscale" {
        let v = &g["grayView"];
        let mut gray = json!({"zoom":v["zoom"].as_f64().unwrap_or(1.),"x":v["x"].as_f64().unwrap_or(50.),"y":v["y"].as_f64().unwrap_or(50.)});
        if let Some(c) = v["coast"].as_object() {
            gray["relief"] = c["relief"].clone();
            gray["threshold"] = c["threshold"].clone();
        }
        f["grayView"] = gray;
    }
    f
}
pub(super) fn update(d: &mut Value, f: &Value) {
    let initial = fields(d);
    let g = &mut d["generation"];
    for (k, v) in f.as_object().unwrap() {
        if initial[k] == *v {
            continue;
        }
        match k.as_str() {
            "grayView" => {
                let gray = &mut g["grayView"];
                for key in ["zoom", "x", "y"] {
                    gray[key] = v[key].clone();
                }
                if !v["relief"].is_null() {
                    let c = &mut gray["coast"];
                    let threshold = if c["relative"] == true && v["threshold"] == c["threshold"] {
                        let scale = v["relief"].as_f64().unwrap_or_default()
                            / c["relief"].as_f64().unwrap_or(1.);
                        json!(
                            (scale * v["threshold"].as_f64().unwrap_or_default() * 10000.).round()
                                / 10000.
                        )
                    } else {
                        v["threshold"].clone()
                    };
                    c["threshold"] = threshold;
                    c["relief"] = v["relief"].clone();
                }
                if gray["zoom"].as_f64() == Some(1.)
                    && gray["coast"].is_null()
                    && gray["lake"].is_null()
                {
                    strip(g, &["grayView"]);
                }
            }
            "noise" => {
                let algorithm = g["noise"]["algorithm"].clone();
                g[k] = v.clone();
                g[k]["algorithm"] = algorithm;
            }
            _ => g[k] = v.clone(),
        }
    }
}
impl Studio {
    pub(super) fn mutate_map(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Layout)) {
        if self.shell.working || self.shell.flow.cities.is_none() {
            return;
        }
        let l = self.language;
        let a = active(self);
        if let Err(e) = a.flush(cx, l) {
            self.failed = Some(e);
            cx.notify();
            return;
        }
        change(a);
        if a.draft["generation"]["mode"] != "empty" {
            a.welcome = false;
        }
        a.modified = true;
        a.form = Form::new(form_value(a.tab, &a.draft, &a.recipe, &a.metadata));
        a.stats = None;
        self.saved = false;
        self.failed = None;
        cx.notify()
    }
    pub(super) fn scan_map_sources(&mut self, dir: Option<PathBuf>, cx: &mut Context<Self>) {
        let l = self.language;
        let dir = dir.or_else(|| self.editor_directory().map(PathBuf::from));
        let a = active(self);
        let project = a.project.clone();
        let mut payload = json!({"language":a.recipe["language"],"sources":a.recipe["sources"],"shared_sources":a.recipe["shared_sources"]});
        if let Some(path) = dir {
            payload["directory"] = json!(path);
        }
        self.service(
            cx,
            move |app| command(app, &project, "map-editor-discover-sources", payload, l),
            |s, result, _| {
                let a = active(s);
                if result["ready"] == true {
                    for group in ["sources", "shared_sources"] {
                        if a.recipe[group] != result[group] {
                            a.recipe[group] = result[group].clone();
                            a.modified = true;
                        }
                    }
                }
                a.discovery = Some(result);
            },
        );
    }
    fn choose_map_input(&mut self, choice: Choice, cx: &mut Context<Self>) {
        let l = self.language;
        let directory = matches!(choice, Choice::Directory);
        let prompt = match choice {
            Choice::Directory => l.t("选择游戏目录", "Select game directory"),
            Choice::Height => l.t("导入 PNG 或 JPEG 灰度图", "Import a PNG or JPEG heightmap"),
            Choice::File(..) => l.t("选择资源包", "Select a package"),
        };
        let project = active(self).project.clone();
        let dialog = crate::ui::path_dialog::pick(
            cx,
            PathPromptOptions {
                files: !directory,
                directories: directory,
                multiple: false,
                prompt: Some(prompt.into()),
            },
        );
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = dialog.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |s, cx| {
                    if s.shell.working
                        || !s
                            .shell
                            .flow
                            .cities
                            .as_ref()
                            .is_some_and(|a| a.project == project)
                    {
                        return;
                    }
                    match choice {
                        Choice::Directory => s.scan_map_sources(Some(path), cx),
                        Choice::File(group, key) => s.mutate_map(cx, |a| {
                            a.recipe[group][key] = json!(path);
                            a.discovery = None;
                        }),
                        Choice::Height => {
                            s.service(
                                cx,
                                move |app| {
                                    let result = command(
                                        app,
                                        &project,
                                        "map-editor-import",
                                        json!({"path":path}),
                                        l,
                                    )?;
                                    Ok((path, result))
                                },
                                |s, (path, result), cx| {
                                    s.mutate_map(cx, |a| {
                                        imported(&mut a.draft, &path.to_string_lossy(), &result)
                                    })
                                },
                            );
                        }
                    }
                });
            }
        })
        .detach()
    }
}
enum Choice {
    Directory,
    Height,
    File(&'static str, &'static str),
}
pub(super) fn controls(a: &Layout, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let g = &a.draft["generation"];
    let mut options = row().flex_wrap().flex_none();
    let mode = if g["realistic"] == true {
        "landscape"
    } else if g["mode"] == "noise" {
        g["noise"]["algorithm"].as_str().unwrap_or("legacy")
    } else {
        g["mode"].as_str().unwrap_or_default()
    };
    for (key, zh, en) in [
        ("landscape", "真实地形", "Natural terrain"),
        ("coastal", "半海湾", "Half coast"),
        ("legacy", "传统噪声", "Legacy"),
    ]
    .into_iter()
    .chain(ALGORITHMS)
    {
        options = options.child(
            ctl(key, l.t(zh, en), mode == key, cx, move |s, _, cx| {
                s.mutate_map(cx, |a| set_mode(&mut a.draft, key))
            })
            .debug_selector(move || format!("studio-{key}").into()),
        );
    }
    let mut import = row().flex_wrap().flex_none().child(ctl(
        "map-height-import",
        l.t("导入高度图", "Import heightmap"),
        mode == "grayscale",
        cx,
        |s, _, cx| s.choose_map_input(Choice::Height, cx),
    ));
    if !matches!(mode, "grayscale" | "baked") && g["asset"].as_str().is_some_and(|v| !v.is_empty())
    {
        import = import.child(ctl(
            "map-grayscale",
            l.t("使用已有灰度图", "Use existing image"),
            false,
            cx,
            |s, _, cx| s.mutate_map(cx, |a| set_mode(&mut a.draft, "grayscale")),
        ));
    }
    let mut content = scroll("terrain-configuration")
        .gap_2()
        .child(heading(l.t("地形来源", "Terrain source")))
        .child(import)
        .child(options);
    if mode == "grayscale" {
        content = content
            .child(muted(p, g["asset"].as_str().unwrap_or_default().to_owned()).truncate())
            .child(
                Switch::new("map-protect")
                    .label(l.t("保护海岸线", "Protect coastline"))
                    .checked(!g["grayView"]["coast"].is_null())
                    .on_click(cx.listener(|s, on: &bool, _, cx| {
                        s.mutate_map(cx, |a| {
                            if *on {
                                let relief = a.draft["generation"]["maxElevation"]
                                    .as_f64()
                                    .map(|cap| {
                                        (cap - a.draft["seaLevel"].as_f64().unwrap_or_default())
                                            .max(1.)
                                    })
                                    .unwrap_or(500.);
                                calibrate(&mut a.draft, relief, None);
                            } else {
                                strip(&mut a.draft["generation"]["grayView"], &["coast"]);
                            }
                        })
                    })),
            );
        if g["grayView"]["lake"].is_object() && g["grayView"]["coast"].is_object() {
            content = content.child(ctl(
                "restore-lake",
                l.t("恢复湖面", "Restore lake level"),
                false,
                cx,
                |s, _, cx| {
                    s.mutate_map(cx, |a| {
                        let v = &mut a.draft["generation"]["grayView"];
                        for key in ["threshold", "relief"] {
                            v["coast"][key] = v["lake"][key].clone();
                        }
                    })
                },
            ));
        }
    }
    if g["nativeHeights"] == true
        && !matches!(mode, "coastal" | "baked")
        && (mode != "grayscale" || g["grayView"]["coast"].is_null())
    {
        content = content.child(
            Switch::new("map-ceiling")
                .label(l.t("限制最高海拔", "Limit maximum elevation"))
                .checked(!g["maxElevation"].is_null())
                .on_click(cx.listener(|s, on: &bool, _, cx| {
                    s.mutate_map(cx, |a| {
                        if *on {
                            a.draft["generation"]["maxElevation"] = json!(
                                a.stats
                                    .map_or(1024., |(_, max)| (max * 100.).round() / 100.)
                                    .clamp(-1024., 1024.)
                            );
                        } else {
                            strip(&mut a.draft["generation"], &["maxElevation"]);
                        }
                    })
                })),
        );
    }
    stack().flex_1().child(content)
}
fn source_label(key: &str, l: Locale) -> &'static str {
    match key {
        "app" => l.t("应用资源", "Application assets"),
        "ep1" => l.t("未来之城扩展包", "Cities of Tomorrow"),
        "game" => l.t("游戏数据", "Game data"),
        "terrain" => l.t("地区地形", "Region terrain"),
        "locale" => l.t("语言包", "Locale"),
        "launcher" => l.t("启动器", "Launcher"),
        "panel" => l.t("面板", "Panel"),
        _ => l.t("缺少资源包", "Missing package"),
    }
}
pub(super) fn details(a: &Layout, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut view = scroll("map-config-details").gap_3();
    if a.tab == Tab::Advanced {
        let mut m = a.state["manifest"].clone();
        for (key, value) in a.metadata.as_object().unwrap() {
            m[key] = value.clone();
        }
        m["map_editor"] = a.draft.clone();
        m["map_recipe"] = a.recipe.clone();
        view = view
            .child(heading(l.t("高级配置 · 只读", "Advanced · Read only")))
            .child(
                div()
                    .text_size(px(12.))
                    .child(serde_json::to_string_pretty(&m).unwrap_or_default()),
            );
    } else if a.tab == Tab::Sources {
        view=view.child(heading(l.t("查找地图源文件","Locate map sources")))
       .child(muted(p,l.t("选择游戏安装目录或 SimCityData 文件夹，检查通过后将更新源文件路径。","Select the installation folder or SimCityData. Paths update when all required packages are found.")))
       .child(row().flex_wrap()
            .child(ctl("map-directory",l.t("选择目录","Choose directory"),true,cx,|s,_,cx|s.choose_map_input(Choice::Directory,cx)))
            .child(ctl("map-rescan",l.t("重新检查","Check again"),false,cx,|s,_,cx|s.scan_map_sources(None,cx))));
        if let Some(found) = &a.discovery {
            view = view.child(muted(
                p,
                found["directory"].as_str().unwrap_or_default().to_owned(),
            ));
            if found["ready"] == true {
                view = view.child(heading(l.t("源文件齐全", "Sources ready")));
            } else {
                for key in found["missing"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    view = view.child(
                        muted(
                            p,
                            format!("{} · {}", l.t("缺少", "Missing"), source_label(key, l)),
                        )
                        .text_color(rgb(p.danger)),
                    );
                }
            }
        }
        for (group, keys) in [
            ("sources", &["app", "ep1", "game", "terrain", "locale"][..]),
            ("shared_sources", &["launcher", "panel"][..]),
        ] {
            view = view.child(heading(if group == "sources" {
                l.t("必需文件", "Required files")
            } else {
                l.t("共享文件（可选）", "Shared files (optional)")
            }));
            for &key in keys {
                let path = a.recipe[group][key]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("—")
                    .to_owned();
                view = view.child(
                    row()
                        .flex_none()
                        .child(
                            stack()
                                .flex_1()
                                .child(div().child(source_label(key, l)))
                                .child(muted(p, path)),
                        )
                        .child(ctl(
                            key,
                            l.t("选择文件", "Choose file"),
                            false,
                            cx,
                            move |s, _, cx| s.choose_map_input(Choice::File(group, key), cx),
                        )),
                );
            }
        }
    } else {
        view = view
            .child(heading(
                a.metadata["name"].as_str().unwrap_or_default().to_owned(),
            ))
            .child(muted(
                p,
                format!(
                    "{} · {} · {}",
                    a.metadata["version"].as_str().unwrap_or_default(),
                    a.metadata["author"].as_str().unwrap_or_default(),
                    a.recipe["language"].as_str().unwrap_or_default()
                ),
            ))
            .child(
                div().child(
                    a.metadata["description"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                ),
            );
        for (label, count) in [
            (l.t("城市", "Cities"), cities(&a.draft).len()),
            (
                l.t("路线", "Routes"),
                a.draft["routes"].as_array().map_or(0, Vec::len),
            ),
            (
                l.t("资源图层", "Resource layers"),
                layers::list(&a.draft).len(),
            ),
            (
                l.t("资源笔划", "Brush strokes"),
                a.draft["strokes"].as_array().map_or(0, Vec::len),
            ),
        ] {
            view = view.child(
                row()
                    .child(muted(p, label))
                    .child(div().child(count.to_string())),
            );
        }
        for lang in LANGS {
            view = view.child(heading(lang));
            for t in a.recipe["labels"][lang]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                view = view.child(muted(p, t.to_owned()));
            }
        }
        view = view.child(heading(l.t("构建前检查", "Before building")));
        let warnings = issues(&a.draft, &a.recipe, &a.metadata, l);
        if warnings.is_empty() {
            view = view.child(muted(
                p,
                l.t("已填写所有必填字段。", "All required fields are complete."),
            ));
        }
        for warning in warnings {
            view = view.child(muted(p, warning).text_color(rgb(p.danger)));
        }
    }
    panel(p).flex_1().child(view)
}

pub(super) fn welcome(p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let card = panel(p).items_center().text_center().p_8()
        .w(px(420.))
        .max_w_full()
        .gap_3()
        .flex_none()
        .child(
            row().size(px(44.)).justify_center().rounded_md().bg(rgb(p.active)).child(Icon::default()
                .path("lucide/Map.svg")
                .size(px(22.))
                .text_color(rgb(p.brand))),
        )
        .child(heading(l.t("创建地图地形", "Create map terrain")))
        .child(muted(
            p,
            l.t(
                "选择真实地形生成连片平原与山地，或导入灰度图。",
                "Generate connected plains and uplands or import a heightmap.",
            ),
        ).w(px(216.)).max_w_full())
        .child(muted(
            p,
            l.t(
                "先生成地形或导入灰度图，即可在「组件库 → 交通规划」添加高速公路。",
                "Generate terrain or import a heightmap to add a highway in Component library → Transport planning.",
            ),
        ).w(px(216.)).max_w_full())
        .child(
            ctl(
                "start-landscape",
                l.t("真实地形", "Natural terrain"),
                true,
                cx,
                |s, _, cx| s.mutate_map(cx, |a| set_mode(&mut a.draft, "landscape")),
            )
            .flex_row_reverse().child(Icon::default().path("lucide/SlidersHorizontal.svg").size(px(13.)))
            .debug_selector(|| "studio-landscape".into()),
        )
        .child(ctl(
            "map-height-import",
            l.t("导入灰度图", "Import heightmap"),
            false,
            cx,
            |s, _, cx| s.choose_map_input(Choice::Height, cx),
        ));
    stack().flex_1().items_center().justify_center().child(card)
}

impl Studio {
    pub(super) fn map_project_tree(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let mut files = scroll("map-project-files").gap_0();
        let package = self
            .shell
            .project
            .entries
            .iter()
            .find(|f| f.relative_path == "package.json");
        files = files.child(
            item("map-package-file", false, cx, |s, _, cx| {
                s.city_tab(Tab::Package, false, cx)
            })
            .debug_selector(|| "studio-map-file-package".into())
            .child(muted(p, "{}"))
            .child(div().flex_1().child("package.json"))
            .when_some(package.and_then(|f| f.size), |v, n| {
                v.child(muted(p, format!("{}K", n.div_ceil(1024))))
            }),
        );
        for (i, f) in self.shell.project.entries.iter().enumerate() {
            if f.relative_path == "package.json" || f.kind == "folder" {
                continue;
            }
            let path = f.relative_path.clone();
            files = files.child(
                item(("map-asset", i), false, cx, move |s, w, cx| {
                    s.open_project_view(&path, w, cx)
                })
                .child(div().flex_1().truncate().child(f.relative_path.clone())),
            );
        }
        stack()
            .flex_none()
            .w(px(236.))
            .border_r_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.surface))
            .child(
                muted(p, l.t("项目文件", "Project files"))
                    .p_2()
                    .border_b_1()
                    .border_color(rgb(p.line)),
            )
            .child(files)
    }
}
