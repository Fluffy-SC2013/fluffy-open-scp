//! Asset viewer inspector. All values are sourced from the same decoded
//! document and LotEditorSession as the viewport. Only local annotations are editable.
use super::*;
use asset::{LAYERS, Viewer, project};
use deck::{pair, title};
use flow::behavior::effect_panel::{self, Host, Notes};
use serde_json::Value;

fn source(v: &Viewer) -> Option<[u32; 3]> {
    let t = &v.session.as_ref()?.tgi;
    Some([t.type_id, t.group, t.instance])
}
impl Studio {
    pub(in crate::ui::shell) fn package_effect_notes(
        &mut self,
        package: u64,
        owner: [u32; 3],
    ) -> Option<&mut Option<Notes>> {
        let b = &mut self.shell.browser;
        if b.selected()?.0 != package {
            return None;
        }
        let v = &mut b.deck.model.as_mut()?.viewer;
        if source(v)? != owner {
            return None;
        }
        Some(&mut v.effect_notes)
    }
}

fn fmt_id(data: &Tgi) -> String {
    format!(
        "{:08X}:{:08X}:{:08X}",
        data.type_id, data.group, data.instance
    )
}
fn vec3(v: Vec3) -> String {
    format!("{:.3}   {:.3}   {:.3}", v.x, v.y, v.z)
}
fn dim(v: Vec3) -> String {
    format!("{:.2} × {:.2} × {:.2} m", v.x, v.y, v.z)
}
fn group(v: &Viewer, i: usize, l: Locale) -> String {
    let u = &v.units[i];
    format!("{} · #{}", u.layer.label(l), u.index + 1)
}
pub(super) fn summary(m: &Panel, p: Palette) -> Div {
    let v = &m.viewer;
    let l = p.language;
    let mut body = stack()
        .flex_none()
        .child(title(p, l.t("模型信息", "Model information")))
        .child(pair(p, l.t("网格", "Meshes"), v.meshes))
        .child(pair(
            p,
            l.t("三角形", "Triangles"),
            workspace::number(v.triangles),
        ))
        .child(pair(p, l.t("有贴图", "Textured"), v.mapped))
        .child(pair(p, l.t("立面材质", "Facades"), v.facades));
    if let Some([min, max]) = v.bounds {
        body = body.child(pair(p, l.t("尺寸", "Size"), dim((max - min) * v.extent)))
    }
    body
}
fn coordinate(v: &Viewer, p: Palette) -> Div {
    let l = p.language;
    let mut d = stack().gap_1().flex_none();
    if let Some(i) = v.selected {
        let unit = &v.units[i];
        d = d
            .child(title(p, group(v, i, l)))
            .child(pair(
                p,
                l.t("位置 (m)", "Position (m)"),
                vec3(unit.location),
            ))
            .child(title(p, l.t("局部坐标轴", "Local basis")));
        for (i, vec) in unit.basis.chunks_exact(3).enumerate() {
            d = d.child(pair(p, ["X", "Y", "Z"][i], vec3(Vec3::from_slice(vec))))
        }
        d = d.child(pair(
            p,
            l.t("缩放", "Scale"),
            vec3(Vec3::new(
                Vec3::from_slice(&unit.basis[..3]).length(),
                Vec3::from_slice(&unit.basis[3..6]).length(),
                Vec3::from_slice(&unit.basis[6..]).length(),
            )),
        ));
    } else {
        if let Some([min, max]) = v.bounds {
            d = d
                .child(title(p, l.t("模型边界 (m)", "Model bounds (m)")))
                .child(pair(p, l.t("最小值", "Minimum"), vec3(min * v.extent)))
                .child(pair(p, l.t("最大值", "Maximum"), vec3(max * v.extent)))
                .child(pair(
                    p,
                    l.t("中心", "Center"),
                    vec3((max + min) * 0.5 * v.extent),
                ))
                .child(pair(p, l.t("尺寸", "Size"), dim((max - min) * v.extent)));
        }
        if let Some(matrix) = v.session.as_ref().and_then(|s| s.lot_placement) {
            d = d.child(title(p, l.t("地面放置矩阵", "Lot placement")));
            for (i, vec) in matrix.chunks_exact(3).enumerate() {
                d = d.child(pair(
                    p,
                    ["X", "Y", "Z", l.t("平移", "Offset")][i],
                    vec3(Vec3::from_slice(vec)),
                ))
            }
        }
    }
    d
}
fn datum(v: &Viewer) -> Option<Value> {
    let u = v.units.get(v.selected?)?;
    let unit = v.session.as_ref()?.units.get(u.index)?;
    serde_json::to_value(unit).ok()
}
fn display(value: &Value, l: Locale) -> String {
    match value {
        Value::Bool(v) => if *v {
            l.t("是", "Yes")
        } else {
            l.t("否", "No")
        }
        .into(),
        Value::String(s) => s.clone(),
        Value::Object(_) if value.get("typeId").is_some() => format!(
            "{:08X}:{:08X}:{:08X}",
            value["typeId"].as_u64().unwrap_or(0),
            value["group"].as_u64().unwrap_or(0),
            value["instance"].as_u64().unwrap_or(0)
        ),
        _ => value.to_string(),
    }
}
fn metadata(m: &Panel, p: Palette) -> Div {
    let v = &m.viewer;
    let l = p.language;
    let mut d = stack().flex_none().gap_1();
    if let Some(data) = datum(v) {
        d = d.child(title(p, l.t("组件元数据", "Component metadata")));
        if let Some(attrs) = data.as_object() {
            for (k, value) in attrs {
                if matches!(k.as_str(), "transform" | "fields") || value.is_null() {
                    continue;
                }
                d = d.child(pair(p, k.clone(), display(value, l)));
            }
        }
        return d;
    }
    d = d.child(title(p, l.t("资源标识", "Source identifiers")));
    if let Some(s) = &v.session {
        d = d.child(pair(p, l.t("资产", "Asset"), fmt_id(&s.tgi)));
        for (i, model) in s.model_lods.iter().enumerate() {
            if let Some(model) = model {
                d = d.child(pair(p, format!("LOD{}", i + 1), fmt_id(&model.tgi)))
            }
        }
        if let Some([w, h]) = s.lot_tile_period {
            d = d.child(pair(
                p,
                l.t("贴图周期", "Tile period"),
                format!("{w:.2} × {h:.2} m"),
            ));
        }
        d = d
            .child(pair(
                p,
                l.t("贴花纹理", "Decal textures"),
                s.decal_textures.len(),
            ))
            .child(pair(
                p,
                l.t("音频绑定", "Audio bindings"),
                s.audio_bindings.len(),
            ));
        if !s.diagnostics.is_empty() {
            d = d.child(title(p, l.t("诊断", "Diagnostics")));
            for msg in &s.diagnostics {
                d = d.child(muted(p, msg.clone()))
            }
        }
    } else if let Some(id) = &v.model_id {
        d = d.child(pair(p, "RW4", fmt_id(id)))
    }
    d.child(summary(m, p))
}
fn times(m: &Panel, p: Palette) -> Div {
    let v = &m.viewer;
    let l = p.language;
    let ms = |x: f64| format!("{x:.2} ms");
    let mut d = stack()
        .gap_1()
        .flex_none()
        .child(title(p, l.t("各阶段耗时", "Stage timings")));
    if let Some(t) = v.session.as_ref().and_then(|s| s.backend_ms.as_ref()) {
        d = d
            .child(pair(p, l.t("原包解析", "Parsing"), ms(t.parse_ms)))
            .child(pair(p, l.t("纹理烘焙", "Baking"), ms(t.bake_ms)))
            .child(pair(p, l.t("读取合计", "Read total"), ms(t.total_ms)));
    }
    if v.load_ms > 0. {
        d = d.child(pair(p, l.t("场景组装", "Scene setup"), ms(v.load_ms)))
    }
    if v.frames > 0 {
        d = d
            .child(pair(p, l.t("绘制次数", "Frames"), v.frames))
            .child(pair(
                p,
                l.t("平均绘制", "Mean render"),
                ms(v.total_ms / v.frames as f64),
            ))
            .child(title(
                p,
                l.t("最近绘制与回读", "Recent render and readback"),
            ));
        for (i, t) in v.history.iter().enumerate() {
            d = d.child(pair(p, format!("#{}", v.frames - i as u64), ms(*t)))
        }
    }
    d
}
fn properties(s: &Studio, m: &Panel, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let v = &m.viewer;
    let mut d = stack().flex_none().gap_1();
    if let Some(i) = v.selected {
        if let Some(sc_properties::LotUnit::Effect { effect_id, .. }) = v
            .session
            .as_ref()
            .and_then(|session| session.units.get(v.units[i].index))
        {
            if let (Some(id), Some((package, _)), Some(source)) =
                (effect_id, s.shell.browser.selected(), source(v))
            {
                let key = [id.type_id, id.group, id.instance];
                d = d.child(effect_panel::tags(
                    v.effect_notes.as_ref(),
                    Host::Viewer { package, source },
                    key,
                    p,
                    cx,
                ));
            } else {
                d = d.child(muted(
                    p,
                    l.t(
                        "缺少效果资源编号，无法读取或标注。",
                        "Missing effect ID. Details and tags are unavailable.",
                    ),
                ));
            }
            d = d.child(title(p, l.t("属性行", "Property rows")));
        } else {
            d = d.child(title(p, group(v, i, l)));
        }
        if let Some(data) = datum(v)
            && let Some(fields) = data["fields"].as_array().filter(|a| !a.is_empty())
        {
            for field in fields {
                let hash = field["hash"].as_u64().unwrap_or_default();
                d = d.child(
                    stack()
                        .flex_none()
                        .gap_1()
                        .py_1()
                        .border_b_1()
                        .border_color(rgb(p.line))
                        .child(muted(
                            p,
                            format!(
                                "0x{hash:08X}   {}",
                                field["typeName"].as_str().unwrap_or_default()
                            ),
                        ))
                        .child(display(&field["value"], l)),
                );
            }
        } else {
            d = d.child(pair(
                p,
                l.t("位置 (m)", "Position (m)"),
                vec3(v.units[i].location),
            ));
        }
        return d;
    }
    d = d
        .child(title(p, l.t("资产属性", "Asset properties")))
        .child(pair(p, l.t("名称", "Name"), m.name.clone()));
    if let Some(s) = &v.session {
        d = d.child(pair(
            p,
            l.t("实例", "Instance"),
            format!("0x{:08X}", s.tgi.instance),
        ));
        if let Some([w, h]) = s.lot_size {
            d = d.child(pair(p, l.t("地面", "Lot"), format!("{w:.2} × {h:.2} m")))
        }
        if v.model_id.is_some() {
            d = d.child(pair(
                p,
                l.t("细节级别", "Detail level"),
                format!("LOD{}", v.lod + 1),
            ))
        }
    }
    if let Some([min, max]) = v.bounds {
        d = d.child(pair(
            p,
            l.t("模型尺寸", "Model size"),
            dim((max - min) * v.extent),
        ))
    }
    if v.units.is_empty() {
        return d.child(summary(m, p));
    }
    d = d
        .child(title(
            p,
            format!("{} · {}", l.t("组件", "Components"), v.units.len()),
        ))
        .child(muted(
            p,
            l.t(
                "点选视口中的组件，或从下面的图层开始浏览。",
                "Pick a component in the viewport or browse its layer below.",
            ),
        ));
    for layer in LAYERS {
        if !v.on(layer) {
            continue;
        }
        let Some(i) = v.units.iter().position(|u| u.layer == layer) else {
            continue;
        };
        d = d.child(
            row()
                .id(("asset-jump", layer as usize))
                .flex_none()
                .px_2()
                .h(px(29.))
                .justify_between()
                .rounded(px(4.))
                .cursor_pointer()
                .map(crate::ui::pressable)
                .hover(move |d| d.bg(rgb(p.hover)))
                .child(layer.label(l))
                .child(muted(p, format!("{}   ›", v.counts[layer as usize])))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(m) = &mut s.shell.browser.deck.model {
                        m.viewer.select(Some(i));
                        cx.notify()
                    }
                })),
        );
    }
    d
}
fn cycle(s: &mut Studio, step: isize, cx: &mut Context<Studio>) {
    let Some(m) = &mut s.shell.browser.deck.model else {
        return;
    };
    let v = &mut m.viewer;
    if let Some(i) = v.selected {
        let n = v.units.len();
        let selected = (1..=n)
            .map(|delta| (i as isize + step * delta as isize).rem_euclid(n as isize) as usize)
            .find(|&j| v.on(v.units[j].layer));
        v.select(selected);
        cx.notify()
    }
}
pub(super) fn panel(s: &Studio, m: &Panel, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let v = &m.viewer;
    let mut panel = stack()
        .w(px(if l.0 { 358. } else { 316. }))
        .h_full()
        .flex_none()
        .bg(rgb(p.surface))
        .border_l_1()
        .border_color(rgb(p.line))
        .child(
            row()
                .flex_none()
                .px_1()
                .border_b_1()
                .border_color(rgb(p.line))
                .gap_0()
                .children(
                    [
                        l.t("属性", "Properties"),
                        l.t("坐标", "Transform"),
                        l.t("元数据", "Metadata"),
                        l.t("渲染遥测", "Telemetry"),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(n, label)| {
                        row()
                            .id(("asset-tab", n))
                            .cursor_pointer()
                            .map(crate::ui::pressable)
                            .h(px(40.))
                            .px_2()
                            .justify_center()
                            .text_size(px(12.))
                            .text_color(rgb(if v.tab == n { p.ink } else { p.muted }))
                            .border_b_2()
                            .border_color(rgb(if v.tab == n { p.brand } else { p.surface }))
                            .hover(move |d| d.bg(rgb(p.hover)))
                            .child(label)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(m) = &mut s.shell.browser.deck.model {
                                    m.viewer.tab = n;
                                    cx.notify()
                                }
                            }))
                    }),
                ),
        );
    if let Some(i) = v.selected {
        panel = panel.child(
            deck::toolbar(p)
                .child(ctl(
                    "asset-unpick",
                    l.t("全部", "All"),
                    false,
                    cx,
                    |s, _, cx| {
                        if let Some(m) = &mut s.shell.browser.deck.model {
                            m.viewer.selected = None;
                            cx.notify()
                        }
                    },
                ))
                .when(
                    v.units.iter().filter(|u| v.on(u.layer)).take(2).count() > 1,
                    |d| {
                        d.child(ctl("asset-prev", "‹", false, cx, |s, _, cx| {
                            cycle(s, -1, cx)
                        }))
                        .child(ctl(
                            "asset-next",
                            "›",
                            false,
                            cx,
                            |s, _, cx| cycle(s, 1, cx),
                        ))
                    },
                )
                .child(muted(p, group(v, i, l))),
        );
    }
    let content = match v.tab {
        0 => properties(s, m, p, cx),
        1 => coordinate(v, p),
        2 => metadata(m, p),
        _ => times(m, p),
    };
    panel.child(
        scroll("asset-inspect")
            .id(("asset-inspect", v.tab + 4 * v.selected.map_or(0, |i| i + 1)))
            .p_3()
            .child(content),
    )
}
pub(super) fn overlay(mut canvas_root: Div, m: &Panel, p: Palette) -> Div {
    let v = &m.viewer;
    let Some([w, h]) = m.requested else {
        return canvas_root;
    };
    let view = Vec2::new(w as f32, h as f32);
    canvas_root = measures::overlay(canvas_root, m, view, p);
    if let Some(i) = v.selected
        && let Some(unit) = v.units.get(i)
        && v.on(unit.layer)
        && let Some(a) = project(m.camera, view, unit.location / v.extent)
    {
        canvas_root = canvas_root.child(
            div()
                .absolute()
                .left(relative(a.x))
                .top(relative(a.y))
                .rounded(px(3.))
                .bg(rgb(p.primary))
                .text_color(rgb(0xffffff))
                .px_2()
                .text_size(px(11.))
                .child(group(v, i, p.language)),
        );
    }
    canvas_root
}
