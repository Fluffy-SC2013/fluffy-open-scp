//! Read-only project tree, README and project summary.
use super::*;
impl Studio {
    pub(super) fn reveal_project_file(&mut self, path: Option<String>, cx: &mut Context<Self>) {
        let Some(pr) = &self.shell.project.selected else {
            return;
        };
        let request = CodeExplorerRequest {
            project: pr.rel_path.clone(),
            relative_path: path,
        };
        self.service(
            cx,
            move |a| a.block_on(code_open_in_explorer(&a.state, request)),
            |_, _, _| {},
        )
    }
    pub(super) fn project_readme(
        &self,
        tree: Div,
        p: Palette,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let pr = &self.shell.project;
        let l = p.language;
        let Some(project) = &pr.selected else {
            return stack();
        };
        let edit = project.clone();
        let mut about = stack()
            .id("project-about")
            .overflow_y_scroll()
            .gap_3()
            .w(relative(0.28))
            .flex_none()
            .min_w(px(180.))
            .max_w(px(295.));
        let summary = pr.source.as_ref();
        let desc = summary
            .map(|v| v.description.as_str())
            .filter(|v| !v.trim().is_empty())
            .or(project.description.as_deref())
            .unwrap_or_else(|| l.t("暂无项目描述", "No project description"));
        let group = self
            .shell
            .desk
            .groups
            .iter()
            .find(|g| Some(g.id) == project.group_id)
            .map(|g| g.name.to_owned())
            .unwrap_or_else(|| l.t("未分组", "Ungrouped").into());
        about = about.child(
            stack()
                .gap_2()
                .flex_none()
                .p_3()
                .child(
                    row()
                        .child(heading(l.t("介绍", "About")).flex_1())
                        .child(ctl(
                            "edit-about",
                            l.t("编辑", "Edit"),
                            false,
                            cx,
                            move |s, w, cx| {
                                s.navigate(Page::Projects, cx);
                                s.start_project_form(Some(edit.clone()), w, cx)
                            },
                        )),
                )
                .child(desc.to_owned())
                .child(muted(p, group)),
        );
        if let Some(v) = summary {
            let author = if v.author.is_empty() {
                l.t("未填写", "Not specified")
            } else {
                &v.author
            };
            about = about.child(
                stack()
                    .gap_2()
                    .flex_none()
                    .p_3()
                    .child(heading(l.t("作者", "Author")))
                    .child(author.to_owned())
                    .child(muted(p, v.version.clone())),
            );
            let mut releases = stack().gap_2().flex_none().p_3().child(heading(format!(
                "{}  {}",
                l.t("Releases", "Releases"),
                v.releases.len()
            )));
            for (i, r) in v.releases.iter().enumerate() {
                let path = r.relative_path.clone();
                releases = releases
                    .child(
                        item(("project-release", i), false, cx, move |s, _, cx| {
                            s.reveal_project_file(Some(path.clone()), cx)
                        })
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_color(rgb(p.brand))
                                .child(r.name.clone()),
                        ),
                    )
                    .child(muted(p, format!("{}  ·  {} B", r.format, r.size)));
                if let Some(runtime) = &r.panel_runtime {
                    let path = runtime.relative_path.clone();
                    releases = releases.child(
                        item(("release-runtime", i), false, cx, move |s, _, cx| {
                            s.reveal_project_file(Some(path.clone()), cx)
                        })
                        .child(muted(p, runtime.name.clone()).truncate()),
                    );
                }
            }
            about = about.child(releases);
            if v.total_source_bytes > 0 {
                let mut types = stack()
                    .gap_2()
                    .flex_none()
                    .p_3()
                    .gap_2()
                    .child(heading(l.t("语言", "Languages")));
                let colors = [
                    p.brand, p.primary, 0x6d96cb, 0x3dd68c, 0xf0b429, 0xa78bfa, p.muted,
                ];
                let radius = chart_bar_radius(8.);
                let mut strip = row().gap_0().h(px(8.)).rounded(radius).overflow_hidden();
                let mut entries: Vec<_> = v
                    .languages
                    .iter()
                    .take(5)
                    .map(|e| (e.extension.as_str(), e.bytes))
                    .collect();
                if v.languages.len() > 5 {
                    entries.push(("other", v.languages[5..].iter().map(|e| e.bytes).sum()))
                }
                let last = entries.len().checked_sub(1);
                for (i, (ext, bytes)) in entries.into_iter().enumerate() {
                    let hash = ext
                        .encode_utf16()
                        .fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(u32::from(c)));
                    let ratio = bytes as f32 / v.total_source_bytes as f32;
                    let color = if ext == "other" {
                        p.muted
                    } else {
                        colors[(hash as usize + i) % colors.len()]
                    };
                    let name = if matches!(ext, "other" | "(none)") {
                        l.t("其他", "Other")
                    } else {
                        ext
                    };
                    let percent = if ratio <= 0. {
                        "0%".to_owned()
                    } else if ratio < 0.01 {
                        "<1%".to_owned()
                    } else {
                        format!("{:.1}%", ratio * 100.)
                    };
                    strip = strip.child(
                        div()
                            .h_full()
                            .w(relative(ratio))
                            .bg(rgb(color))
                            .when(i == 0, |d| d.rounded_l(radius))
                            .when(Some(i) == last, |d| d.rounded_r(radius)),
                    );
                    types = types.child(
                        row()
                            .child(div().size(px(9.)).rounded_full().bg(rgb(color)))
                            .child(div().flex_1().truncate().child(name.to_owned()))
                            .child(muted(p, percent)),
                    );
                }
                about = about.child(types.child(strip).when(v.language_truncated, |d| {
                    d.child(muted(p, l.t("只统计了部分文件", "Partial file statistics")))
                }));
            }
        }
        about = about.child(
            row()
                .gap_2()
                .flex_wrap()
                .child(
                    ctl(
                        "remove-project",
                        l.t("删除项目", "Delete project"),
                        false,
                        cx,
                        |s, w, cx| s.remove_selected_project(w, cx),
                    )
                    .text_color(rgb(p.danger)),
                ),
        );
        let mut docs = panel(p).flex_1().p_0().rounded(px(4.)).child(
            row()
                .debug_selector(|| "readme-header".into())
                .w_full()
                .px_3()
                .h(px(38.))
                .flex_none()
                .border_b_1()
                .border_color(rgb(p.line))
                .child(Icon::default().path("lucide/BookOpen.svg").size(px(14.)))
                .child(heading("README")),
        );
        if let Some(text) = &pr.readme {
            docs = docs.child(preview::render(
                p,
                &format!("{}/README.md", project.rel_path),
                text.clone().into(),
                w,
                cx,
            ));
        } else {
            let path = project.rel_path.clone();
            let text = format!("# {}\n\n", project.name);
            let empty = stack()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_3()
                .child(
                    muted(
                        p,
                        l.t("项目还没有说明文档。", "This project has no README."),
                    )
                    .text_center()
                    .debug_selector(|| "readme-hint".into()),
                )
                .child(
                    ctl(
                        "add-readme",
                        l.t("添加 README", "Add README"),
                        true,
                        cx,
                        move |s, w, cx| {
                            let (project, content) = (path.clone(), text.clone());
                            s.guard(w, cx, move |s, _, cx| {
                                s.shell.desk.pending = Some(Draft {
                                    file: File::Readme(project),
                                    text: content,
                                    path: "README.md".into(),
                                    revision: String::new(),
                                });
                                cx.notify()
                            })
                        },
                    )
                    .debug_selector(|| "add-readme".into()),
                );
            docs = docs
                .debug_selector(|| "readme-empty-card".into())
                .gap_0()
                .min_h(px(112.))
                .child(empty);
        }
        div()
            .flex()
            .flex_1()
            .gap_3()
            .min_w_0()
            .min_h_0()
            .child(
                stack()
                    .id("project-code-column")
                    .flex_1()
                    .gap_4()
                    .when(pr.readme.is_none(), |d| d.overflow_y_scroll())
                    .child(tree.flex_none())
                    .child(docs),
            )
            .child(about)
    }
}
