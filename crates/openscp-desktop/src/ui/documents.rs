//! WorkspaceTree, DocumentTabs and DocumentStatusBar share one editor per
//! open path. The session file contains paths only, never draft text.
use super::*;
use serde_json::{Value, json};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Documents {
    tabs: Vec<Tab>,
    selected: String,
    active: String,
    targets_open: bool,
    session: Option<(PathBuf, String)>,
    pub(super) loaded: bool,
    pub(super) restore: Vec<Draft>,
    action: Option<Operation>,
}
struct Tab {
    buffer: Buffer,
    loading: bool,
    error: Option<String>,
    preview: bool,
}
impl Tab {
    fn path(&self) -> &str {
        &self.buffer.original.path
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Operation {
    File,
    Folder,
    Rename,
    Move,
}
impl Operation {
    fn title(self, l: Locale) -> &'static str {
        match self {
            Self::File => l.t("新建 Markdown 文件", "New Markdown file"),
            Self::Folder => l.t("新建文件夹", "New folder"),
            Self::Rename => l.t("重命名", "Rename"),
            Self::Move => l.t("移动到目标文件夹", "Move to target folder"),
        }
    }
}
fn parent(path: &str) -> &str {
    path.rsplit_once('/')
        .map(|(dir, _)| dir)
        .unwrap_or_default()
}
fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}
fn child(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}
fn inside(path: &str, dir: &str) -> bool {
    path == dir
        || path
            .strip_prefix(dir)
            .is_some_and(|tail| tail.starts_with('/'))
}
fn rebase(path: &mut String, from: &str, to: &str) {
    if inside(path, from) {
        path.replace_range(..from.len(), to)
    }
}
impl Desk {
    pub(in crate::ui::shell) fn documents_changed(&self, cx: &App) -> bool {
        self.tabs.tabs.iter().any(|t| t.buffer.changed(cx))
    }
}
impl Documents {
    pub(super) async fn read(
        &mut self,
        a: &Services,
        root: Option<&str>,
        entries: &[WorkspaceEntry],
    ) {
        self.loaded = true;
        let Some(root) = root else { return };
        let Ok(dir) = a.handle().path().app_local_data_dir() else {
            return;
        };
        let file = dir.join("desktop-document-tabs.json");
        self.session = Some((file.clone(), root.to_string()));
        let Some(data) = std::fs::read(file)
            .ok()
            .and_then(|v| serde_json::from_slice::<Value>(&v).ok())
        else {
            return;
        };
        if data["root"] != root {
            return;
        }
        let Some(paths) = data["paths"].as_array() else {
            return;
        };
        let mut allowed: HashSet<_> = entries
            .iter()
            .filter(|e| e.kind != "folder")
            .map(|e| e.relative_path.as_str())
            .collect();
        for path in paths.iter().filter_map(Value::as_str) {
            if allowed.remove(path)
                && let Ok(doc) = workspace_read_markdown(
                    &a.state,
                    RelativePathRequest {
                        relative_path: path.into(),
                    },
                )
                .await
            {
                self.restore.push(Draft::doc(doc))
            }
        }
        self.selected = data["activePath"].as_str().unwrap_or_default().into();
    }
    pub(super) fn finish_action(&mut self) {
        self.action = None;
    }
    pub(super) fn persist(&self) {
        let Some((file, root)) = &self.session else {
            return;
        };
        let session = json!({"root":root,"paths":self.tabs.iter().map(Tab::path).collect::<Vec<_>>(),"activePath":self.active});
        let _ = openscp_project::write_atomic(file, session.to_string().as_bytes(), true);
    }
    pub(super) fn reveal(&self, strip: &ScrollHandle) {
        if let Some(index) = self.tabs.iter().position(|t| t.path() == self.active) {
            strip.scroll_to_item(index);
        }
    }
    pub(super) fn select_new(&mut self) {
        self.selected = self.active.clone()
    }
    pub(super) fn select_restored(&mut self) {
        if self.tabs.iter().any(|t| t.path() == self.selected) {
            self.active = self.selected.clone()
        }
        self.selected = self.active.clone();
    }
    pub(super) fn install(&mut self, buffer: Buffer) {
        self.active = buffer.original.path.clone();
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.path() == self.active) {
            if tab.loading {
                tab.buffer = buffer;
                tab.loading = false;
                tab.error = None;
            }
        } else {
            self.tabs.push(Tab {
                buffer,
                preview: false,
                loading: false,
                error: None,
            })
        }
        self.action = None;
    }
    #[cfg(all(feature = "shell-smoke", debug_assertions, windows))]
    pub(super) fn previewing(&self) -> bool {
        self.tabs
            .iter()
            .any(|v| v.path() == self.active && v.preview)
    }
    pub(super) fn current(&self) -> Option<&Buffer> {
        self.tabs
            .iter()
            .find(|t| t.path() == self.active)
            .map(|t| &t.buffer)
    }
    pub(super) fn failed(&mut self, path: &str, message: String) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.path() == path) {
            tab.loading = false;
            tab.error = Some(message);
        }
    }
    pub(super) fn saved(&mut self, d: Draft) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.path() == d.path) {
            tab.error = None;
            tab.buffer.original = d
        }
    }
    fn rebase(&mut self, from: &str, to: &str) {
        rebase(&mut self.selected, from, to);
        rebase(&mut self.active, from, to);
        for t in &mut self.tabs {
            rebase(&mut t.buffer.original.path, from, to)
        }
        self.action = None;
        self.persist()
    }
}
impl Studio {
    pub(super) fn guard_root(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        op: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if self.shell.working {
            return;
        }
        if !self.shell.desk.documents_changed(cx) {
            return self.guard(w, cx, op);
        }
        let l = self.language;
        let answer = w.prompt(
            PromptLevel::Warning,
            l.t(
                "放弃所有未保存的文档修改？",
                "Discard all unsaved document edits?",
            ),
            None,
            &[l.t("取消", "Cancel"), l.t("放弃修改", "Discard")],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update_in(cx, |s, w, cx| {
                    if matches!(
                        s.shell.buffer.as_ref().map(|b| &b.original.file),
                        Some(File::Markdown)
                    ) {
                        s.shell.buffer = None
                    }
                    s.shell.desk.tabs = Default::default();
                    s.guard(w, cx, op)
                });
            }
        })
        .detach()
    }
    pub(super) fn activate_document(
        &mut self,
        path: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shell.working {
            return;
        }
        let tabs = &mut self.shell.desk.tabs;
        tabs.selected = path.clone();
        tabs.action = None;
        if let Some(tab) = tabs.tabs.iter().find(|t| t.path() == path) {
            tabs.active = path;
            if !tab.preview {
                tab.buffer.input.update(cx, |v, cx| v.focus(w, cx));
            } else {
                self.focus.focus(w);
            }
            tabs.reveal(&self.shell.document_strip);
            if self
                .shell
                .buffer
                .as_ref()
                .is_none_or(|b| matches!(b.original.file, File::Markdown))
            {
                self.shell.buffer = Some(tab.buffer.clone())
            }
            tabs.persist();
            cx.notify()
        } else {
            self.guard(w, cx, move |s, w, cx| {
                // Open a tab immediately, including when a stale index points
                // at a missing file. Never expose its empty buffer for writing.
                s.shell.desk.pending = Some(Draft {
                    file: File::Markdown,
                    path: path.clone(),
                    text: String::new(),
                    revision: String::new(),
                });
                s.mount_buffer(w, cx);
                if let Some(tab) = s.shell.desk.tabs.tabs.iter_mut().find(|t| t.path() == path) {
                    tab.loading = true;
                }
                let relative_path = path.clone();
                s.read_service(
                    cx,
                    move |a| {
                        Ok(a.block_on(workspace_read_markdown(
                            &a.state,
                            RelativePathRequest { relative_path },
                        )))
                    },
                    move |s, result, _| match result {
                        Ok(doc) => s.shell.desk.pending = Some(Draft::doc(doc)),
                        Err(e) => s.shell.desk.tabs.failed(&path, error_text(e)),
                    },
                );
            })
        }
    }
    fn drop_document(&mut self, path: &str, cx: &mut Context<Self>) {
        let tabs = &mut self.shell.desk.tabs;
        let Some(i) = tabs.tabs.iter().position(|t| t.path() == path) else {
            return;
        };
        tabs.tabs.remove(i);
        if tabs.active == path {
            tabs.active = tabs
                .tabs
                .get(i)
                .or_else(|| tabs.tabs.last())
                .map(Tab::path)
                .unwrap_or_default()
                .into()
        }
        tabs.reveal(&self.shell.document_strip);
        if tabs.selected == path {
            tabs.selected = tabs.active.clone()
        }
        if self
            .shell
            .buffer
            .as_ref()
            .is_some_and(|b| matches!(b.original.file, File::Markdown) && b.original.path == path)
        {
            self.shell.buffer = tabs.current().cloned()
        }
        tabs.persist();
        cx.notify()
    }
    pub(super) fn close_document(&mut self, path: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        if !self
            .shell
            .desk
            .tabs
            .tabs
            .iter()
            .any(|t| t.path() == path && t.buffer.changed(cx))
        {
            return self.drop_document(&path, cx);
        }
        let l = self.language;
        let answer = w.prompt(
            PromptLevel::Warning,
            &if l.0 {
                format!(
                    "\"{}\" has unsaved changes that will be lost. Close anyway?",
                    name(&path)
                )
            } else {
                format!("「{}」有未保存的修改，关闭后将丢失。", name(&path))
            },
            Some(&path),
            &[l.t("继续编辑", "Keep editing"), l.t("放弃修改", "Discard")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if let Ok(1) = answer.await {
                let _ = this.update(cx, |s, cx| s.drop_document(&path, cx));
            }
        })
        .detach()
    }
    fn begin_document(&mut self, op: Operation, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let d = &mut self.shell.desk;
        let tabs = &mut d.tabs;
        let path = &tabs.selected;
        let folder = d
            .docs
            .iter()
            .any(|e| e.kind == "folder" && e.relative_path == *path);
        let text = match op {
            Operation::File => self.language.t("未命名.md", "Untitled.md").to_owned(),
            Operation::Folder => String::new(),
            Operation::Move if folder => String::new(),
            Operation::Move => parent(path).to_owned(),
            Operation::Rename => name(path).to_owned(),
        };
        tabs.targets_open = false;
        self.failed = None;
        tabs.action = Some(op);
        self.shell.name = field(w, cx, text);
        self.shell.name.update(cx, |v, cx| v.focus(w, cx));
        cx.notify()
    }
    fn apply_document(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.shell.desk.tabs.action else {
            return;
        };
        if self.shell.working {
            return;
        }
        let input = val(&self.shell.name, cx);
        let label = input.trim();
        if action != Operation::Move {
            if label.is_empty() {
                return;
            }
            if label.contains(['/', '\\']) || matches!(label, "." | "..") {
                self.failed = Some(
                    self.language
                        .t("名称中不能包含路径。", "Enter a name without a path.")
                        .to_owned(),
                );
                cx.notify();
                return;
            }
        }
        match action {
            Operation::File | Operation::Folder => {
                let path = child(&self.shell.desk.tabs.selected, label);
                self.guard(w, cx, move |s, _, cx| {
                    s.create_entry_at(action == Operation::Folder, path, cx)
                })
            }
            Operation::Move | Operation::Rename => {
                self.organize_doc(action == Operation::Rename, cx)
            }
        }
    }
    pub(in crate::ui::shell) fn organize_doc(&mut self, rename: bool, cx: &mut Context<Self>) {
        let tabs = &self.shell.desk.tabs;
        let from = if tabs.action.is_some() {
            tabs.selected.clone()
        } else {
            tabs.active.clone()
        };
        if from.is_empty() {
            return;
        }
        let folder = self
            .shell
            .desk
            .docs
            .iter()
            .any(|e| e.kind == "folder" && e.relative_path == from);
        let mut dest = val(&self.shell.name, cx).trim().replace('\\', "/");
        if rename && !folder && !dest.to_lowercase().ends_with(".md") {
            dest.push_str(".md")
        }
        let to = if rename {
            child(parent(&from), &dest)
        } else {
            child(&dest, name(&from))
        };
        let relative_path = from.clone();
        self.service(
            cx,
            move |a| {
                a.block_on(async {
                    if rename {
                        workspace_rename(
                            &a.state,
                            RenameRequest {
                                relative_path,
                                new_name: dest,
                            },
                        )
                        .await
                    } else {
                        workspace_move(
                            &a.state,
                            MoveRequest {
                                relative_path,
                                target_directory: dest,
                            },
                        )
                        .await
                    }
                })
            },
            move |s, entries, _| {
                s.shell.desk.docs = entries;
                s.shell.desk.tabs.rebase(&from, &to);
                if let Some(b) = &mut s.shell.buffer
                    && matches!(b.original.file, File::Markdown)
                {
                    rebase(&mut b.original.path, &from, &to)
                }
                s.saved = true
            },
        )
    }
    fn sync_documents(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.guard_root(w, cx, |s, _, cx| {
            s.shell.desk.documents_syncing = true;
            s.service(
                cx,
                |a| Ok(a.block_on(workspace_sync_legacy(&a.state))),
                |s, result, cx| {
                    s.shell.desk.documents_syncing = false;
                    let outcome = match result {
                        Ok(v) => v,
                        Err(e) => {
                            s.failed = Some(error_text(e));
                            return;
                        }
                    };
                    if outcome.copied_count > 0 {
                        s.shell.desk.synced_documents = Some(outcome.copied_count);
                        cx.spawn(async move |this, cx| {
                            cx.background_executor()
                                .timer(std::time::Duration::from_secs(3))
                                .await;
                            let _ = this.update(cx, |s, cx| {
                                s.shell.desk.synced_documents = None;
                                cx.notify()
                            });
                        })
                        .detach();
                    }
                    s.shell.desk.tabs = Default::default();
                    if matches!(
                        s.shell.buffer.as_ref().map(|b| &b.original.file),
                        Some(File::Markdown)
                    ) {
                        s.shell.buffer = None
                    }
                    s.read_desk(cx)
                },
            )
        })
    }
}

