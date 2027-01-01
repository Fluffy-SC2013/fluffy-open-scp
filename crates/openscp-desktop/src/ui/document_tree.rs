//! WorkspaceTree.vue and the four dialogs in workspace/index.vue.
use super::*;
use gpui_component::{
    menu::{ContextMenuExt, PopupMenuItem},
    tooltip::Tooltip,
};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Root,
    Folder,
    File,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Open,
    Edit(Operation),
}
fn actions(target: Target, l: Locale) -> Vec<(&'static str, Action)> {
    use self::Action::{Edit, Open};
    use Operation::*;
    match target {
        Target::Root => vec![
            (l.t("新建根文件夹", "New root folder"), Edit(Folder)),
            (
                l.t("在根目录新建 Markdown", "New Markdown in root"),
                Edit(File),
            ),
        ],
        Target::Folder => vec![
            (l.t("新建 Markdown", "New Markdown"), Edit(File)),
            (l.t("新建子文件夹", "New subfolder"), Edit(Folder)),
            (l.t("重命名", "Rename"), Edit(Rename)),
            (l.t("移动到…", "Move to…"), Edit(Move)),
        ],
        Target::File => vec![
            (l.t("打开", "Open"), Open),
            (l.t("重命名", "Rename"), Edit(Rename)),
            (l.t("移动到…", "Move to…"), Edit(Move)),
        ],
    }
}
fn rows(entries: &[WorkspaceEntry]) -> Vec<(usize, usize)> {
    let mut children = HashMap::<&str, Vec<usize>>::new();
    for (i, entry) in entries.iter().enumerate() {
        children
            .entry(parent(&entry.relative_path))
            .or_default()
            .push(i);
    }
    let mut rows = Vec::with_capacity(entries.len());
    let mut next = children
        .remove("")
        .unwrap_or_default()
        .into_iter()
        .rev()
        .map(|i| (i, 0))
        .collect::<Vec<_>>();
    while let Some((i, depth)) = next.pop() {
        rows.push((i, depth));
        let entry = &entries[i];
        if entry.kind == "folder"
            && let Some(group) = children.remove(entry.relative_path.as_str())
        {
            next.extend(group.into_iter().rev().map(|i| (i, depth + 1)));
        }
    }
    rows
}
fn menu(
    element: Stateful<Div>,
    target: Target,
    path: String,
    l: Locale,
    cx: &Context<Studio>,
) -> impl IntoElement {
    let owner = cx.weak_entity();
    element.context_menu(move |mut menu, _, _| {
        for (title, action) in actions(target, l) {
            let owner = owner.clone();
            let path = path.clone();
            menu = menu.item(PopupMenuItem::new(title).on_click(move |_, w, cx| {
                let _ = owner.update(cx, |s, cx| {
                    if s.shell.working {
                        return;
                    }
                    match action {
                        Action::Open => s.activate_document(path.clone(), w, cx),
                        Action::Edit(op) => {
                            s.shell.desk.tabs.selected = path.clone();
                            s.begin_document(op, w, cx)
                        }
                    }
                });
            }));
        }
        menu
    })
}
pub(super) fn tree(d: &Desk, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let mut head = row()
        .flex_none()
        .justify_between()
        .px(px(12.))
        .pt(px(8.))
        .pb(px(6.))
        .child(
            div()
                .id("doc-tree-label")
                .text_color(rgb(if p.dark { 0x78899f } else { 0x52667d }))
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(l.t("文档树", "DOCUMENTS"))
                .tooltip(move |w, cx| {
                    Tooltip::new(l.t(
                        "右键空白区或条目可创建、重命名与移动",
                        "Right-click empty space or entries to create, rename, and move",
                    )).rounded(crate::ui::control_radius())
                    .build(w, cx)
                }),
        );
    if let Some(status) = d.legacy.as_ref().filter(|s| s.legacy_dir.is_some()) {
        let count = status.pending_count;
        let title = if d.documents_syncing {
            l.t("同步中…", "Syncing…").to_owned()
        } else if l.0 {
            format!("Sync {count} legacy items")
        } else {
            format!("同步 {count} 项历史数据")
        };
        let hint = if l.0 {
            format!(
                "Copy the previously chosen folder into the app-managed folder ({count} items); the workspace switches automatically afterwards."
            )
        } else {
            format!(
                "把此前手动指定的目录内容拷入应用管理的内部目录（待同步 {count} 项），完成后自动切换。"
            )
        };
        head = head.child(
            row()
                .id("docs-sync")
                .debug_selector(|| "docs-sync".into())
                .min_w_0()
                .text_size(px(12.))
                .gap(px(5.))
                .text_color(rgb(p.muted))
                .rounded(px(4.))
                .px(px(7.))
                .py(px(3.))
                .child(lucide("RefreshCw").size(px(14.)))
                .child(div().truncate().child(title))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).rounded(crate::ui::control_radius()).build(w, cx))
                .when(!status.can_sync || d.documents_syncing, |e| e.opacity(0.5))
                .when(status.can_sync && !d.documents_syncing, |e| {
                    e.hover(move |e| e.bg(rgb(p.active)).text_color(rgb(p.ink)))
                        .cursor_pointer().map(crate::ui::pressable)
                        .on_click(cx.listener(|s, _, w, cx| s.sync_documents(w, cx)))
                }),
        );
    }
    let mut list = scroll("workspace-tree").gap_0();
    for (i, depth) in rows(&d.docs) {
        let entry = &d.docs[i];
        let path = &entry.relative_path;
        let key = path.clone();
        let folder = entry.kind == "folder";
        let target = if folder { Target::Folder } else { Target::File };
        let selected = *path == d.tabs.active;
        let label = name(path).to_owned();
        let item = row()
            .id(("doc-entry", i))
            .debug_selector(|| format!("doc-entry-{path}"))
            .w_full()
            .h(px(28.))
            .flex_none()
            .cursor_pointer().map(crate::ui::pressable)
            .overflow_hidden()
            .gap(px(7.))
            .pl(px(10. + 14. * depth as f32))
            .pr(px(8.))
            .text_size(px(12.))
            .text_color(rgb(if folder || selected { p.ink } else { p.muted }))
            .when(folder, |e| e.font_weight(FontWeight::MEDIUM))
            .when(selected, |e| {
                e.bg(rgb(p.active))
                    .font_weight(FontWeight::SEMIBOLD)
                    .relative()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .bottom_0()
                            .w(px(2.))
                            .bg(rgb(p.primary)),
                    )
            })
            .hover(move |e| {
                e.text_color(rgb(p.ink))
                    .bg(rgb(if selected { p.active } else { p.hover }))
            })
            .when(!folder, |e| {
                e.on_click(cx.listener(move |s, _, w, cx| s.activate_document(key.clone(), w, cx)))
            })
            .child(
                Icon::new(if folder {
                    IconName::Folder
                } else {
                    IconName::File
                })
                .size(px(14.))
                .flex_none(),
            )
            .child(div().min_w_0().flex_1().truncate().child(label));
        list = list.child(div().id(("doc-row", i)).w_full().flex_none().child(menu(
            item,
            target,
            path.clone(),
            l,
            cx,
        )));
    }
    let empty = div()
        .id("doc-tree-empty")
        .debug_selector(|| "doc-tree-empty".into())
        .size_full()
        .when(d.docs.is_empty(), |e| {
            e.child(
                muted(
                    p,
                    l.t(
                        "工作区还没有内容。右键创建文件夹或 Markdown 文档。",
                        "Workspace is empty. Right-click to create a folder or Markdown document.",
                    ),
                )
                .p_3(),
            )
        });
    list = list.child(
        div()
            .id("doc-tree-root")
            .w_full()
            .flex_1()
            .min_h(px(28.))
            .child(menu(empty, Target::Root, String::new(), l, cx)),
    );
    stack()
        .w(px(260.))
        .min_w(px(200.))
        .flex_none()
        .bg(rgb(p.surface))
        .border_r_1()
        .border_color(rgb(p.line))
        .child(head)
        .child(list)
}

