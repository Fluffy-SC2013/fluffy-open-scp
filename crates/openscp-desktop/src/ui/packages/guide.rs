//! Bind the shared tour to the package explorer's normal actions and their
//! successful results. No package reads, selections or path guesses in the renderer.
use super::*;
use serde::Deserialize;
use tour::{Anchor, Command, Tour};
use workspace::basename;

const DEFAULT: &str = include_str!("../../../assets/tours/package-unit.json");

#[cfg(all(test, feature = "overview-tests"))]
#[path = "guide_tests.rs"]
mod tests;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Target {
    Package { file: String },
    PropertyTab,
    PropertyRow { semantic: String },
    Details,
    Preview,
    AssetViewer,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Spot {
    File(usize),
    Tab(usize),
    Property(usize),
    Row(usize),
    Details,
    Preview,
    AssetViewer,
    Import,
    Search,
    MissingType,
}

pub(super) struct Guide {
    tour: Tour<Target>,
    anchor: Anchor,
    spot: Option<Spot>,
    viewport: Size<Pixels>,
}

impl Guide {
    fn load(path: Option<PathBuf>) -> anyhow::Result<Self> {
        let tour = Tour::<Target>::load(path, DEFAULT)?;
        let mut package = false;
        let mut property = false;
        let mut selection = None;
        let mut preview = false;
        for (i, step) in tour.steps.iter().enumerate() {
            match &step.target {
                Target::Package { file } => {
                    anyhow::ensure!(
                        basename(file) == file && file.to_ascii_lowercase().ends_with(".package"),
                        "invalid package name"
                    );
                    package = true;
                    property = false;
                    selection = None;
                    preview = false;
                }
                Target::PropertyTab => {
                    anyhow::ensure!(package, "missing package");
                    property = true;
                    selection = None;
                    preview = false;
                }
                Target::PropertyRow { semantic } => {
                    anyhow::ensure!(
                        property && !semantic.trim().is_empty(),
                        "invalid property target"
                    );
                    selection = Some(semantic.as_str());
                    preview = false;
                }
                Target::Details => anyhow::ensure!(selection.is_some(), "missing selection"),
                Target::Preview => {
                    anyhow::ensure!(selection.is_some(), "missing selection");
                    preview = true;
                }
                Target::AssetViewer => anyhow::ensure!(
                    preview
                        && selection.is_some_and(properties::has_viewer)
                        && i + 1 == tour.steps.len(),
                    "the asset viewer must finish a supported property preview"
                ),
            }
        }
        Ok(Self {
            tour,
            anchor: Anchor::default(),
            spot: None,
            viewport: Size::default(),
        })
    }
}

fn strip_index(b: &Browser) -> Option<usize> {
    b.current
        .as_ref()?
        .resources
        .type_counts
        .iter()
        .position(|ty| ty.type_id == rows::PROP)
        .map(|i| i + 1) // "All" is first.
}

fn matches_row(e: &package::ResourceSummary, semantic: &str) -> bool {
    e.tgi.type_id == rows::PROP && e.semantic.as_ref().is_some_and(|tag| tag.id == semantic)
}

impl Browser {
    pub(super) fn mark<E: ParentElement + Styled>(&self, spot: Spot, element: E) -> E {
        if let Some(g) = &self.guide
            && g.spot == Some(spot)
        {
            g.anchor.mark(element)
        } else {
            element
        }
    }

    fn next_step(&mut self) {
        let Some(g) = &mut self.guide else { return };
        if g.tour.index + 1 == g.tour.steps.len() {
            self.guide = None;
        } else {
            g.tour.index += 1;
            g.spot = None;
        }
    }
    pub(super) fn guided_opened(&mut self) {
        if let Some(g) = &self.guide
            && let Target::Package { file } = g.tour.current()
            && self
                .current
                .as_ref()
                .is_some_and(|v| basename(&v.package.path).eq_ignore_ascii_case(file))
        {
            self.next_step();
        }
    }
    pub(super) fn guided_filtered(&mut self) {
        if self.filter == Some(rows::PROP)
            && self
                .guide
                .as_ref()
                .is_some_and(|g| matches!(g.tour.current(), Target::PropertyTab))
        {
            self.next_step();
        }
    }
    pub(super) fn guided_selected(&mut self) {
        if let Some(g) = &self.guide
            && let Target::PropertyRow { semantic } = g.tour.current()
            && self.filter == Some(rows::PROP)
            && let Some(current) = &self.current
            && current
                .resources
                .items
                .iter()
                .any(|e| self.selected.as_ref() == Some(&e.tgi) && matches_row(e, semantic))
        {
            self.next_step();
        }
    }

