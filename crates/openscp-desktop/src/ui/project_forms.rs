//! ProjectFormSheet, ProjectTaskPicker and GroupManagerSheet.
use super::*;
fn hint(k: &str, l: Locale) -> &'static str {
    match k{
        "assets"=>l.t("创建后导入建筑模型，编辑材质、Lot 地面、菜单和建筑行为。","Import a model, then edit materials, Lot ground, menus and behavior."),
        "vanilla_variant"=>l.t("先选择原版建筑，再按其支持的参数制作独立变体。","Pick a base building, then edit supported settings for a new variant."),
        "numeric_tuning"=>l.t("按 TGI 添加资产卡片，调整费用、劳工、排班和水电。","Add resource cards by TGI to edit costs, labor, shifts and utilities."),
        "picture_filter"=>l.t("创建源文件副本，在同一集合中编辑多个滤镜的颜色和名称。","Copy source files and edit named color filters in a shared collection."),
        "camera"=>l.t("读取镜头配置，再调整距离、角度和移动效果。","Load the camera configuration before editing distance, angles and motion."),
        "map"=>l.t("绘制地形、道路和资源。全图扩展为单城 8192 × 8192 米，需要扩展运行环境。","Author terrain, roads and resources. The 8192 × 8192 m single-city workflow needs the extended runtime."),
        "map_resources"=>l.t("选择地图包、存档或 EGB，编辑矿产、地下水、森林和风向。","Choose a map package, save or EGB to edit deposits, groundwater, forests and wind."),
        "road"=>l.t("选择道路配方，编辑断面、路灯、建造成本和菜单。","Choose a road recipe and edit cross sections, lighting, cost and menus."),
        _=>l.t("使用源文件和现有流程工具。初始化工作流时需填写作者和描述。","Manage source files with existing workflow tools. Initialization requires the author and description.")
    }
}
fn valid(kind: Option<&str>, name: &str, author: &str, description: &str) -> bool {
    if name.trim().is_empty() {
        return false;
    }
    let Some(kind) = kind else { return false };
    (!matches!(kind, "assets" | "map") || !author.trim().is_empty())
        && (kind != "assets" || !description.trim().is_empty())
}
impl Studio {
    pub(super) fn start_project_form(
        &mut self,
        item: Option<ModProjectView>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shell.working {
            return;
        }
        self.shell.target = field(
            w,
            cx,
            item.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
        );
        self.shell.author = field(w, cx, "");
        self.shell.description = field(
            w,
            cx,
            item.as_ref()
                .and_then(|p| p.description.clone())
                .unwrap_or_default(),
        );
        for input in [
            &self.shell.target,
            &self.shell.author,
            &self.shell.description,
        ] {
            cx.subscribe(input, |_, _, _: &gpui_component::input::InputEvent, cx| {
                cx.notify()
            })
            .detach()
        }
        let project = &mut self.shell.project;
        project.catalog.chosen = false;
        project.group = item.as_ref().and_then(|p| p.group_id);
        project.creating = item.is_none();
        project.editing = item;
        self.failed = None;
        self.shell.target.update(cx, |v, cx| v.focus(w, cx));
        cx.notify()
    }
    fn confirm_project_removal(
        &mut self,
        target: ModProjectView,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shell.working || self.flow_guard(cx) {
            return;
        }
        let l = self.language;
        if self.shell.text_changed(cx) || self.changed() || self.shell.camera.changed(cx) {
            self.failed = Some(
                l.t("请先保存所有修改。", "Save all open edits first.")
                    .into(),
            );
            cx.notify();
            return;
        }
        let answer=w.prompt(PromptLevel::Warning,l.t("永久删除项目及目录中的全部文件？此操作无法撤销。","Permanently delete the project and all files in its folder? This cannot be undone."),
            Some(target.folder_path.as_deref().unwrap_or(&target.name)),&[l.t("取消","Cancel"),l.t("永久删除","Delete permanently")],cx);
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, move |s, cx| {
                    let id = target.id;
                    if s.shell.project.editing.as_ref().is_none_or(|v| v.id != id) {
                        return;
                    }
                    s.service(
                        cx,
                        move |a| {
                            a.block_on(async {
                                let current = mod_project_list(&a.state)
                                    .await?
                                    .into_iter()
                                    .find(|p| p.id == id);
                                if current.is_none_or(|v| {
                                    v.rel_path != target.rel_path
                                        || v.folder_path != target.folder_path
                                        || v.updated_at != target.updated_at
                                }) {
                                    return Err(support::invalid(l.t(
                                        "项目已改变，请刷新。",
                                        "The project changed. Refresh first.",
                                    )));
                                }
                                if let Some(root) = target.folder_path
                                    && build_queue_list(a.queue(), root).await?.iter().any(|j| {
                                        matches!(
                                            j.status,
                                            BuildJobStatus::Running | BuildJobStatus::Queued
                                        )
                                    })
                                {
                                    return Err(support::invalid(l.t(
                                        "请等待项目构建结束。",
                                        "Wait for the project build to finish.",
                                    )));
                                }
                                mod_project_delete(&a.state, ModProjectIdRequest { id }).await
                            })
                        },
                        move |s, _, cx| {
                            if s.shell
                                .project
                                .selected
                                .as_ref()
                                .is_some_and(|p| p.id == id)
                            {
                                s.shell.flow.clear(cx);
                                s.shell.project = Project {
                                    generation: s.shell.project.generation + 1,
                                    ..Default::default()
                                };
                                s.shell.buffer = None;
                            }
                            s.shell.project.editing = None;
                            s.refresh(cx)
                        },
                    )
                });
            }
        })
        .detach()
    }
    pub(super) fn project_form(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let pr = &self.shell.project;
        let creating = pr.creating;
        let task = pr.catalog.chosen.then_some(KINDS[pr.kind].0);
        let can_save = if creating {
            valid(
                task,
                &val(&self.shell.target, cx),
                &val(&self.shell.author, cx),
                &val(&self.shell.description, cx),
            )
        } else {
            !val(&self.shell.target, cx).trim().is_empty()
        };
        let mut form = panel(p)
            .max_w(px(790.))
            .w_full()
            .flex_none()
            .child(heading(if creating {
                l.t("新建项目", "New project")
            } else {
                l.t("项目资料", "Project details")
            }));
        if creating {
            let mut options = row().gap_2().flex_wrap().flex_none();
            for i in [0usize, 7, 6, 4, 5, 1, 3, 2, 9, 8] {
                let (k, zh, en) = KINDS[i];
                options = options.child(ctl(
                    ("kind", i),
                    l.t(zh, en),
                    task == Some(k),
                    cx,
                    move |s, _, cx| {
                        s.shell.project.catalog.chosen = true;
                        s.shell.project.kind = i;
                        cx.notify()
                    },
                ))
            }
            form = form
                .child(muted(
                    p,
                    l.t("你想制作什么？", "What would you like to create?"),
                ))
                .child(options)
                .child(
                    muted(
                        p,
                        task.map(|k| hint(k, l))
                            .unwrap_or_else(|| l.t("请选择创作任务。", "Choose a creation task.")),
                    )
                    .border_l_2()
                    .border_color(rgb(p.brand))
                    .pl_2(),
                )
        }
        for (i, (title, input, required)) in [
            (l.t("项目名称", "Project name"), &self.shell.target, true),
            (
                l.t("作者", "Author"),
                &self.shell.author,
                matches!(task, Some("assets" | "map")),
            ),
            (
                l.t("描述", "Description"),
                &self.shell.description,
                task == Some("assets"),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            if !creating && i == 1 {
                continue;
            }
            form = form.child(
                row()
                    .child(
                        muted(p, format!("{title}{}", if required { " *" } else { "" }))
                            .w(px(115.)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(input).disabled(self.shell.working)),
                    ),
            )
        }
        let mut groups = row()
            .gap_2()
            .flex_wrap()
            .child(muted(p, l.t("所属分组", "Group")).w(px(115.)));
        for (i, (id, label)) in std::iter::once((None, l.t("未分组", "Ungrouped")))
            .chain(
                self.shell
                    .desk
                    .groups
                    .iter()
                    .map(|g| (Some(g.id), g.name.as_str())),
            )
            .enumerate()
        {
            groups = groups.child(ctl(
                ("form-group", i),
                label.to_owned(),
                pr.group == id,
                cx,
                move |s, _, cx| {
                    s.shell.project.group = id;
                    cx.notify()
                },
            ))
        }
        form = form.child(groups);
        let mut footer = row().border_t_1().border_color(rgb(p.line)).pt_3();
        if let Some(project) = &pr.editing {
            let mut statuses = row().child(muted(p, l.t("状态", "Status")).w(px(115.)));
            for id in ["active", "released", "archived"] {
                statuses = statuses.child(ctl(
                    id,
                    status(id, l),
                    project.status == id,
                    cx,
                    move |s, _, cx| {
                        if let Some(v) = s.shell.project.editing.as_mut() {
                            v.status = id.to_owned();
                            cx.notify()
                        }
                    },
                ))
            }
            let target = project.clone();
            form = form
                .child(statuses)
                .child(muted(p, project.folder_path.clone().unwrap_or_default()).truncate());
            footer = footer.child(
                ctl(
                    "remove-project",
                    l.t("删除项目", "Delete project"),
                    false,
                    cx,
                    move |s, w, cx| s.confirm_project_removal(target.clone(), w, cx),
                )
                .text_color(rgb(p.danger)),
            );
        }
        footer = footer
            .child(div().flex_1())
            .child(ctl(
                "cancel-project",
                l.t("取消", "Cancel"),
                false,
                cx,
                |s, _, cx| {
                    if s.shell.working {
                        return;
                    }
                    s.shell.project.editing = None;
                    s.shell.project.creating = false;
                    s.shell.project.group = None;
                    s.failed = None;
                    cx.notify()
                },
            ))
            .child(
                ctl(
                    "save-project",
                    if creating {
                        l.t("创建并打开", "Create and open")
                    } else {
                        l.t("保存", "Save")
                    },
                    true,
                    cx,
                    move |s, w, cx| {
                        if !can_save || s.shell.working {
                            return;
                        }
                        if creating {
                            s.guard(w, cx, |s, _, cx| s.create_project(cx))
                        } else {
                            s.save_project_details(cx)
                        }
                    },
                )
                .when(!can_save, |d| d.opacity(0.45)),
            );
        stack().flex_1().child(
            scroll("project-form")
                .items_center()
                .child(form.child(footer)),
        )
    }
    pub(super) fn manage_groups(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let id = self.shell.project.catalog.rename;
        let mut rows = scroll("group-management").gap_1();
        for (i, g) in self.shell.desk.groups.iter().enumerate() {
            let count = self
                .shell
                .desk
                .projects
                .iter()
                .filter(|v| v.group_id == Some(g.id))
                .count();
            let selected = g.id;
            let name = g.name.clone();
            rows = rows.child(
                row()
                    .flex_none()
                    .h(px(40.))
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(div().flex_1().truncate().child(g.name.clone()))
                    .child(muted(p, format!("{count} {}", l.t("个项目", "projects"))))
                    .child(ctl(
                        ("group-rename", i),
                        l.t("重命名", "Rename"),
                        false,
                        cx,
                        move |s, w, cx| {
                            if s.shell.working {
                                return;
                            }
                            s.shell.project.catalog.rename = Some(selected);
                            s.shell.group_input = field(w, cx, name.clone());
                            s.shell.group_input.update(cx, |v, cx| v.focus(w, cx));
                            cx.notify()
                        },
                    ))
                    .child(ctl(
                        ("group-remove", i),
                        l.t("删除", "Delete"),
                        false,
                        cx,
                        move |s, w, cx| {
                            if s.shell.working {
                                return;
                            }
                            let answer = w.prompt(
                                PromptLevel::Warning,
                                l.t(
                                    "删除此分组？组内项目将移到未分组。",
                                    "Delete this group? Its projects will be ungrouped.",
                                ),
                                None,
                                &[l.t("取消", "Cancel"), l.t("删除", "Delete")],
                                cx,
                            );
                            cx.spawn(async move |this, cx| {
                                if let Ok(1) = answer.await {
                                    let _ = this.update(cx, |s, cx| {
                                        s.service(
                                            cx,
                                            move |a| {
                                                a.block_on(mod_group_delete(
                                                    &a.state,
                                                    ModGroupIdRequest { id: selected },
                                                ))
                                            },
                                            |s, _, cx| {
                                                s.shell.project.catalog.rename = None;
                                                s.refresh(cx)
                                            },
                                        )
                                    });
                                }
                            })
                            .detach()
                        },
                    )),
            )
        }
        let label = if id.is_some() {
            l.t("保存名称", "Save name")
        } else {
            l.t("新建分组", "New group")
        };
        let mut edit = row()
            .child(
                div()
                    .flex_1()
                    .child(Input::new(&self.shell.group_input).disabled(self.shell.working)),
            )
            .child(ctl("group-submit", label, true, cx, move |s, _, cx| {
                let name = val(&s.shell.group_input, cx).trim().to_owned();
                if name.is_empty() {
                    s.failed = Some(l.t("请输入分组名称。", "Enter a group name.").into());
                    cx.notify();
                    return;
                }
                s.service(
                    cx,
                    move |a| {
                        a.block_on(async {
                            if let Some(id) = id {
                                mod_group_rename(&a.state, ModGroupRenameRequest { id, name })
                                    .await?;
                            } else {
                                mod_group_create(&a.state, ModGroupNameRequest { name }).await?;
                            }
                            Ok(())
                        })
                    },
                    |s, _, cx| {
                        s.shell.project.catalog.rename = None;
                        s.refresh(cx)
                    },
                )
            }));
        if id.is_some() {
            edit = edit.child(ctl(
                "group-cancel",
                l.t("取消", "Cancel"),
                false,
                cx,
                |s, w, cx| {
                    s.shell.project.catalog.rename = None;
                    s.shell.group_input = field(w, cx, "");
                    cx.notify()
                },
            ))
        }
        stack().flex_1().items_center().child(
            panel(p)
                .flex_1()
                .max_w(px(700.))
                .w_full()
                .child(
                    row()
                        .child(heading(l.t("管理分组", "Manage groups")).flex_1())
                        .child(ctl(
                            "group-finish",
                            l.t("完成", "Done"),
                            false,
                            cx,
                            |s, _, cx| {
                                s.shell.project.catalog.groups = false;
                                s.failed = None;
                                cx.notify()
                            },
                        )),
                )
                .child(edit)
                .child(rows),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::valid;
    #[test]
    fn project_task_requirements_match_the_form() {
        assert!(!valid(None, "Title", "A", "D"));
        assert!(!valid(Some("map"), "Title", " ", ""));
        assert!(valid(Some("map"), "Title", "A", ""));
        assert!(!valid(Some("assets"), "Title", "A", ""));
        assert!(valid(Some("assets"), "Title", "A", "D"));
        assert!(valid(Some("camera"), "Title", "", ""));
    }
}
