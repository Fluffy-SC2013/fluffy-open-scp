//! Native equivalent of studio/index.vue. Group selection in a form must
//! never change the list filter, and activity data remains in UTC buckets.
use super::*;
use chrono::{Datelike, Utc};
#[path = "project_dashboard.rs"]
mod dashboard;
#[path = "project_forms.rs"]
mod forms;

const PER_PAGE: usize = 10;
#[derive(Clone, Copy, PartialEq, Default)]
enum Filter {
    #[default]
    All,
    Ungrouped,
    Group(i64),
}
impl Filter {
    fn accepts(self, id: Option<i64>) -> bool {
        match self {
            Self::All => true,
            Self::Ungrouped => id.is_none(),
            Self::Group(n) => id == Some(n),
        }
    }
}
#[derive(Default)]
pub(super) struct Catalog {
    filter: Filter,
    page: usize,
    stats: Option<ModProjectStatsResponse>,
    root: Option<String>,
    legacy: Option<LegacySyncStatus>,
    year: Option<i32>,
    day: Option<i64>,
    groups: bool,
    rename: Option<i64>,
    picker: Option<forms::Picker>,
    picker_index: usize,
    picker_scroll: ScrollHandle,
    form_locale: Option<bool>,
    installed: Option<usize>,
    pub(super) jobs: Vec<BuildJob>,
    pub(super) detail: Option<String>,
    pub(super) stage: Option<String>,
    generation: u64,
    build_target: Option<i64>,
    show_targets: bool,
    synced: Option<u64>,
}
fn stamp(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .filter(|_| ms > 0)
        .map(|v| {
            v.with_timezone(&chrono::Local)
                .format("%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "—".into())
}
pub(super) fn status<'a>(k: &'a str, l: Locale) -> &'a str {
    match k {
        "active" => l.t("开发中", "Active"),
        "released" => l.t("已发布", "Released"),
        "archived" => l.t("已归档", "Archived"),
        _ => k,
    }
}
fn pages(count: usize) -> usize {
    count.div_ceil(PER_PAGE).max(1)
}
pub(super) fn badge(text: String, color: u32) -> Div {
    div()
        .text_size(px(12.))
        .rounded(px(4.))
        .px_2()
        .py(px(1.))
        .text_color(rgb(color))
        .bg(Hsla::from(rgb(color)).opacity(0.10))
        .child(text)
}
impl Studio {
    pub(in crate::ui::shell) fn refresh_projects(&mut self, cx: &mut Context<Self>) {
        self.service(
            cx,
            |a| {
                let installed = Self::inventory_data(a);
                a.block_on(async {
                    let state = &a.state;
                    let projects = mod_project_list(state).await?;
                    let groups = mod_group_list(state).await?;
                    let setup = serde_json::to_value(setup_status(state).await?)
                        .map_err(support::invalid)?;
                    let root = setup["modRoot"]["path"].as_str().map(str::to_string);
                    let legacy = studio_legacy_status(state).await.ok();
                    let stats = mod_project_stats(state).await;
                    Ok((projects, groups, root, legacy, stats, installed))
                })
            },
            |s, (projects, groups, root, legacy, stats, installed), cx| {
                let installed = match installed {
                    Ok(data) => {
                        let count = data.0.len();
                        s.apply_inventory(data);
                        Some(count)
                    }
                    Err(e) => {
                        s.failed = Some(error_text(e));
                        None
                    }
                };
                let state = &mut s.shell.project;
                let c = &mut state.catalog;
                if let Filter::Group(id) = c.filter
                    && !groups.iter().any(|g| g.id == id)
                {
                    c.filter = Filter::All
                }
                c.page = c.page.min(
                    pages(
                        projects
                            .iter()
                            .filter(|v| c.filter.accepts(v.group_id))
                            .count(),
                    ) - 1,
                );
                c.root = root;
                c.legacy = legacy;
                c.installed = installed;
                c.stats = match stats {
                    Ok(v) => Some(v),
                    Err(e) => {
                        s.failed = Some(error_text(e));
                        None
                    }
                };
                if !projects
                    .iter()
                    .any(|v| v.folder_exists && Some(v.id) == c.build_target)
                {
                    c.build_target = state
                        .selected
                        .as_ref()
                        .filter(|p| projects.iter().any(|q| q.id == p.id && q.folder_exists))
                        .or_else(|| projects.iter().find(|v| v.folder_exists))
                        .map(|v| v.id)
                }
                if let Some(selected) = &mut state.selected
                    && let Some(fresh) = projects.iter().find(|v| v.id == selected.id)
                {
                    *selected = fresh.clone()
                }
                s.shell.desk.projects = projects;
                s.shell.desk.groups = groups;
                if s.shell.page == Page::Projects {
                    s.load_catalog_history(cx)
                }
            },
        )
    }
    fn sync_projects(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.flow_guard(cx) || self.shell.working {
            return;
        }
        if self.changed() || self.shell.text_changed(cx) || self.shell.camera.changed(cx) {
            self.failed = Some(
                self.language
                    .t(
                        "请先保存项目、文本和视图修改。",
                        "Save project, text and viewport changes first.",
                    )
                    .into(),
            );
            cx.notify();
            return;
        }
        let l = self.language;
        let answer = w.prompt(
            PromptLevel::Warning,
            l.t(
                "将旧项目复制到内部目录并切换工作台？",
                "Copy legacy projects to the managed directory and switch the workbench?",
            ),
            self.shell.project.catalog.root.as_deref(),
            &[l.t("取消", "Cancel"), l.t("同步", "Sync")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, |s, cx| {
                    s.service(
                        cx,
                        |a| a.block_on(studio_sync_legacy(&a.state)),
                        |s, outcome, cx| {
                            s.shell.flow.clear(cx);
                            let generation = s.shell.project.generation + 1;
                            s.shell.project = Project {
                                generation,
                                ..Default::default()
                            };
                            s.shell.project.catalog.synced = Some(outcome.copied_count);
                            s.refresh(cx)
                        },
                    )
                });
            }
        })
        .detach()
    }
    fn project_toolbar(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let c = &self.shell.project.catalog;
        let mut bar = row()
            .flex_none()
            .flex_wrap()
            .gap_2()
            .child(Icon::new(IconName::FolderOpen).size(px(16.)))
            .child(muted(p, l.t("项目管理目录", "Mod project root")))
            .child(
                div().flex_1().min_w_0().truncate().child(
                    c.root
                        .clone()
                        .unwrap_or_else(|| l.t("未配置", "Not configured").into()),
                ),
            );
        if let Some(s) = c.legacy.as_ref().filter(|v| v.legacy_dir.is_some()) {
            let can = s.can_sync;
            let text = format!(
                "{}  ·  {}",
                l.t("同步旧目录", "Sync legacy projects"),
                s.pending_count
            );
            bar = bar.child(
                ctl("project-sync", text, false, cx, move |s, w, cx| {
                    if can {
                        s.sync_projects(w, cx)
                    }
                })
                .when(!can, |d| d.opacity(0.5)),
            )
        }
        if let Some(n) = c.synced {
            bar = bar.child(muted(p, format!("{}  {n}", l.t("已同步", "Copied"))))
        }
        let enabled = c.root.is_some();
        bar.child(ctl(
            "project-groups",
            l.t("管理分组", "Manage groups"),
            false,
            cx,
            |s, w, cx| {
                if s.shell.working {
                    return;
                }
                s.shell.group_input = field(w, cx, "");
                s.shell.project.catalog.groups = true;
                s.shell.project.catalog.rename = None;
                cx.notify()
            },
        ))
        .child(
            ctl(
                "create-project",
                l.t("新建项目", "New project"),
                true,
                cx,
                move |s, w, cx| {
                    if enabled {
                        s.start_project_form(None, w, cx)
                    }
                },
            )
            .debug_selector(|| "create-project".into())
            .child(Icon::new(IconName::Plus).size(px(14.)))
            .flex_row_reverse()
            .when(!enabled, |d| d.opacity(0.5)),
        )
    }
    fn project_rows(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let d = &self.shell.desk;
        let c = &self.shell.project.catalog;
        let none = l.t("未分组", "Ungrouped");
        let mut tabs = row()
            .id("project-filters")
            .overflow_x_scroll()
            .flex_none()
            .gap_1()
            .h(px(40.))
            .px_2();
        for (i, (filter, title)) in [(Filter::All, l.t("全部", "All")), (Filter::Ungrouped, none)]
            .into_iter()
            .chain(
                d.groups
                    .iter()
                    .map(|g| (Filter::Group(g.id), g.name.as_str())),
            )
            .enumerate()
        {
            let n = d
                .projects
                .iter()
                .filter(|v| filter.accepts(v.group_id))
                .count();
            let active = c.filter == filter;
            tabs = tabs.child(
                row()
                    .id(("project-filter", i))
                    .h_full()
                    .px_2()
                    .flex_none()
                    .cursor_pointer()
                    .when(active, |d| {
                        d.border_b_2()
                            .border_color(rgb(p.brand))
                            .text_color(rgb(p.brand))
                    })
                    .hover(move |d| d.bg(rgb(p.hover)))
                    .child(title.to_owned())
                    .child(muted(p, n.to_string()))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let c = &mut s.shell.project.catalog;
                        c.filter = filter;
                        c.page = 0;
                        cx.notify()
                    })),
            )
        }
        let rows: Vec<_> = d
            .projects
            .iter()
            .filter(|v| c.filter.accepts(v.group_id))
            .collect();
        let total = rows.len();
        let count = pages(total);
        let page = c.page.min(count - 1);
        let start = page * PER_PAGE;
        let mut table = stack()
            .flex_none()
            .rounded(px(6.))
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .child(tabs);
        if total == 0 {
            return table.child(
                muted(
                    p,
                    if self.shell.working {
                        l.t("正在加载项目…", "Loading projects…")
                    } else if d.projects.is_empty() {
                        l.t(
                            "点击右上角的新建项目，创建第一个项目。",
                            "Select New project to get started.",
                        )
                    } else {
                        l.t(
                            "此分组中还没有项目。",
                            "There are no projects in this group.",
                        )
                    },
                )
                .p_4(),
            );
        }
        table = table.child(
            row()
                .h(px(30.))
                .px_3()
                .flex_none()
                .bg(rgb(p.bg))
                .child(muted(p, l.t("项目", "Project")).flex_1())
                .child(muted(p, l.t("状态", "Status")).w(px(86.)))
                .child(muted(p, l.t("分组", "Group")).w(px(125.)))
                .child(muted(p, l.t("更新时间", "Updated")).w(px(108.)))
                .child(muted(p, l.t("操作", "Actions")).text_right().w(px(136.))),
        );
        for (i, v) in rows.into_iter().skip(start).take(PER_PAGE).enumerate() {
            let project = v.clone();
            let edit = v.clone();
            let group = d
                .groups
                .iter()
                .find(|g| Some(g.id) == v.group_id)
                .map(|g| g.name.clone())
                .unwrap_or_else(|| none.into());
            let color = match v.status.as_str() {
                "active" => p.brand,
                "released" => {
                    if p.dark {
                        0x4ed575
                    } else {
                        0x168142
                    }
                }
                _ => p.muted,
            };
            let mut title = stack().flex_1().child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(v.name.clone()),
            );
            if !v.folder_exists {
                title = title
                    .child(muted(p, l.t("文件夹缺失", "Missing folder")).text_color(rgb(p.danger)))
            } else if let Some(detail) = v.description.as_ref().filter(|s| !s.is_empty()) {
                title = title.child(muted(p, detail.clone()).truncate())
            }
            table = table.child(
                row()
                    .id(("project", i))
                    .h(px(49.))
                    .flex_none()
                    .px_3()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .hover(move |r| r.bg(rgb(p.hover)))
                    .when(
                        self.shell
                            .project
                            .selected
                            .as_ref()
                            .is_some_and(|a| a.id == v.id),
                        |r| r.bg(rgb(p.active)),
                    )
                    .child(title)
                    .child(
                        row()
                            .w(px(86.))
                            .child(badge(status(&v.status, l).into(), color)),
                    )
                    .child(muted(p, group).w(px(125.)).truncate())
                    .child(muted(p, stamp(v.updated_at)).w(px(108.)))
                    .child(
                        row()
                            .w(px(136.))
                            .justify_end()
                            .child(ctl(
                                ("project-edit", i),
                                l.t("编辑", "Edit"),
                                false,
                                cx,
                                move |s, w, cx| {
                                    cx.stop_propagation();
                                    s.start_project_form(Some(edit.clone()), w, cx)
                                },
                            ))
                            .child(
                                ctl(
                                    ("project-open", i),
                                    l.t("详情", "Details"),
                                    false,
                                    cx,
                                    move |s, w, cx| {
                                        let project = project.clone();

                                        s.guard(w, cx, move |s, _, cx| {
                                            s.choose_project(project, cx)
                                        })
                                    },
                                )
                                .child(Icon::new(IconName::ExternalLink).size(px(12.)))
                                .text_color(rgb(p.brand)),
                            ),
                    ),
            )
        }
        let summary = if l.0 {
            format!(
                "Page {} / {count}    ·    {}–{} of {total}",
                page + 1,
                start + 1,
                (start + PER_PAGE).min(total)
            )
        } else {
            format!(
                "第 {} / {count} 页    ·    第 {}–{} 项，共 {total} 项",
                page + 1,
                start + 1,
                (start + PER_PAGE).min(total)
            )
        };
        table.child(
            row()
                .flex_none()
                .px_3()
                .h(px(42.))
                .border_t_1()
                .border_color(rgb(p.line))
                .child(muted(p, summary).flex_1())
                .child(
                    ctl(
                        "project-prev",
                        l.t("上一页", "Previous"),
                        false,
                        cx,
                        move |s, _, cx| {
                            s.shell.project.catalog.page = page.saturating_sub(1);
                            cx.notify()
                        },
                    )
                    .when(page == 0, |d| d.opacity(0.5)),
                )
                .child(
                    ctl(
                        "project-next",
                        l.t("下一页", "Next"),
                        false,
                        cx,
                        move |s, _, cx| {
                            s.shell.project.catalog.page = (page + 1).min(count - 1);
                            cx.notify()
                        },
                    )
                    .when(page + 1 == count, |d| d.opacity(0.5)),
                ),
        )
    }
    fn load_catalog_history(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.shell.project.catalog;
        let Some(target) = self
            .shell
            .desk
            .projects
            .iter()
            .find(|v| Some(v.id) == c.build_target)
        else {
            c.jobs.clear();
            return;
        };
        let Some(root) = target.folder_path.clone() else {
            c.jobs.clear();
            return;
        };
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        c.generation += 1;
        let generation = c.generation;
        cx.spawn(async move |this, cx| {
            loop {
                let app = app.clone();
                let root = root.clone();
                let jobs = cx
                    .background_executor()
                    .spawn(async move { app.queue().list(&root) })
                    .await;
                let pending = jobs
                    .iter()
                    .any(|j| matches!(j.status, BuildJobStatus::Queued | BuildJobStatus::Running));
                let active = this
                    .update(cx, |s, cx| {
                        let c = &mut s.shell.project.catalog;
                        if c.generation != generation || s.shell.page != Page::Projects {
                            return false;
                        }
                        c.jobs = jobs;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !active || !pending {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(800))
                    .await;
            }
        })
        .detach()
    }
    pub(super) fn focus_catalog_build(
        &mut self,
        id: i64,
        jobs: Vec<BuildJob>,
        cx: &mut Context<Self>,
    ) {
        let c = &mut self.shell.project.catalog;
        c.build_target = Some(id);
        c.jobs = jobs;
        c.detail = None;
        c.stage = None;
        if self.shell.page == Page::Projects {
            self.load_catalog_history(cx)
        }
    }
    fn project_shortcuts(&self, p: Palette, cx: &Context<Self>) -> Div {
        let c = &self.shell.project.catalog;
        let projects = &self.shell.desk.projects;
        let l = p.language;
        let mut cards = stack().gap_3().flex_none();
        let mut library = row().child(heading(Page::Distribution.title(l)));
        if let Some(count) = c.installed {
            library = library.child(muted(p, format!("{} {count}", l.t("已安装", "Installed"))))
        }
        cards = cards.child(
            panel(p)
                .p_3()
                .child(library.child(div().flex_1()).child(ctl(
                    "project-mods",
                    l.t("安装与转换", "Install and convert"),
                    false,
                    cx,
                    |s, w, cx| s.go(Page::Distribution, w, cx),
                )))
                .child(self.project_mods(p, cx)),
        );
        let mut bar = row()
            .child(heading(l.t("构建与记录", "Builds and history")))
            .child(div().flex_1());
        let project = projects
            .iter()
            .find(|v| Some(v.id) == c.build_target && v.folder_exists);
        if let Some(v) = project {
            let build = v.clone();
            bar = bar.child(
                ctl(
                    "studio-build",
                    l.t("构建已保存的项目", "Build saved project"),
                    true,
                    cx,
                    move |s, _, cx| s.build_saved_project(build.clone(), true, cx),
                )
                .debug_selector(|| "studio-build".into()),
            );

            let target = v.clone();
            bar = bar
                .child(
                    ctl("actions-target", v.name.clone(), false, cx, |s, _, cx| {
                        let c = &mut s.shell.project.catalog;
                        c.show_targets = !c.show_targets;
                        cx.notify()
                    })
                    .child(Icon::new(IconName::ChevronDown).size(px(12.))),
                )
                .child(ctl(
                    "project-actions",
                    l.t("打开 Actions", "Open Actions"),
                    false,
                    cx,
                    move |s, w, cx| {
                        let target = target.clone();
                        s.guard(w, cx, move |s, _, cx| {
                            s.choose_project_page(target, Page::Actions, cx)
                        })
                    },
                ))
        } else {
            bar = bar.child(muted(p, l.t("没有可用的项目。", "No projects available.")))
        }
        let mut actions = panel(p).p_3().child(bar);
        if c.show_targets {
            let mut choices = stack()
                .gap_1()
                .id("project-actions-list")
                .overflow_y_scroll()
                .max_h(px(176.));
            for (i, v) in projects.iter().filter(|v| v.folder_exists).enumerate() {
                let id = v.id;
                choices = choices.child(
                    item(
                        ("build-target", i),
                        Some(id) == c.build_target,
                        cx,
                        move |s, _, cx| {
                            let c = &mut s.shell.project.catalog;
                            c.build_target = Some(id);
                            c.show_targets = false;
                            c.jobs.clear();
                            c.detail = None;
                            c.stage = None;
                            s.load_catalog_history(cx);
                            cx.notify()
                        },
                    )
                    .child(div().truncate().child(v.name.clone())),
                )
            }
            actions = actions.child(choices)
        }
        if let Some(project) = project {
            actions = actions.child(
                stack()
                    .h(px(296.))
                    .flex_none()
                    .child(self.job_history(project, true, p, cx)),
            );
        }
        cards.child(actions)
    }
    pub(in crate::ui::shell) fn projects_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let c = &self.shell.project.catalog;
        if c.groups {
            return self.manage_groups(p, cx);
        }
        let mut content = scroll("project-overview")
            .gap_3()
            .child(self.project_toolbar(p, cx));
        if let Some(stats) = &c.stats {
            content = content.child(dashboard::view(stats, c, p, cx))
        }
        stack().flex_1().child(
            content
                .child(self.project_rows(p, cx))
                .child(self.project_shortcuts(p, cx)),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::{Filter, pages};
    #[test]
    fn project_pagination_and_ungrouped_filter() {
        assert_eq!((pages(0), pages(10), pages(11), pages(100)), (1, 1, 2, 10));
        assert!(Filter::All.accepts(None));
        assert!(Filter::Ungrouped.accepts(None));
        assert!(!Filter::Ungrouped.accepts(Some(9)));
        assert!(Filter::Group(9).accepts(Some(9)));
    }
}
