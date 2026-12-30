//! MapResourceLayers.vue:92–292 and MapNoiseParameters.vue.
//! Changing the resource type only changes the next insert, never a saved layer.
use super::*;
type Choice = (&'static str, &'static str, &'static str);
const MASKS: &[Choice] = &[
    ("none", "仅基础地形规则", "Base terrain rules only"),
    (
        "alluvial",
        "河谷冲积与低地（地下水/土壤）",
        "Alluvial valleys and lowlands (water/soil)",
    ),
    (
        "convex_ridge",
        "山脊凸度与岩层（金属矿/煤矿）",
        "Convex ridges and outcrops (ore/coal)",
    ),
    (
        "humid_slope",
        "陆地缓坡与林线（森林）",
        "Gentle slopes and tree line (forest)",
    ),
    (
        "sedimentary_basin",
        "沉积盆地与陆架（石油）",
        "Sedimentary basins and shelf (oil)",
    ),
];
const BLENDS: &[Choice] = &[
    ("replace", "替换", "Replace"),
    ("max", "取较大值", "Maximum"),
    ("add", "累加", "Add"),
];
const NOISE: &[Choice] = &[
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
        "Eroded mountains (World Machine)",
    ),
    (
        "coastal_eroded",
        "海湾水系侵蚀（World Machine）",
        "Coastal erosion (World Machine)",
    ),
];
fn layer_name(v: &Value, l: Locale) -> &'static str {
    layers::KINDS
        .iter()
        .find(|kind| v["kind"] == kind.0)
        .map(|kind| l.t(kind.1, kind.2))
        .unwrap_or("—")
}
fn edit_choice(
    p: Palette,
    cx: &Context<Studio>,
    index: usize,
    active: &Value,
    field: &'static str,
    label: &'static str,
    choices: &'static [Choice],
) -> Div {
    let l = p.language;
    let key = if field == "algorithm" {
        &active["noise"][field]
    } else {
        &active[field]
    };
    let selected = choices.iter().position(|v| key == v.0).unwrap_or_default();
    let choice = choices[selected];
    let owner = cx.weak_entity();
    stack()
        .min_w_0()
        .flex_1()
        .gap_1()
        .child(muted(p, label))
        .child(
            config_select(field, l.t(choice.1, choice.2), p).dropdown_menu(
                move |mut menu, _, _| {
                    for (k, &(id, zh, en)) in choices.iter().enumerate() {
                        let owner = owner.clone();
                        menu = menu.item(
                            PopupMenuItem::new(l.t(zh, en))
                                .checked(k == selected)
                                .on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |s, cx| {
                                        if s.shell
                                            .flow
                                            .cities
                                            .as_ref()
                                            .is_none_or(|a| a.tab != Tab::Resources(index))
                                        {
                                            return;
                                        }
                                        s.mutate_map(cx, |a| {
                                            let Some(layer) =
                                                a.draft["resourceLayers"].get_mut(index)
                                            else {
                                                return;
                                            };
                                            if field == "algorithm" {
                                                layer["noise"]["algorithm"] = json!(id)
                                            } else if id == "none" {
                                                if let Some(obj) = layer.as_object_mut() {
                                                    obj.remove(field);
                                                }
                                            } else {
                                                layer[field] = json!(id)
                                            }
                                        })
                                    });
                                }),
                        );
                    }
                    menu
                },
            ),
        )
}