fn targets(d: &Desk) -> impl Iterator<Item = &str> {
    std::iter::once("").chain(
        d.docs
            .iter()
            .filter(|e| e.kind == "folder" && !inside(&e.relative_path, &d.tabs.selected))
            .map(|e| e.relative_path.as_str()),
    )
}

impl Studio {
    pub(in crate::ui::shell) fn document_dialog_open(&self) -> bool {
        self.shell.page == Page::Docs && self.shell.desk.tabs.action.is_some()
    }
    fn cancel_document_action(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        self.shell.desk.tabs.action = None;
        self.failed = None;
        self.focus.focus(w);
        cx.notify();
    }
    pub(in crate::ui::shell) fn document_dialog_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.document_dialog_open() {
            return;
        }
        let k = e.keystroke.key.as_str();
        if matches!(k, "escape" | "enter") {
            use gpui::EntityInputHandler;
            if self
                .shell
                .name
                .update(cx, |s, cx| s.marked_text_range(w, cx).is_some())
            {
                return;
            }
            if k == "escape" {
                if self.shell.desk.tabs.targets_open {
                    self.shell.desk.tabs.targets_open = false;
                    cx.notify()
                } else {
                    self.cancel_document_action(w, cx)
                }
            } else if !self.shell.desk.tabs.targets_open {
                self.apply_document(w, cx);
            }
            cx.stop_propagation();
            w.prevent_default();
        }
    }
    pub(in crate::ui::shell) fn document_dialog(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let d = &self.shell.desk;
        let op = d.tabs.action.expect("document dialog is open");
        let mut body = stack()
            .id("workspace-action")
            .debug_selector(|| "doc-dialog".into())
            .w(px(400.))
            .max_w_full()
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(crate::ui::control_radius())
            .shadow_md()
            .gap(px(12.))
            .p(px(16.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when_some(self.failed.as_deref(), |d, e| d.child(crate::ui::feedback::banner(p, e)))
            .child(heading(op.title(l)))
            .when(!d.tabs.selected.is_empty(), |e| {
                e.child(muted(p, d.tabs.selected.clone()).truncate())
            });
        if op == Operation::Move {
            let dest = val(&self.shell.name, cx);
            let root = l.t("工作区根目录", "Workspace root");
            let current = if dest.is_empty() {
                root.to_owned()
            } else {
                dest.clone()
            };
            let mut select = stack().relative().child(
                row()
                    .id("doc-target")
                    .debug_selector(|| "doc-target".into())
                    .w_full()
                    .h(px(32.))
                    .px(px(10.))
                    .bg(rgb(if p.dark { 0x182542 } else { 0xfbfcfe }))
                    .border_1()
                    .border_color(rgb(p.line))
                    .rounded(px(4.))
                    .cursor_pointer().map(crate::ui::pressable)
                    .child(div().flex_1().truncate().child(current))
                    .child(Icon::new(IconName::ChevronDown).size(px(12.)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        let t = &mut s.shell.desk.tabs;
                        t.targets_open = !t.targets_open;
                        cx.notify();
                    })),
            );
            if d.tabs.targets_open {
                let mut list = scroll("document-folders")
                    .flex_none()
                    .w(px(280.))
                    .max_w_full()
                    .max_h(px(190.))
                    .gap_0()
                    .bg(rgb(p.surface))
                    .p_1()
                    .border_1()
                    .border_color(rgb(p.line))
                    .rounded(px(4.))
                    .shadow_md();
                for (i, dir) in targets(d).enumerate() {
                    let target = dir.to_owned();
                    let title = if dir.is_empty() { root } else { dir };
                    let icon = if dest == dir {
                        lucide("Check")
                    } else if dir.is_empty() {
                        Icon::new(IconName::Folder)
                    } else {
                        lucide("FolderOpen")
                    };
                    list = list.child(
                        item(("move-folder", i), dest == dir, cx, move |s, w, cx| {
                            s.shell.name = field(w, cx, target.clone());
                            s.shell.desk.tabs.targets_open = false;
                            cx.notify();
                        })
                        .debug_selector(|| format!("target-{dir}"))
                        .child(icon.size(px(14.)))
                        .child(div().flex_1().truncate().child(title.to_owned())),
                    );
                }
                select = select.child(deferred(
                    div().absolute().top(px(36.)).left_0().occlude().child(list),
                ));
            }
            body = body
                .child(muted(p, l.t("目标文件夹", "Target folder")))
                .child(select);
        } else {
            body = body
                .child(muted(p, l.t("名称", "Name")))
                .child(Input::new(&self.shell.name).disabled(self.shell.working));
        }
        body = body.child(
            row()
                .justify_end()
                .child(ctl(
                    "document-cancel",
                    l.t("取消", "Cancel"),
                    false,
                    cx,
                    |s, w, cx| s.cancel_document_action(w, cx),
                ))
                .child(
                    ctl(
                        "document-apply",
                        l.t("确认", "Confirm"),
                        true,
                        cx,
                        |s, w, cx| s.apply_document(w, cx),
                    )
                    .debug_selector(|| "doc-confirm".into()),
                ),
        );
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_center()
            .p(px(16.))
            .bg(rgba(0x06091573))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| s.cancel_document_action(w, cx)),
            )
            .child(body)
    }
}
