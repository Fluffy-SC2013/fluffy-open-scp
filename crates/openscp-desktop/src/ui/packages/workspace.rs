//! Rust equivalent of stores/gamePackages.ts. Only the active page resolves
//! names. Package handles live until their tab closes, including across pages.
use super::*;
use std::{cell::Cell, collections::HashMap, rc::Rc};

type Regions = Vec<sc_properties::region_map::RegionSummary>;
type Id = (u32, u32, u32);
pub(super) fn id(t: &Tgi) -> Id {
    (t.type_id, t.group, t.instance)
}
pub(super) fn label(t: &Tgi) -> String {
    format!("{:08x}:{:08x}:{:08x}", t.type_id, t.group, t.instance)
}
pub(super) fn display_path(path: &str) -> String {
    if let Some(s) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{s}")
    } else {
        path.strip_prefix(r"\\?\").unwrap_or(path).to_string()
    }
}
pub(super) fn basename(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}
pub(super) fn same_path(a: &str, b: &str) -> bool {
    let a = display_path(a);
    let b = display_path(b);
    if cfg!(windows) {
        a.replace('/', "\\")
            .eq_ignore_ascii_case(&b.replace('/', "\\"))
    } else {
        a == b
    }
}
pub(super) fn number(value: usize) -> String {
    let raw = value.to_string();
    let mut result = String::with_capacity(raw.len() + raw.len() / 3);
    for (i, c) in raw.chars().enumerate() {
        if i > 0 && (raw.len() - i) % 3 == 0 {
            result.push(',');
        }
        result.push(c);
    }
    result
}
pub(super) fn size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut n = bytes as f64 / 1024.;
    for unit in ["KB", "MB"] {
        if n < 1024. {
            return if n < 10. {
                format!("{n:.1} {unit}")
            } else {
                format!("{n:.0} {unit}")
            };
        }
        n /= 1024.;
    }
    format!("{n:.1} GB")
}
pub(super) struct Node {
    pub depth: usize,
    pub name: String,
    pub path: String,
    pub folder: Option<usize>,
    pub expanded: bool,
}
#[derive(Default)]
pub(super) struct Tree {
    pub nodes: Vec<Node>,
    pub visible: Vec<usize>,
}
impl Tree {
    fn append(&mut self, folders: Vec<GameFolder>, depth: usize) {
        for folder in folders {
            self.nodes.push(Node {
                depth,
                name: folder.name,
                path: folder.path,
                folder: Some(folder.package_count),
                expanded: depth == 0,
            });
            self.append(folder.children, depth + 1);
            for f in folder.files {
                self.nodes.push(Node {
                    depth: depth + 1,
                    name: f.name,
                    path: f.path,
                    folder: None,
                    expanded: false,
                })
            }
        }
    }
    pub fn refresh(&mut self) {
        self.visible.clear();
        let mut until = usize::MAX;
        for (i, node) in self.nodes.iter().enumerate() {
            if node.depth > until {
                continue;
            }
            self.visible.push(i);
            until = if node.folder.is_some() && !node.expanded {
                node.depth
            } else {
                usize::MAX
            };
        }
    }
    fn new(folders: Vec<GameFolder>) -> Self {
        let mut tree = Self::default();
        tree.append(folders, 0);
        tree.refresh();
        tree
    }
}
pub(super) struct Tab {
    pub initial: package::OpenPackageResponse,
    regions: Regions,
}
impl Tab {
    pub fn id(&self) -> u64 {
        self.initial.package.package_id
    }
}
pub(super) struct Workspace {
    pub tabs: Vec<Tab>,
    pub codecs: media::Codecs,
    pub tree: Tree,
    pub root: Option<String>,
    pub default_import: bool,
    pub rows: UniformListScrollHandle,
    pub hex_scroll: UniformListScrollHandle,
    pub tree_scroll: UniformListScrollHandle,
    pub packages: ScrollHandle,
    pub categories: ScrollHandle,
    pub preview_mode: bool,
    pub copied: Option<Id>,
    pub counts: HashMap<Id, usize>,
    pub matches: HashMap<Id, String>,
    pub bounds: Rc<Cell<Bounds<Pixels>>>,
    pub sizes: [f32; 2],
    pub resizing: Option<usize>,
    pub selection_name: Option<String>,
    pub unit: bool,
    pub mesh_targets: Option<Vec<(String, package::LodModelRef)>>,
    search: Option<Task<()>>,
    generation: u64,
}
impl Workspace {
    pub fn new() -> Self {
        let sizes = preferences()
            .and_then(|p| std::fs::read(p.with_file_name("package-layout-v1.json")).ok())
            .and_then(|data| serde_json::from_slice::<[f32; 2]>(&data).ok())
            .filter(|[a, b]| *a >= 0.17 && *b >= 0.20 && a + b <= 0.661)
            .unwrap_or([0.23, 0.25]);
        Self {
            tabs: vec![],
            codecs: media::Codecs::default(),
            tree: Tree::default(),
            root: None,
            default_import: false,
            rows: UniformListScrollHandle::new(),
            hex_scroll: UniformListScrollHandle::new(),
            tree_scroll: UniformListScrollHandle::new(),
            packages: ScrollHandle::new(),
            categories: ScrollHandle::new(),
            preview_mode: false,
            copied: None,
            counts: Default::default(),
            matches: Default::default(),
            bounds: Default::default(),
            sizes,
            resizing: None,
            selection_name: None,
            unit: false,
            mesh_targets: None,
            search: None,
            generation: 0,
        }
    }
    pub fn handle(&self, path: &str) -> Option<u64> {
        self.tabs
            .iter()
            .find(|tab| same_path(&tab.initial.package.path, path))
            .map(Tab::id)
    }
    pub fn remember(&mut self, initial: package::OpenPackageResponse, regions: Regions) {
        self.tabs.push(Tab { initial, regions })
    }
    pub fn name(&self, t: &Tgi) -> String {
        self.matches
            .get(&id(t))
            .cloned()
            .unwrap_or_else(|| format!("0x{:08x}", t.instance))
    }
    pub fn resize(&mut self, x: Pixels) {
        let bounds = self.bounds.get();
        if bounds.size.width <= px(0.) {
            return;
        }
        let pos = (x - bounds.origin.x) / bounds.size.width;
        match self.resizing {
            Some(0) => self.sizes[0] = pos.clamp(0.17, (0.66 - self.sizes[1]).max(0.17)),
            Some(1) => self.sizes[1] = (1. - pos).clamp(0.20, (0.66 - self.sizes[0]).max(0.20)),
            _ => {}
        }
    }
}
impl Studio {
    pub(super) fn finish_resize(&mut self, cx: &mut Context<Self>) {
        let ws = &mut self.shell.browser.workspace;
        if ws.resizing.take().is_none() {
            return;
        }
        cx.notify();
        if self.smoke {
            return;
        }
        let sizes = ws.sizes;
        if let Some(p) = preferences() {
            cx.background_executor()
                .spawn(async move {
                    if let (Some(dir), Ok(data)) = (p.parent(), serde_json::to_vec(&sizes)) {
                        let _ = std::fs::create_dir_all(dir);
                        let _ = std::fs::write(p.with_file_name("package-layout-v1.json"), data);
                    }
                })
                .detach();
        }
    }
    pub(in crate::ui::shell) fn scan_packages(&mut self, cx: &mut Context<Self>) {
        if self.shell.browser.edit.is_some() {
            return;
        }
        if self.shell.browser.workspace.root.is_none() {
            self.load_package_tree(None, cx);
        }
        if self.shell.browser.current.is_some() {
            self.browser_names(cx);
        }
    }
    pub(super) fn load_package_tree(&mut self, source: Option<String>, cx: &mut Context<Self>) {
        self.service(
            cx,
            move |a| {
                a.block_on(async {
                    let root = if source.is_some() {
                        source
                    } else {
                        settings_get(&a.state).await?.game_data_path
                    };
                    let folders = if let Some(root) = &root {
                        list_game_tree(DirectoryRequest { root: root.clone() }).await?
                    } else {
                        vec![]
                    };
                    Ok((root, Tree::new(folders)))
                })
            },
            |s, (root, tree), _| {
                let ws = &mut s.shell.browser.workspace;
                ws.tree = tree;
                ws.root = root;
                ws.tree_scroll = UniformListScrollHandle::new();
            },
        )
    }
    pub(super) fn import_folder(&mut self, cx: &mut Context<Self>) {
        if self.shell.browser.workspace.default_import {
            return self.load_package_tree(None, cx);
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                self.language
                    .t("选择 SimCity 数据目录", "Choose SimCity data directory")
                    .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = paths.await
                && let Some(root) = paths.pop()
            {
                let _ = this.update(cx, |s, cx| {
                    s.load_package_tree(Some(root.display().to_string()), cx)
                });
            }
        })
        .detach()
    }
    pub(super) fn activate_browser(&mut self, handle: u64, raster: bool, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let b = &mut self.shell.browser;
        let Some(i) = b.workspace.tabs.iter().position(|tab| tab.id() == handle) else {
            return;
        };
        b.clear(cx);
        let item = &b.workspace.tabs[i];
        b.current = Some(item.initial.clone());
        b.regions = item.regions.clone();
        b.filter = None;
        b.selected = None;
        b.workspace.selection_name = None;
        b.workspace.unit = false;
        b.workspace.copied = None;
        b.workspace.rows = UniformListScrollHandle::new();
        b.workspace.packages.scroll_to_item(i);
        b.workspace.categories.set_offset(point(px(0.), px(0.)));
        if raster || !val(&b.query, cx).trim().is_empty() {
            self.page_resources(0, raster.then_some(studio_tools::RASTER), cx);
        } else {
            self.browser_names(cx);
            if self.shell.browser.workspace.root.is_none() {
                self.load_package_tree(None, cx)
            }
        }
        cx.notify()
    }
    pub(in crate::ui::shell) fn close_browser(&mut self, cx: &mut Context<Self>) {
        if let Some(v) = &self.shell.browser.current {
            self.close_package_tab(v.package.package_id, cx)
        }
    }
    pub(super) fn close_package_tab(&mut self, handle: u64, cx: &mut Context<Self>) {
        if self.shell.browser.edit.is_some() {
            return;
        }
        self.service(
            cx,
            move |app| match app.block_on(package::close_package(&app.state, handle)) {
                Err(e) if e.code == "not_found" => Ok(()),
                result => result,
            },
            move |s, _, cx| {
                let b = &mut s.shell.browser;
                let Some(i) = b.workspace.tabs.iter().position(|tab| tab.id() == handle) else {
                    return;
                };
                b.workspace.tabs.remove(i);
                if b.current
                    .as_ref()
                    .is_some_and(|v| v.package.package_id == handle)
                {
                    if let Some(tab) = b.workspace.tabs.get(i).or_else(|| b.workspace.tabs.last()) {
                        let handle = tab.id();
                        s.activate_browser(handle, false, cx)
                    } else {
                        b.clear(cx);
                        b.current = None;
                        b.selected = None;
                        b.filter = None;
                        b.regions.clear();
                        b.workspace.generation += 1;
                        b.workspace.matches.clear();
                    }
                }
            },
        )
    }
    pub(super) fn browser_names(&mut self, cx: &mut Context<Self>) {
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let b = &mut self.shell.browser;
        let Some(v) = &b.current else {
            return;
        };
        let package_id = v.package.package_id;
        let tgis = v.resources.items.iter().map(|e| e.tgi.clone()).collect();
        b.workspace.generation += 1;
        b.workspace.matches.clear();
        let generation = b.workspace.generation;
        let task = cx.background_executor().spawn(async move {
            let data = app
                .block_on(package::resolve_names(
                    &app.state,
                    package::ResolveNamesRequest { package_id, tgis },
                ))
                .unwrap_or_default();
            let names = data
                .into_iter()
                .filter_map(|x| x.display_name.map(|name| (id(&x.tgi), name)))
                .collect::<HashMap<_, _>>();
            let mut counts = HashMap::new();
            for note in app
                .block_on(annotations_list(&app.state, None))
                .unwrap_or_default()
            {
                *counts
                    .entry((note.type_id, note.group_id, note.instance))
                    .or_insert(0usize) += 1;
            }
            (names, counts)
        });
        cx.spawn(async move |this, cx| {
            let (names, counts) = task.await;
            let _ = this.update(cx, |s, cx| {
                let b = &mut s.shell.browser;
                if b.workspace.generation != generation {
                    return;
                }
                b.workspace.matches = names;
                b.workspace.counts = counts;
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn defer_package_query(&mut self, cx: &mut Context<Self>) {
        self.shell.browser.workspace.search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            loop {
                let running = this.update(cx, |s, cx| {
                    if s.shell.page != Page::Packages || s.shell.browser.current.is_none() {
                        return false;
                    }
                    if s.shell.working {
                        return true;
                    }
                    s.page_resources(0, s.shell.browser.filter, cx);
                    false
                });
                if !matches!(running, Ok(true)) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DirectoryRequest, GameFolder, PackageFile, Services, Tgi, Tree, basename, display_path,
        label, list_game_tree, number, package, same_path, service, size, studio_tools,
    };
    #[test]
    fn package_tree_disclosure_and_path_identity() {
        let folder = GameFolder {
            name: "source".into(),
            path: "x".into(),
            package_count: 1,
            children: vec![GameFolder {
                name: "sub".into(),
                path: "sub".into(),
                package_count: 1,
                children: vec![],
                files: vec![PackageFile {
                    name: "a.package".into(),
                    path: "sub/a.package".into(),
                    size: 1,
                }],
            }],
            files: vec![PackageFile {
                name: "top.package".into(),
                path: "top.package".into(),
                size: 1,
            }],
        };
        let mut t = Tree::new(vec![folder]);
        assert_eq!(t.visible, vec![0, 1, 3]);
        t.nodes[1].expanded = true;
        t.refresh();
        assert_eq!(t.visible, vec![0, 1, 2, 3]);
        t.nodes[0].expanded = false;
        t.refresh();
        assert_eq!(t.visible, vec![0]);
        assert_eq!(display_path(r"\\?\D:\测试\SimCity"), r"D:\测试\SimCity");
        assert_eq!(
            display_path(r"\\?\UNC\server\share\a.package"),
            r"\\server\share\a.package"
        );
        assert_eq!(basename(r"\\?\D:\a\b.package"), "b.package");
        assert!(same_path(r"\\?\D:\a\b.package", r"D:\a\b.package"));
        if cfg!(windows) {
            assert!(same_path("d:/a/B.PACKAGE", r"D:\a\b.package"));
        }
        assert!(!same_path("D:/a/b.package", "D:/b/b.package"));
    }
    #[test]
    fn package_size_and_identifier_formats() {
        assert_eq!(number(0), "0");
        assert_eq!(number(184_193), "184,193");
        assert_eq!(number(4_562_432), "4,562,432");
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1024), "1.0 KB");
        assert_eq!(size(25 << 20), "25 MB");
        assert_eq!(
            label(&Tgi {
                type_id: 0x2f4e681b,
                group: 0xA,
                instance: 0xff
            }),
            "2f4e681b:0000000a:000000ff"
        );
    }
    #[test]
    #[ignore = "requires OPENSCP_DESKTOP_GRAPHICS"]
    fn package_browser_live_tree_tabs_search_and_virtual_hex() {
        use std::{path::PathBuf, time::Instant};
        let path = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp")
            .join(format!("package-{}", uuid::Uuid::new_v4()));
        let work = root.join("workspace");
        std::fs::create_dir_all(&work).unwrap();
        sc_store::Store::open(root.join("openscp.db"))
            .unwrap()
            .set_workspace_config(&work.to_string_lossy())
            .unwrap();
        let app = Services::open(service::Paths {
            local: root.clone(),
            roaming: root.clone(),
            resources: root,
        })
        .unwrap();
        let data = path.parent().unwrap();
        let tree = Tree::new(
            app.block_on(list_game_tree(DirectoryRequest {
                root: data.display().to_string(),
            }))
            .unwrap(),
        );
        assert!(
            tree.nodes
                .iter()
                .any(|n| same_path(&n.path, &path.to_string_lossy()))
        );
        let start = Instant::now();
        let first = app
            .block_on(package::open_package(
                &app.state,
                package::OpenPackageRequest {
                    path: path.display().to_string(),
                },
            ))
            .unwrap();
        let open = start.elapsed();
        let id = first.package.package_id;
        let alternate = app
            .block_on(package::open_package(
                &app.state,
                package::OpenPackageRequest {
                    path: data.join("SimCity_App.package").display().to_string(),
                },
            ))
            .unwrap();
        let alt = alternate.package.package_id;
        assert_ne!(id, alt);
        assert!(app.package(id).is_ok());
        app.block_on(package::close_package(&app.state, alt))
            .unwrap();
        assert!(app.package(alt).is_err() && app.package(id).is_ok());
        let page = |offset, kind, query| {
            app.block_on(package::list_resources(
                &app.state,
                package::ListResourcesRequest {
                    package_id: id,
                    offset: Some(offset),
                    limit: Some(first.resources.limit),
                    filter: query,
                    type_id: kind,
                },
            ))
            .unwrap()
        };
        let before = Instant::now();
        let raster = page(0, Some(studio_tools::RASTER), None);
        let filter = before.elapsed();
        assert!(raster.total > raster.items.len());
        let next = page(raster.limit, Some(studio_tools::RASTER), None);
        assert_eq!(next.offset, raster.limit);
        let row = &next.items[0];
        let t = row.tgi.clone();
        let found = page(0, None, Some(label(&t)));
        assert!(found.items.iter().any(|r| r.tgi == t));
        assert!(
            page(0, None, Some("badbad00:badbad00:badbad00".into()))
                .items
                .is_empty()
        );
        let bytes = app
            .block_on(package::read_resource_bytes(
                &app.state,
                package::ReadResourceBytesRequest {
                    package_id: id,
                    tgi: t,
                    offset: 0,
                    length: row
                        .decompressed_size
                        .min(package::RESOURCE_BYTES_MAX as u64)
                        as usize,
                },
            ))
            .unwrap();
        assert!(!bytes.bytes.is_empty());
        let start = Instant::now();
        for _ in 0..100 {
            for i in 0..bytes.bytes.len().div_ceil(16).min(30) {
                std::hint::black_box(super::super::details::hex_line(0, &bytes.bytes, i).unwrap());
            }
        }
        eprintln!(
            "entries={}, tree={}, page={}, open={open:?} filter={filter:?} visible hex formatting (100 passes)={:?}",
            first.package.entry_count,
            tree.nodes.len(),
            first.resources.limit,
            start.elapsed()
        );
        let file = app.package(id).unwrap();
        let (tgi, sections) = file
            .entries()
            .iter()
            .filter(|row| row.id.type_id == super::super::rows::RW4)
            .find_map(|row| {
                let data = file.read(row).ok()?;
                let rw = rw4::Rw4File::parse(&data).ok()?;
                let n = rw
                    .sections_of_type(rw4::SectionType::MESH)
                    .filter(|s| {
                        rw.decode_mesh(&data, s.number)
                            .is_ok_and(|m| m.is_exportable())
                    })
                    .count();
                (n >= 2).then_some((Tgi::from(row.id), n))
            })
            .expect("multi-mesh model");
        let instance = tgi.instance;
        let lotm = app
            .block_on(package::read_lot_model_meshes(
                &app.state,
                package::LotModelMeshesRequest {
                    package_id: id,
                    tgi,
                },
            ))
            .unwrap();
        let glb = super::super::mesh::white_glb(&lotm).unwrap();
        let n = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let desc: serde_json::Value = serde_json::from_slice(&glb[20..20 + n]).unwrap();
        let meshes = desc["meshes"].as_array().unwrap();
        assert_eq!(meshes.len(), sections);
        let bin = &glb[28 + n..];
        for v in desc["bufferViews"].as_array().unwrap() {
            assert!(
                v["byteOffset"].as_u64().unwrap() + v["byteLength"].as_u64().unwrap()
                    <= bin.len() as u64
            );
        }
        for m in meshes {
            let a = &m["primitives"][0]["attributes"];
            assert!(a.get("POSITION").is_some() && a.get("TEXCOORD_1").is_none());
            let uv = a["TEXCOORD_0"].as_u64().unwrap() as usize;
            assert_eq!(desc["accessors"][uv]["type"], "VEC2");
        }
        eprintln!(
            "model={instance:08X}, mesh sections={sections}, GLB={} bytes",
            glb.len()
        );
        app.block_on(package::close_package(&app.state, id))
            .unwrap();
        assert!(app.package(id).is_err());
    }
}