pub(super) fn render(
    studio: &Studio,
    a: &Layout,
    i: usize,
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let l = p.language;
    let source = layers::list(&a.draft);
    let next = a.next_layer_kind;
    let owner = cx.weak_entity();
    let (_, zh, en, _) = layers::KINDS[next];
    let types =
        config_select("new-layer-kind", l.t(zh, en), p).dropdown_menu(move |mut menu, _, _| {
            for (k, (_, zh, en, _)) in layers::KINDS.into_iter().enumerate() {
                let owner = owner.clone();
                menu = menu.item(PopupMenuItem::new(l.t(zh, en)).checked(k == next).on_click(
                    move |_, _, cx| {
                        let _ = owner.update(cx, |s, cx| {
                            if let Some(a) = s.shell.flow.cities.as_mut() {
                                a.next_layer_kind = k;
                                cx.notify()
                            }
                        });
                    },
                ));
            }
            menu
        });
    let mut form=scroll("package-layer-fields").gap_3().child(
        row().flex_none().flex_wrap().child(div().flex_1().min_w(px(105.)).child(types))
        .child(ctl("package-add-layer",l.t("添加算法层","Add generator layer"),false,cx,|s,_,cx|{
            if s.shell.flow.cities.as_ref().is_some_and(|a|layers::list(&a.draft).len()<16){
                s.mutate_map(cx,|a|a.tab=Tab::Resources(layers::add(&mut a.draft,layers::KINDS[a.next_layer_kind].0)))
            }
        }).when(source.len()>=16,|d|d.opacity(0.45).cursor_default()).debug_selector(||"package-add-layer".into()))
        .child(ctl("package-preset",l.t("应用地貌联动预设","Apply terrain preset"),false,cx,|s,_,cx|{
            s.mutate_map(cx,|a|{
                let seed=a.draft["generation"]["seed"].as_u64().unwrap_or_default() as u32;
                a.draft["resourceLayers"]=layers::preset(seed);
                a.tab=Tab::Resources(0)
            })
        }).debug_selector(||"package-preset".into())))
        .child(muted(p,l.t("每层独立生成一种资源，仅在陆地生成。地下水受生态、水岸距离和地形影响，矿产优先分布在平缓地带。各层按列表顺序叠加，最后应用局部资源笔刷。风向与风力使用独立工具。","Each layer generates one resource on land. Groundwater depends on biome, shore distance and terrain. Minerals favor flat areas. Layers combine in order, with local brush edits applied last. Wind uses a separate tool.")).flex_none());
    if source.is_empty() {
        form = form.child(muted(
            p,
            l.t(
                "尚未添加资源算法层，沿用当前地图的资源基底。",
                "No resource generators yet. Keeping the current base resources.",
            ),
        ));
    } else {
        let mut list = stack()
            .id("package-resource-generators")
            .overflow_y_scroll()
            .flex_none()
            .gap_1()
            .h(px((source.len().min(5) * 32) as f32));
        for (j, layer) in source.iter().enumerate() {
            let enabled = if i == j {
                &a.form.value["enabled"]
            } else {
                &layer["enabled"]
            };
            let status = if enabled == true {
                l.t("启用", "Enabled")
            } else {
                l.t("停用", "Disabled")
            };
            list = list.child(
                item(
                    ("package-resource-layer", j),
                    i == j,
                    cx,
                    move |s, _, cx| s.city_tab(Tab::Resources(j), false, cx),
                )
                .flex_none()
                .h(px(28.))
                .debug_selector(move || format!("package-resource-layer-{j}"))
                .justify_between()
                .bg(rgb(if j == i { p.hover } else { p.bg }))
                .child(layer_name(layer, l))
                .child(muted(
                    p,
                    format!("{} · {status}", layer["id"].as_str().unwrap_or_default()),
                )),
            );
        }
        form = form.child(list);
    }
    if let Some(layer) = source.get(i) {
        let values = &a.form.value;
        let field = |key: &str| {
            studio
                .config_field(p, cx, a, key, "", &values[key])
                .flex_1()
                .min_w_0()
        };
        let enable = Switch::new("selected-resource-enabled")
            .checked(values["enabled"] == true)
            .disabled(studio.shell.working)
            .on_click(cx.listener(move |s, on: &bool, _, cx| {
                if !s.shell.working {
                    active(s).form.replace("/enabled", json!(on));
                    cx.notify();
                }
            }));
        form = form
            .child(
                row()
                    .flex_none()
                    .child(heading(layer_name(layer, l)).flex_1())
                    .child(muted(p, l.t("启用", "Enabled")))
                    .child(enable),
            )
            .child(
                row()
                    .flex_none()
                    .items_start()
                    .child(field("seed"))
                    .child(field("frequency"))
                    .child(field("coverage")),
            )
            .child(
                row()
                    .flex_none()
                    .items_start()
                    .child(field("density"))
                    .child(edit_choice(
                        p,
                        cx,
                        i,
                        layer,
                        "blend",
                        l.t("叠加方式", "Blending"),
                        BLENDS,
                    ))
                    .child(edit_choice(
                        p,
                        cx,
                        i,
                        layer,
                        "terrainMask",
                        l.t("地貌耦合遮罩", "Terrain mask"),
                        MASKS,
                    )),
            );
        let mut cells = vec![edit_choice(
            p,
            cx,
            i,
            layer,
            "algorithm",
            l.t("噪声算法", "Noise algorithm"),
            NOISE,
        )];
        let fractal = matches!(
            layer["noise"]["algorithm"].as_str(),
            Some("fbm" | "ridged" | "eroded" | "coastal_eroded")
        );
        for key in ["octaves", "persistence", "lacunarity", "warp", "offset"] {
            if (!fractal && !matches!(key, "warp" | "offset")) || !values["noise"][key].is_number()
            {
                continue;
            }
            cells.push(
                studio
                    .config_field(p, cx, a, key, "/noise", &values["noise"][key])
                    .flex_1()
                    .min_w_0(),
            );
        }
        while !cells.is_empty() {
            let cols = cells.len().min(3);
            let mut line = row()
                .flex_none()
                .items_start()
                .children(cells.drain(..cols));
            for _ in cols..3 {
                line = line.child(div().flex_1());
            }
            form = form.child(line);
        }
        form = form.child(a.plan.package_preview(a, p));
        let mut actions = row().flex_none().flex_wrap();
        for (key, delta, label) in [
            ("layer-up", -1isize, l.t("上移", "Move up")),
            ("layer-down", 1, l.t("下移", "Move down")),
            ("layer-remove", 0, l.t("移除", "Remove")),
        ] {
            let to = i.checked_add_signed(delta).filter(|j| *j < source.len());
            actions = actions.child(
                ctl(key, label, false, cx, move |s, _, cx| {
                    if let Some(dst) = to {
                        s.mutate_map(cx, |a| {
                            let Some(rows) = a.draft["resourceLayers"].as_array_mut() else {
                                return;
                            };
                            if rows.len() <= i.max(dst) {
                                return;
                            }
                            if delta == 0 {
                                rows.remove(i);
                                a.tab = Tab::Resources(0);
                            } else {
                                rows.swap(i, dst);
                                a.tab = Tab::Resources(dst);
                            }
                        });
                    }
                })
                .when(to.is_none(), |d| d.opacity(0.45).cursor_default())
                .when(delta == 0, |d| d.text_color(rgb(p.danger))),
            );
        }
        form = form.child(actions);
    }
    stack().flex_1().min_w_0().child(form)
}
