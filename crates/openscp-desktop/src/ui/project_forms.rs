//! ProjectFormSheet, ProjectTaskPicker and GroupManagerSheet.
use super::*;
fn valid(kind: Option<&str>, name: &str, author: &str, description: &str) -> bool {
    if name.trim().is_empty() {
        return false;
    }
    let Some(kind) = kind else { return false };
    TASKS.contains(&kind)
        && (!matches!(kind, "assets" | "map") || !author.trim().is_empty())
        && (kind != "assets" || !description.trim().is_empty())
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Picker {
    Task,
    Group,
}
impl Studio {
    pub(in crate::ui::shell) fn start_project_form(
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
        self.shell.description = cx.new(|cx| {
            InputState::new(w, cx)
                .multi_line(true)
                .rows(2)
                .default_value(
                    item.as_ref()
                        .and_then(|p| p.description.clone())
                        .unwrap_or_default(),
                )
        });
        self.shell.project.catalog.form_locale = None;
        self.project_placeholders(w, cx);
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
        project.task = None;
        project.catalog.picker = None;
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
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update_in(cx, move |s, _, cx| {
                    let id = target.id;
                    if s.shell.project.selected.as_ref().is_none_or(|v| v.id != id) {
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
                            s.navigate(Page::Projects, cx);
                            s.refresh(cx)
                        },
                    )
                });
            }
        })
        .detach()
    }

    pub(in crate::ui::shell) fn project_dialog_open(&self) -> bool {
        self.shell.page == Page::Projects
            && (self.shell.project.catalog.groups
                || self.shell.project.creating
                || self.shell.project.editing.is_some())
    }
    pub(in crate::ui::shell) fn project_placeholders(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let l = self.language;
        if self.shell.project.catalog.form_locale == Some(l.0) {
            return;
        }
        self.shell.project.catalog.form_locale = Some(l.0);
        if self.shell.project.catalog.groups {
            self.shell.group_input.update(cx, |f, cx| {
                f.set_placeholder(
                    l.t("分组名称，例如：交通", "Group name, e.g. Transit"),
                    w,
                    cx,
                )
            });
            return;
        }
        self.shell.target.update(cx, |f, cx| {
            f.set_placeholder(l.t("例如：地铁 Mod", "e.g. Metro Mod"), w, cx)
        });
        self.shell.description.update(cx, |f, cx| {
            f.set_placeholder(
                l.t("用一句话说明这个项目", "Describe the project in one line"),
                w,
                cx,
            )
        });
    }
    fn close_project_form(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let pr = &mut self.shell.project;
        pr.catalog.picker = None;
        pr.catalog.groups = false;
        pr.catalog.rename = None;
        pr.task = None;
        pr.editing = None;
        pr.creating = false;
        pr.group = None;
        self.failed = None;
        self.focus.focus(w);
        cx.notify()
    }
    fn can_submit_project(&self, cx: &App) -> bool {
        let name = val(&self.shell.target, cx);
        let pr = &self.shell.project;
        !self.shell.working
            && if pr.creating {
                valid(
                    pr.task,
                    &name,
                    &val(&self.shell.author, cx),
                    &val(&self.shell.description, cx),
                )
            } else {
                pr.editing.is_some() && !name.trim().is_empty()
            }
    }
    fn submit_project_form(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit_project(cx) {
            return;
        }
        if let Some(task) = self.shell.project.task {
            self.guard(w, cx, move |s, _, cx| s.create_project(task, cx))
        } else {
            self.save_project_details(cx)
        }
    }
    pub(in crate::ui::shell) fn project_form_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = e.keystroke.key.as_str();
        if self.shell.project.catalog.groups {
            if key == "escape" {
                self.close_project_form(w, cx);
                cx.stop_propagation();
            } else if key == "enter" {
                use gpui::Focusable;
                let rename = self
                    .shell
                    .project
                    .catalog
                    .rename
                    .as_ref()
                    .is_some_and(|(_, input)| input.read(cx).focus_handle(cx).is_focused(w));
                self.submit_group(rename, w, cx);
                cx.stop_propagation();
            }
            return;
        }
        let picker = self.shell.project.catalog.picker;
        if let Some(which) = picker {
            let task = which == Picker::Task;
            let len = 1 + if task {
                TASKS.len()
            } else {
                self.shell.desk.groups.len()
            };
            let pr = &mut self.shell.project;
            let cur = pr.catalog.picker_index.min(len - 1);
            let next = match key {
                "home" => 0,
                "end" => len - 1,
                "down" => (cur + 1) % len,
                "up" => (cur + len - 1) % len,
                "enter" | "space" => {
                    if task {
                        pr.task = cur.checked_sub(1).map(|i| TASKS[i]);
                    } else {
                        pr.group = cur.checked_sub(1).map(|i| self.shell.desk.groups[i].id)
                    }
                    pr.catalog.picker = None;
                    cur
                }
                "tab" => {
                    pr.catalog.picker = None;
                    cx.notify();
                    return;
                }
                "escape" => {
                    pr.catalog.picker = None;
                    cur
                }
                _ => return,
            };
            pr.catalog.picker_index = next;
            pr.catalog.picker_scroll.scroll_to_item(next);
            cx.notify();
        } else if key == "escape" {
            self.close_project_form(w, cx)
        } else if key == "enter"
            && (e.keystroke.modifiers.control
                || e.keystroke.modifiers.platform
                || self.shell.target.read(cx).focus_handle(cx).is_focused(w)
                || self.shell.author.read(cx).focus_handle(cx).is_focused(w))
        {
            self.submit_project_form(w, cx)
        } else {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
    }
    fn form_picker(&self, which: Picker, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let pr = &self.shell.project;
        let task = which == Picker::Task;
        let id = if task { "task-picker" } else { "group-picker" };
        let (selected, options): (usize, Vec<String>) = if task {
            (
                pr.task
                    .and_then(|k| TASKS.iter().position(|s| *s == k))
                    .map_or(0, |i| i + 1),
                std::iter::once("")
                    .chain(TASKS)
                    .map(|k| task_text(k, l).0.to_owned())
                    .collect(),
            )
        } else {
            (
                self.shell
                    .desk
                    .groups
                    .iter()
                    .position(|g| Some(g.id) == pr.group)
                    .map_or(0, |i| i + 1),
                std::iter::once(l.t("未分组", "Ungrouped").to_owned())
                    .chain(self.shell.desk.groups.iter().map(|g| g.name.clone()))
                    .collect(),
            )
        };
        let open = pr.catalog.picker == Some(which);
        let surface = if p.dark { 0x18243f } else { p.surface };
        let mut picker = stack().relative().flex_none().child(
            row()
                .id(id)
                .focusable()
                .tab_index(0)
                .debug_selector(move || id.to_string())
                .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                    if !s.shell.working
                        && matches!(e.keystroke.key.as_str(), "down" | "up" | "enter" | "space")
                    {
                        s.focus.focus(w);
                        let c = &mut s.shell.project.catalog;
                        c.picker = Some(which);
                        c.picker_index = selected;
                        c.picker_scroll.scroll_to_item(selected);
                        cx.notify();
                        cx.stop_propagation()
                    }
                }))
                .w_full()
                .h(px(32.))
                .px_2()
                .bg(rgb(surface))
                .rounded(px(4.))
                .border_1()
                .border_color(rgb(if open { p.ring } else { p.line }))
                .focus(|d| p.focused_control(d))
                .active(|d| d.border_color(rgb(p.ring)))
                .cursor_pointer()
                .child(div().flex_1().truncate().child(options[selected].clone()))
                .child(Icon::new(IconName::ChevronDown).size(px(13.)))
                .on_click(cx.listener(move |s, _, w, cx| {
                    if !s.shell.working {
                        s.focus.focus(w);
                        let c = &mut s.shell.project.catalog;
                        c.picker = (!open).then_some(which);
                        c.picker_index = selected;
                        c.picker_scroll.scroll_to_item(selected);
                        cx.notify()
                    }
                })),
        );
        if open {
            let mut list = stack()
                .id("project-picker-options")
                .track_scroll(&pr.catalog.picker_scroll)
                .overflow_y_scroll()
                .max_h(px(242.))
                .p_1()
                .rounded(px(4.))
                .shadow_md()
                .bg(rgb(surface))
                .border_1()
                .border_color(rgb(p.line));
            for (i, label) in options.into_iter().enumerate() {
                let choice = if task && i > 0 {
                    Some(TASKS[i - 1])
                } else {
                    None
                };
                let group = if !task && i > 0 {
                    Some(self.shell.desk.groups[i - 1].id)
                } else {
                    None
                };
                list = list.child(
                    item((id, i), i == selected, cx, move |s, _, cx| {
                        if s.shell.working {
                            return;
                        }
                        let pr = &mut s.shell.project;
                        if task {
                            pr.task = choice
                        } else {
                            pr.group = group
                        }
                        pr.catalog.picker = None;
                        cx.notify()
                    })
                    .when(i == pr.catalog.picker_index, |d| d.bg(rgb(p.hover)))
                    .debug_selector(move || format!("{id}-{i}"))
                    .child(
                        Icon::new(if i == selected {
                            IconName::Check
                        } else {
                            IconName::Minus
                        })
                        .size(px(13.)),
                    )
                    .child(div().flex_1().truncate().child(label)),
                )
            }
            picker = picker.child(
                deferred(
                    div()
                        .absolute()
                        .left_0()
                        .w(px(if task { 280. } else { 220. }))
                        .max_w_full()
                        .when(task, |el| el.top(px(34.)))
                        .when(!task, |el| el.bottom(px(34.)))
                        .occlude()
                        .on_mouse_down_out(cx.listener(move |s, _, _, cx| {
                            if s.shell.project.catalog.picker == Some(which) {
                                s.shell.project.catalog.picker = None;
                                cx.notify()
                            }
                        }))
                        .child(list),
                )
                .with_priority(2),
            );
        }
        picker
    }
    pub(in crate::ui::shell) fn project_form(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        if self.shell.project.catalog.groups {
            return self.manage_groups(p, cx);
        }
        let pr = &self.shell.project;
        let create = pr.creating;
        let busy = self.shell.working;
        let task = pr.task;
        let submit = self.can_submit_project(cx);
        let mut form = stack().flex_none().gap(px(16.)).p(px(16.)).child(
            row()
                .child(
                    heading(if create {
                        l.t("新建项目", "New project")
                    } else {
                        l.t("编辑项目", "Edit project")
                    })
                    .flex_1(),
                )
                .child(
                    ctl("project-form-close", "", false, cx, |s, w, cx| {
                        s.close_project_form(w, cx)
                    })
                    .w(px(26.))
                    .px_0()
                    .child(Icon::new(IconName::Close).size(px(14.))),
                ),
        );
        if create {
            let (_, desc, next) = task_text(task.unwrap_or_default(), l);
            form = form.child(
                stack()
                    .gap_2()
                    .child(
                        heading(l.t("你想制作什么？", "What would you like to create?"))
                            .text_size(px(13.)),
                    )
                    .child(self.form_picker(Picker::Task, p, cx))
                    .child(
                        stack()
                            .gap_1()
                            .border_l_2()
                            .border_color(rgb(p.primary))
                            .pl_2()
                            .child(desc)
                            .when(!next.is_empty(), |d| d.child(muted(p, next))),
                    ),
            );
        }
        for (i, (label, input, required)) in [
            (l.t("项目名称", "Project name"), &self.shell.target, true),
            (
                l.t("作者", "Author"),
                &self.shell.author,
                matches!(task, Some("map" | "assets")),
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
            if i == 1 && !create {
                continue;
            }
            let hint = if required {
                l.t("（必填）", "(required)")
            } else {
                l.t("（可选）", "(optional)")
            };
            form=form.child(stack().gap_1().flex_none().child(muted(p,format!("{label} {hint}")))
                .child(Input::new(input).disabled(busy).when(i==2,|v|v.h(px(58.))))
                .when(i==0,|d|d.child(muted(p,l.t("名称同时用作项目文件夹名（改名会同步磁盘）","The name is also used for the project folder. Renaming it updates the folder on disk.")))));
        }
        form = form.child(
            stack()
                .gap_1()
                .child(muted(p, l.t("分组", "Group")))
                .child(self.form_picker(Picker::Group, p, cx)),
        );
        if let Some(edit) = &pr.editing {
            let mut statuses = row().gap_2();
            for status_id in ["active", "released", "archived"] {
                statuses = statuses.child(
                    ctl(
                        status_id,
                        status(status_id, l),
                        edit.status == status_id,
                        cx,
                        move |s, _, cx| {
                            if !s.shell.working
                                && let Some(edit) = &mut s.shell.project.editing
                            {
                                edit.status = status_id.to_owned();
                                cx.notify()
                            }
                        },
                    )
                    .flex_1(),
                );
            }
            form = form.child(
                stack()
                    .gap_1()
                    .child(muted(p, l.t("状态", "Status")))
                    .child(statuses),
            );
        }
        if let Some(error) = &self.failed {
            form = form.child(muted(p, error.clone()).text_color(rgb(p.danger)))
        }
        if create && task.is_none() {
            form = form.child(muted(p, l.t("请先选择创作任务。", "Choose a task first.")))
        }
        let button = if busy {
            l.t("加载中…", "Loading…")
        } else if create {
            l.t("创建项目", "Create project")
        } else {
            l.t("保存", "Save")
        };
        form = form.child(
            row()
                .justify_end()
                .child(ctl(
                    "cancel-project",
                    l.t("取消", "Cancel"),
                    false,
                    cx,
                    |s, w, cx| s.close_project_form(w, cx),
                ))
                .child(
                    ctl("save-project", button, true, cx, |s, w, cx| {
                        s.submit_project_form(w, cx)
                    })
                    .debug_selector(|| "submit-project".into())
                    .child(Icon::new(IconName::Check).size(px(14.)))
                    .flex_row_reverse()
                    .when(!submit, |d| d.opacity(0.55)),
                ),
        );
        self.studio_sheet(form, "project-form-sheet", p, cx)
    }
    fn studio_sheet(
        &self,
        form: Div,
        selector: &'static str,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        div()
            .absolute()
            .inset_0()
            .flex()
            .occlude()
            .bg(rgba(0x00000066))
            .child(
                div()
                    .id("form-mask")
                    .flex_1()
                    .h_full()
                    .on_click(cx.listener(|s, _, w, cx| s.close_project_form(w, cx))),
            )
            .child(
                stack()
                    .id("project-form")
                    .debug_selector(move || selector.into())
                    .h_full()
                    .w(px(360.))
                    .max_w(relative(0.92))
                    .bg(rgb(p.surface))
                    .border_l_1()
                    .border_color(rgb(p.line))
                    .shadow_xl()
                    .overflow_y_scroll()
                    .child(form),
            )
    }
    pub(in crate::ui::shell) fn remove_selected_project(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(project) = self.shell.project.selected.clone() {
            self.confirm_project_removal(project, w, cx)
        }
    }
    fn submit_group(&mut self, rename: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let (id, input) = if rename {
            let Some((id, input)) = &self.shell.project.catalog.rename else {
                return;
            };
            (Some(*id), input)
        } else {
            (None, &self.shell.group_input)
        };
        let name = val(input, cx).trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.failed = None;
        let window = w.window_handle();
        self.service(
            cx,
            move |a| {
                a.block_on(async {
                    if let Some(id) = id {
                        mod_group_rename(&a.state, ModGroupRenameRequest { id, name }).await?;
                    } else {
                        mod_group_create(&a.state, ModGroupNameRequest { name }).await?;
                    }
                    Ok(())
                })
            },
            move |s, _, cx| {
                if id.is_some() {
                    s.shell.project.catalog.rename = None;
                } else {
                    let input = s.shell.group_input.clone();
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, w, cx| {
                            input.update(cx, |v, cx| v.set_value("", w, cx))
                        });
                    });
                }
                s.refresh(cx);
            },
        );
    }
    fn manage_groups(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let busy = self.shell.working;
        let mut list = stack().flex_none().gap_1();
        if self.shell.desk.groups.is_empty() {
            list = list.child(
                muted(
                    p,
                    l.t(
                        "还没有分组——用上方输入框创建第一个。",
                        "No groups yet — create the first one via the input above.",
                    ),
                )
                .debug_selector(|| "group-empty".into()),
            );
        }
        for (i, g) in self.shell.desk.groups.iter().enumerate() {
            let selected = g.id;
            let name = g.name.clone();
            let count = self
                .shell
                .desk
                .projects
                .iter()
                .filter(|p| p.group_id == Some(selected))
                .count();
            let line = row()
                .flex_none()
                .min_h(px(40.))
                .gap_1()
                .border_b_1()
                .border_color(rgb(p.line));
            if let Some((id, input)) = &self.shell.project.catalog.rename
                && *id == selected
            {
                list = list.child(
                    line.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .debug_selector(|| "group-rename-input".into())
                            .child(Input::new(input).disabled(busy)),
                    )
                    .child(
                        ctl("group-apply", "", false, cx, |s, w, cx| {
                            s.submit_group(true, w, cx)
                        })
                        .child(Icon::new(IconName::Check).size(px(14.)))
                        .debug_selector(|| "group-apply".into()),
                    )
                    .child(
                        ctl("group-cancel", "", false, cx, |s, _, cx| {
                            s.shell.project.catalog.rename = None;
                            cx.notify()
                        })
                        .child(Icon::new(IconName::Close).size(px(14.)))
                        .debug_selector(|| "group-cancel".into()),
                    ),
                );
                continue;
            }
            list = list.child(
                line.child(div().flex_1().min_w_0().truncate().child(g.name.clone()))
                    .child(muted(p, count.to_string()))
                    .child(
                        ctl(("group-rename", i), "", false, cx, move |s, w, cx| {
                            if s.shell.working {
                                return;
                            }
                            let input = field(w, cx, name.clone());
                            input.update(cx, |v, cx| v.focus(w, cx));
                            s.shell.project.catalog.rename = Some((selected, input));
                            cx.notify()
                        })
                        .child(Icon::default().path("lucide/Pencil.svg").size(px(14.)))
                        .debug_selector(move || format!("group-rename-{i}")),
                    )
                    .child(
                        ctl(("group-remove", i), "", false, cx, move |s, w, cx| {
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
                        })
                        .child(Icon::new(IconName::Delete).size(px(14.)))
                        .debug_selector(move || format!("group-remove-{i}")),
                    ),
            );
        }
        let ready = !busy && !val(&self.shell.group_input, cx).trim().is_empty();
        let form = stack()
            .flex_none()
            .gap(px(16.))
            .p(px(16.))
            .child(
                row()
                    .child(heading(l.t("分组管理", "Manage groups")).flex_1())
                    .child(
                        ctl("group-finish", "", false, cx, |s, w, cx| {
                            s.close_project_form(w, cx)
                        })
                        .child(Icon::new(IconName::Close).size(px(14.)))
                        .debug_selector(|| "group-finish".into()),
                    ),
            )
            .child(
                row()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .debug_selector(|| "group-create-input".into())
                            .child(Input::new(&self.shell.group_input).disabled(busy)),
                    )
                    .child(
                        ctl(
                            "group-submit",
                            l.t("新建分组", "Create group"),
                            true,
                            cx,
                            |s, w, cx| s.submit_group(false, w, cx),
                        )
                        .child(Icon::new(IconName::Plus).size(px(13.)))
                        .flex_row_reverse()
                        .when(!ready, |d| d.opacity(0.55))
                        .debug_selector(|| "group-submit".into()),
                    ),
            )
            .when_some(self.failed.clone(), |v, reason| {
                v.child(muted(p, reason).text_color(rgb(p.danger)))
            })
            .child(list)
            .child(muted(
                p,
                l.t(
                    "删除分组只移除分组本身，不影响项目。",
                    "Deleting a group only removes the group itself. Projects are untouched.",
                ),
            ));
        self.studio_sheet(form, "group-manager-sheet", p, cx)
    }
}
#[cfg(test)]
mod tests {
    use super::valid;
    #[test]
    fn project_task_requirements_match_the_form() {
        assert!(!valid(None, "Title", "A", "D"));
        for kind in [
            "code",
            "gameplay",
            "numeric_tuning",
            "vanilla_variant",
            "unknown",
        ] {
            assert!(!valid(Some(kind), "Title", "Author", "Description"));
        }
        assert_eq!(
            super::TASKS,
            [
                "assets",
                "picture_filter",
                "camera",
                "map",
                "map_resources",
                "road"
            ]
        );
        assert!(!valid(Some("map"), "Title", " ", ""));
        assert!(valid(Some("map"), "Title", "A", ""));
        assert!(!valid(Some("assets"), "Title", "A", ""));
        assert!(valid(Some("assets"), "Title", "A", "D"));
        assert!(valid(Some("camera"), "Title", "", ""));
    }
}
