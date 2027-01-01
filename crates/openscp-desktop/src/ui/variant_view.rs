use super::*;
const ART_KEYS: [&str; 2] = ["iconPng", "marqueePng"];
#[derive(Clone, Copy)]
enum Browse {
    Data,
    Scripts,
    Art(usize),
}
fn replace(input: &Entity<InputState>, text: &str, w: &mut Window, cx: &mut Context<Studio>) {
    input.update(cx, |v, cx| v.set_value(text.to_owned(), w, cx))
}
impl Studio {
    fn variant_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let v = active(self);
        if v.tab == tab {
            return;
        }
        if (tab == Tab::Picker || v.tab == Tab::Picker) && v.changed(cx) {
            self.failed = Some(
                l.t(
                    "请先保存修改，或重新加载以放弃修改。",
                    "Save your changes first, or reload to discard them.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        if let Err(e) = v.flush(cx, l) {
            self.failed = Some(e)
        } else {
            v.tab = tab;
            self.failed = None
        }
        cx.notify()
    }
    fn pick_variant_path(&mut self, kind: Browse, w: &mut Window, cx: &mut Context<Self>) {
        self.variant_files(kind, None, w, cx)
    }
    fn variant_files(&mut self, kind: Browse, dropped: Option<Vec<std::path::PathBuf>>, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let project = active(self).saved.project.clone();
        let action = match kind {
            Browse::Data => l.t("选择 SimCityData", "Choose SimCityData"),
            Browse::Scripts => l.t("选择 Scripts 包", "Choose the Scripts package"),
            Browse::Art(0) => l.t("选择 PNG 图标", "Choose a PNG icon"),
            _ => l.t("选择 PNG 或 JPEG 背景图", "Choose a PNG or JPEG marquee"),
        };
        let dir = matches!(kind, Browse::Data);
        let query = crate::ui::path_dialog::pick_or_drop(cx, dropped, PathPromptOptions {
            files: !dir,
            directories: dir,
            multiple: false,
            prompt: Some(action.into()),
        }, &[]);
        cx.spawn_in(w,async move|this,cx|{
        if let Ok(Ok(Some(mut paths)))=query.await&&let Some(path)=paths.pop(){
            let _=this.update_in(cx,|s,w,cx|{
                if s.shell.working||!s.shell.flow.variant.as_ref().is_some_and(|v|v.saved.project==project){return}
                let f=active(s).inputs.as_ref().unwrap();
                match kind{
                    Browse::Data=>{
                        replace(&f.directory,&path.to_string_lossy(),w,cx);
                        replace(&f.scripts,"",w,cx);
                    },
                    Browse::Scripts=>replace(&f.scripts,&path.to_string_lossy(),w,cx),
                    Browse::Art(index)=>{
                        s.service(cx,move|a|{
                            let kind=["icon","marquee"][index];
                            let request=FlowRequest{project:project.clone(),action:"import-menu-image".into(),payload:json!({"kind":kind,"path":path,"contentAddressed":true})};
                            let import=a.block_on(code_flow(&a.state,request))?;
                            let relative=text(&import["asset"]);
                            let picture=image(service::workflow::artwork(a,&project,relative).map_err(support::invalid)?).ok_or_else(||support::invalid(l.t("无法读取图片。","Could not decode the image.")))?;
                            Ok((relative.to_owned(),picture))
                        },move|s,(path,picture),_|{
                            let v=active(s);
                            v.saved.manifest["vanillaVariant"][ART_KEYS[index]]=json!(path);
                            v.saved.overrides[index]=Some(picture);v.modified=true
                        })
                    }
                }
                cx.notify()
            });
        }
    }).detach()
    }
    fn confirm_variant(&mut self, scene_only: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let l = self.language;
        let v = active(self);
        if !scene_only && v.saved.pending && v.saved.scene_revision.is_none() {
            return self.register_variant(cx);
        }
        if scene_only && v.saved.scene_revision.is_none() {
            return self.restore_scene(cx);
        }
        let project = v.saved.project.clone();
        let message = if scene_only {
            l.t(
                "将使用原版 Lot 替换已保存的场景。",
                "Replace the saved scene with the stock Lot?",
            )
        } else {
            l.t(
                "更换原版建筑将重置已保存的菜单、属性和场景。",
                "Changing the source resets the saved menu, properties and scene. Continue?",
            )
        };
        let confirm = w.prompt(
            PromptLevel::Warning,
            message,
            None,
            &[l.t("取消", "Cancel"), l.t("替换", "Replace")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = confirm.await {
                let _ = this.update(cx, |s, cx| {
                    if !s
                        .shell
                        .flow
                        .variant
                        .as_ref()
                        .is_some_and(|v| v.saved.project == project)
                    {
                        return;
                    }
                    if scene_only {
                        s.restore_scene(cx)
                    } else {
                        s.register_variant(cx)
                    }
                });
            }
        })
        .detach()
    }
    fn restore_scene(&mut self, cx: &mut Context<Self>) {
        if self.shell.working || self.flow_guard(cx) {
            return;
        }
        if self.shell.text_changed(cx) || self.changed() {
            self.failed = Some(
                self.language
                    .t(
                        "请先保存文件和场景修改。",
                        "Save file and scene edits first.",
                    )
                    .into(),
            );
            cx.notify();
            return;
        }
        let l = self.language;
        let v = active(self);
        let project = v.saved.project.clone();
        let revision = v.saved.revision.clone();
        let scene_rev = v.saved.scene_revision.clone();
        let source = v.saved.manifest["vanillaVariant"].clone();
        self.service(
            cx,
            move |a| {
                if read(a, &project, MANIFEST)?.revision != revision {
                    return Err(support::invalid(
                        l.t("请重新加载项目。", "Reload the project."),
                    ));
                }
                scene::initialize(a, project, &source, scene_rev)
            },
            |s, data, _| s.shell.flow.variant = Some(Variant::new(data)),
        )
    }
    pub(in crate::ui::shell) fn variant_view(
        &self,
        p: Palette,
        cx: &Context<Self>,
        top: Div,
    ) -> Div {
        let l = p.language;
        let v = self.shell.flow.variant.as_ref().unwrap();
        let Some(inputs) = &v.inputs else { return top };
        let mut top = top.child(ctl(
            "variant-reload",
            l.t("重载", "Reload"),
            false,
            cx,
            |s, w, cx| s.discard_flow(w, cx),
        ));
        if v.tab != Tab::Picker {
            top = top.child(ctl(
                "variant-save",
                l.t("保存", "Save"),
                v.changed(cx),
                cx,
                |s, _, cx| s.save_flow(cx),
            ));
            if v.saved.has_scene {
                top = top.child(ctl(
                    "variant-scene",
                    l.t("编辑场景", "Edit scene"),
                    false,
                    cx,
                    |s, w, cx| s.open_project_view(scene::SCENE, w, cx),
                ))
            } else {
                top = top.child(ctl(
                    "variant-scene",
                    l.t("生成场景", "Generate scene"),
                    true,
                    cx,
                    |s, w, cx| s.confirm_variant(true, w, cx),
                ))
            }
        }
        let mut layout = stack().flex_1().gap_2().child(top);
        if !text(&v.saved.manifest["vanillaVariant"]["unit"]).is_empty() {
            let mut tabs = row().flex_none().flex_wrap();
            for (id, tab, label) in [
                ("variant-menu", Tab::Menu, l.t("菜单", "Menu")),
                ("variant-fields", Tab::Fields, l.t("建筑属性", "Properties")),
                (
                    "variant-deps",
                    Tab::Dependencies,
                    l.t("已登记引用", "References"),
                ),
                (
                    "variant-source",
                    Tab::Picker,
                    l.t("更换建筑", "Change source"),
                ),
            ] {
                tabs = tabs.child(ctl(id, label, v.tab == tab, cx, move |s, _, cx| {
                    s.variant_tab(tab, cx)
                }))
            }
            layout = layout.child(tabs.child(muted(
                p,
                text(&v.saved.manifest["vanillaVariant"]["unit"]).to_owned(),
            )))
        }
        for e in &v.saved.warnings {
            layout = layout.child(crate::ui::feedback::banner(p, &e).truncate())
        }
        let busy = self.shell.working;
        layout.child(match v.tab {
            Tab::Picker => v.picker(inputs, busy, p, cx),
            Tab::Menu => v.menu_view(inputs, busy, p, cx),
            Tab::Fields => v.fields_view(busy, p, cx),
            Tab::Dependencies => v.dependencies_view(p, cx),
        })
    }
}
impl Variant {
    fn picker(&self, f: &Inputs, busy: bool, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let mut top = row()
            .flex_wrap()
            .flex_none()
            .child(heading(l.t("选择原版建筑", "Select a stock building")));
        for (mode, label) in [
            l.t("按游戏菜单选择", "Game menu"),
            l.t("解析 R/C/I TGI", "R/C/I by TGI"),
        ]
        .into_iter()
        .enumerate()
        {
            top = top.child(ctl(
                ("variant-mode", mode),
                label,
                self.by_tgi == (mode == 1),
                cx,
                move |s, w, cx| {
                    if s.shell.working {
                        return;
                    }
                    let v = active(s);
                    if v.by_tgi != (mode == 1) {
                        v.by_tgi = mode == 1;
                        v.set_matches(None, vec![]);
                        replace(&v.inputs.as_ref().unwrap().query, "", w, cx);
                        cx.notify()
                    }
                },
            ))
        }
        top = top.child(ctl(
            "variant-paths",
            l.t("游戏资源路径", "Game files"),
            self.paths,
            cx,
            |s, _, cx| {
                let v = active(s);
                v.paths = !v.paths;
                cx.notify()
            },
        ));
        let mut pane = stack().flex_1().gap_2().child(top);
        if self.paths {
            let mut paths = panel(p).p_2().gap_2().flex_none();
            for (i, label, input, kind) in [
                (0usize, "SimCityData", &f.directory, Browse::Data),
                (1, l.t("脚本包", "Scripts"), &f.scripts, Browse::Scripts),
            ] {
                paths = paths.child(
                    row()
                        .child(muted(p, label).w(px(92.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(input).disabled(busy)),
                        )
                        .child(ctl(
                            ("variant-path", i),
                            l.t("浏览…", "Browse…"),
                            false,
                            cx,
                            move |s, w, cx| s.pick_variant_path(kind, w, cx),
                        )),
                )
            }
            pane = pane.child(paths.child(muted(
                p,
                l.t(
                    "脚本包留空时自动选择最新版本。",
                    "Leave Scripts empty to select the latest version.",
                ),
            )))
        }
        let mut query = row()
            .flex_none()
            .child(muted(
                p,
                if self.by_tgi {
                    l.t("建筑、外观或模型 TGI", "Building, appearance or model TGI")
                } else {
                    l.t("筛选当前菜单", "Filter menu")
                },
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&f.query).disabled(busy)),
            );
        if self.by_tgi {
            query = query.child(ctl(
                "variant-find",
                l.t("解析建筑", "Resolve"),
                true,
                cx,
                |s, _, cx| {
                    let q = val(&active(s).inputs.as_ref().unwrap().query, cx);
                    s.variant_lookup(&q, cx)
                },
            ))
        }
        pane = pane.child(query);
        let mut body = div().flex().gap_2().flex_1().min_h_0();
        if !self.by_tgi {
            body = body.child(self.menu_browser(&val(&f.query, cx), p, cx))
        }
        let mut right = panel(p)
            .gap_2()
            .child(heading(l.t("开发外观", "Appearance")));
        if !self.by_tgi {
            right = right.w(px(290.)).flex_none()
        } else {
            right = right.flex_1()
        }
        let mut choices = scroll("variant-choices");
        if self.matches.is_empty() {
            choices = choices.child(muted(
                p,
                if self.by_tgi {
                    l.t(
                        "使用冒号分隔十六进制类型、组和实例编号。",
                        "Separate the hexadecimal type, group and instance with colons.",
                    )
                } else {
                    l.t(
                        "选择建筑以查看外观。",
                        "Select a building to inspect its appearances.",
                    )
                },
            ))
        }
        for (i, row) in self.matches.iter().enumerate() {
            let hint = if row.matched {
                l.t("匹配", "Match")
            } else if row.primary {
                l.t("默认", "Default")
            } else {
                ""
            };
            choices = choices.child(
                item(
                    ("variant-choice", i),
                    self.selected == Some(i),
                    cx,
                    move |s, _, cx| {
                        if !s.shell.working {
                            active(s).selected = Some(i);
                            cx.notify()
                        }
                    },
                )
                .h(px(68.))
                .child(
                    stack()
                        .flex_1()
                        .child(div().truncate().child(format!("{}  {hint}", row.name)))
                        .child(muted(p, format!("Unit  {}", row.unit)))
                        .child(muted(p, format!("Lot    {}", row.lot))),
                ),
            )
        }
        right = right.child(choices);
        if self.selected.is_some() {
            right = right.child(ctl(
                "variant-register",
                l.t("开始开发", "Start editing"),
                true,
                cx,
                |s, w, cx| s.confirm_variant(false, w, cx),
            ))
        }
        pane.child(body.child(right))
    }
    fn menu_browser(&self, query: &str, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let Some(group) = catalogue().groups.get(self.category) else {
            return panel(p).child(l.t("无法读取原版菜单。", "The game menu could not be loaded."));
        };
        let mut categories = scroll("variant-categories");
        for group in &catalogue().groups {
            let i = group.index;
            if i == 0 || i == catalogue::DEVELOPMENT {
                categories = categories.child(
                    muted(
                        p,
                        if i == 0 {
                            l.t("城市", "City")
                        } else {
                            l.t("城市发展", "Development")
                        },
                    )
                    .py_1()
                    .px_2(),
                )
            }
            if group.entries.is_empty() {
                continue;
            }
            categories = categories.child(
                item(
                    ("variant-category", i),
                    self.category == i,
                    cx,
                    move |s, _, cx| {
                        if s.shell.working {
                            return;
                        }
                        let v = active(s);
                        v.category = i;
                        v.sub = None;
                        v.set_matches(None, vec![]);
                        cx.notify()
                    },
                )
                .child(div().flex_1().truncate().child(l.t(group.zh, group.en)))
                .child(muted(p, group.entries.len().to_string())),
            )
        }
        let mut menu = panel(p).p_2().gap_1().flex_1();
        if !group.tabs.is_empty() {
            let mut subtabs = row().flex_wrap().flex_none();
            for (idx, label) in std::iter::once(l.t("全部", "All"))
                .chain(group.tabs.iter().map(String::as_str))
                .enumerate()
            {
                let sub = idx.checked_sub(1);
                subtabs = subtabs.child(ctl(
                    ("variant-sub", idx),
                    label.to_owned(),
                    self.sub == sub,
                    cx,
                    move |s, _, cx| {
                        if !s.shell.working {
                            let v = active(s);
                            v.sub = sub;
                            v.set_matches(None, vec![]);
                            cx.notify()
                        }
                    },
                ))
            }
            menu = menu.child(subtabs)
        }
        let query = query.trim().to_lowercase();
        let mut listing = scroll("variant-menu-list");
        let mut count = 0;
        for (i, entry) in group.entries.iter().enumerate() {
            if self.sub.is_some() && self.sub != entry.sub {
                continue;
            }
            if !query.is_empty()
                && ![
                    &entry.id,
                    &entry.label,
                    &entry.desc,
                    entry.parent.as_ref().unwrap_or(&entry.label),
                ]
                .iter()
                .any(|s| s.to_lowercase().contains(&query))
                && !entry.variants.iter().any(|v| {
                    v.unit.to_lowercase().contains(&query) || v.lot.to_lowercase().contains(&query)
                })
            {
                continue;
            }
            count += 1;
            let label = if let Some(parent) = &entry.parent {
                format!("{}  ›  {}", parent, entry.label)
            } else {
                entry.label.clone()
            };
            listing = listing.child(
                item(
                    ("variant-entry", i),
                    self.menu.as_ref() == Some(&entry.id),
                    cx,
                    move |s, _, cx| s.variant_select(&entry.id, cx),
                )
                .child(div().flex_1().truncate().child(label))
                .child(muted(p, entry.id.clone())),
            )
        }
        if count == 0 {
            listing = listing.child(muted(
                p,
                l.t("没有匹配的可编辑建筑。", "No matching buildings."),
            ))
        }
        div()
            .flex()
            .gap_2()
            .flex_1()
            .min_w_0()
            .child(panel(p).p_2().w(px(146.)).flex_none().child(categories))
            .child(menu.child(listing))
    }
}

fn preview(pic: &Picture, p: Palette, w: f32, h: f32) -> Div {
    let tile = row()
        .flex_none()
        .bg(rgb(p.bg))
        .w(px(w))
        .h(px(h))
        .justify_center()
        .rounded(px(4.))
        .overflow_hidden();
    if let Some(pic) = pic {
        tile.child(img(pic.clone()).size_full().object_fit(ObjectFit::Contain))
    } else {
        tile.child(muted(p, "—"))
    }
}
impl Variant {
    fn menu_view(&self, f: &Inputs, busy: bool, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let source = &self.saved.manifest["vanillaVariant"];
        let entry = entry_for(text(&source["unit"]));
        let mut original = panel(p)
            .flex_none()
            .child(heading(l.t("原版菜单信息", "Original menu")));
        if let Some(entry) = entry {
            original = original
                .child(heading(entry.label.clone()))
                .child(muted(p, entry.desc.clone()))
                .child(ctl(
                    "variant-original-text",
                    l.t("使用原版名称和介绍", "Use original title and description"),
                    false,
                    cx,
                    move |s, w, cx| {
                        if s.shell.working {
                            return;
                        }
                        let f = active(s).inputs.as_ref().unwrap();
                        replace(&f.title, &entry.label, w, cx);
                        replace(&f.description, &entry.desc, w, cx)
                    },
                ))
        } else {
            original = original.child(muted(
                p,
                l.t(
                    "未找到对应的原版菜单条目。",
                    "No corresponding game menu item.",
                ),
            ))
        }
        let mut main = panel(p)
            .flex_none()
            .child(heading(l.t("变体", "Variant")))
            .child(muted(p, l.t("菜单名称", "Menu title")))
            .child(Input::new(&f.title).disabled(busy))
            .child(muted(p, l.t("介绍", "Description")))
            .child(Input::new(&f.description).h(px(96.)).disabled(busy));
        for (index, key) in ART_KEYS.iter().enumerate() {
            let (label, format, width) = if index == 0 {
                (l.t("图标", "Icon"), "PNG", 64.)
            } else {
                (l.t("背景图", "Marquee"), "JPEG / PNG", 122.)
            };
            let original_pic = &self.saved.originals[index];
            original = original.child(row().child(preview(original_pic, p, width, 64.)).child(
                muted(
                    p,
                    if original_pic.is_some() {
                        label
                    } else {
                        l.t("原版图片暂不可用。", "Original artwork unavailable.")
                    },
                ),
            ));
            let custom = &self.saved.overrides[index];
            let path = text(&source[*key]);
            let mut controls = row().flex_wrap().child(ctl(
                ("variant-img", index),
                format!("{label}…"),
                false,
                cx,
                move |s, w, cx| s.pick_variant_path(Browse::Art(index), w, cx),
            ));
            if !path.is_empty() {
                controls = controls.child(ctl(
                    ("variant-clear", index),
                    l.t("恢复原版", "Reset"),
                    false,
                    cx,
                    move |s, _, cx| {
                        if s.shell.working {
                            return;
                        }
                        let v = active(s);
                        if let Some(variant) = v.saved.manifest["vanillaVariant"].as_object_mut() {
                            variant.remove(ART_KEYS[index]);
                        }
                        v.saved.overrides[index] = None;
                        v.modified = true;
                        cx.notify()
                    },
                ))
            }
            main = main.child(
                row()
                    .when(!busy, |d| d.image_drop(
                        if index == 0 { ImageSlot::Png } else { ImageSlot::PngJpeg },
                        cx, move |s, files, w, cx| s.variant_files(Browse::Art(index), Some(files), w, cx),
                    ))
                    .child(preview(
                        if path.is_empty() {
                            original_pic
                        } else {
                            custom
                        },
                        p,
                        width,
                        64.,
                    ))
                    .child(
                        stack().flex_1().min_w_0().gap_1().child(controls).child(
                            if path.is_empty() {
                                muted(p, format.to_owned()).truncate()
                            } else {
                                row().child(path_text(p, ("variant-art-path", index), path)
                                    .text_color(rgb(p.muted)))
                            },
                        ),
                    ),
            )
        }
        original = original
            .child(muted(p, format!("Lot   {}", text(&source["lot"]))))
            .child(row().child(
                path_text(p, "variant-original-package", text(&source["packagePath"]))
                    .text_color(rgb(p.muted)),
            ));
        div()
            .flex()
            .gap_2()
            .flex_1()
            .min_h_0()
            .child(scroll("variant-properties").child(main))
            .child(scroll("variant-original").child(original))
    }
    fn dependencies_view(&self, p: Palette, cx: &Context<Studio>) -> Div {
        const PAGE: usize = 48;
        let l = p.language;
        let rows = array(&self.saved.manifest["dependencies"]["vanillaVariant"]["resources"]);
        let unresolved = rows.iter().filter(|v| v["mode"] == "unresolved").count();
        let pages = rows.len().div_ceil(PAGE).max(1);
        let page = self.dependencies_page.min(pages - 1);
        let mut top = row()
            .flex_none()
            .child(heading(format!(
                "{}  {}",
                l.t("已登记引用", "References"),
                rows.len()
            )))
            .child(muted(
                p,
                format!("{}  {unresolved}", l.t("未解析", "Unresolved")),
            ))
            .child(div().flex_1());
        if page > 0 {
            top = top.child(ctl(
                "variant-prev",
                l.t("上一页", "Previous"),
                false,
                cx,
                move |s, _, cx| {
                    active(s).dependencies_page = page - 1;
                    cx.notify()
                },
            ))
        }
        top = top.child(muted(p, format!("{} / {pages}", page + 1)));
        if page + 1 < pages {
            top = top.child(ctl(
                "variant-next",
                l.t("下一页", "Next"),
                false,
                cx,
                move |s, _, cx| {
                    active(s).dependencies_page = page + 1;
                    cx.notify()
                },
            ))
        }
        let mut list = scroll("variant-deps-list");
        for edge in rows.iter().skip(page * PAGE).take(PAGE) {
            let mode = text(&edge["mode"]);
            let label = match mode {
                "unresolved" => l.t("未解析", "Unresolved"),
                "variant" => l.t("变体", "Variant"),
                "runtimeKey" => l.t("运行时", "Runtime"),
                "source" | "vanilla" => l.t("原版", "Stock"),
                _ => mode,
            };
            let target = edge["to"].as_str().unwrap_or(text(&edge["key"]));
            list = list.child(
                row()
                    .h(px(27.))
                    .flex_none()
                    .text_size(px(12.))
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(text(&edge["from"]).to_owned()),
                    )
                    .child(
                        muted(p, format!("{} [{}]", text(&edge["field"]), edge["row"])).w(px(126.)),
                    )
                    .child(div().flex_1().truncate().child(target.to_owned()))
                    .child(
                        muted(p, label.to_owned())
                            .w(px(100.))
                            .when(mode == "unresolved", |d| d.text_color(rgb(p.danger))),
                    ),
            )
        }
        panel(p)
            .flex_1()
            .child(top)
            .child(
                row()
                    .child(muted(p, l.t("来源", "Source")).flex_1())
                    .child(muted(p, l.t("字段", "Field")).w(px(126.)))
                    .child(muted(p, l.t("引用资源", "Target")).flex_1())
                    .child(muted(p, l.t("类型", "Mode")).w(px(100.))),
            )
            .child(list)
    }
}
fn number(value: &Value) -> String {
    value.as_f64().map(|n| n.to_string()).unwrap_or_default()
}
fn owner_name(id: &str, l: Locale) -> &'static str {
    match id {
        "D552C1F3" => l.t("小型横轴风机", "Small horizontal wind turbine"),
        "2C75D49B" => l.t("大型横轴风机", "Large horizontal wind turbine"),
        "67B022FF" => l.t("垂直风机", "Vertical wind turbine"),
        "2EFE7959" => l.t("高污染燃煤发电机", "Dirty coal generator"),
        "84AD36A0" => l.t("燃煤发电机", "Coal generator"),
        "9AC06C93" => l.t("清洁煤发电机", "Clean coal generator"),
        "3A2900B1" => l.t("传统石油发电机", "Traditional oil generator"),
        "A2EE7C8C" => l.t("燃气发电机", "Gas turbine"),
        "3B1072ED" => l.t("化石燃料发电机", "Fossil fuel generator"),
        "A230F2DC" => l.t("固定太阳能面板", "Fixed solar array"),
        "03004230" => l.t("集中型太阳能面板", "Concentrated solar array"),
        "51201103" => l.t("一代热能反应炉", "First-generation thermal reactor"),
        "F272F26C" => l.t("二代热能反应炉", "Second-generation thermal reactor"),
        "EBC3621B" => l.t("快中子反应炉", "Fast neutron reactor"),
        _ => l.t("发电模块", "Power module"),
    }
}
fn label(name: &str, l: Locale) -> &str {
    match name {
        "powerInterval" => l.t("用电周期（模拟 tick）", "Power interval (ticks)"),
        "waterInterval" => l.t("用水周期（模拟 tick）", "Water interval (ticks)"),
        "electricity" => l.t("发电量", "Electricity output"),
        "windElectricity" => l.t("风机发电量", "Wind output"),
        "coalStorage" => l.t("煤炭仓容", "Coal storage"),
        "oilStorage" => l.t("原油仓容", "Oil storage"),
        "fuel" => l.t("单次燃料消耗", "Fuel per cycle"),
        "airPollution" => l.t("空气污染排放参数", "Air pollution"),
        "groundPollution" => l.t("地面污染排放参数", "Ground pollution"),
        _ => numeric_labels::numeric_label(name, l).unwrap_or(name),
    }
}
impl Variant {
    fn fields_view(&self, busy: bool, p: Palette, cx: &Context<Studio>) -> Div {
        let source = &self.saved.manifest["vanillaVariant"];
        let l = p.language;
        let mut listing = scroll("variant-field-list");
        let mut index = 0;
        let base = std::iter::once((None, &source["fields"]));
        let owners = source["powerProduction"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, data)| (Some(name), data));
        for (owner, fields) in base.chain(owners) {
            let Some(fields) = fields.as_object() else {
                continue;
            };
            let power = owner.is_some();
            let group = match owner.map(String::as_str) {
                None => l.t("建筑属性", "Building properties").to_owned(),
                Some("plant") => l.t("电厂本体", "Power plant").to_owned(),
                Some(name) => format!("{}  {name}", owner_name(name, l)),
            };
            if !fields.is_empty() {
                listing = listing.child(heading(group).py_2())
            }
            for (name, data) in fields {
                if name == "minimumWorkers" {
                    continue;
                }
                let Some(original) = data["original"].as_f64() else {
                    continue;
                };
                let path = if let Some(owner) = owner {
                    format!("/vanillaVariant/powerProduction/{owner}/{name}")
                } else {
                    format!("/vanillaVariant/fields/{name}")
                };
                let selected = self.edit.as_ref().is_some_and(|e| e.path == path);
                let title = label(name, l).to_owned();
                let name = name.clone();
                let initial = number(&data["value"]);
                let value = if selected {
                    val(&self.edit.as_ref().unwrap().input, cx)
                } else {
                    initial.clone()
                };
                let changed = value != original.to_string();
                listing = listing.child(
                    item(
                        ("variant-field", index as usize),
                        selected,
                        cx,
                        move |s, w, cx| {
                            if s.shell.working {
                                return;
                            }
                            let v = active(s);
                            if let Err(e) = v.flush(cx, l) {
                                s.failed = Some(e);
                                cx.notify();
                                return;
                            }
                            let input = field(w, cx, initial.clone());
                            watch(&input, cx);
                            input.update(cx, |i, cx| i.focus(w, cx));
                            v.edit = Some(Edit {
                                path: path.clone(),
                                name: name.clone(),
                                initial: initial.clone(),
                                input,
                                original,
                                power,
                            });
                            s.failed = None;
                            cx.notify()
                        },
                    )
                    .child(div().flex_1().truncate().child(title))
                    .child(
                        muted(p, original.to_string())
                            .w(px(78.))
                            .text_right()
                            .truncate(),
                    )
                    .child(
                        div()
                            .w(px(84.))
                            .text_right()
                            .truncate()
                            .when(changed, |d| d.text_color(rgb(p.brand)))
                            .child(value),
                    ),
                );
                index += 1
            }
        }
        if index == 0 {
            listing = listing.child(muted(
                p,
                l.t(
                    "此建筑没有已识别的可编辑属性。",
                    "No editable properties were found.",
                ),
            ))
        }
        let mut editor = panel(p).w(px(264.)).flex_none();
        if let Some(edit) = &self.edit {
            let data = self.saved.manifest.pointer(&edit.path).unwrap();
            editor = editor
                .child(heading(label(&edit.name, l).to_owned()))
                .child(muted(
                    p,
                    format!(
                        "{}  ·  {} {}",
                        text(&data["hash"]),
                        l.t("原值", "Original"),
                        edit.original
                    ),
                ))
                .child(Input::new(&edit.input).disabled(busy))
                .child(
                    row()
                        .child(ctl(
                            "variant-apply",
                            l.t("应用", "Apply"),
                            true,
                            cx,
                            |s, _, cx| {
                                if s.shell.working {
                                    return;
                                }
                                let l = s.language;
                                s.failed = active(s).flush(cx, l).err();
                                cx.notify()
                            },
                        ))
                        .child(ctl(
                            "variant-reset",
                            l.t("还原原值", "Reset"),
                            false,
                            cx,
                            |s, w, cx| {
                                if s.shell.working {
                                    return;
                                }
                                if let Some(e) = &active(s).edit {
                                    replace(&e.input, &e.original.to_string(), w, cx)
                                }
                            },
                        )),
                );
            if data["consumerBound"] == false {
                editor = editor.child(muted(
                    p,
                    l.t(
                        "未找到库存绑定，实际消耗需单独验证。",
                        "No inventory binding found. Verify consumption separately.",
                    ),
                ))
            }
            if edit.name == "windElectricity" {
                editor = editor.child(muted(
                    p,
                    l.t(
                        "发电量须为 4 的正整数倍。",
                        "Output must be a positive multiple of 4.",
                    ),
                ))
            }
        } else {
            editor = editor.child(muted(
                p,
                l.t(
                    "选择属性后可编辑数值。保存后写入 package.json。",
                    "Select a property to edit. Save to update package.json.",
                ),
            ))
        }
        div()
            .flex()
            .gap_2()
            .flex_1()
            .min_h_0()
            .child(
                panel(p)
                    .flex_1()
                    .child(
                        row()
                            .px_2()
                            .child(muted(p, l.t("属性", "Property")).flex_1())
                            .child(muted(p, l.t("原值", "Original")).w(px(78.)).text_right())
                            .child(muted(p, l.t("当前值", "Value")).w(px(84.)).text_right()),
                    )
                    .child(listing),
            )
            .child(editor)
    }
}
