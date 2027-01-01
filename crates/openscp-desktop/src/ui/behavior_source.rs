//! AssetSourceTree.vue rows, loadTree, toggleFolder and onRowClick.
use super::*;
use gpui_component::{Icon, IconName};
use std::collections::HashSet;

#[derive(Default)]
pub(in super::super) struct Tree {
    entries: Vec<CodeTreeNode>,
    pub(super) expanded: HashSet<String>,
}
pub(in super::super) fn read(a: &Services, project: &str) -> Option<Vec<CodeTreeNode>> {
    a.block_on(code_tree(
        a.handle(),
        &a.state,
        CodeProjectRequest {
            project: project.to_owned(),
        },
    ))
    .ok()
    .map(|v| v.entries)
}
impl Tree {
    pub(in super::super) fn saved_scene(&mut self, bytes: usize) {
        if let Some(scene) = self
            .entries
            .iter_mut()
            .find(|e| e.relative_path == "asset.lot.json")
        {
            scene.size = Some(bytes as _);
        }
    }

    pub(in super::super) fn replace(&mut self, entries: Option<Vec<CodeTreeNode>>) {
        let Some(mut entries) = entries else { return };
        fn sort(list: &mut [CodeTreeNode]) {
            list.sort_by_cached_key(|n| (n.kind != "folder", n.name.to_lowercase()));
            for n in list {
                sort(&mut n.children)
            }
        }
        sort(&mut entries);
        if self.entries.is_empty() {
            self.expanded = entries
                .iter()
                .filter(|n| n.kind == "folder")
                .map(|n| n.relative_path.clone())
                .collect();
        }
        self.entries = entries;
    }
    fn visible(&self) -> Vec<(usize, &CodeTreeNode)> {
        fn walk<'a>(
            rows: &mut Vec<(usize, &'a CodeTreeNode)>,
            list: &'a [CodeTreeNode],
            expanded: &HashSet<String>,
            depth: usize,
        ) {
            for n in list {
                rows.push((depth, n));
                if n.kind == "folder" && expanded.contains(&n.relative_path) {
                    walk(rows, &n.children, expanded, depth + 1)
                }
            }
        }
        let mut rows = vec![];
        walk(&mut rows, &self.entries, &self.expanded, 0);
        rows
    }
}
fn size_text(n: u64) -> String {
    if n > 1_048_576 {
        format!("{:.1}M", n as f64 / 1_048_576.)
    } else {
        format!("{}K", n.div_ceil(1024))
    }
}
fn icon(name: &str, folder: bool, open: bool, p: Palette) -> Div {
    let body = row().flex_none().text_color(rgb(p.primary)).gap_1();
    if folder {
        body.child(
            Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size(px(11.)),
        )
        .child(
            Icon::new(if open {
                IconName::FolderOpen
            } else {
                IconName::Folder
            })
            .size(px(13.)),
        )
    } else {
        match name
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "glb" | "lotm" => body.child(asset_icon("Box", 13.)),
            "package" => body.child(asset_icon("Package", 13.)),
            "png" | "jpeg" | "jpg" | "dds" => body.child(asset_icon("Image", 13.)),
            "json" => body.child(asset_icon("Braces", 13.)),
            _ => body.child(Icon::new(IconName::File).size(px(13.))),
        }
    }
}
pub(super) fn files(_s: &Studio, b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let mut tree = scroll("asset-source-files").py_1();
    let fallback = CodeTreeNode {
        name: "package.json".into(),
        kind: "file",
        relative_path: "package.json".into(),
        children: vec![],
        size: None,
    };
    let mut rows = b.assets.tree.visible();
    if !rows.iter().any(|(_, n)| n.relative_path == "package.json") {
        rows.push((0, &fallback));
    }
    for (i, (depth, n)) in rows.into_iter().enumerate() {
        let path = n.relative_path.clone();
        let folder = n.kind == "folder";
        let open = b.assets.tree.expanded.contains(&path);
        let package = path == "package.json";
        let active = if package {
            matches!(
                b.assets.section,
                Section::Summary
                    | Section::Basic
                    | Section::Menu
                    | Section::Logic
                    | Section::Properties
                    | Section::Panels
                    | Section::Dependencies
                    | Section::Advanced
            )
        } else {
            b.draft.data["assetPath"] == path
        };
        let selector = if package {
            "asset-package".to_owned()
        } else if folder {
            format!("asset-folder-{path}")
        } else {
            format!("asset-file-{path}")
        };
        let mut line = item(("asset-file", i), active, cx, move |s, w, cx| {
            if folder {
                if let Some(b) = s.shell.flow.behavior.as_mut() {
                    let set = &mut b.assets.tree.expanded;
                    if !set.remove(&path) {
                        set.insert(path.clone());
                    }
                    cx.notify();
                }
            } else if package {
                s.edit_behavior(cx, |b, _| b.assets.section = Section::Summary);
            } else if path.to_ascii_lowercase().ends_with(".package") {
                if let Some(base) = s
                    .shell
                    .flow
                    .behavior
                    .as_ref()
                    .and_then(|b| b.base.path.parent())
                {
                    tgi::begin(s, w, cx, Some(base.join(&path)))
                }
            } else if !s.flow_guard(cx) {
                s.open_project_view(&path, w, cx)
            }
        })
        .debug_selector(move || selector.clone())
        .h(px(28.))
        .pl(px(8. + 13. * depth as f32))
        .gap_1()
        .text_size(px(12.))
        .child(icon(&n.name, folder, open, p))
        .child(div().flex_1().min_w_0().truncate().child(n.name.clone()));
        if let Some(n) = n.size {
            line = line.child(muted(p, size_text(n)).flex_none().text_size(px(10.)));
        }
        tree = tree.child(line);
    }
    stack()
        .h_full()
        .w_full()
        .min_w_0()
        .overflow_hidden()
        .child(
            row()
                .flex_none()
                .justify_between()
                .p_2()
                .border_b_1()
                .border_color(rgb(p.line))
                .child(muted(p, p.language.t("项目文件", "Project files")))
                .child(
                    ctl("asset-file-import", "＋", false, cx, |s, _, cx| {
                        s.asset_pick(Binding::Model(0), cx)
                    })
                    .debug_selector(|| "asset-file-import".into()),
                ),
        )
        .child(tree)
}
#[cfg(test)]
mod tests {
    #[test]
    fn studio_asset_tree_sizes() {
        assert_eq!(super::size_text(1025), "2K");
        assert_eq!(super::size_text(1_048_576), "1024K");
        assert_eq!(super::size_text(1_572_864), "1.5M");
    }
}
