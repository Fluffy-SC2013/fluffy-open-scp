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
    collapsed: HashSet<String>,
    session: Option<(PathBuf, String)>,
    pub(super) loaded: bool,
    pub(super) restore: Vec<Draft>,
    action: Option<Operation>,
}
struct Tab {
    buffer: Buffer,
    preview: bool,
}
impl Tab {
    fn path(&self) -> &str {
        &self.buffer.original.path
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Operation {
    File,
    Folder,
    Rename,
    Move,
}
impl Operation {
    fn title(self, l: Locale) -> &'static str {
        match self {
            Self::File => l.t("新建文档", "New document"),
            Self::Folder => l.t("新建目录", "New folder"),
            Self::Rename => l.t("重命名", "Rename"),
            Self::Move => l.t("移动到", "Move to"),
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
    pub(super) fn persist(&self) {
        let Some((file, root)) = &self.session else {
            return;
        };
        let session = json!({"root":root,"paths":self.tabs.iter().map(Tab::path).collect::<Vec<_>>(),"activePath":self.active});
        let _ = openscp_project::write_atomic(file, session.to_string().as_bytes(), true);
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
        if !self.tabs.iter().any(|t| t.path() == self.active) {
            self.tabs.push(Tab {
                buffer,
                preview: false,
            })
        }
        self.action = None;
    }
    pub(super) fn current(&self) -> Option<&Buffer> {
        self.tabs
            .iter()
            .find(|t| t.path() == self.active)
            .map(|t| &t.buffer)
    }
    pub(super) fn saved(&mut self, d: Draft) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.path() == d.path) {
            tab.buffer.original = d
        }
    }
    fn rebase(&mut self, from: &str, to: &str) {
        rebase(&mut self.selected, from, to);
        rebase(&mut self.active, from, to);
        for t in &mut self.tabs {
            rebase(&mut t.buffer.original.path, from, to)
        }
        self.collapsed = self
            .collapsed
            .drain()
            .map(|mut p| {
                rebase(&mut p, from, to);
                p
            })
            .collect();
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
    pub(super) fn activate_document(&mut self, path: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let tabs = &mut self.shell.desk.tabs;
        tabs.selected = path.clone();
        tabs.action = None;
        if let Some(tab) = tabs.tabs.iter().find(|t| t.path() == path) {
            tabs.active = path;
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
            self.guard(w, cx, move |s, _, cx| s.open_text(path, None, cx))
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
            l.t(
                "关闭并放弃文档修改？",
                "Close and discard document changes?",
            ),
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
        let mut dir = if folder { path.as_str() } else { parent(path) };
        let text = match op {
            Operation::File | Operation::Folder => child(dir, ""),
            Operation::Move => {
                dir = parent(path);
                dir.to_owned()
            }
            Operation::Rename => name(path).to_owned(),
        };
        tabs.action = Some(op);
        self.shell.name = field(w, cx, text);
        self.shell.name.update(cx, |v, cx| v.focus(w, cx));
        cx.notify()
    }
    fn apply_document(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self.shell.desk.tabs.action else {
            return;
        };
        match action {
            Operation::File | Operation::Folder => {
                let path = val(&self.shell.name, cx);
                let tabs = &mut self.shell.desk.tabs;
                tabs.collapsed.remove(parent(&path));
                tabs.action = None;
                self.guard(w, cx, move |s, _, cx| {
                    s.create_entry(action == Operation::Folder, cx)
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
            s.service(
                cx,
                |a| a.block_on(workspace_sync_legacy(&a.state)),
                |s, _, cx| {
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

fn tree(d: &Desk, entry_name: &Entity<InputState>, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let state = &d.tabs;
    let mut tools = row()
        .h(px(42.))
        .px_2()
        .flex_none()
        .child(heading(l.t("文档", "Documents")).flex_1());
    for (i, op, icon) in [
        (0, Operation::File, IconName::Plus),
        (1, Operation::Folder, IconName::Folder),
    ] {
        tools = tools.child(tool(
            ("doc-tree", i as usize),
            op.title(l),
            Icon::new(icon),
            p,
            cx,
            move |s, w, cx| s.begin_document(op, w, cx),
        ))
    }
    tools = tools.child(tool(
        "document-reload",
        l.t("刷新", "Refresh"),
        lucide("RefreshCw"),
        p,
        cx,
        |s, _, cx| s.read_desk(cx),
    ));
    let mut rail = stack()
        .flex_none()
        .w(px(248.))
        .bg(rgb(p.side))
        .border_r_1()
        .border_color(rgb(p.line))
        .child(tools);
    if let Some(status) = d
        .legacy
        .as_ref()
        .filter(|s| s.legacy_dir.is_some() && s.can_sync)
    {
        rail = rail.child(
            ctl(
                "docs-sync",
                format!(
                    "{}  ·  {}",
                    l.t("同步旧目录", "Sync old directory"),
                    status.pending_count
                ),
                false,
                cx,
                |s, w, cx| s.sync_documents(w, cx),
            )
            .mx_2(),
        )
    }
    if let Some(op) = state.action {
        let mut dialog = stack()
            .gap_2()
            .p_2()
            .bg(rgb(p.surface))
            .flex_none()
            .child(heading(op.title(l)));
        if op == Operation::Move {
            let mut dirs = scroll("document-folders").flex_none().max_h(px(152.));
            let selected = val(entry_name, cx);
            for (i, dir) in std::iter::once("")
                .chain(
                    d.docs
                        .iter()
                        .filter(|e| {
                            e.kind == "folder" && !inside(&e.relative_path, &state.selected)
                        })
                        .map(|e| e.relative_path.as_str()),
                )
                .enumerate()
            {
                let target = dir.to_owned();
                let title = if dir.is_empty() {
                    l.t("根目录", "Workspace root")
                } else {
                    dir
                };
                dirs = dirs.child(
                    item(("move-folder", i), selected == dir, cx, move |s, w, cx| {
                        s.shell.name = field(w, cx, target.clone());
                        cx.notify()
                    })
                    .child(div().truncate().child(title.to_string())),
                )
            }
            dialog = dialog.child(dirs)
        } else {
            dialog = dialog.child(Input::new(entry_name))
        }
        rail = rail.child(
            dialog.child(
                row()
                    .child(ctl(
                        "document-apply",
                        l.t("确定", "Confirm"),
                        true,
                        cx,
                        |s, w, cx| s.apply_document(w, cx),
                    ))
                    .child(ctl(
                        "document-cancel",
                        l.t("取消", "Cancel"),
                        false,
                        cx,
                        |s, _, cx| {
                            s.shell.desk.tabs.action = None;
                            cx.notify()
                        },
                    )),
            ),
        )
    }
    let mut list = scroll("workspace-tree").gap_0().px_1();
    for (i, entry) in d.docs.iter().enumerate() {
        let path = entry.relative_path.as_str();
        if state
            .collapsed
            .iter()
            .any(|dir| dir != path && inside(path, dir))
        {
            continue;
        }
        let depth = path.matches('/').count();
        let folder = entry.kind == "folder";
        let key = path.to_owned();
        let mut tree_item = item(
            ("doc-entry", i),
            path == state.selected,
            cx,
            move |s, w, cx| {
                if s.shell.working {
                    return;
                }
                if folder {
                    let t = &mut s.shell.desk.tabs;
                    t.action = None;
                    t.selected = key.clone();
                    if !t.collapsed.remove(&key) {
                        t.collapsed.insert(key.clone());
                    }
                    cx.notify()
                } else {
                    s.activate_document(key.clone(), w, cx)
                }
            },
        )
        .pl(px(7. + 14. * depth.min(10) as f32))
        .gap_1()
        .h(px(29.));
        if folder {
            let closed = state.collapsed.contains(path);
            tree_item = tree_item
                .child(
                    Icon::new(if closed {
                        IconName::ChevronRight
                    } else {
                        IconName::ChevronDown
                    })
                    .size(px(12.)),
                )
                .child(
                    Icon::new(if closed {
                        IconName::FolderClosed
                    } else {
                        IconName::FolderOpen
                    })
                    .size(px(14.)),
                )
        } else {
            tree_item = tree_item.child(Icon::new(IconName::File).size(px(14.)).ml_4())
        }
        list = list.child(tree_item.child(div().truncate().child(name(path).to_owned())))
    }
    if d.docs.is_empty() {
        list = list.child(muted(p, l.t("暂无文档", "No documents")).p_2())
    }
    rail = rail.child(list);
    if !state.selected.is_empty() && state.action.is_none() {
        let mut actions = row()
            .p_2()
            .border_t_1()
            .border_color(rgb(p.line))
            .flex_none();
        for (i, op) in [Operation::Rename, Operation::Move].into_iter().enumerate() {
            actions = actions.child(ctl(
                ("doc-op", i),
                op.title(l),
                false,
                cx,
                move |s, w, cx| s.begin_document(op, w, cx),
            ));
        }
        rail = rail.child(actions)
    }
    rail
}
impl Studio {
    pub(super) fn documents_view(&self, p: Palette, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let l = p.language;
        let d = &self.shell.desk;
        let docs = &d.tabs;
        let mut tabs = row()
            .id("document-tabs")
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .gap_0();
        for (i, t) in docs.tabs.iter().enumerate() {
            let path = t.path().to_string();
            let close = path.clone();
            let title = name(&path).to_owned();
            let active = path == docs.active;
            tabs = tabs.child(
                row()
                    .flex_none()
                    .gap_1()
                    .h(px(40.))
                    .px_2()
                    .border_r_1()
                    .border_color(rgb(p.line))
                    .when(active, |d| {
                        d.bg(rgb(p.bg)).border_b_2().border_color(rgb(p.brand))
                    })
                    .child(
                        row()
                            .id(("document-tab", i))
                            .h_full()
                            .cursor_pointer()
                            .gap_1()
                            .child(Icon::new(IconName::File).size(px(14.)))
                            .child(div().truncate().max_w(px(176.)).child(title))
                            .when(t.buffer.changed(cx), |r| {
                                r.child(div().text_color(rgb(p.brand)).child("•"))
                            })
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.activate_document(path.clone(), w, cx)
                            })),
                    )
                    .child(
                        tool(
                            ("close-document", i),
                            l.t("关闭文档", "Close document"),
                            lucide("X"),
                            p,
                            cx,
                            move |s, w, cx| s.close_document(close.clone(), w, cx),
                        )
                        .size(px(20.)),
                    ),
            )
        }
        let mut top = row()
            .bg(rgb(p.surface))
            .border_b_1()
            .border_color(rgb(p.line))
            .h(px(41.))
            .pr_2()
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
            for (i, mode, title) in [
                (0, false, l.t("编辑", "Edit")),
                (1, true, l.t("预览", "Preview")),
            ] {
                top = top.child(
                    ctl(
                        ("document-mode", i as usize),
                        title,
                        false,
                        cx,
                        move |s, _, cx| {
                            let tabs = &mut s.shell.desk.tabs;
                            if let Some(t) = tabs.tabs.iter_mut().find(|t| t.path() == tabs.active)
                            {
                                t.preview = mode
                            }
                            cx.notify()
                        },
                    )
                    .when(t.preview == mode, |d| {
                        d.bg(rgb(p.active)).text_color(rgb(p.brand))
                    }),
                )
            }
            top = top.child(
                ctl(
                    "document-save",
                    l.t("保存", "Save"),
                    true,
                    cx,
                    |s, _, cx| s.save_text(cx),
                )
                .when(!dirty, |d| d.opacity(0.5)),
            );
            if t.preview {
                body = body.child(
                    div().flex_1().min_h_0().p_4().child(
                        gpui_component::text::TextView::markdown(
                            "workspace-preview",
                            text.clone(),
                            w,
                            cx,
                        )
                        .selectable(true)
                        .scrollable(true),
                    ),
                )
            } else {
                body = body.child(markdown::toolbar(p, cx)).child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .px_4()
                        .py_3()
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
                if let Some(n) = markdown::unclosed(&text) {
                    body = body.child(
                        muted(
                            p,
                            format!(
                                "{}  ·  {}",
                                l.t("代码块未闭合，起始行", "Unclosed code block at line"),
                                n
                            ),
                        )
                        .text_color(rgb(p.danger))
                        .mx_3()
                        .mb_2(),
                    )
                }
            }
            let (words, chars) = markdown::counts(&text);
            status = status
                .child(muted(p, t.path().to_owned()).flex_1().truncate())
                .when(dirty, |r| {
                    r.child(muted(p, l.t("未保存", "Unsaved")).text_color(rgb(p.brand)))
                })
                .child(muted(
                    p,
                    format!(
                        "{} {}   ·   {} {}",
                        words,
                        l.t("词", "words"),
                        chars,
                        l.t("字符", "characters")
                    ),
                ))
        } else {
            body = body
                .items_center()
                .justify_center()
                .gap_2()
                .child(Icon::new(IconName::File).size(px(26.)))
                .child(heading(l.t("选择文档", "Select a document")))
                .child(muted(
                    p,
                    l.t(
                        "在左侧打开 Markdown 文件，或新建文档。",
                        "Open a Markdown file in the tree or create a document.",
                    ),
                ));
            status = status.child(muted(p, d.workspace.clone().unwrap_or_default()).truncate())
        }
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(tree(d, &self.shell.name, p, cx))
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
