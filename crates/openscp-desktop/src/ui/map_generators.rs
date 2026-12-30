//! MapResourceLayers.vue. The same typed stack drives the terrain preview,
//! resource brush grid and saved project.
use super::*;
#[path = "map_generator_preview.rs"]
mod preview;
#[derive(IntoElement)]
pub(super) struct Refresh(pub WeakEntity<Studio>);
impl RenderOnce for Refresh {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        cx.defer(move |cx| {
            let _ = self.0.update(cx, |s, cx| {
                let Some(ed) = &mut s.editor else { return };
                let stamp = ed.map_sidebar.reload;
                if ed.map_sidebar.loading == stamp {
                    return;
                }
                let Content::Height {
                    data,
                    project: Some(map),
                    ..
                } = &ed.doc.content
                else {
                    return;
                };
                let mut work = map.field_worker();
                let heights = data.clone();
                ed.map_sidebar.loading = stamp;
                cx.spawn(async move |owner, cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move { work.load_fields(&heights).map(|_| work) })
                        .await;
                    let _ = owner.update(cx, |s, cx| {
                        let Some(ed) = &mut s.editor else { return };
                        if ed.map_sidebar.reload != stamp {
                            return;
                        }
                        let Content::Height {
                            project: Some(map), ..
                        } = &mut ed.doc.content
                        else {
                            return;
                        };
                        match result {
                            Ok(work) => {
                                if map.accept_fields(work) {
                                    if let Some((n, _)) = map.field_image() {
                                        ed.field_dirty = Some(crate::edit::Rect::full([n, n]));
                                    }
                                } else {
                                    ed.map_sidebar.reload += 1;
                                }
                            }
                            Err(msg) => s.failed = Some(msg),
                        }
                        ed.map_sidebar.loaded = stamp;
                        cx.notify();
                    });
                })
                .detach();
            });
        });
        div().size_0()
    }
}
pub(super) fn panel(ed: &Editor, map: &MapProject, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let choice = ed.map_sidebar.generator_kind;
    let i = ed.map_sidebar.generator;
    let count = map.generators().count();
    let mut body=column().gap_2()
        .child(row().flex_wrap().child(select("layer-kind",layers::KINDS.iter().map(|k|brush_name(k.0,l).to_string()).collect(),choice,cx,|ed,n|{ed.map_sidebar.generator_kind=n;Ok(())}))
            .child(control("add-layer",l.t("添加算法层","Add layer"),count<16,cx,move|s,_,cx|change(s,cx,|ed|{
                let mut n=0;
                ed.edit_settings(|d|n=layers::add(d,layers::KINDS[choice].0))?;
                ed.map_sidebar.generator=n;Ok(())
            }))).child(control("preset-layers",l.t("应用地貌联动预设","Apply landform preset"),true,cx,|s,_,cx|change(s,cx,|ed|{
                ed.edit_settings(|d|d["resourceLayers"]=layers::preset(d["generation"]["seed"].as_u64().unwrap_or(0) as u32))?;
                ed.map_sidebar.generator=0;Ok(())
            }))))
        .child(hint(p,l.t("每层独立生成一种资源，仅在陆地生成。地下水受生态、水岸距离和地形影响，矿产优先分布在平缓地带。各层按列表顺序叠加，最后应用局部资源笔刷。风向与风力使用独立工具。","Each layer generates one resource on land. Groundwater follows biome, banks and terrain. Minerals favor gentle slopes. Layers run in order before local brushes. Wind direction and speed have separate tools.")));
    if count == 0 {
        return body.child(hint(
            p,
            l.t(
                "尚未添加资源算法层，沿用当前地图的资源基底。",
                "No resource layers yet. The current map's resource base is used.",
            ),
        ));
    }
    let mut list = column();
    for (n, (id, kind, on)) in map.generators().enumerate() {
        let label = if on {
            l.t("启用", "Enabled")
        } else {
            l.t("停用", "Disabled")
        };
        list = list.child(entry(
            ("gen", n),
            "Layers",
            brush_name(kind, l),
            format!("{id} · {label}"),
            n == i,
            cx,
            move |s, _, cx| {
                change(s, cx, |ed| {
                    ed.map_sidebar.generator = n;
                    Ok(())
                })
            },
        ));
    }
    body = body.child(list);
    let Some(active) = map.generator_settings(i) else {
        return body;
    };
    body = body.child(
        row()
            .justify_between()
            .child(heading(
                p,
                brush_name(active["kind"].as_str().unwrap_or_default(), l),
            ))
            .child(
                row().child(l.t("启用", "Enabled")).child(
                    Switch::new("generator-enabled")
                        .checked(active["enabled"] == true)
                        .on_click(cx.listener(move |s, v: &bool, _, cx| {
                            change(s, cx, |ed| {
                                ed.edit_settings(|d| d["resourceLayers"][i]["enabled"] = json!(v))
                            })
                        })),
                ),
            ),
    );
    for (k, label) in [
        ("seed", l.t("随机种子", "Seed")),
        ("frequency", l.t("噪声频率", "Frequency")),
        ("coverage", l.t("分布阈值覆盖（%）", "Coverage (%)")),
        ("density", l.t("最高浓度（%）", "Peak density (%)")),
        ("octaves", l.t("细节层数", "Octaves")),
        ("persistence", l.t("细节强度衰减", "Persistence")),
        ("lacunarity", l.t("细节频率倍率", "Lacunarity")),
        ("warp", l.t("域扭曲强度", "Warp")),
        ("offset", l.t("数值偏移", "Offset")),
    ] {
        let noise = active.get(k).is_none();
        if matches!(k, "octaves" | "persistence" | "lacunarity")
            && !matches!(
                active["noise"]["algorithm"].as_str(),
                Some("fbm" | "ridged" | "eroded" | "coastal_eroded")
            )
        {
            continue;
        }
        let percent = matches!(k, "coverage" | "density");
        let v = if noise {
            &active["noise"][k]
        } else {
            &active[k]
        };
        let val = if percent {
            (v.as_f64().unwrap_or_default() * 100.).round().to_string()
        } else {
            v.to_string()
        };
        body = body.child(
            row()
                .flex_none()
                .child(div().flex_1().child(hint(p, label)))
                .child(div().w(px(112.)).child(input(
                    format!("layer-{i}-{k}"),
                    val,
                    cx,
                    move |ed, text| {
                        let v = if percent {
                            json!(
                                text.parse::<f64>()
                                    .map_err(|_| "mapEditor.invalidGenerator")?
                                    / 100.
                            )
                        } else {
                            serde_json::from_str::<Value>(text)
                                .map_err(|_| "mapEditor.invalidGenerator")?
                        };
                        ed.edit_settings(|d| {
                            let a = &mut d["resourceLayers"][i];
                            if noise {
                                a["noise"][k] = v;
                            } else {
                                a[k] = v;
                            }
                        })
                    },
                ))),
        );
    }
    body = options(body, p, cx, i, &active);
    if active["enabled"] == true {
        body = body.child(preview::Preview {
            owner: cx.weak_entity(),
            layer: i,
            revision: ed.map_sidebar.reload,
        });
    }
    let mut actions = row().flex_wrap().flex_none();
    for (k, title, delta) in [
        ("layer-up", l.t("上移", "Move up"), -1isize),
        ("layer-down", l.t("下移", "Move down"), 1),
        ("layer-remove", l.t("删除", "Remove"), 0),
    ] {
        let dest = i.checked_add_signed(delta).filter(|n| *n < count);
        actions = actions.child(control(k, title, dest.is_some(), cx, move |s, _, cx| {
            change(s, cx, |ed| {
                let Some(dest) = dest else { return Ok(()) };
                ed.edit_settings(|d| {
                    let rows = d["resourceLayers"].as_array_mut().unwrap();
                    if delta == 0 {
                        rows.remove(i);
                    } else {
                        rows.swap(i, dest);
                    }
                })?;
                ed.map_sidebar.generator = if delta == 0 { 0 } else { dest };
                Ok(())
            })
        }));
    }
    body.child(actions)
}
fn options(mut body: Div, p: Palette, cx: &Context<Studio>, i: usize, active: &Value) -> Div {
    let l = p.language;
    for (key, title, opts) in [
        (
            "blend",
            l.t("叠加方式", "Blending"),
            &[
                ("replace", "替换", "Replace"),
                ("max", "取较大值", "Maximum"),
                ("add", "累加", "Add"),
            ][..],
        ),
        (
            "terrainMask",
            l.t("地貌耦合遮罩", "Terrain mask"),
            &[
                ("none", "仅基础地形规则", "Base rules only"),
                ("alluvial", "河谷冲积与低地", "Alluvial valley"),
                ("convex_ridge", "山脊凸度与岩层", "Convex ridge"),
                ("humid_slope", "陆地缓坡与林线", "Humid slope"),
                ("sedimentary_basin", "沉积盆地与陆架", "Sedimentary basin"),
            ][..],
        ),
        (
            "algorithm",
            l.t("噪声算法", "Noise algorithm"),
            &[
                ("value", "值噪声", "Value"),
                ("perlin", "Perlin 梯度噪声", "Perlin"),
                ("fbm", "分形布朗运动", "fBm"),
                ("ridged", "山脊分形", "Ridged"),
                ("cellular", "细胞噪声", "Cellular"),
                ("eroded", "水力侵蚀山脉", "Eroded"),
                ("coastal_eroded", "海湾水系侵蚀", "Coastal erosion"),
            ][..],
        ),
    ] {
        let current = if key == "algorithm" {
            &active["noise"][key]
        } else {
            &active[key]
        };
        let idx = opts.iter().position(|v| current == v.0).unwrap_or(0);
        let choices = opts.to_vec();
        body = body.child(
            row()
                .flex_none()
                .flex_wrap()
                .justify_between()
                .child(hint(p, title))
                .child(select(
                    key,
                    opts.iter().map(|v| l.t(v.1, v.2).to_string()).collect(),
                    idx,
                    cx,
                    move |ed, n| {
                        ed.edit_settings(|d| {
                            let row = &mut d["resourceLayers"][i];
                            if key == "algorithm" {
                                row["noise"][key] = json!(choices[n].0)
                            } else if choices[n].0 == "none" {
                                row.as_object_mut().unwrap().remove(key);
                            } else {
                                row[key] = json!(choices[n].0)
                            }
                        })
                    },
                )),
        );
    }
    body
}
