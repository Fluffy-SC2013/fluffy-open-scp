//! RasterEditor standalone rails. Transient UI belongs here, document
//! settings and the original four-channel pixels remain in paint::Art.
use super::*;
use board::glyph;
use gpui_component::Sizable;
use paint::Style;
use sign::decal;
#[path = "decal_controls.rs"]
mod motifs;
pub(super) fn design_name(mode: usize, l: Locale) -> &'static str {
    motifs::name(mode, l)
}
fn number(
    id: usize,
    title: &'static str,
    value: i32,
    range: std::ops::RangeInclusive<i32>,
    cx: &Context<Studio>,
) -> Div {
    let row = row().gap_1().child(div().flex_1().child(title));
    let adjust = move |s: &mut Studio, n: i32, cx: &mut Context<Studio>| {
        let d = &mut s.shell.tools.raster.desk;
        let v = n.clamp(*range.start(), *range.end());
        match id {
            0 => d.brush.width = v,
            1 => d.brush.strength = v as u8,
            2 => d.change_style(|a| a.speed = v as u8),
            3 => d.radius = v,
            5 => d.brush.tolerance = v,
            6 => d.brush.length = v,
            7 => d.brush.spacing = v,

            _ => {}
        }
        cx.notify()
    };
    let minus = adjust.clone();
    row.child(ctl(
        ("raster-minus", id),
        "−",
        false,
        cx,
        move |s, _, cx| minus(s, value - 1, cx),
    ))
    .child(div().w(px(44.)).text_center().child(if id == 2 {
        format!("{:.1}", value as f32 * 0.1)
    } else {
        value.to_string()
    }))
    .child(
        ctl(("raster-plus", id), "+", false, cx, move |s, _, cx| {
            adjust(s, value + 1, cx)
        })
        .debug_selector(move || format!("raster-plus-{id}")),
    )
}
fn fold(
    d: &Desk,
    id: usize,
    title: &'static str,
    description: String,
    p: Palette,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    let open = d.fold[id];
    row()
        .id(("raster-section", id))
        .debug_selector(move || format!("raster-section-{id}"))
        .cursor_pointer().map(crate::ui::pressable)
        .flex_none()
        .py_2()
        .border_t_1()
        .border_color(rgb(p.line))
        .child(heading(title))
        .child(div().flex_1())
        .child(muted(p, description))
        .child(glyph(if open { "ChevronUp" } else { "ChevronDown" }))
        .on_click(cx.listener(move |s, _, _, cx| {
            let d = &mut s.shell.tools.raster.desk;
            d.fold[id] = !d.fold[id];
            cx.notify()
        }))
}
fn purpose(l: Locale) -> Vec<String> {
    vec![
        l.t("地面绘制", "Ground painting").into(),
        l.t("贴花绘制", "Decal painting").into(),
        l.t("涂鸦", "Graffiti").into(),
    ]
}
const LAYOUTS: [(&str, &str); 12] = [
    ("轨道旅店", "Orbital hotel"),
    ("错层商号", "Offset shop"),
    ("扫描光带", "Scan lines"),
    ("斜切工业", "Industrial cut"),
    ("方形门牌", "Square plaque"),
    ("竖向灯箱", "Vertical lightbox"),
    ("灯泡剧院", "Bulb theatre"),
    ("导向箭头", "Directional arrow"),
    ("圆形电台", "Radio dial"),
    ("图标侧标", "Side emblem"),
    ("竖排字塔", "Letter tower"),
    ("混合天际线", "Mixed skyline"),
];
impl Desk {
    pub(super) fn style(&self) -> &Style {
        self.art.as_ref().map(|a| &a.style).unwrap_or(&self.draft)
    }
    pub(super) fn change_style(&mut self, f: impl FnOnce(&mut Style)) {
        if let Some(a) = &mut self.art {
            a.change(f)
        } else {
            f(&mut self.draft)
        }
        self.refresh()
    }
    fn variants(&self, cx: &App) -> Vec<Bitmap> {
        let Some(recipe) = self.recipe(cx) else {
            return vec![];
        };
        let mut cache = self.variants.borrow_mut();
        if let Some((key, thumbs)) = &*cache
            && *key == recipe
        {
            return thumbs.clone();
        }
        let thumbs: Vec<_> = (0..6)
            .map(|i| {
                board::thumbnail(&Recipe {
                    seed: recipe.seed.wrapping_add(i),
                    ..recipe.clone()
                })
            })
            .collect();
        *cache = Some((recipe, thumbs.clone()));
        thumbs
    }
}
impl Studio {
    fn raster_browse(&self, p: Palette, stacked: bool, cx: &Context<Self>) -> Div {
        let l = self.language;
        let r = &self.shell.tools.raster;
        let d = &r.desk;
        let graffiti = r.profile == Some(2);
        let recipe = d.style().recipe.as_ref();
        let mut rail = stack()
            .w(px(272.))
            .flex_none()
            .bg(rgb(p.surface))
            .border_r_1()
            .border_color(rgb(p.line))
            .p_3()
            .gap_2();
        let shuffle = |s: &mut Studio, w: &mut Window, cx: &mut Context<Studio>| {
            let d = &s.shell.tools.raster.desk;
            let n = val(&d.seed, cx)
                .parse::<u32>()
                .unwrap_or(2076)
                .wrapping_add(6);
            set(&d.seed, n.to_string(), w, cx);
            cx.notify()
        };
        let classic = d.mode < decal::CLASSIC;
        let graphic = !d.free && !classic;
        rail = rail.child(d.motifs(l, cx));
        let locked = d.style().layers.iter().any(|s| s.locked);
        let valid = if d.free {
            !val(&d.caption, cx).trim().is_empty() && d.style().layers[d.brush.slot].editable()
        } else {
            !locked && d.recipe(cx).is_some()
        };
        let caption = d.free || decal::text(d.mode);
        let label = if d.free {
            l.t("手绘文字", "Free text")
        } else if caption {
            l.t("招牌文字", "Lettering")
        } else {
            l.t("图案", "Artwork")
        };
        rail = rail.child(row().flex_wrap().child(heading(label)).when_some(
            recipe,
            |row, recipe| {
                row.child(muted(
                    p,
                    format!("{} · #{}", motifs::name(recipe.mode, l), recipe.seed),
                ))
            },
        ));
        if caption {
            rail = rail.child(
                div()
                    .h(px(if d.mode == 13 { 83. } else { 65. }))
                    .flex_none()
                    .child(Input::new(&d.caption).h_full()),
            );
        }
        if !d.free {
            let hint = if locked {
                Some(l.t("请先解锁所有图层。", "Unlock all layers first."))
            } else if val(&d.seed, cx).trim().parse::<u32>().is_err() {
                Some(l.t(
                    "种子须为 0 至 4294967295 的整数。",
                    "Enter a seed from 0 to 4294967295.",
                ))
            } else if !caption {
                None
            } else if matches!(d.mode, 12..=14) {
                Some(if d.mode == 13 {
                    l.t(
                        "最多三行，每行 1–9 个英文字母或数字。留空只生成图徽。",
                        "Up to 3 rows of 1–9 letters or digits. Clear for the emblem alone.",
                    )
                } else {
                    l.t(
                        "最多两行，每行 1–9 个英文字母或数字。留空只生成图徽。",
                        "Up to 2 rows of 1–9 letters or digits. Clear for the emblem alone.",
                    )
                })
            } else if graphic {
                Some(l.t("输入 1–9 个英文字母或数字。", "Use 1–9 letters or digits."))
            } else {
                Some(l.t(
                    "空格或回车分行，每行最多 9 个英文字母或数字。",
                    "Separate lines with a space or Enter. Use up to 9 letters or digits per line.",
                ))
            };
            if let Some(hint) = hint {
                rail = rail.child(muted(p, hint))
            }
        }
        let revise = recipe.is_some_and(|r| {
            r.mode == d.mode && d.recipe(cx).is_some_and(|v| v.size() == r.size())
        });
        let action = if d.free {
            l.t("绘制文字", "Paint text")
        } else if graphic && revise {
            l.t("更新图案", "Update design")
        } else if graphic {
            l.t("生成图案", "Generate design")
        } else if revise {
            l.t("替换招牌文字", "Replace sign text")
        } else {
            l.t("生成招牌", "Generate sign")
        };
        rail = rail.child(
            ctl("raster-create-sign", action, true, cx, move |s, w, cx| {
                if valid {
                    s.raster_generate(None, w, cx)
                }
            })
            .debug_selector(|| "raster-generate".into())
            .when(!valid, |v| v.opacity(0.48)),
        );
        if !d.free {
            if classic {
                rail = rail.child(fold(
                    d,
                    1,
                    l.t("招牌样式", "Sign styles"),
                    String::new(),
                    p,
                    cx,
                ));
                if d.fold[1] {
                    rail = rail.child(menu(
                        "raster-layout",
                        LAYOUTS.iter().map(|&(zh, en)| l.t(zh, en).into()).collect(),
                        Some(d.mode),
                        l.t("版式", "Layout"),
                        cx,
                        |s, i, w, cx| {
                            let d = &mut s.shell.tools.raster.desk;
                            if val(&d.caption, cx)
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" ")
                                == sign::TITLES[d.mode]
                                && d.style().recipe.is_none()
                            {
                                set(&d.caption, sign::TITLES[i].replace(' ', "\n"), w, cx)
                            }
                            d.mode = i;
                            cx.notify()
                        },
                    ));
                }
            } else {
                rail = rail.child(d.adjustments(l, cx));
            }
            if graphic || d.fold[1] {
                rail = rail.child(
                    row()
                        .gap_1()
                        .child(l.t("种子", "Seed"))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .debug_selector(|| "decal-seed".into())
                                .child(Input::new(&d.seed).small()),
                        )
                        .child(
                            ctl("raster-roll", l.t("换一批", "Next six"), false, cx, shuffle)
                                .debug_selector(|| "decal-next".into()),
                        ),
                );
                rail =
                    rail.child(
                        row().gap_1().children(
                            decal::palettes(d.mode).iter().copied().enumerate().map(
                                |(i, colors)| {
                                    row()
                                        .id(("raster-palette", i))
                                        .debug_selector(move || format!("decal-palette-{i}"))
                                        .flex_1()
                                        .cursor_pointer().map(crate::ui::pressable)
                                        .gap_0()
                                        .p(px(2.))
                                        .border_1()
                                        .border_color(rgb(if i == d.palette {
                                            p.brand
                                        } else {
                                            p.line
                                        }))
                                        .rounded(px(4.))
                                        .children(
                                            colors
                                                .into_iter()
                                                .map(|c| div().h(px(20.)).flex_1().bg(rgb(c))),
                                        )
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.shell.tools.raster.desk.palette = i;
                                            cx.notify()
                                        }))
                                },
                            ),
                        ),
                    );
                let thumbs = d.variants(cx);
                for (j, pair) in thumbs.chunks(2).enumerate() {
                    rail = rail.child(row().gap_2().flex_none().children(
                        pair.iter().enumerate().map(|(k, image)| {
                            let index = j * 2 + k;
                            stack()
                                .id(("raster-variant", index))
                                .debug_selector(move || format!("raster-design-{index}"))
                                .flex_1()
                                .min_w_0()
                                .h(px(70.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(rgb(p.line))
                                .bg(rgb(0x101622))
                                .p_1()
                                .cursor_pointer().map(crate::ui::pressable)
                                .hover(move |v| v.border_color(rgb(p.brand)))
                                .child(
                                    img(image.clone())
                                        .size_full()
                                        .object_fit(ObjectFit::Contain),
                                )
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    if valid {
                                        s.raster_generate(Some(index), w, cx)
                                    }
                                }))
                        }),
                    ))
                }
            }
            if graffiti && (16..20).contains(&d.mode) {
                rail = rail.child(heading(l.t("经典像素画", "Classic pixel art")));
                for (i, title) in [
                    l.t("像素机器人", "Pixel robot"),
                    l.t("日落街区", "Sunset skyline"),
                    l.t("几何花卉", "Geometric flower"),
                ]
                .into_iter()
                .enumerate()
                {
                    rail = rail.child(ctl(
                        ("raster-mural", i),
                        title,
                        false,
                        cx,
                        move |s, w, cx| {
                            if valid {
                                s.raster_mural(i, w, cx)
                            }
                        },
                    ))
                }
            }
        }
        if let Some(trial) = self.decal_trial(p, cx) {
            rail = rail.child(trial);
        } else if d.art.is_some() {
            rail = rail
                .child(heading(if graffiti {
                    l.t("墙面预览", "Wall preview")
                } else {
                    l.t("亮灯预览", "Light preview")
                }))
                .child(self.raster_preview(p));
            if !graffiti && d.style().marquee {
                rail = rail.child(
                    Switch::new("raster-marquee-play")
                        .label(l.t("播放跑马灯", "Play marquee"))
                        .checked(d.playing)
                        .on_click(cx.listener(|s, value: &bool, _, cx| {
                            s.shell.tools.raster.desk.playing = *value;
                            cx.notify()
                        })),
                )
            }
            if graffiti {
                rail = rail.child(
                    Switch::new("raster-night")
                        .label(l.t("夜晚", "Night"))
                        .checked(d.night)
                        .on_click(cx.listener(|s, v: &bool, _, cx| {
                            s.shell.tools.raster.desk.night = *v;
                            cx.notify()
                        })),
                )
            }
        }
        if stacked {
            return rail.w_full().debug_selector(|| "raster-composer".into());
        }
        stack().h_full().flex_none().child(
            rail.h_full()
                .id("raster-left")
                .debug_selector(|| "raster-composer".into())
                .overflow_y_scroll(),
        )
    }
    fn raster_layers(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let r = &self.shell.tools.raster;
        let d = &r.desk;
        let style = d.style();
        let profile = r.profile.unwrap_or(0);
        let mut area = stack().gap_2().flex_none();
        if profile == 1 {
            area = area
                .child(heading(l.t("发光效果", "Lighting effect")))
                .child(
                    row().children(
                        [l.t("普通发光", "Steady"), l.t("跑马灯", "Marquee")]
                            .into_iter()
                            .enumerate()
                            .map(|(i, title)| {
                                ctl(
                                    ("raster-effect", i),
                                    title,
                                    style.marquee == (i == 1),
                                    cx,
                                    move |s, _, cx| {
                                        s.shell
                                            .tools
                                            .raster
                                            .desk
                                            .change_style(|v| v.marquee = i == 1);
                                        cx.notify()
                                    },
                                )
                            }),
                    ),
                );
            if style.marquee {
                area = area
                    .child(heading(l.t("扫光方向", "Sweep axis")))
                    .child(
                        row().children(
                            [l.t("横向", "Horizontal"), l.t("纵向", "Vertical")]
                                .into_iter()
                                .enumerate()
                                .map(|(i, title)| {
                                    ctl(
                                        ("raster-axis", i),
                                        title,
                                        style.vertical == (i == 1),
                                        cx,
                                        move |s, _, cx| {
                                            s.shell
                                                .tools
                                                .raster
                                                .desk
                                                .change_style(|v| v.vertical = i == 1);
                                            cx.notify()
                                        },
                                    )
                                }),
                        ),
                    )
                    .child(number(
                        2,
                        l.t("扫光速度", "Speed"),
                        style.speed as i32,
                        1..=20,
                        cx,
                    ))
                    .child(muted(
                        p,
                        l.t(
                            "导出 JSON 可保留跑马灯设置。PNG 保存四色遮罩。",
                            "JSON retains the animation. PNG stores the four-channel mask.",
                        ),
                    ));
            }
        }
        area = area.child(heading(match profile {
            1 => l.t("灯光图层", "Light layers"),
            2 => l.t("喷漆颜色", "Spray colors"),
            _ => l.t("地面材质", "Ground materials"),
        }));
        area = area.child(
            row()
                .gap_1()
                .child(div().flex_1())
                .child(muted(p, l.t("可见", "Visible")).w(px(47.)))
                .child(muted(p, l.t("锁定", "Lock")).w(px(43.))),
        );
        for i in if profile == 0 {
            [3, 0, 1, 2]
        } else {
            [0, 1, 2, 3]
        } {
            let layer = style.layers[i];
            let active = i == d.brush.slot;
            let label = format!(
                "{} {}",
                match profile {
                    1 => l.t("灯层", "Light"),
                    2 => l.t("颜色", "Color"),
                    _ => l.t("材质", "Tile"),
                },
                i + 1
            );
            let mut line = row()
                .p_1()
                .gap_1()
                .border_1()
                .border_color(rgb(if active { p.primary } else { p.line }))
                .rounded(px(4.))
                .bg(rgb(if active { p.active } else { p.surface }))
                .child(
                    row()
                        .id(("raster-slot", i))
                        .debug_selector(move || format!("raster-slot-{i}"))
                        .gap_1()
                        .flex_1()
                        .cursor_pointer().map(crate::ui::pressable)
                        .child(div().flex_1().child(label))
                        .child(
                            div()
                                .w(px(39.))
                                .h(px(22.))
                                .rounded(px(3.))
                                .border_1()
                                .border_color(rgb(p.line))
                                .bg(rgb(style.colors[i])),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.shell.tools.raster.desk.brush.slot = i;
                            cx.notify()
                        })),
                );
            for locked in [false, true] {
                line = line.child(
                    div().w(px(42.)).child(
                        Switch::new(("raster-layer", 2 * i + locked as usize))
                            .checked(if locked { layer.locked } else { layer.visible })
                            .on_click(cx.listener(move |s, value: &bool, _, cx| {
                                s.shell.tools.raster.desk.change_style(|style| {
                                    if locked {
                                        style.layers[i].locked = *value
                                    } else {
                                        style.layers[i].visible = *value
                                    }
                                });
                                cx.notify()
                            })),
                    ),
                )
            }
            area = area.child(line);
        }
        let slot = d.brush.slot;
        area = area.child(
            row()
                .child(muted(p, l.t("颜色", "Color")))
                .when(!style.layers[slot].locked, |line| {
                    line.child(
                        gpui_component::color_picker::ColorPicker::new(&d.pickers[slot]).small(),
                    )
                })
                .child(
                    div().min_w_0().flex_1().child(
                        Input::new(&d.colors[slot])
                            .small()
                            .disabled(style.layers[slot].locked),
                    ),
                ),
        );
        if profile == 2 {
            area = area.child(number(
                1,
                l.t("喷漆浓度", "Spray strength"),
                d.brush.strength as i32,
                128..=255,
                cx,
            ))
        }
        if profile != 0 {
            area=area.child(muted(p,l.t("编号越大越靠上。隐藏层保留在草稿中，导出只包含可见层。","Higher layers appear on top. Hidden layers remain in JSON. Exports include visible layers only.")))
        }
        if profile == 0 {
            area = area.child(self.raster_materials(p, cx))
        }
        area
    }
    fn raster_inspector(&self, p: Palette, stacked: bool, cx: &Context<Self>) -> Div {
        let l = self.language;
        let r = &self.shell.tools.raster;
        let d = &r.desk;
        let profile = r.profile.unwrap_or(0);
        let status = if self.shell.tools.raster_dirty() {
            l.t("已修改", "Modified")
        } else {
            l.t("未修改", "Unmodified")
        };
        let mut rail = stack()
            .w(px(286.))
            .flex_none()
            .p_3()
            .gap_2()
            .bg(rgb(p.surface))
            .border_l_1()
            .border_color(rgb(p.line));
        if profile > 0 {
            rail = rail.child(fold(
                d,
                2,
                l.t("贴花信息", "Decal information"),
                status.into(),
                p,
                cx,
            ))
        }
        if d.fold[2] || profile == 0 {
            rail = rail
                .child(muted(p, l.t("文档名称", "Document name")))
                .child(Input::new(&d.name).small());
            if profile > 0 {
                rail = rail.child(
                    row().children(
                        [
                            l.t("招牌 / 广告牌", "Sign / billboard"),
                            l.t("涂鸦", "Graffiti"),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, v)| {
                            ctl(
                                ("raster-switch", i),
                                v,
                                profile == i + 1,
                                cx,
                                move |s, w, cx| s.raster_profile(i + 1, w, cx),
                            )
                        }),
                    ),
                )
            }
        }
        if profile > 0 {
            rail = rail.child(fold(
                d,
                3,
                l.t("画布设置", "Canvas settings"),
                d.art
                    .as_ref()
                    .map(|a| format!("{} × {}", a.size[0], a.size[1]))
                    .unwrap_or_default(),
                p,
                cx,
            ));
            if d.fold[3] {
                let sets = if profile == 1 { SIGN } else { GRAFFITI };
                let labels = [
                    l.t("横幅", "Wide"),
                    l.t("竖幅", "Tall"),
                    l.t("方形", "Square"),
                ];
                rail =
                    rail.child(row().gap_1().flex_none().children(
                        sets.into_iter().enumerate().map(|(i, size)| {
                            let scale = 24. / size[0].max(size[1]) as f32;
                            stack()
                                .id(("raster-preset", i))
                                .gap_1()
                                .py_2()
                                .items_center()
                                .flex_1()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(rgb(p.line))
                                .cursor_pointer().map(crate::ui::pressable)
                                .hover(move |s| s.bg(rgb(p.hover)))
                                .child(
                                    div().h(px(24.)).flex().items_center().child(
                                        div()
                                            .w(px(size[0] as f32 * scale))
                                            .h(px(size[1] as f32 * scale))
                                            .border_1()
                                            .border_color(rgb(p.muted))
                                            .rounded(px(2.)),
                                    ),
                                )
                                .child(labels[i])
                                .child(
                                    muted(p, format!("{} × {}", size[0], size[1]))
                                        .text_size(px(11.)),
                                )
                                .on_click(
                                    cx.listener(move |s, _, w, cx| s.raster_blank(size, w, cx)),
                                )
                        }),
                    ))
                    .child(fold(
                        d,
                        4,
                        l.t("导入与自定义尺寸", "Import and custom size"),
                        String::new(),
                        p,
                        cx,
                    ));
                if d.fold[4] {
                    rail = rail
                        .child(ctl(
                            "raster-import",
                            l.t("导入图片或 JSON", "Import image or JSON"),
                            false,
                            cx,
                            Studio::raster_import,
                        ).image_drop(ImageSlot::Raster, cx, Studio::raster_drop))
                        .child(self.raster_catalogue(p, cx))
                }
            }
        }
        if profile == 0 {
            if d.art.is_some() {
                rail = rail.child(self.raster_plan_tabs(cx))
            }
            if d.planner.enabled {
                rail = rail.child(self.raster_planner(p, cx));
                if stacked {
                    return rail.w_full().debug_selector(|| "raster-inspector".into());
                }
                return stack().h_full().flex_none().child(
                    rail.h_full()
                        .id("raster-inspector")
                        .debug_selector(|| "raster-inspector".into())
                        .overflow_y_scroll(),
                );
            }
            rail = rail.child(self.raster_meters(p, cx));
            if d.projection.available() {
                rail = rail.child(
                    div()
                        .flex()
                        .flex_none()
                        .debug_selector(|| "lot-building-projection".into())
                        .child(
                            Switch::new("lot-building-projection")
                                .label(l.t("建筑俯视投影", "Building projection"))
                                .checked(!d.projection.hidden)
                                .on_click(cx.listener(|s, value: &bool, _, cx| {
                                    s.shell.tools.raster.desk.projection.hidden = !*value;
                                    cx.notify()
                                })),
                        ),
                );
            }
        }
        rail = rail.child(number(
            0,
            l.t("笔宽", "Brush width"),
            d.brush.width,
            1..=256,
            cx,
        ));
        if matches!(d.brush.pen, Pen::Circle | Pen::Disc) {
            rail = rail.child(number(
                3,
                l.t("半径（像素）", "Radius (px)"),
                d.radius,
                1..=4096,
                cx,
            ))
        }
        if d.brush.pen == Pen::Fill {
            rail = rail.child(number(
                5,
                l.t("填充容差", "Tolerance"),
                d.brush.tolerance,
                0..=510,
                cx,
            ));
            if profile != 0 {
                rail = rail.child(
                    Switch::new("raster-fill-locked")
                        .label(l.t("穿过锁定轮廓", "Fill through locked outlines"))
                        .checked(d.brush.through)
                        .on_click(cx.listener(|s, value: &bool, _, cx| {
                            s.shell.tools.raster.desk.brush.through = *value;
                            cx.notify()
                        })),
                )
            }
        }
        if d.brush.pen == Pen::Parking {
            rail = rail
                .child(number(
                    6,
                    l.t("停车线长度", "Line length"),
                    d.brush.length,
                    1..=256,
                    cx,
                ))
                .child(number(
                    7,
                    l.t("停车线间距", "Spacing"),
                    d.brush.spacing,
                    1..=256,
                    cx,
                ));
        }
        rail = rail.child(self.raster_layers(p, cx));
        rail = rail.child(fold(
            d,
            5,
            l.t("资源设置", "Resource settings"),
            String::new(),
            p,
            cx,
        ));
        if d.fold[5] {
            rail = rail.child(
                Switch::new("raster-export-mips")
                    .label(l.t("生成 mip 层级", "Generate mipmaps"))
                    .checked(self.shell.tools.mips)
                    .on_click(cx.listener(|s, v: &bool, _, cx| {
                        s.shell.tools.mips = *v;
                        s.shell
                            .tools
                            .raster
                            .desk
                            .change_style(|a| a.meta["sampling"]["generateMips"] = json!(*v));
                        cx.notify()
                    })),
            );
            if profile != 0 {
                rail = rail
                    .child(self.raster_dictionary(p, cx))
                    .child(muted(
                        p,
                        l.t("条目 ID（留空自动生成）", "Entry ID (blank for automatic)"),
                    ))
                    .child(Input::new(&d.entry).small())
                    .child(muted(
                        p,
                        l.t(
                            "替换实例 ID（留空追加）",
                            "Replace instance ID (blank to append)",
                        ),
                    ))
                    .child(Input::new(&d.replace).small());
                if profile == 1
                    && !d.style().marquee
                    && d.art.as_ref().is_some_and(|a| a.owner_path.is_some())
                {
                    rail = rail.child(ctl(
                        "raster-write-atlas",
                        l.t("写入图集副本", "Save atlas copy"),
                        false,
                        cx,
                        |s, _, cx| s.raster_save(Format::Atlas, cx),
                    ))
                }
            }
        }
        if stacked {
            return rail.w_full().debug_selector(|| "raster-inspector".into());
        }
        stack().h_full().flex_none().child(
            rail.h_full()
                .id("raster-inspector")
                .debug_selector(|| "raster-inspector".into())
                .overflow_y_scroll(),
        )
    }
    pub(in crate::ui::shell::studio_tools) fn raster_source(
        &self,
        p: Palette,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let l = self.language;
        let r = &self.shell.tools.raster;
        let d = &r.desk;
        let prompt = l.t("选择 Raster 类型以开始", "Choose a Raster type to begin");
        let decal = r.profile.is_some_and(|n| n > 0);
        let graffiti = r.profile == Some(2);
        let mut header = row()
            .flex_wrap()
            .gap_2()
            .flex_none()
            .px_4()
            .py_2()
            .min_h(px(54.))
            .bg(rgb(p.surface))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(muted(p, l.t("Raster 用途", "Raster purpose")))
            .child(menu(
                "raster-purpose",
                purpose(l),
                r.profile,
                prompt,
                cx,
                Studio::raster_profile,
            ))
            .child(div().flex_1());
        if r.profile == Some(0) {
            header = header.child(ctl(
                "raster-clear",
                l.t("清空绘制", "Clear drawing"),
                false,
                cx,
                |s, _, cx| {
                    let d = &mut s.shell.tools.raster.desk;
                    if let Some(a) = &mut d.art {
                        a.clear();
                        d.refresh();
                        cx.notify()
                    }
                },
            ))
        }
        let package = if graffiti {
            Format::Atlas
        } else {
            Format::Package
        };
        for (i, (label, kind)) in [
            (
                if decal {
                    l.t("导出遮罩 PNG", "Export mask PNG")
                } else {
                    l.t("无损 PNG", "Lossless PNG")
                },
                Format::Png,
            ),
            (l.t("导出 JSON", "Export JSON"), Format::Json),
            (
                if graffiti {
                    l.t("写入图集副本", "Save atlas copy")
                } else if decal {
                    l.t("保存副本 .package", "Save copy .package")
                } else {
                    l.t("创建 Lot 副本", "Create Lot copy")
                },
                package,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if i == 2 && d.style().marquee {
                continue;
            }
            let enabled = d
                .art
                .as_ref()
                .is_some_and(|a| kind != Format::Atlas || a.owner_path.is_some())
                && !self.shell.working;
            header = header.child(
                ctl(("raster-export", i), label, i == 2, cx, move |s, _, cx| {
                    if enabled {
                        s.raster_save(kind, cx)
                    }
                })
                .when(!enabled, |v| v.opacity(0.45).cursor_default()),
            )
        }
        if decal {
            header = header.child(
                ctl(
                    "raster-inspect",
                    l.t("属性", "Properties"),
                    false,
                    cx,
                    |s, _, cx| {
                        let d = &mut s.shell.tools.raster.desk;
                        d.fold[0] = !d.fold[0];
                        cx.notify()
                    },
                )
                .debug_selector(|| "raster-toggle".into())
                .child(glyph("SlidersHorizontal")),
            )
        }
        let header = if self.project_drawing_open() {
            self.drawing_header(p, cx)
        } else {
            header
        };
        if let Some(id) = d.lot.expanded {
            return self.expanded_lot(id, p, cx);
        }
        let top = stack().flex_1().overflow_hidden().child(header);
        if r.profile.is_none() {
            return top.child(
                stack()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .child(heading(prompt)),
            );
        }
        // RasterEditor.vue: Lot details move below the two-column editor
        // at 1100px. Signs stack at 760px; reserve the expanded sidebar too.
        let width = f32::from(w.viewport_size().width);
        let room = width - if self.shell.compact { 50. } else { 232. };
        let stacked =
            width <= if decal { 760. } else { 700. } || room <= if decal { 705. } else { 480. };
        let below = !decal && width <= 1100. && !stacked;
        let mut content = if stacked {
            stack().w_full().flex_none()
        } else {
            row()
                .items_start()
                .gap_0()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .overflow_hidden()
        };
        if !decal {
            let mut left = stack()
                .w(px(if below { 190. } else { 244. }))
                .p_3()
                .gap_2()
                .flex_none()
                .bg(rgb(p.surface));
            if let Some(art) = d.art.as_ref().filter(|a| a.base.is_some()) {
                left = left.child(heading(l.t("底图层", "Base layer"))).child(
                    Switch::new("raster-base-visible")
                        .label(l.t("可见", "Visible"))
                        .checked(art.base_visible)
                        .on_click(cx.listener(|s, v: &bool, _, cx| {
                            let d = &mut s.shell.tools.raster.desk;
                            if let Some(art) = &mut d.art {
                                art.base_visible = *v;
                                art.invalidate();
                                d.refresh();
                                cx.notify()
                            }
                        })),
                );
            }
            if let Some(art) = d.art.as_ref().filter(|a| a.base.is_some()) {
                left = left
                    .child(
                        Switch::new("raster-base-lock")
                            .label(l.t("锁定", "Locked"))
                            .checked(art.base_locked)
                            .on_click(cx.listener(|s, value: &bool, _, cx| {
                                if let Some(art) = &mut s.shell.tools.raster.desk.art {
                                    art.base_locked = *value;
                                    cx.notify()
                                }
                            })),
                    )
                    .child(heading(l.t("绘制层", "Drawing layer")));
            }
            left = left
                .child(ctl(
                    "raster-import",
                    l.t("导入图片或 JSON", "Import image or JSON"),
                    false,
                    cx,
                    Studio::raster_import,
                ).image_drop(ImageSlot::Raster, cx, Studio::raster_drop))
                .when(!self.project_drawing_open(), |left| {
                    left.child(self.raster_catalogue(p, cx))
                });
            if d.art.is_some() {
                left = left.child(self.lot_cards(p, cx))
            }
            content = if stacked {
                content.child(left.w_full())
            } else {
                content.child(left.h_full().id("raster-lot").overflow_y_scroll())
            };
        } else if d.fold[0] {
            content = content.child(self.raster_browse(p, stacked, cx))
        }
        let stage = self.raster_stage(p, cx).image_drop(ImageSlot::Raster, cx, Studio::raster_drop);
        if stacked {
            content = content.child(
                div()
                    .flex()
                    .flex_none()
                    .w_full()
                    .h(px(if decal { 500. } else { 550. }))
                    .child(stage),
            );
        } else {
            content = content.child(stage)
        }
        if !decal || d.fold[0] {
            let inspector = self.raster_inspector(p, stacked || below, cx);
            if below {
                return top.child(
                    stack().flex_1().child(content).child(
                        stack()
                            .id("raster-bottom")
                            .overflow_y_scroll()
                            .flex_none()
                            .h((w.viewport_size().height * 0.32).min(px(360.)))
                            .child(inspector),
                    ),
                );
            }
            content = content.child(inspector)
        }
        if stacked {
            return top.child(
                stack()
                    .id("raster-narrow")
                    .track_scroll(&d.small_screen)
                    .overflow_y_scroll()
                    .flex_1()
                    .child(content),
            );
        }
        top.child(content)
    }
}
