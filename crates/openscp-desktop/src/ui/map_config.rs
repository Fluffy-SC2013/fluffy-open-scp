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
    ("value", "值噪声", "Value noise"),
    ("perlin", "Perlin 梯度噪声", "Perlin gradient noise"),
    (
        "fbm",
        "分形布朗运动（fBm）",
        "Fractional Brownian motion (fBm)",
    ),
    ("ridged", "山脊分形", "Ridged fractal"),
    ("cellular", "细胞噪声（Worley）", "Cellular noise (Worley)"),
    (
        "eroded",
        "水力侵蚀山脉（World Machine）",
        "Hydraulic eroded mountains (World Machine)",
    ),
    (
        "coastal_eroded",
        "海湾水系侵蚀（World Machine）",
        "Bay & valley erosion (World Machine)",
    ),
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
    let sea = d["seaLevel"].as_f64().unwrap_or(-870.);
    let g = &mut d["generation"];
    if g["processing"].is_null() {
        g["processing"] = processing();
    }
    if mode == "landscape" {
        if !g["landform"].is_object() {
            if g["realistic"] != true {
                g["amplitude"] = json!(140.);
            }
            // The generator builds its own floodplains. Avoid running the
            // imported-image plateau solver over a new map a second time.
            if g["mode"] == "empty" && g["processing"] == processing() {
                g["processing"]["leveling"] = json!(0);
            }
            // A previous image can have a different datum and fitted peak.
            g["base"] = json!(sea - g["offset"].as_f64().unwrap_or(0.));
            strip(g, &["maxElevation"]);
            g["landform"] = json!(sc_map::procedural::landform::Landform::default());
        }
    } else {
        strip(g, &["landform"]);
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
        "landform",
        "processing",
    ] {
        if !g[key].is_null() {
            f[key] = g[key].clone();
        }
    }
    if f["processing"].is_null() && g["mode"] == "empty" {
        f["processing"] = processing();
    }
    if f["processing"].is_null() {
        f["processing"] = json!({"coast":if g["autoWaterDepth"]==false{0}else{100},
      "leveling":if g["flattenPlains"]==true || g["mode"]=="noise" || g["mode"]=="grayscale" {100}else{0},
      "erosion":if g["mode"]=="noise" && matches!(g["noise"]["algorithm"].as_str(),Some("eroded"|"coastal_eroded")) {100}else{0}});
    }
    if f["reliefScale"].is_null() {
        f["reliefScale"] = json!(1.);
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
/// Bounds from MapGrayView.vue and MapMaximumElevation.vue. Reject
/// out-of-range input before it reaches previews or the saved draft.
pub(super) fn elevation_input(
    draft: &Value,
    form: &Value,
    path: &str,
    value: f64,
) -> Result<Option<f64>, ()> {
    let view = &form["grayView"];
    match path {
        "/maxElevation" => (-1024.0..=1024.0)
            .contains(&value)
            .then_some(None)
            .ok_or(()),
        "/grayView/threshold" => (0.0..=view["relief"].as_f64().ok_or(())? - 0.001)
            .contains(&value)
            .then_some(None)
            .ok_or(()),
        "/grayView/relief" => {
            let relative = draft["generation"]["grayView"]["coast"]["relative"] == true;
            let threshold = view["threshold"].as_f64().ok_or(())?;
            let min = if relative {
                1.
            } else {
                (threshold + 0.001).max(1.)
            };
            if !(min..=10000.).contains(&value) {
                return Err(());
            }
            let rescaled = if relative {
                let relief = view["relief"].as_f64().ok_or(())?;
                if relief <= 0. {
                    return Err(());
                }
                Some((threshold * value / relief * 10000.).round() / 10000.)
            } else {
                None
            };
            Ok(rescaled)
        }
        _ => Ok(None),
    }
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
    pub(in crate::ui::shell) fn mutate_map(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Layout),
    ) {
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
        self.shell.reading = self.shell.working;
    }
    fn choose_map_input(&mut self, choice: Choice, cx: &mut Context<Self>) {
        self.map_input_files(choice, None, cx)
    }
    fn map_input_files(&mut self, choice: Choice, dropped: Option<Vec<std::path::PathBuf>>, cx: &mut Context<Self>) {
        let l = self.language;
        let directory = matches!(choice, Choice::Directory);
        let prompt = match choice {
            Choice::Directory => l.t("选择游戏目录", "Select game directory"),
            Choice::Height => l.t("导入 PNG 或 JPEG 灰度图", "Import a PNG or JPEG heightmap"),
            Choice::File(..) => l.t("选择资源包", "Select a package"),
        };
        let project = active(self).project.clone();
        let dialog = crate::ui::path_dialog::pick_or_drop(
            cx,
            dropped,
            PathPromptOptions {
                files: !directory,
                directories: directory,
                multiple: false,
                prompt: Some(prompt.into()),
            },
            &[],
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
                                    if s.shell.page == Page::Editor {
                                        s.navigate(Page::Develop, cx);
                                        s.city_tab(Tab::Generation, false, cx);
                                    }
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
    import = import.image_drop(ImageSlot::PngJpeg, cx, Studio::drop_graymap);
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
    if mode == "landscape" {
        content = content.child(package::landform_controls(a, p, cx));
    }
    if mode == "grayscale" {
        content = content.child(
            row().flex_none().min_w_0().child(
                path_text(
                    p,
                    "map-grayscale-path",
                    g["asset"].as_str().unwrap_or_default(),
                )
                .text_color(rgb(p.muted)),
            ),
        );
        content = gray_controls(content, a, p, cx);
    }
    let content = height_controls(content, a, p, cx);
    stack().flex_1().child(content)
}

pub(super) fn gray_controls(
    mut content: Stateful<Div>,
    a: &Layout,
    p: Palette,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    let l = p.language;
    let g = &a.draft["generation"];
    if g["mode"] == "grayscale" {
        content = content.child(
            Switch::new("map-protect")
                .label(l.t("保护沿海低地", "Protect coastal lowlands"))
                .checked(!g["grayView"]["coast"].is_null())
                .on_click(cx.listener(|s, on: &bool, _, cx| {
                    s.mutate_map(cx, |a| {
                        if *on {
                            let relief = a.draft["generation"]["maxElevation"]
                                .as_f64()
                                .map(|cap| {
                                    (cap - a.draft["seaLevel"].as_f64().unwrap_or_default()).max(1.)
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
            if let Some(level) = g["grayView"]["lake"]["threshold"].as_f64() {
                content = content.child(muted(p, if l.0 {
                    format!("Estimated lake level in the source image is {level} m. Raise the cutoff to expand the water or lower it to expose land.")
                } else {
                    format!("估算湖面在原图高程 {level} 米。调高分界会扩大水域，调低会露出更多陆地。")
                }));
            }
            content = content.child(ctl(
                "restore-lake",
                l.t("恢复估算值", "Restore estimate"),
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
    content
}

pub(super) fn height_controls(
    mut content: Stateful<Div>,
    a: &Layout,
    p: Palette,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    let l = p.language;
    let g = &a.draft["generation"];
    let mode = g["mode"].as_str().unwrap_or_default();
    if g["nativeHeights"] == true
        && matches!(mode, "grayscale" | "noise" | "empty")
        && (mode != "grayscale" || g["grayView"]["coast"].is_null())
    {
        content = content.child(
            Switch::new("map-ceiling")
                .label(l.t("限制地图最高高程", "Limit maximum elevation"))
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
        if let Some(max) = a.form.value["maxElevation"].as_f64() {
            let height =
                ((max - a.draft["seaLevel"].as_f64().unwrap_or_default()) * 100.).round() / 100.;
            let text = if l.0 {
                format!(
                    "{height} m above the current sea level. Later sea-level changes do not reshape terrain."
                )
            } else {
                format!("比当前海平面高 {height} 米。之后改变海平面不会改变地形。")
            };
            content = content.child(muted(p, text).flex_none());
        }
        content=content.child(muted(p,l.t(
            "启用后按游戏公式反算灰度上限，将地形平滑缩放到指定峰值；笔刷也不能超过该上限。预览和打包使用同一组调整后的样本。",
            "Uses the inverse game formula to scale terrain samples smoothly to this peak. Brushes respect the same ceiling. Preview and package share the adjusted samples."
        )).flex_none());
    }
    if mode != "coastal" && (mode != "grayscale" || g["grayView"]["coast"].is_null()) {
        if g["nativeHeights"] == true {
            content = content.child(muted(p, l.t("按游戏原生规则自动计算高程（归一化样本 × 2048 − 1024 米）。海平面只改变水位，预览和打包使用同一高度场。", "Elevation follows the native game rule (normalized sample × 2048 − 1024 m). Sea level changes water only. Preview and package share one height field.")));
        } else {
            content = content.child(muted(p, l.t("此项目保留此前保存的高度映射。可按游戏原生规则重新计算，无需手动设置黑白高度。", "This project retains its saved height mapping. Recalculate with the native game rule without entering black or white heights.")))
            .child(ctl("map-native-heights", l.t("按游戏规则重新计算高程","Recalculate native elevations"), false,cx,|s,_,cx|s.mutate_map(cx,|a| a.draft["generation"]["nativeHeights"] = json!(true))));
        }
    }
    if mode == "grayscale" {
        content = content.child(muted(p,l.t("导入低起伏灰度图时自动把地形峰值抬到 +200 米、海平面同步上移，并把水下深度设为 6 倍，使新图默认具备原版的岩体厚度和足够水深。高度足够的灰度图不会被压低。导入后仍可在地图尺寸页微调。","A low-relief import is lifted so its peak reaches +200 m, the sea level moves with it and the underwater depth defaults to 6x, giving a new map stock-like slab thickness and water depth. Taller imports are left alone. Both stay adjustable on the Map size tab.")));
    }
    content
}
pub(super) fn source_label(key: &str, l: Locale) -> &'static str {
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
        return stack()
            .min_w_0()
            .min_h_0()
            .flex_1()
            .child(crate::ui::shell::packages::CodePreview::json("map-advanced-json",m));
    } else if a.tab == Tab::Sources {
        view=view.child(heading(l.t("准备地图制作所需的游戏文件","Prepare the game files for map creation")))
       .child(muted(p,l.t("选择游戏安装目录或 SimCityData 文件夹，检查通过后将更新源文件路径。","Select the installation folder or SimCityData. Paths update when all required packages are found.")))
       .child(row().flex_wrap()
            .child(ctl("map-directory",l.t("选择 SimCityData 文件夹","Choose SimCityData folder"),true,cx,|s,_,cx|s.choose_map_input(Choice::Directory,cx)))
            .child(ctl("map-rescan",l.t("重新检查","Check again"),false,cx,|s,_,cx|s.scan_map_sources(None,cx))));
        if let Some(found) = &a.discovery {
            view = view.child(
                row().flex_none().min_w_0().child(
                    path_text(
                        p,
                        "map-source-directory",
                        found["directory"].as_str().unwrap_or_default(),
                    )
                    .text_color(rgb(p.muted)),
                ),
            );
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
        view = view.child(
            item("map-files-advanced", false, cx, |s, _, cx| {
                let a = active(s);
                a.advanced_sources = !a.advanced_sources;
                cx.notify()
            })
            .child(if a.advanced_sources { "▾" } else { "▸" })
            .child(l.t(
                "高级：手动指定单个资源文件（通常无需修改）",
                "Advanced: select individual files (usually unnecessary)",
            )),
        );
        if !a.advanced_sources {
            return panel(p).flex_1().child(view);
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
                                .child(
                                    row().flex_none().min_w_0().child(
                                        path_text(
                                            p,
                                            SharedString::from(format!("map-source-path-{key}")),
                                            &path,
                                        )
                                        .text_color(rgb(p.muted)),
                                    ),
                                ),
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
        return super::package::overview(a, p, cx);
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
            row().size(px(44.)).justify_center().rounded(crate::ui::control_radius()).bg(rgb(p.active)).child(Icon::default()
                .path("lucide/Map.svg")
                .size(px(22.))
                .text_color(rgb(p.brand))),
        )
        .child(heading(l.t("创建地图地形", "Create map terrain")))
        .child(muted(
            p,
            l.t(
                "选「真实地形」可随机生成或指定平原、峡谷、群岛等地貌。也可以导入灰度图。",
                "Generate a random map, choose plains, canyons, islands and more, or import a heightmap.",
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
    stack().flex_1().items_center().justify_center().child(card).image_drop(ImageSlot::PngJpeg, cx, Studio::drop_graymap)
}

impl Studio {
    pub(super) fn drop_graymap(&mut self, files: Vec<std::path::PathBuf>, _: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.shell.flow.cities.is_none() { return; }
        if self.shell.page == Page::Editor && self.changed() {
            self.failed = Some(self.language.t("请先保存地形和路网修改。","Save terrain and route changes first.").into());
            cx.notify();
            return;
        }
        self.map_input_files(Choice::Height, Some(files), cx)
    }
    pub(super) fn import_graymap(&mut self, cx: &mut Context<Self>) {
        self.choose_map_input(Choice::Height, cx)
    }
}
