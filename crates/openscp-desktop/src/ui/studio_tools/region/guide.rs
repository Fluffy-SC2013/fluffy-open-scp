//! Map preview uses the same picker, asynchronous loader and render cache in a tour.
use super::*;
use serde::Deserialize;
use tour::{Anchor, Command, Tour};

const DEFAULT: &str = include_str!("../../../../assets/tours/map-preview.json");

#[cfg(all(
    test,
    feature = "overview-tests",
    feature = "shell-smoke",
    debug_assertions
))]
#[path = "guide_tests.rs"]
mod tests;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Target {
    Region { package: String, group: String },
    Render,
}

pub(super) struct Guide {
    tour: Tour<Target>,
    anchor: Anchor,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Spot {
    Source,
    Package,
    Region,
    Render,
}

impl Guide {
    fn load(path: Option<PathBuf>) -> anyhow::Result<Self> {
        let tour = Tour::<Target>::load(path, DEFAULT)?;
        anyhow::ensure!(
            tour.steps.len() == 2 && matches!(tour.steps[1].target, Target::Render),
            "expected a region followed by render"
        );
        let Target::Region { package, group } = tour.current() else {
            anyhow::bail!("expected a region");
        };
        anyhow::ensure!(
            package.ends_with(".package")
                && !package.contains(['/', '\\', ':'])
                && group.len() == 8
                && group.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid terrain package or region group"
        );
        Ok(Self {
            tour,
            anchor: Anchor::default(),
        })
    }

    fn region(&self) -> (&str, &str) {
        let Target::Region { package, group } = &self.tour.steps[0].target else {
            unreachable!("validated by Guide::load")
        };
        (package, group)
    }
}

impl Panel {
    fn guide_file(&self) -> Option<usize> {
        let (file, _) = self.guide.as_ref()?.region();
        self.sources
            .paths
            .iter()
            .position(|p| scope::name(p).eq_ignore_ascii_case(file))
    }

    fn guide_group(&self) -> Option<usize> {
        let (_, group) = self.guide.as_ref()?.region();
        self.regions
            .iter()
            .position(|r| r.group.eq_ignore_ascii_case(group))
    }

    fn guide_spot(&self) -> Option<Spot> {
        let guide = self.guide.as_ref()?;
        Some(match self.guide_file() {
            None => Spot::Source,
            Some(i) if i != self.sources.selected => Spot::Package,
            _ if matches!(guide.tour.current(), Target::Render)
                && self.group.is_some()
                && self.group == self.guide_group() =>
            {
                Spot::Render
            }
            _ => Spot::Region,
        })
    }

    pub(in crate::ui::shell::studio_tools) fn restart_guide(&mut self) {
        if let Some(g) = &mut self.guide {
            g.tour.index = 0;
        }
    }

    pub(super) fn guide_selected(&mut self, index: usize) {
        if self.guide.is_some() {
            let selected = self.guide_file() == Some(self.sources.selected)
                && self.guide_group() == Some(index);
            if let Some(g) = &mut self.guide {
                g.tour.index = usize::from(selected);
            }
        }
    }

    pub(super) fn guide_rendered(&mut self) {
        if self.guide_spot() == Some(Spot::Render) {
            self.guide = None;
        }
    }

    pub(in crate::ui::shell::studio_tools) fn mark_source(
        &self,
        d: Stateful<Div>,
    ) -> Stateful<Div> {
        self.guide_mark(Spot::Source, d)
    }

    pub(super) fn guide_mark<E: ParentElement + Styled>(&self, spot: Spot, element: E) -> E {
        if let Some(g) = &self.guide
            && self.guide_spot() == Some(spot)
        {
            return g.anchor.mark(element);
        }
        element
    }

    pub(super) fn mark_picker(&self, spot: Spot, picker: AnyElement) -> AnyElement {
        if self.guide_spot() != Some(spot) {
            return picker;
        }
        self.guide_mark(spot, div().flex_none().child(picker))
            .into_any_element()
    }

    // The menu is deferred. Its visible target supersedes the picker anchor
    // during prepaint, so dismissing it automatically restores the button.
    pub(super) fn guided_item(&self) -> Option<(usize, Anchor)> {
        let g = self.guide.as_ref()?;
        (self.guide_spot() == Some(Spot::Region)).then_some((self.guide_group()?, g.anchor.clone()))
    }
}

impl Studio {
    pub(in crate::ui::shell) fn close_map_guide(&mut self) -> bool {
        self.shell.tools.map.guide.take().is_some()
    }

    pub(in crate::ui::shell::studio_tools) fn start_map_guide(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match Guide::load(tour::config_path(self.smoke, "map-preview.json")) {
            Ok(guide) => {
                self.shell.tools.map.guide = Some(guide);
                self.focus.focus(w);
                cx.notify();
            }
            Err(e) => {
                eprintln!("map-preview.json: {e}");
                self.toast(
                    toast::Notice::Warning(
                        "无法读取示教，请检查 map-preview.json。",
                        "Cannot load the tour. Check map-preview.json.",
                    ),
                    cx,
                );
            }
        }
    }

    pub(in crate::ui::shell::studio_tools) fn map_guide_overlay(
        &self,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<Deferred> {
        let m = &self.shell.tools.map;
        let g = m.guide.as_ref()?;
        if self.modal
            || self.shell.working
            || self.shell.navigation.searching
            || self.shell.notices.open
            || m.loader.busy()
            || m.fullscreen
        {
            return None;
        }
        let l = self.language;
        let (file, group) = g.region();
        let (hint, action) = match m.guide_spot()? {
            Spot::Source => (
                Some(if l.0 {
                    format!("Choose a SimCityData folder containing {file}.")
                } else {
                    format!("请选择包含 {file} 的 SimCityData 文件夹。")
                }),
                l.t("选择文件夹", "Choose folder"),
            ),
            Spot::Package => (
                Some(if l.0 {
                    format!("Choose {file} from the package list first.")
                } else {
                    format!("请先在资源包列表中选择 {file}。")
                }),
                l.t("选择资源包", "Select package"),
            ),
            Spot::Region if m.guide_group().is_none() => (
                Some(if l.0 {
                    format!(
                        "Region {group} is unavailable in {file}. Check the folder and try again."
                    )
                } else {
                    format!("{file} 中找不到区域 {group}，请检查目录后重试。")
                }),
                l.t("选择文件夹", "Choose folder"),
            ),
            Spot::Region => (None, l.t("下一步", "Next")),
            Spot::Render => (None, l.t("渲染", "Render")),
        };
        Some(
            g.tour
                .overlay(
                    g.anchor.clone(),
                    hint,
                    Some(action),
                    w,
                    cx,
                    Self::map_guide_command,
                )
                .with_priority(2),
        )
    }

    fn map_guide_command(&mut self, cmd: Command, _: &mut Window, cx: &mut Context<Self>) {
        let m = &mut self.shell.tools.map;
        match cmd {
            Command::Close => m.guide = None,
            Command::Previous => m.restart_guide(),
            Command::Next if !self.shell.working && !m.loader.busy() => match m.guide_spot() {
                Some(Spot::Package) => {
                    if let Some(i) = m.guide_file() {
                        self.map_file(i, cx);
                    }
                }
                Some(Spot::Region) if let Some(i) = m.guide_group() => m.select_group(i, cx),
                Some(Spot::Source | Spot::Region) => self.select_sources(true, cx),
                Some(Spot::Render) => self.render_map(cx),
                None => {}
            },
            Command::Next => {}
        }
        cx.notify();
    }
}