    pub(super) fn guided_previewed(&mut self) {
        let Some(g) = &self.guide else { return };
        // The preview tab is already clickable while the details pane is highlighted.
        if matches!(g.tour.current(), Target::Details)
            && g.tour
                .steps
                .get(g.tour.index + 1)
                .is_some_and(|s| matches!(s.target, Target::Preview))
        {
            self.next_step();
        }
        if self
            .guide
            .as_ref()
            .is_some_and(|g| matches!(g.tour.current(), Target::Preview))
        {
            self.next_step();
        }
    }

    pub(super) fn guided_viewer_opened(&mut self) {
        if self
            .guide
            .as_ref()
            .is_some_and(|g| matches!(g.tour.current(), Target::AssetViewer))
        {
            self.next_step();
        }
    }

    // Non-modal interactions can close a required tab or switch away from
    // Property. Guide the user back to the first missing prerequisite.
    fn reconcile(&self, g: &mut Guide) {
        let mut last_file = None;
        for (i, step) in g.tour.steps[..g.tour.index].iter().enumerate() {
            let missing =
                match &step.target {
                    Target::Package { file } => {
                        last_file = Some((i, file));
                        !self.workspace.tabs.iter().any(|tab| {
                            basename(&tab.initial.package.path).eq_ignore_ascii_case(file)
                        })
                    }
                    Target::PropertyTab => self.filter != Some(rows::PROP),
                    Target::PropertyRow { semantic } => !self.current.as_ref().is_some_and(|v| {
                        v.resources.items.iter().any(|e| {
                            self.selected.as_ref() == Some(&e.tgi) && matches_row(e, semantic)
                        })
                    }),
                    Target::Preview => !self.workspace.preview_mode || self.props.is_none(),
                    Target::Details | Target::AssetViewer => false,
                };
            if missing {
                g.tour.index = i;
                break;
            }
        }
        if !matches!(g.tour.current(), Target::Package { .. })
            && let Some((i, file)) = last_file
            && !self
                .current
                .as_ref()
                .is_some_and(|v| basename(&v.package.path).eq_ignore_ascii_case(file))
        {
            g.tour.index = i;
        }
    }

    fn resolve(&mut self, target: &Target) -> Spot {
        let ws = &mut self.workspace;
        match target {
            Target::Package { file } => {
                let tree = &mut ws.tree;
                if let Some(i) = tree
                    .nodes
                    .iter()
                    .position(|n| n.folder.is_none() && n.name.eq_ignore_ascii_case(file))
                {
                    if !tree.visible.contains(&i) {
                        let mut depth = tree.nodes[i].depth;
                        for parent in tree.nodes[..i].iter_mut().rev() {
                            if parent.depth < depth {
                                parent.expanded = true;
                                depth = parent.depth;
                            }
                            if depth == 0 {
                                break;
                            }
                        }
                        tree.refresh();
                    }
                    Spot::File(i)
                } else if let Some(i) = ws
                    .tabs
                    .iter()
                    .position(|tab| basename(&tab.initial.package.path).eq_ignore_ascii_case(file))
                {
                    Spot::Tab(i)
                } else {
                    Spot::Import
                }
            }
            Target::PropertyTab => strip_index(self)
                .map(Spot::Property)
                .unwrap_or(Spot::MissingType),
            Target::PropertyRow { semantic } => self
                .current
                .as_ref()
                .and_then(|v| {
                    v.resources
                        .items
                        .iter()
                        .position(|e| matches_row(e, semantic))
                })
                .map(Spot::Row)
                .unwrap_or(Spot::Search),
            Target::Details => Spot::Details,
            Target::Preview => Spot::Preview,
            Target::AssetViewer => Spot::AssetViewer,
        }
    }

    pub(in crate::ui::shell) fn prepare_guide(&mut self, viewport: Size<Pixels>) {
        let Some(mut g) = self.guide.take() else {
            return;
        };
        self.reconcile(&mut g);
        let spot = self.resolve(g.tour.current());
        let ws = &self.workspace;
        if g.spot != Some(spot) || g.viewport != viewport {
            g.viewport = viewport;
            match spot {
                Spot::File(i) => {
                    if let Some(row) = ws.tree.visible.iter().position(|id| *id == i) {
                        ws.tree_scroll.scroll_to_item(row, ScrollStrategy::Center);
                    }
                }
                Spot::Tab(i) => ws.packages.scroll_to_item(i),
                Spot::Property(i) => ws.categories.scroll_to_item(i),
                Spot::Row(i) => ws.rows.scroll_to_item(i, ScrollStrategy::Center),
                _ => {}
            }
        }
        g.spot = Some(spot);
        g.anchor = Anchor::default();
        self.guide = Some(g);
    }
}

impl Studio {
    pub(super) fn guide_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let b = &mut self.shell.browser;
        if b.props.is_some() && b.workspace.preview_mode {
            b.guided_previewed();
            cx.notify();
        } else if !b.deck.busy
            && let Some(t) = b.selected.clone()
        {
            self.resource_preview(t, w, cx);
        }
    }

