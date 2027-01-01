//! MapPlotDetails.vue and MapResourceControls.vue, following the original
//! resource order. Intro levels and measured raster coverage are independent.
use super::*;
use gpui_component::tooltip::Tooltip;
impl Panel {
    pub(super) fn details(&self, data: &Plan, p: Palette) -> Div {
        let l = p.language;
        let pane = panel(p)
            .debug_selector(|| "region-inspector".into())
            .flex_none()
            .w(px(280.))
            .h_full()
            .when(self.narrow.is_some(), |d| d.w_full().h(px(340.)))
            .gap_0()
            .overflow_hidden();
        let Some(index) = self.selected.filter(|i| *i < data.sites.len()) else {
            return pane
                .items_center()
                .justify_center()
                .gap_2()
                .text_center()
                .child(
                    Icon::default()
                        .path("lucide/MapPin.svg")
                        .size(px(28.))
                        .text_color(rgb(p.muted)),
                )
                .child(heading(l.t("请选择槽位", "Select a slot")))
                .child(muted(
                    p,
                    l.t(
                        "点击左侧地图中的城市或伟大工程槽位，查看详情。",
                        "Render the region, then choose a city or great work slot.",
                    ),
                ));
        };
        let site = &data.sites[index];
        let city = site.kind == "city";
        let summary = &data.summaries[index];
        let field = |key: &'static str, value: String| {
            row()
                .justify_between()
                .flex_none()
                .child(muted(p, key))
                .child(div().text_size(px(12.)).child(value))
        };
        let mut body = scroll("region-details")
            .gap_2()
            .child(heading(site_name(l, site)).debug_selector(move || {
                if city {
                    "region-city-name".into()
                } else {
                    "region-greatwork".into()
                }
            }))
            .child(muted(
                p,
                if city {
                    format!("{} {}", l.t("城市地块", "City Site"), site.uid)
                } else {
                    site_name(l, site)
                },
            ));
        if city {
            let description = site.info.as_ref().and_then(|info| {
                if l.0 {
                    info.description_en.clone()
                } else {
                    info.description.clone()
                }
            });
            body = body.child(div().py_2().text_size(px(13.)).line_height(px(21.)).child(
                description.unwrap_or_else(|| {
                    l.t(
                        "当前语言的城市介绍未包含在已安装资源中。",
                        "The installed assets do not include a city description in this language.",
                    )
                    .into()
                }),
            ));
        }
        if let Some(info) = &site.info {
            let yn = |v: bool| {
                if v {
                    l.t("是", "Yes").to_string()
                } else {
                    l.t("否", "No").to_string()
                }
            };
            for (key, value) in [
                (
                    l.t("可建设比例", "Buildable area"),
                    info.buildable.map(|v| format!("{v}%")),
                ),
                (
                    l.t("风力等级", "Wind rating"),
                    info.wind.map(|v| format!("{v} / 3")),
                ),
                (l.t("铁路连接", "Rail connection"), info.rail.map(yn)),
                (
                    l.t("航运连接", "Shipping connection"),
                    info.shipping.map(yn),
                ),
            ] {
                if let Some(v) = value {
                    body = body.child(field(key, v));
                }
            }
        }
        body = body
            .child(field(
                l.t("中心坐标", "Center coordinates"),
                format!("{:.0}, {:.0} m", site.x, site.y),
            ))
            .child(field(
                l.t("场地高程", "Site elevation"),
                format!("{:.1} m", site.z),
            ));
        if city {
            body = body
                .child(field(
                    l.t("城市范围", "City extent"),
                    "2,048 × 2,048 m".into(),
                ))
                .child(field(
                    l.t("城市资源组", "City resource group"),
                    summary.environment.clone().unwrap_or_else(|| {
                        l.t("暂无可用资源信息", "No resource information available")
                            .into()
                    }),
                ))
                .child(
                    heading(l.t("城市资源信息", "City resources"))
                        .debug_selector(|| "region-city-resources".into())
                        .mt_3(),
                );
            if let Some(info) = &site.info {
                let format_level =
                    |v: Option<u32>| v.map_or_else(|| "—".to_string(), |v| v.to_string());
                body = body.child(muted(
                    p,
                    format!(
                        "{} {} {} · {} {} · {} {} · {} {}",
                        l.t("游戏介绍等级（0–3）：", "Game ratings (0–3):"),
                        l.t("煤", "coal"),
                        format_level(info.coal),
                        l.t("油", "oil"),
                        format_level(info.oil),
                        l.t("矿", "ore"),
                        format_level(info.ore),
                        l.t("地下水", "groundwater"),
                        format_level(info.water)
                    ),
                ));
            }
            body=body.child(muted(p,l.t("显示初始网格中非零资源的面积占比，不代表可开采储量。","Coverage is the area occupied by nonzero cells in the initial grid. It does not measure extractable reserves.")));
            for (i, key) in [
                l.t("煤矿", "Coal"),
                l.t("原矿", "Raw Ore"),
                l.t("原油", "Crude Oil"),
                l.t("城市地下水", "City Groundwater"),
                l.t("森林", "Forest"),
                l.t("土壤", "Soil"),
                l.t("风力", "Wind"),
                l.t("辐射", "Radiation"),
                l.t("土地污染", "Ground pollution"),
            ]
            .into_iter()
            .enumerate()
            {
                body = body.child(field(
                    key,
                    summary.coverage[i].map_or_else(
                        || l.t("无数据", "No data").to_string(),
                        |v| format!("{v:.1}% {}", l.t("面积", "area")),
                    ),
                ));
            }
        }
        pane.child(body)
    }
    pub(super) fn toolbar(
        &self,
        data: &Plan,
        title: String,
        p: Palette,
        cx: &Context<Studio>,
    ) -> Div {
        let l = p.language;
        let mut options = row()
            .flex_wrap()
            .gap(px(3.))
            .child(muted(p, l.t("资源", "Resources")).mr_2());
        for i in 0usize..=7 {
            let index = i.checked_sub(1);
            let name = index.map_or(l.t("关闭", "Off"), |j| l.t(KINDS[j].0, KINDS[j].1));
            let enabled = index.is_none_or(|j| data.available[j]);
            let selected = self.resource == index;
            let button = ctl(("region-resource", i), name, false, cx, move |s, _, cx| {
                if enabled {
                    let m = &mut s.shell.tools.map;
                    m.resource = if m.resource == index { None } else { index };
                    cx.notify();
                }
            })
            .when(enabled, |d| d.tab_index(10 + i as isize))
            .debug_selector(move || format!("region-resource-{i}"))
            .h(px(24.))
            .px_2()
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(12.))
            .text_color(rgb(if selected { p.ink } else { p.muted }))
            .when(!selected, |d| d.border_color(rgb(p.surface)))
            .when(selected, |d| d.bg(rgb(p.hover)))
            .when(!enabled, |d| {
                d.opacity(0.42).cursor_default().tooltip(move |w, cx| {
                    Tooltip::new(l.t(
                        "该资源没有可用的静态分布数据",
                        "No static distribution is available for this resource.",
                    )).rounded(crate::ui::control_radius())
                    .build(w, cx)
                })
            });
            options = options.child(button);
        }
        let controls = stack()
            .min_w_0()
            .max_w_full()
            .gap_2()
            .child(options)
            .when_some(self.resource, |d, i| {
                d.child(
                    row()
                        .justify_end()
                        .flex_wrap()
                        .child(muted(p, l.t("低", "Low")))
                        .child(div().w(px(90.)).h(px(6.)).rounded_sm().bg(linear_gradient(
                            90.,
                            linear_color_stop(rgb(0xe5e5e5), 0.),
                            linear_color_stop(rgb(KINDS[i].2), 1.),
                        )))
                        .child(muted(p, l.t("高", "High")))
                        .child(muted(p, l.t("图层不透明度", "Layer opacity")).ml_2())
                        .child(
                            div()
                                .debug_selector(|| "region-opacity".into())
                                .w(px(90.))
                                .child(Slider::new(&self.opacity)),
                        ),
                )
            });
        let full = self.fullscreen;
        row()
            .flex_none()
            .px_3()
            .py_2()
            .flex_wrap()
            .justify_end()
            .border_b_1()
            .border_color(rgb(p.line))
            .child(heading(title).flex_1().min_w(px(80.)).truncate())
            .child(controls)
            .child(
                ctl("region-full", "", false, cx, |s, _, cx| {
                    let m = &mut s.shell.tools.map;
                    m.fullscreen = !m.fullscreen;
                    m.drag = None;
                    cx.notify();
                })
                .tab_index(20)
                .debug_selector(|| "region-full".into())
                .gap_0()
                .size(px(28.))
                .px_0()
                .child(
                    (if full {
                        Icon::new(IconName::Close)
                    } else {
                        Icon::default().path("lucide/Expand.svg")
                    })
                    .size(px(15.)),
                )
                .tooltip(move |w, cx| {
                    Tooltip::new(if full {
                        l.t("关闭", "Close")
                    } else {
                        l.t("全屏检查", "Inspect fullscreen")
                    }).rounded(crate::ui::control_radius())
                    .build(w, cx)
                }),
            )
    }
    pub(super) fn switches(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut bar = row()
            .p_2()
            .flex_none()
            .when(!self.fullscreen, |d| d.flex_wrap())
            .gap_3()
            .border_t_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.surface));
        for (i, name) in [
            l.t("地块", "Plots"),
            l.t("植被", "Vegetation"),
            l.t("水面", "Water"),
            l.t("道路预览", "Road preview"),
        ]
        .into_iter()
        .enumerate()
        {
            bar = bar.child(
                div()
                    .debug_selector(move || format!("region-layer-{i}"))
                    .child(
                        Switch::new(("map-layer", i))
                            .checked(self.controls[i])
                            .label(name)
                            .on_click(cx.listener(move |s, v: &bool, _, cx| {
                                s.shell.tools.map.controls[i] = *v;
                                cx.notify();
                            })),
                    ),
            );
        }
        if self.fullscreen {
            return bar;
        }
        bar.child(div().flex_1()).child(muted(
            p,
            l.t(
                "中键旋转 · 右键平移 · 滚轮缩放",
                "Middle drag to orbit · Right drag to pan · Scroll to zoom",
            ),
        ))
    }
}
