//! ProjectRepoSettingsTab.vue, ProjectRepoCodeTab.vue. Keep metadata separate
//! from distribution autosave and from the project creation sheet.
use super::*;

const STATUSES: [&str; 3] = ["active", "released", "archived"];

pub(super) struct Metadata {
    id: i64,
    name: Entity<InputState>,
    description: Entity<InputState>,
    group: Option<i64>,
    status: String,
}
pub(super) struct SourceSheet {
    id: i64,
    readme: bool,
    text: Entity<InputState>,
}

fn validate_name(name: &str, l: Locale) -> Option<&'static str> {
    let name = name.trim();
    if name.is_empty() {
        Some(l.t("请填写项目名称。", "Enter a project name."))
    } else if name.len() > 80 {
        Some(l.t(
            "项目名称不能超过 80 个字节。",
            "Project names cannot exceed 80 bytes.",
        ))
    } else if name.starts_with('.')
        || name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
    {
        Some(l.t(
            "名称不能以点开头或含文件夹名不允许的字符。",
            "Names cannot start with a dot or contain invalid folder-name characters.",
        ))
    } else {
        None
    }
}
impl Project {
    pub(in crate::ui::shell) fn metadata_changed(&self, cx: &App) -> bool {
        self.metadata
            .as_ref()
            .zip(self.selected.as_ref())
            .is_some_and(|(draft, project)| draft.changed(project, cx))
    }
}
impl Metadata {
    fn changed(&self, p: &ModProjectView, cx: &App) -> bool {
        self.id == p.id
            && (val(&self.name, cx).trim() != p.name.trim()
                || val(&self.description, cx).trim()
                    != p.description.as_deref().unwrap_or_default().trim()
                || self.group != p.group_id
                || self.status != p.status)
    }
    fn error(&self, s: &Studio, cx: &App) -> Option<&'static str> {
        let l = s.language;
        validate_name(&val(&self.name, cx), l)
            .or_else(|| {
                self.group
                    .filter(|id| !s.shell.desk.groups.iter().any(|g| g.id == *id))
                    .map(|_| l.t("分组已不存在，请重新选择。", "Select an existing group."))
            })
            .or_else(|| {
                (!STATUSES.contains(&self.status.as_str()))
                    .then(|| l.t("请选择有效的项目状态。", "Choose a valid project status."))
            })
    }
}
impl Studio {
    pub(in crate::ui::shell) fn mount_project_metadata(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.repo_active() || self.repo_tab() != repo::Tab::Settings {
            return;
        }
        if self.shell.project.reload_metadata && !self.shell.working {
            self.shell.project.reload_metadata = false;
            self.load_distribution_config(false, w, cx);
        }
        let Some(pr) = self.shell.project.selected.as_ref() else {
            return;
        };
        if self
            .shell
            .project
            .metadata
            .as_ref()
            .is_some_and(|f| f.id == pr.id)
        {
            return;
        }
        let name = field(w, cx, pr.name.clone());
        let description = cx.new(|cx| {
            InputState::new(w, cx)
                .multi_line(true)
                .default_value(pr.description.clone().unwrap_or_default())
        });
        for input in [&name, &description] {
            cx.subscribe(input, |_, _, _: &gpui_component::input::InputEvent, cx| {
                cx.notify()
            })
            .detach()
        }
        self.shell.project.metadata = Some(Metadata {
            id: pr.id,
            name,
            description,
            group: pr.group_id,
            status: pr.status.clone(),
        });
    }
    pub(in crate::ui::shell) fn project_metadata_view(
        &self,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let l = p.language;
        let (Some(pr), Some(m)) = (&self.shell.project.selected, &self.shell.project.metadata)
        else {
            return div();
        };
        let groups = &self.shell.desk.groups;
        let mut names = vec![l.t("未分组", "Ungrouped").to_owned()];
        names.extend(groups.iter().map(|g| g.name.clone()));
        let selected = m
            .group
            .and_then(|id| groups.iter().position(|g| g.id == id))
            .map(|i| i + 1)
            .unwrap_or(0);
        let busy = self.shell.working;
        let dirty = m.changed(pr, cx);
        let error = m.error(self, cx);
        let group = studio_tools::scope::menu(
            "settings-project-group",
            names,
            Some(selected),
            l.t("分组", "Group"),
            cx,
            |s, i, _, cx| {
                if s.shell.working {
                    return;
                }
                if let Some(m) = &mut s.shell.project.metadata {
                    m.group = i
                        .checked_sub(1)
                        .and_then(|n| s.shell.desk.groups.get(n))
                        .map(|g| g.id);
                    cx.notify()
                }
            },
        );
        let status = studio_tools::scope::menu(
            "settings-project-status",
            vec![
                l.t("开发中", "Active").into(),
                l.t("已发布", "Released").into(),
                l.t("已归档", "Archived").into(),
            ],
            STATUSES.iter().position(|&v| v == m.status),
            l.t("状态", "Status"),
            cx,
            |s, i, _, cx| {
                if s.shell.working {
                    return;
                }
                if let Some(m) = &mut s.shell.project.metadata
                    && let Some(&status) = STATUSES.get(i)
                {
                    m.status = status.to_owned();
                    cx.notify();
                }
            },
        );
        let pick = |title: &'static str, control: AnyElement| {
            stack()
                .w(relative(0.23))
                .min_w(px(126.))
                .gap_2()
                .child(div().child(title))
                .child(
                    div()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(rgb(p.line))
                        .bg(rgb(p.hover))
                        .child(control),
                )
        };
        panel(p).flex_none().gap_4()
            .child(stack().gap_1().pb_3().border_b_1().border_color(rgb(p.line))
             .child(heading(l.t("项目设置","Project settings")))
             .child(muted(p,l.t("编辑名称、分组、状态与描述；删除仅移除数据库记录。","Edit the project name, group, status and description. Deletion only removes the database record."))))
            .child(row().flex_wrap().items_start().gap_3()
             .child(stack().flex_1().min_w(px(220.)).gap_1()
                .child(div().child(l.t("项目名称 *","Project name *")))
                .child(div().debug_selector(||"studio-meta-name".into()).child(Input::new(&m.name).disabled(busy)))
                .child(muted(p,error.unwrap_or_else(||l.t("名称同时用作项目文件夹名（改名会同步磁盘）","The name is also the folder name. Changes rename the folder on disk."))).when(error.is_some(),|v|v.text_color(rgb(p.danger)))))
             .child(pick(l.t("分组","Group"),group))
             .child(pick(l.t("状态","Status"),status)))
            .child(stack().gap_1().flex_none().child(div().child(l.t("描述","Description")))
               .child(div().h(px(94.)).debug_selector(||"studio-meta-desc".into()).child(Input::new(&m.description).h_full().disabled(busy))))
            .child(row().pt_3().border_t_1().border_color(rgb(p.line)).flex_wrap()
              .child(muted(p,if dirty{l.t("项目设置尚未保存。","Unsaved project settings.")}else{l.t("项目设置已是最新。","Project settings are up to date.")}).flex_1())
              .when(dirty,|v|v.child(ctl("metadata-discard",l.t("放弃修改","Discard changes"),false,cx,|s,_,cx|{
                 if !s.shell.working{s.shell.project.metadata=None;cx.notify()}
              })))
              .child(ctl("remove-project",l.t("删除项目","Delete project"),false,cx,|s,w,cx|if !s.shell.working{s.remove_selected_project(w,cx)}).text_color(rgb(p.danger)))
              .child(ctl("metadata-save",l.t("保存项目设置","Save project settings"),true,cx,move |s,w,cx|if !busy&&dirty&&error.is_none(){s.save_project_metadata(w,cx)})
               .debug_selector(||"studio-save-metadata".into()).when(busy||!dirty||error.is_some(),|v|v.opacity(0.45))))
    }
    pub(in crate::ui::shell) fn commit_metadata(&mut self, about: bool, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let Some(pr) = self.shell.project.selected.as_ref() else {
            return;
        };
        let (name, group_id, status, description) = if about {
            let Some(sheet) = &self.shell.project.sheet else {
                return;
            };
            if sheet.id != pr.id || sheet.readme {
                return;
            }
            (
                pr.name.clone(),
                pr.group_id,
                pr.status.clone(),
                val(&sheet.text, cx),
            )
        } else {
            let Some(m) = &self.shell.project.metadata else {
                return;
            };
            if !m.changed(pr, cx) || m.error(self, cx).is_some() {
                return;
            }
            (
                val(&m.name, cx).trim().to_owned(),
                m.group,
                m.status.clone(),
                val(&m.description, cx),
            )
        };
        let request = ModProjectUpdateRequest {
            id: pr.id,
            name,
            group_id,
            status,
            description: Some(description.trim().to_owned()).filter(|v| !v.is_empty()),
        };
        if self.flow_guard(cx) {
            return;
        }
        self.service(
            cx,
            move |a| a.block_on(mod_project_update(&a.state, request)),
            move |s, updated, cx| {
                if let Some(project) = s
                    .shell
                    .desk
                    .projects
                    .iter_mut()
                    .find(|pr| pr.id == updated.id)
                {
                    *project = updated.clone();
                }
                if let Some(old) = &s.shell.project.selected
                    && old.id == updated.id
                {
                    if old.rel_path != updated.rel_path {
                        s.shell.flow.clear(cx);
                        s.shell.buffer = None;
                        s.shell.project.entries.clear();
                        s.shell.project.jobs.clear();
                        s.shell.project.actions = Default::default();
                        s.shell.project.folded.clear();
                        s.shell.project.reload_metadata = true;
                    }
                    s.shell.project.selected = Some(updated);
                    s.shell.project.metadata = None;
                    s.shell.project.sheet = None;
                    if about {
                        s.fetch_files(cx)
                    }
                    s.saved = true;
                }
            },
        )
    }
    pub(in crate::ui::shell) fn open_source_sheet(
        &mut self,
        readme: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pr) = self.shell.project.selected.as_ref() else {
            return;
        };
        let value = if readme {
            format!("# {}\n\n", pr.name)
        } else {
            self.shell
                .project
                .source
                .as_ref()
                .map(|d| d.description.trim())
                .filter(|s| !s.is_empty())
                .or(pr.description.as_deref())
                .unwrap_or_default()
                .to_owned()
        };
        let l = self.language;
        let text = cx.new(|cx| {
            InputState::new(w, cx)
                .multi_line(true)
                .placeholder(if readme {
                    ""
                } else {
                    l.t(
                        "可选：一句话说明这个项目",
                        "Optional: describe this project in one line",
                    )
                })
                .default_value(value)
        });
        if !readme {
            cx.subscribe(&text, |_, _, _: &gpui_component::input::InputEvent, cx| {
                cx.notify()
            })
            .detach()
        }
        self.failed = None;
        text.update(cx, |v, cx| v.focus(w, cx));
        self.shell.project.sheet = Some(SourceSheet {
            id: pr.id,
            readme,
            text,
        });
        cx.notify();
    }
    pub(in crate::ui::shell) fn close_source_sheet(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.shell.working {
            self.shell.project.sheet = None;
            self.focus.focus(w);
            cx.notify()
        }
    }
    pub(in crate::ui::shell) fn source_sheet_open(&self) -> bool {
        self.shell.project.sheet.is_some()
            && self.repo_active()
            && self.repo_tab() == repo::Tab::Code
    }
    fn save_source_sheet(&mut self, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let Some(sheet) = &self.shell.project.sheet else {
            return;
        };
        if !sheet.readme {
            return self.commit_metadata(true, cx);
        }
        let Some(project) = self
            .shell
            .project
            .selected
            .as_ref()
            .filter(|p| p.id == sheet.id)
        else {
            return;
        };
        let request = CodeWriteTextRequest {
            project: project.rel_path.clone(),
            relative_path: "README.md".into(),
            content: val(&sheet.text, cx),
            expected_revision: None,
        };
        self.service(
            cx,
            move |a| a.block_on(code_write_text(&a.state, request)),
            |s, _, cx| {
                s.shell.project.sheet = None;
                s.fetch_files(cx);
                s.saved = true;
            },
        )
    }
    pub(in crate::ui::shell) fn source_sheet(&self, p: Palette, cx: &Context<Self>) -> Div {
        let Some(sheet) = &self.shell.project.sheet else {
            return div();
        };
        let l = p.language;
        let busy = self.shell.working;
        let (title, hint, field, save) = if sheet.readme {
            (
                l.t("添加 README", "Add a README"),
                l.t(
                    "用 README 概述这个项目。",
                    "Add a README with an overview of your project.",
                ),
                "README.md",
                l.t("添加 README", "Add a README"),
            )
        } else {
            (
                l.t("编辑仓库详情", "Edit repository details"),
                l.t(
                    "更新项目介绍，将显示在 About 区域。",
                    "Update the project description shown in About.",
                ),
                l.t("描述", "Description"),
                l.t("保存", "Save"),
            )
        };
        let remaining = 350isize - val(&sheet.text, cx).encode_utf16().count() as isize;
        let disabled = busy || (!sheet.readme && remaining < 0);
        div()
            .absolute()
            .inset_0()
            .flex()
            .occlude()
            .bg(rgba(0x00000066))
            .child(
                div()
                    .id("source-sheet-mask")
                    .flex_1()
                    .h_full()
                    .on_click(cx.listener(|s, _, w, cx| s.close_source_sheet(w, cx))),
            )
            .child(
                stack()
                    .id("source-sheet")
                    .debug_selector(|| "studio-source-sheet".into())
                    .h_full()
                    .w(px(if sheet.readme { 560. } else { 480. }))
                    .max_w(relative(0.94))
                    .overflow_y_scroll()
                    .p_4()
                    .gap_3()
                    .bg(rgb(p.surface))
                    .border_l_1()
                    .border_color(rgb(p.line))
                    .shadow_xl()
                    .child(
                        row().child(heading(title).flex_1()).child(
                            ctl("source-sheet-close", "", false, cx, |s, w, cx| {
                                s.close_source_sheet(w, cx)
                            })
                            .child(Icon::new(IconName::Close).size(px(14.))),
                        ),
                    )
                    .child(muted(p, hint).flex_none())
                    .child(muted(p, field).flex_none())
                    .child(
                        div()
                            .flex_none()
                            .overflow_hidden()
                            .h(px(if sheet.readme { 300. } else { 108. }))
                            .child(Input::new(&sheet.text).h_full().disabled(busy)),
                    )
                    .when(!sheet.readme, |v| {
                        v.child(
                            muted(
                                p,
                                if l.0 {
                                    format!("{remaining} characters remaining")
                                } else {
                                    format!("还可输入 {remaining} 个字符")
                                },
                            )
                            .when(remaining < 0, |d| d.text_color(rgb(p.danger))),
                        )
                    })
                    .when_some(self.failed.as_ref(), |v, error| {
                        v.child(muted(p, error.clone()).text_color(rgb(p.danger)))
                    })
                    .child(
                        row()
                            .flex_none()
                            .justify_end()
                            .child(ctl(
                                "source-sheet-cancel",
                                l.t("取消", "Cancel"),
                                false,
                                cx,
                                |s, w, cx| s.close_source_sheet(w, cx),
                            ))
                            .child(
                                ctl(
                                    "source-sheet-save",
                                    if busy {
                                        l.t("加载中…", "Loading…")
                                    } else {
                                        save
                                    },
                                    true,
                                    cx,
                                    move |s, _, cx| {
                                        if !disabled {
                                            s.save_source_sheet(cx)
                                        }
                                    },
                                )
                                .when(disabled, |d| d.opacity(0.6))
                                .debug_selector(|| "studio-source-save".into()),
                            ),
                    ),
            )
    }
}