#[cfg(all(
    test,
    feature = "overview-tests",
    feature = "shell-smoke",
    debug_assertions
))]
#[path = "document_headless.rs"]
mod document_headless;
#[path = "document_tree.rs"]
mod document_tree;

impl Studio {
    pub(super) fn documents_view(&self, p: Palette, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let l = p.language;
        let d = &self.shell.desk;
        let docs = &d.tabs;
        if docs.loaded && d.workspace.is_none() {
            return div().flex().flex_1().items_center().justify_center().child(
                row().max_w(px(760.)).mx_4().p(px(24.)).gap(px(12.)).bg(rgb(p.surface)).rounded(crate::ui::control_radius()).border_1().border_color(rgb(p.line))
                .child(row().size(px(42.)).flex_none().justify_center().bg(rgb(p.active)).rounded(crate::ui::control_radius()).text_color(rgb(p.primary)).child(lucide("FolderPlus").size(px(22.))))
                .child(stack().flex_1().gap_1().child(heading(l.t("内部文档目录不可用","Managed documents folder unavailable"))).child(muted(p,l.t("文档目录由应用在安装（首次启动）时自动创建于安装目录下；当前不可用，请检查应用数据目录权限后重启。","The documents folder is created automatically next to the app on first run; it is currently unavailable. Check the app data directory permissions and restart.")))));
        }
        let mut tabs = row()
            .id("document-tabs")
            .track_scroll(&self.shell.document_strip)
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .gap_0();
        let elevated = rgb(if p.dark { 0x182542 } else { 0xfbfcfe });
        for (i, t) in docs.tabs.iter().enumerate() {
            let path = t.path().to_string();
            let tooltip = path.clone();
            let middle = path.clone();
            let close = path.clone();
            let active = path == docs.active;
            let loading = t.loading;
            let changed = t.buffer.changed(cx);
            let title = cx
                .text_system()
                .line_wrapper(font("Segoe UI"), px(12.))
                .truncate_line(
                    name(&path).to_owned().into(),
                    px(if changed { 154. } else { 166. }),
                    "…",
                    &mut Vec::new(),
                );
            let close_tip = format!("{} · {}", name(&path), l.t("关闭页签", "Close tab"));
            tabs = tabs.child(
                row()
                    .relative()
                    .id(("document-tab", i))
                    .flex_none()
                    .max_w(px(220.))
                    .gap_0()
                    .h(px(34.))
                    .text_size(px(12.))
                    .border_r_1()
                    .border_color(rgb(p.line))
                    .text_color(rgb(if active { p.ink } else { p.muted }))
                    .when(!active, |d| {
                        d.hover(move |d| d.bg(rgb(p.hover)).text_color(rgb(p.ink)))
                    })
                    .when(active, |d| {
                        d.bg(elevated).font_weight(FontWeight::SEMIBOLD).child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top_0()
                                .h(px(2.))
                                .bg(rgb(p.primary)),
                        )
                    })
                    .child(
                        row()
                            .id(("document-main", i))
                            .debug_selector(move || format!("doc-tab-{i}"))
                            .h_full()
                            .min_w_0()
                            .gap(px(6.))
                            .pl(px(12.))
                            .pr(px(4.))
                            .cursor_pointer().map(crate::ui::pressable)
                            .when(changed, |d| {
                                d.child(
                                    div()
                                        .size(px(6.))
                                        .rounded(gpui::px(2.))
                                        .flex_none()
                                        .bg(rgb(p.primary)),
                                )
                            })
                            .when(loading, |d| d.child(lucide("LoaderCircle").size(px(12.))))
                            .child(div().whitespace_nowrap().overflow_hidden().child(title))
                            .tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(tooltip.clone()).rounded(crate::ui::control_radius()).build(w, cx)
                            })
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(move |s, _, w, cx| {
                                    w.prevent_default();
                                    cx.stop_propagation();
                                    s.close_document(middle.clone(), w, cx);
                                }),
                            )
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.activate_document(path.clone(), w, cx)
                            })),
                    )
                    .child(
                        row()
                            .id(("close-document", i))
                            .size(px(20.))
                            .mr(px(6.))
                            .justify_center()
                            .flex_none()
                            .cursor_pointer().map(crate::ui::pressable)
                            .rounded(px(3.))
                            .text_color(rgb(if p.dark { 0x78899f } else { 0x52667d }))
                            .hover(move |d| d.text_color(rgb(p.ink)).bg(rgba((p.ink << 8) | 36)))
                            .tooltip(move |w, cx| {
                                gpui_component::tooltip::Tooltip::new(close_tip.clone()).rounded(crate::ui::control_radius())
                                    .build(w, cx)
                            })
                            .child(lucide("X").size(px(12.)))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.close_document(close.clone(), w, cx)
                            })),
                    ),
            );
        }
        let mut top = row()
            .bg(rgb(p.surface))
            .border_b_1()
            .border_color(rgb(p.line))
            .h(px(35.))
            .pr(px(8.))
            .gap(px(6.))
            .flex_none()
            .child(tabs);
        let mut status = row()
            .h(px(28.))
            .px_3()
            .flex_none()
            .bg(rgb(p.surface))
            .border_t_1()
            .border_color(rgb(p.line));
        let mut body = stack().flex_1();
        if let Some(t) = docs.tabs.iter().find(|t| t.path() == docs.active) {
            let b = &t.buffer;
            let text = b.input.read(cx).value();
            let dirty = b.changed(cx);
            let mut modes = row()
                .gap_0()
                .rounded(px(3.))
                .overflow_hidden()
                .flex_none()
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.hover));
            for (i, mode, title, icon) in [
                (0usize, false, l.t("编辑", "Edit"), "Pencil"),
                (1, true, l.t("预览", "Preview"), "Eye"),
            ] {
                modes = modes.child(
                    row()
                        .id(("document-mode", i))
                        .debug_selector(move || {
                            if mode {
                                "preview-tab".into()
                            } else {
                                "edit-tab".into()
                            }
                        })
                        .cursor_pointer().map(crate::ui::pressable)
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.muted))
                        .gap(px(5.))
                        .h(px(24.))
                        .px(px(9.))
                        .when(t.preview == mode, |d| d.bg(elevated).text_color(rgb(p.ink)))
                        .hover(move |d| d.text_color(rgb(p.ink)))
                        .child(lucide(icon).size(px(13.)))
                        .child(title)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let tabs = &mut s.shell.desk.tabs;
                            if let Some(t) = tabs.tabs.iter_mut().find(|t| t.path() == tabs.active)
                            {
                                t.preview = mode;
                                if !mode {
                                    t.buffer.input.update(cx, |v, cx| v.focus(w, cx));
                                }
                            }
                            cx.notify();
                        })),
                );
            }
            top = top.child(modes).child(
                row()
                    .id("document-save")
                    .debug_selector(|| "doc-save".into())
                    .flex_none()
                    .gap(px(5.))
                    .h(px(26.))
                    .px(px(8.))
                    .bg(rgb(p.primary))
                    .rounded(px(3.))
                    .text_size(px(12.))
                    .whitespace_nowrap()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0xffffff))
                    .child(lucide("Save").size(px(13.)))
                    .child(l.t("保存 Markdown", "Save Markdown"))
                    .tooltip(move |w, cx| {
                        gpui_component::tooltip::Tooltip::new(
                            l.t("保存（Ctrl+S）", "Save (Ctrl+S)"),
                        ).rounded(crate::ui::control_radius())
                        .build(w, cx)
                    })
                    .when(!dirty || self.shell.working, |d| d.opacity(0.45))
                    .when(dirty && !self.shell.working, |d| {
                        d.cursor_pointer().map(crate::ui::pressable)
                            .on_click(cx.listener(|s, _, _, cx| s.save_text(cx)))
                    }),
            );
            if let Some(error) = &t.error {
                body = body.child(
                    crate::ui::feedback::banner(p, &error)
                        .debug_selector(|| "doc-error".into())
                        .px(px(14.))
                        .pt(px(10.))
                        .text_color(rgb(p.danger)),
                );
            }
            if t.loading {
                body = body.child(
                    row()
                        .p_3()
                        .child(lucide("LoaderCircle").size(px(14.)))
                        .child(l.t("加载中…", "Loading…")),
                );
            } else if b.original.revision.is_empty() && t.error.is_some() {
                // The load failed. Keep the failure attached to this tab.
            } else if t.preview {
                body = body.child(preview::render(p, t.path(), text.clone(), w, cx));
            } else {
                body = body
                    .child(markdown::toolbar(p, markdown::unclosed(&text), cx))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .max_w(px(880.))
                            .mx_auto()
                            .font_family("Consolas")
                            .text_size(px(13.))
                            .line_height(px(22.75))
                            .p(px(16.))
                            .pb(px(24.))
                            .capture_key_down(
                                cx.listener(|s, e: &KeyDownEvent, w, cx| s.markdown_key(e, w, cx)),
                            )
                            .child(
                                Input::new(&b.input)
                                    .disabled(self.shell.working)
                                    .h_full()
                                    .appearance(false),
                            ),
                    );
            }
            let (words, chars) = markdown::counts(&text);
            let path = t.path().to_owned();
            status = status
                .child(
                    div()
                        .id("document-path")
                        .flex_1()
                        .min_w_0()
                        .child(muted(p, path.clone()).truncate())
                        .tooltip(move |w, cx| {
                            gpui_component::tooltip::Tooltip::new(path.clone()).rounded(crate::ui::control_radius()).build(w, cx)
                        }),
                )
                .when(dirty, |r| {
                    r.child(
                        muted(p, l.t("未保存", "Unsaved"))
                            .text_color(rgb(p.primary))
                            .bg(rgb(p.active))
                            .px(px(8.))
                            .py(px(1.))
                            .rounded(gpui::px(2.))
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                })
                .child(muted(
                    p,
                    format!(
                        "{} {}   ·   {} {}",
                        words,
                        l.t("个词", "words"),
                        chars,
                        l.t("个字符", "characters")
                    ),
                ))
        } else {
            body = body
                .items_center()
                .justify_center()
                .gap_2()
                .child(lucide("FileText").size(px(26.)))
                .child(heading(l.t("没有打开的文档","No document open")))
                .child(muted(
                    p,
                    l.t(
                        "从左侧文档树打开 Markdown 文件，或右键新建。",
                        "Open a Markdown file from the tree on the left, or right-click to create one.",
                    ),
                ));
            status = status
                .child(
                    muted(p, d.workspace.clone().unwrap_or_default())
                        .flex_1()
                        .truncate(),
                )
                .child(muted(p, l.t("0 个词 · 0 个字符", "0 words · 0 characters")))
        }
        div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .when_some(d.synced_documents, |e, count| {
                e.child(deferred(
                    row()
                        .absolute()
                        .right(px(16.))
                        .top(px(16.))
                        .rounded(crate::ui::control_radius())
                        .shadow_md()
                        .border_1()
                        .border_color(rgb(p.line))
                        .bg(rgb(p.surface))
                        .px(px(12.))
                        .py(px(8.))
                        .child(lucide("CircleCheck").size(px(16.)))
                        .child(if l.0 {
                            format!("Synced {count} items to the managed folder")
                        } else {
                            format!("已同步 {count} 项到内部目录")
                        }),
                ))
            })
            .child(document_tree::tree(d, p, cx))
            .child(
                stack()
                    .flex_1()
                    .child(top)
                    .child(body)
                    .child(status)
                    .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                        if e.keystroke.key == "s"
                            && (e.keystroke.modifiers.control || e.keystroke.modifiers.platform)
                        {
                            s.save_text(cx);
                            cx.stop_propagation()
                        }
                    })),
            )
    }
}
#[cfg(test)]
mod tests {
    use super::{inside, rebase};
    #[test]
    fn renamed_folders_rebase_only_their_own_open_descendants() {
        let mut paths = ["a".to_string(), "a/中文.md".into(), "aa/b.md".into()];
        for p in &mut paths {
            rebase(p, "a", "x/y")
        }
        assert_eq!(paths, ["x/y", "x/y/中文.md", "aa/b.md"]);
        assert!(inside(&paths[1], "x"));
        assert!(!inside(&paths[2], "a"));
    }
}
