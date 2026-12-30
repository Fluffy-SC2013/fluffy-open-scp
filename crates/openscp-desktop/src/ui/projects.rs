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
    calendar_cell_size: Option<u8>,
    groups: bool,
    rename: Option<(i64, Entity<InputState>)>,
    picker: Option<forms::Picker>,
    picker_index: usize,
    picker_scroll: ScrollHandle,
    form_locale: Option<bool>,
    installed: Option<usize>,
    pub(super) jobs: Vec<BuildJob>,
    pub(super) actions: actions::Panel,
    generation: u64,
    build_target: Option<i64>,
    pub(super) build_kind: String,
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
        let root = c
            .root
            .clone()
            .unwrap_or_else(|| l.t("未配置", "Not configured").into());
        let mut bar = row()
            .flex_none()
            .px_3()
            .py_2()
            .gap_2()
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(5.))
            .bg(rgb(p.surface))
            .child(Icon::default().path("lucide/FolderOpen.svg").size(px(15.)))
            .child(muted(p, l.t("项目管理目录", "Mod project root")).flex_none())
            .child(
                div()
                    .id("studio-root")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .when(c.root.is_none(), |v| v.text_color(rgb(p.danger)))
                    .child(root.clone())
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(root.clone()).build(w, cx)
                    }),
            );
        if let Some(s) = c
            .legacy
            .as_ref()
            .filter(|v| v.legacy_dir.as_ref().is_some_and(|s| !s.is_empty()))
        {
            let can = s.can_sync;
            let n = s.pending_count;
            let text = if l.0 {
                format!("Sync {n} legacy items")
            } else {
                format!("同步 {n} 项历史数据")
            };
            bar = bar.child(
                ctl("project-sync", text, false, cx, move |s, w, cx| {
                    if can {
                        s.sync_projects(w, cx)
                    }
                })
                .h(px(36.))
                .px_3()
                .flex_row_reverse()
                .child(Icon::default().path("lucide/FolderSync.svg").size(px(13.)))
                .when(!can, |d| d.opacity(0.55)),
            )
        }
        if let Some(n) = c.synced {
            bar = bar.child(muted(p, format!("{}  {n}", l.t("已同步", "Copied"))))
        }
        let enabled = c.root.is_some();
        bar.child(
            ctl(
                "project-groups",
                l.t("分组管理", "Manage groups"),
                false,
                cx,
                |s, w, cx| {
                    if s.shell.working {
                        return;
                    }
                    s.shell.group_input = cx.new(|cx| {
                        InputState::new(w, cx).placeholder(
                            s.language
                                .t("分组名称，例如：交通", "Group name, e.g. Transit"),
                        )
                    });
                    cx.subscribe(
                        &s.shell.group_input,
                        |_, _, event: &gpui_component::input::InputEvent, cx| {
                            if matches!(event, gpui_component::input::InputEvent::Change) {
                                cx.notify()
                            }
                        },
                    )
                    .detach();
                    s.shell.project.catalog.groups = true;
                    s.shell.project.catalog.rename = None;
                    cx.notify()
                },
            )
            .h(px(36.))
            .px_3()
            .flex_row_reverse()
            .child(Icon::default().path("lucide/Tag.svg").size(px(13.)))
            .debug_selector(|| "project-groups".into()),
        )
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
            .h(px(36.))
            .px_3()
            .child(Icon::new(IconName::Plus).size(px(13.)))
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
            .pt_2()
            .px_3()
            .border_b_1()
            .border_color(rgb(p.line))
            .text_size(px(12.));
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
                    .text_color(rgb(p.muted))
                    .when(active, |d| {
                        d.border_b_2()
                            .border_color(rgb(p.primary))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(p.ink))
                    })
                    .hover(move |d| d.bg(rgb(p.hover)))
                    .child(title.to_owned())
                    .child(
                        div()
                            .rounded_full()
                            .bg(rgb(p.hover))
                            .px(px(7.))
                            .text_size(px(11.))
                            .child(n.to_string()),
                    )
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
                .gap_3()
                .font_weight(FontWeight::SEMIBOLD)
                .child(muted(p, l.t("项目", "Project")).flex_1())
                .child(muted(p, l.t("状态", "Status")).w(px(92.)))
                .child(muted(p, l.t("分组", "Group")).w(relative(0.20)))
                .child(muted(p, l.t("更新时间", "Updated")).w(px(110.)))
                .child(muted(p, l.t("操作", "Actions")).text_right().w(px(68.))),
        );
        for (i, v) in rows.into_iter().skip(start).take(PER_PAGE).enumerate() {
            let project = v.clone();
            let group = d
                .groups
                .iter()
                .find(|g| Some(g.id) == v.group_id)
                .map(|g| g.name.clone())
                .unwrap_or_else(|| none.into());
            let color = match v.status.as_str() {
                "released" => p.primary,
                "active" => {
                    if p.dark {
                        0x4ed575
                    } else {
                        0x168142
                    }
                }
                _ => p.muted,
            };
            let title = row()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .max_w(relative(0.60))
                        .truncate()
                        .child(v.name.clone()),
                )
                .when_some(
                    v.description.as_ref().filter(|s| !s.is_empty()),
                    |d, detail| d.child(muted(p, detail.clone()).truncate()),
                )
                .when(!v.folder_exists, |d| {
                    d.child(muted(p, l.t("文件夹缺失", "Missing folder")).text_color(rgb(p.danger)))
                });
            table = table.child(
                row()
                    .id(("project", i))
                    .h(px(39.))
                    .gap_3()
                    .flex_none()
                    .px_3()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .hover(move |r| r.bg(rgb(p.hover)))
                    .child(title)
                    .child(
                        row().w(px(92.)).child(
                            badge(status(&v.status, l).into(), color)
                                .rounded_full()
                                .px(px(9.)),
                        ),
                    )
                    .child(muted(p, group).w(relative(0.20)).truncate())
                    .child(muted(p, stamp(v.updated_at)).w(px(110.)))
                    .child(
                        row().w(px(68.)).justify_end().child(
                            ctl(
                                ("project-open", i),
                                l.t("详情", "Details"),
                                false,
                                cx,
                                move |s, w, cx| {
                                    let project = project.clone();

                                    s.guard(w, cx, move |s, _, cx| s.choose_project(project, cx))
                                },
                            )
                            .child(Icon::new(IconName::ExternalLink).size(px(12.)))
                            .debug_selector(move || format!("project-open-{i}"))
                            .h(px(26.))
                            .px_1()
                            .gap_1()
                            .flex_row_reverse()
                            .border_0()
                            .text_color(rgb(p.primary)),
                        ),
                    ),
            )
        }
        let summary = if l.0 {
            format!(
                "Page {} of {count} · Showing {}–{} of {total} projects",
                page + 1,
                start + 1,
                (start + PER_PAGE).min(total)
            )
        } else {
            format!(
                "第 {} / {count} 页 · 显示第 {}–{} 项，共 {total} 项",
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
                .when(count > 1, |r| {
                    r.child(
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
                    )
                }),
        )
    }
    fn load_catalog_history(&mut self, cx: &mut Context<Self>) {
        let c = &mut self.shell.project.catalog;
        c.generation += 1;
        c.build_kind.clear();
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
        let project = target.rel_path.clone();
        let generation = c.generation;
        cx.spawn(async move |this, cx| {
            let kind = {
                let app = app.clone();
                cx.background_executor()
                    .spawn(async move {
                        let request = CodePathRequest {
                            project,
                            relative_path: "package.json".into(),
                        };
                        app.block_on(code_read_text(&app.state, request))
                            .ok()
                            .and_then(|v| serde_json::from_str(&v.content).ok())
                            .map(|manifest| checks::kind(&manifest))
                            .unwrap_or_default()
                    })
                    .await
            };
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
                        c.build_kind.clone_from(&kind);
                        c.actions.retain(&jobs);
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
        c.actions = Default::default();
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
        let candidates: Vec<_> = projects.iter().filter(|v| v.folder_exists).collect();
        let index = candidates.iter().position(|v| Some(v.id) == c.build_target);
        let project = index.map(|i| candidates[i]);
        let hint = match project {
            Some(v) if l.0 => format!("Background build runs for {}", v.name),
            Some(v) => format!("正在查看 {} 的后台构建任务", v.name),
            None => l
                .t(
                    "提交打包后可关闭编辑器，在此查看进度与详情",
                    "You can close the editor and follow your build progress here.",
                )
                .into(),
        };
        let mut bar = row()
            .gap_3()
            .flex_wrap()
            .flex_none()
            .child(
                row()
                    .justify_center()
                    .size(px(34.))
                    .rounded(px(4.))
                    .bg(Hsla::from(rgb(p.primary)).opacity(0.12))
                    .child(
                        Icon::default()
                            .path("lucide/Activity.svg")
                            .size(px(16.))
                            .text_color(rgb(p.primary)),
                    ),
            )
            .child(
                stack()
                    .flex_1()
                    .child(heading("OpenSCP Actions"))
                    .child(muted(p, hint)),
            );
        if !candidates.is_empty() {
            bar = bar
                .child(muted(p, l.t("项目", "Project")))
                .child(studio_tools::scope::menu(
                    "actions-target",
                    candidates.iter().map(|v| v.name.clone()).collect(),
                    index,
                    l.t("选择项目…", "Select a project…"),
                    cx,
                    |s, i, _, cx| {
                        let Some(project) = s
                            .shell
                            .desk
                            .projects
                            .iter()
                            .filter(|v| v.folder_exists)
                            .nth(i)
                        else {
                            return;
                        };
                        let c = &mut s.shell.project.catalog;
                        c.build_target = Some(project.id);
                        c.jobs.clear();
                        c.actions = Default::default();
                        s.load_catalog_history(cx);
                        cx.notify()
                    },
                ));
        }
        let mut actions = panel(p).mt_4().p_4().child(bar);
        if let Some(project) = project {
            actions = actions.child(self.build_actions_panel(project, true, p, cx));
        } else {
            actions = actions.child(muted(
                p,
                l.t(
                    "尚无项目——先创建项目并完成一次打包",
                    "Create a project and run a build to get started.",
                ),
            ));
        }
        cards.child(actions)
    }
    pub(in crate::ui::shell) fn projects_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let c = &self.shell.project.catalog;
        let mut content = scroll("project-overview")
            .gap_4()
            .child(self.project_toolbar(p, cx));
        if let Some(stats) = &c.stats {
            content = content.child(dashboard::view(stats, c, p, cx))
        }
        stack().flex_1().child(
            content
                .when(
                    c.root.is_some() || !self.shell.desk.projects.is_empty(),
                    |v| v.child(self.project_rows(p, cx)),
                )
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