    pub(in crate::ui::shell) fn close_package_guide(&mut self) -> bool {
        self.shell.browser.guide.take().is_some()
    }

    pub(super) fn start_package_guide(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let path = (!self.smoke)
            .then(preferences)
            .flatten()
            .and_then(|p| p.parent().map(|dir| dir.join("tours/package-unit.json")));
        match Guide::load(path) {
            Ok(guide) => {
                self.shell.browser.guide = Some(guide);
                self.focus.focus(w);
                cx.notify();
            }
            Err(e) => {
                eprintln!("package-unit.json: {e}");
                self.toast(
                    toast::Notice::Warning(
                        "无法读取引导，请检查 package-unit.json。",
                        "Cannot load the guide. Check package-unit.json.",
                    ),
                    cx,
                );
            }
        }
    }

    pub(super) fn guide_overlay(&self, w: &Window, cx: &Context<Self>) -> Option<Deferred> {
        let b = &self.shell.browser;
        let g = b.guide.as_ref()?;
        if self.modal
            || b.notes.is_some()
            || self.shell.navigation.searching
            || self.shell.notices.open
            || self.rw4_section_open()
        {
            return None;
        }
        let l = self.language;
        let (hint, action) = match g.spot? {
            Spot::AssetViewer => (None, Some(l.t("打开", "Open"))),
            Spot::Import => (Some(l.t("在“导入”旁选择“选择文件夹”，再点击“导入”，选择包含所需包的 SimCityData 目录。", "Choose folder next to Import, then import the SimCityData folder containing the required package.").to_owned()), Some(l.t("导入","Import"))),
            Spot::MissingType => (Some(l.t("这个包没有 Property 资源。请返回上一步检查打开的包。","This package has no Property resources. Go back and check the package.").to_owned()),None),
            Spot::Search => {
                let filtered = !val(&b.query,cx).is_empty();
                let paged = b.current.as_ref().is_some_and(|v| v.resources.offset != 0);
                let action = if filtered {Some(l.t("清空搜索","Clear search"))} else if paged {Some(l.t("返回首页","First page"))} else {None};
                (Some(l.t("本页没有匹配的属性。请清空搜索或翻页查找。","No matching property on this page. Clear the search or try another page.").to_owned()),action)
            }
            _ => (None, Some(if g.tour.index + 1 == g.tour.steps.len() {l.t("完成", "Finish")} else {l.t("下一步", "Next")})),
        };
        Some(g.tour.overlay(
            g.anchor.clone(),
            hint,
            action.filter(|_| !self.shell.working && !b.deck.busy),
            w,
            cx,
            Self::guide_command,
        ))
    }

    fn guide_command(&mut self, command: Command, w: &mut Window, cx: &mut Context<Self>) {
        let b = &mut self.shell.browser;
        let Some(g) = &mut b.guide else { return };
        match command {
            Command::Close => b.guide = None,
            Command::Previous => {
                g.tour.index = g.tour.index.saturating_sub(1);
                g.spot = None;
            }
            Command::Next => {
                if self.shell.working || b.deck.busy {
                    return;
                }
                match g.spot {
                    Some(Spot::File(i)) => {
                        let path = b.workspace.tree.nodes[i].path.clone();
                        self.browse(path, cx);
                    }
                    Some(Spot::Tab(i)) => {
                        let id = b.workspace.tabs[i].id();
                        self.activate_browser(id, false, cx);
                    }
                    Some(Spot::Property(_)) => self.page_resources(0, Some(rows::PROP), cx),
                    Some(Spot::Row(i)) => self.select_package_row(i, w, cx),
                    Some(Spot::Details) => b.next_step(),
                    Some(Spot::Preview) => self.guide_preview(w, cx),
                    Some(Spot::AssetViewer) => self.property_viewer(None, cx),
                    Some(Spot::Import) => self.import_folder(cx),
                    Some(Spot::Search) if !val(&b.query, cx).is_empty() => {
                        b.query.update(cx, |q, cx| q.set_value("", w, cx))
                    }
                    Some(Spot::Search) => self.page_resources(0, Some(rows::PROP), cx),
                    _ => {}
                }
            }
        }
        cx.notify();
    }
}
