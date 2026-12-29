use super::*;
use gpui_component::tooltip::Tooltip;
pub(super) struct Navigation {
    pub back: Page,
    pub query: Entity<InputState>,
    logo: Arc<gpui::Image>,
    more: bool,
}
impl Navigation {
    pub fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let query = field(w, cx, "");
        cx.subscribe(&query, |_, _, _: &gpui_component::input::InputEvent, cx| {
            cx.notify()
        })
        .detach();
        Self {
            back: Page::Overview,
            more: false,
            query,
            logo: Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png,
                include_bytes!("../../../../public/scp-logo.png").to_vec(),
            )),
        }
    }
}
type Section = (&'static str, &'static str, &'static [(Page, IconName)]);
const SECTIONS: &[Section] = &[
    ("", "", &[(Page::Overview, IconName::LayoutDashboard)]),
    (
        "工作区",
        "Workspaces",
        &[
            (Page::Docs, IconName::GalleryVerticalEnd),
            (Page::Notes, IconName::File),
        ],
    ),
    (
        "资源浏览",
        "Resources",
        &[(Page::Packages, IconName::Inbox)],
    ),
    (
        "模组/资产制作",
        "Mods / Assets",
        &[
            (Page::Projects, IconName::Building2),
            (Page::Overrides, IconName::Inspector),
            (Page::Maps, IconName::Map),
            (Page::Editor, IconName::Frame),
            (Page::Raster, IconName::Palette),
        ],
    ),
    (
        "管理",
        "Management",
        &[
            (Page::Runtime, IconName::SquareTerminal),
            (Page::Settings, IconName::Settings),
        ],
    ),
    (
        "知识库",
        "Knowledge",
        &[
            (Page::Knowledge, IconName::File),
            (Page::Rendering, IconName::Frame),
            (Page::Engine, IconName::Globe),
        ],
    ),
    ("支持", "Support", &[(Page::Feedback, IconName::GitHub)]),
    (
        "更多工具",
        "More tools",
        &[
            (Page::Camera, IconName::Eye),
            (Page::Distribution, IconName::FolderOpen),
            (Page::Activity, IconName::ChartPie),
            (Page::Files, IconName::Folder),
            (Page::Workflow, IconName::Frame),
            (Page::Actions, IconName::SquareTerminal),
        ],
    ),
];
fn symbol(
    id: &'static str,
    name: IconName,
    p: Palette,
    cx: &Context<Studio>,
    f: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    let l = p.language;
    let tip = match id {
        "menu" => l.t("展开或收起侧栏", "Toggle sidebar"),
        "theme" => {
            if p.dark {
                l.t("切换浅色主题", "Use light theme")
            } else {
                l.t("切换深色主题", "Use dark theme")
            }
        }
        "events" => Page::Activity.title(l),
        "full-screen" => l.t("切换全屏", "Toggle full screen"),
        "settings" => Page::Settings.title(l),
        "close-others" => l.t("关闭其他页签", "Close other tabs"),
        "close-tabs" => l.t("关闭所有页签", "Close all tabs"),
        _ => unreachable!("navigation icon without an accessible name"),
    };
    row()
        .id(id)
        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
        .size(px(28.))
        .flex_none()
        .justify_center()
        .rounded_sm()
        .cursor_pointer()
        .text_color(rgb(p.muted))
        .hover(move |d| d.bg(rgb(p.hover)).text_color(rgb(p.ink)))
        .child(Icon::new(name).size(px(16.)))
        .on_click(cx.listener(move |s, _, w, cx| f(s, w, cx)))
}
fn tab_icon(page: Page) -> IconName {
    if page == Page::Search {
        return IconName::Search;
    }
    SECTIONS
        .iter()
        .flat_map(|s| s.2.iter())
        .find(|(p, _)| *p == page)
        .map(|(_, icon)| icon.clone())
        .unwrap_or(IconName::File)
}
fn adjacent(tabs: &[Page], page: Page, back: bool) -> Page {
    let n = tabs.len();
    let Some(i) = tabs.iter().position(|v| *v == page) else {
        return Page::Overview;
    };
    tabs[if back { (i + n - 1) % n } else { (i + 1) % n }]
}
impl Studio {
    fn changed_tab(&self, page: Page, cx: &App) -> bool {
        match page {
            Page::Workflow => self.shell.flow.changed(cx),
            Page::Editor => self.changed(),
            Page::Packages => self.shell.browser.property_changed(cx),
            Page::Camera => self.shell.camera.changed(cx),
            _ => false,
        }
    }
    fn keep_tabs(&mut self, current: bool, cx: &mut Context<Self>) {
        let protect_text = self.shell.text_changed(cx);
        self.shell.tabs = self
            .shell
            .tabs
            .iter()
            .copied()
            .filter(|&page| {
                page == Page::Overview
                    || current && page == self.shell.page
                    || self.changed_tab(page, cx)
                    || protect_text && matches!(page, Page::Docs | Page::Notes | Page::Files)
            })
            .collect();
        if let Some(i) = self.shell.tabs.iter().position(|v| *v == self.shell.page) {
            self.shell.tab_scroll.scroll_to_item(i)
        }
        cx.notify()
    }
    pub(super) fn close_tab(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        if page == Page::Overview || self.shell.working || self.busy {
            return;
        }
        let Some(i) = self.shell.tabs.iter().position(|v| *v == page) else {
            return;
        };
        self.shell.tabs.remove(i);
        if self.shell.page == page {
            let next = self
                .shell
                .tabs
                .get(i)
                .or_else(|| self.shell.tabs.last())
                .copied()
                .unwrap_or(Page::Overview);
            self.go(next, w, cx);
        } else {
            cx.notify()
        }
    }
    pub(super) fn cycle_tabs(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let next = adjacent(&self.shell.tabs, self.shell.page, back);
        if self.shell.page != next {
            self.go(next, w, cx)
        }
    }
    pub(super) fn tabs_view(&self, p: Palette, cx: &Context<Self>) -> Stateful<Div> {
        let l = p.language;
        let mut tabs = row()
            .id("tabs")
            .gap_0()
            .overflow_x_scroll()
            .track_scroll(&self.shell.tab_scroll)
            .flex_1()
            .min_w_0();
        for &page in &self.shell.tabs {
            let selected = self.shell.page == page;
            let dirty = self.changed_tab(page, cx);
            let title = page.title(l);
            let tip = if dirty {
                format!("{}  ·  {}", title, l.t("未保存", "Unsaved"))
            } else {
                title.to_owned()
            };
            tabs = tabs.child(
                row()
                    .id(("tab", page as usize))
                    .gap_1()
                    .h(px(33.))
                    .pl_3()
                    .pr_2()
                    .cursor_pointer()
                    .flex_none()
                    .text_size(px(12.))
                    .border_b_2()
                    .border_color(rgb(if selected { p.primary } else { p.surface }))
                    .text_color(rgb(if selected { p.ink } else { p.muted }))
                    .when(selected, |tab| {
                        tab.bg(rgb(p.bg)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(move |tab| tab.bg(rgb(p.hover)).text_color(rgb(p.ink)))
                    .child(
                        Icon::new(tab_icon(page))
                            .size(px(14.))
                            .text_color(rgb(if selected { p.brand } else { p.muted })),
                    )
                    .child(div().px_1().child(title))
                    .when(dirty, |tab| {
                        tab.child(div().rounded_full().size(px(6.)).bg(rgb(p.brand)))
                    })
                    .when(page != Page::Overview, |tab| {
                        tab.child(
                            div()
                                .id(("close-tab", page as usize))
                                .flex()
                                .justify_center()
                                .items_center()
                                .size(px(18.))
                                .rounded_sm()
                                .text_color(rgb(p.muted))
                                .hover(move |d| d.bg(rgb(p.active)).text_color(rgb(p.ink)))
                                .child(Icon::new(IconName::Close).size(px(11.)))
                                .tooltip(move |w, cx| {
                                    Tooltip::new(l.t("关闭页签  ·  Ctrl W", "Close tab  ·  Ctrl W"))
                                        .build(w, cx)
                                })
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    cx.stop_propagation();
                                    s.close_tab(page, w, cx)
                                })),
                        )
                    })
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |s, _, w, cx| {
                            cx.stop_propagation();
                            s.close_tab(page, w, cx)
                        }),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if s.shell.page != page {
                            s.go(page, w, cx)
                        }
                    })),
            );
        }
        tabs
    }
    pub(super) fn title_bar(
        &self,
        p: Palette,
        _: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = self.language;
        gpui_component::TitleBar::new()
            .bg(rgb(p.surface))
            .border_color(rgb(p.line))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .pl_2()
                    .pr_3()
                    .child(symbol(
                        "menu",
                        if self.shell.compact {
                            IconName::PanelLeftOpen
                        } else {
                            IconName::PanelLeftClose
                        },
                        p,
                        cx,
                        |s, _, cx| {
                            s.shell.compact = !s.shell.compact;
                            cx.notify()
                        },
                    ))
                    .child(
                        row()
                            .id("home")
                            .cursor_pointer()
                            .child(img(self.shell.navigation.logo.clone()).size(px(22.)))
                            .child(heading("OpenSCP"))
                            .on_click(cx.listener(|s, _, w, cx| s.go(Page::Overview, w, cx))),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .pl_3()
                            .ml_1()
                            .border_l_1()
                            .border_color(rgb(p.line))
                            .text_color(rgb(p.muted))
                            .child(self.shell.page.title(l)),
                    )
                    .child(
                        ctl("find", l.t("搜索", "Search"), false, cx, |s, w, cx| {
                            s.show_search(w, cx)
                        })
                        .h(px(23.))
                        .text_color(rgb(p.muted))
                        .child(Icon::new(IconName::Search).size(px(13.)))
                        .child(muted(p, "Ctrl K").px_1().rounded_sm().bg(rgb(p.hover))),
                    )
                    .child(
                        ctl("language", l.t("EN", "中文"), false, cx, |s, _, cx| {
                            s.change_language(cx)
                        })
                        .border_0()
                        .text_color(rgb(p.muted)),
                    )
                    .child(symbol(
                        "theme",
                        if p.dark {
                            IconName::Sun
                        } else {
                            IconName::Moon
                        },
                        p,
                        cx,
                        move |s, w, cx| s.theme(!p.dark, w, cx),
                    ))
                    .child(symbol("events", IconName::Bell, p, cx, |s, w, cx| {
                        s.go(Page::Activity, w, cx)
                    }))
                    .child(symbol(
                        "full-screen",
                        IconName::Maximize,
                        p,
                        cx,
                        |_, w, _| w.toggle_fullscreen(),
                    ))
                    .child(symbol("settings", IconName::Settings, p, cx, |s, w, cx| {
                        s.go(Page::Settings, w, cx)
                    })),
            )
    }
    pub(super) fn sidebar(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let compact = self.shell.compact;
        let mut list = scroll("navigation").gap_0();
        for (i, &(zh, en, pages)) in SECTIONS.iter().enumerate() {
            if i == SECTIONS.len() - 1 {
                list = list.child(
                    item("more", false, cx, |s, _, cx| {
                        s.shell.navigation.more = !s.shell.navigation.more;
                        cx.notify()
                    })
                    .mt_2()
                    .text_color(rgb(p.muted))
                    .child(
                        Icon::new(if self.shell.navigation.more {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(px(15.)),
                    )
                    .tooltip(move |w, cx| Tooltip::new(l.t(zh, en)).build(w, cx))
                    .when(!compact, |d| d.child(l.t(zh, en))),
                );
                if !self.shell.navigation.more {
                    continue;
                }
            } else if i > 0 && !compact {
                list = list.child(
                    muted(p, l.t(zh, en))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(11.))
                        .px_2()
                        .mt_3()
                        .mb_1()
                        .flex_none(),
                )
            }
            for (page, name) in pages {
                let page = *page;
                let active = page == self.shell.page;
                list = list.child(
                    item(("nav", page as usize), active, cx, move |s, w, cx| {
                        if page != s.shell.page {
                            s.go(page, w, cx)
                        }
                    })
                    .h(px(32.))
                    .when(compact, |v| {
                        v.justify_center()
                            .tooltip(move |w, cx| Tooltip::new(page.title(l)).build(w, cx))
                    })
                    .text_color(rgb(if active { p.ink } else { p.muted }))
                    .child(
                        Icon::new(name.clone())
                            .size(px(16.))
                            .text_color(rgb(if active { p.brand } else { p.muted })),
                    )
                    .when(!compact, |d| {
                        d.child(div().min_w_0().truncate().child(page.title(l)))
                    }),
                );
            }
        }
        stack()
            .h_full()
            .w(px(if compact { 50. } else { 244. }))
            .flex_none()
            .border_r_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.side))
            .px_2()
            .py_3()
            .child(list)
    }
    pub(super) fn tab_actions(&self, p: Palette, cx: &Context<Self>) -> Div {
        row()
            .border_l_1()
            .border_color(rgb(p.line))
            .pl_1()
            .child(symbol(
                "close-others",
                IconName::SortDescending,
                p,
                cx,
                |s, _, cx| {
                    if s.shell.working || s.busy {
                        return;
                    }
                    s.keep_tabs(true, cx);
                },
            ))
            .child(symbol("close-tabs", IconName::Delete, p, cx, |s, w, cx| {
                if !s.shell.working && !s.busy {
                    s.keep_tabs(false, cx);
                    s.go(Page::Overview, w, cx)
                }
            }))
    }
    pub(super) fn show_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working || self.busy {
            return;
        }
        if self.shell.page != Page::Search {
            self.shell.navigation.back = self.shell.page
        }
        self.go(Page::Search, w, cx);
        self.shell
            .navigation
            .query
            .update(cx, |v, cx| v.focus(w, cx))
    }
    pub(super) fn search_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let input = &self.shell.navigation.query;
        let query = val(input, cx).trim().to_lowercase();
        let matches = |v: &str| v.to_lowercase().contains(&query);
        let mut list = scroll("search-results");
        let mut count = 0;
        for (_, _, pages) in SECTIONS {
            for (page, icon) in *pages {
                let page = *page;
                if matches(page.title(Locale(false))) || matches(page.title(Locale(true))) {
                    list = list.child(
                        item(("result", page as usize), false, cx, move |s, w, cx| {
                            s.go(page, w, cx)
                        })
                        .child(Icon::new(icon.clone()).size(px(15.)))
                        .child(page.title(l)),
                    );
                    count += 1
                }
            }
        }
        for (i, v) in self
            .shell
            .desk
            .projects
            .iter()
            .enumerate()
            .filter(|(_, v)| matches(&v.name))
        {
            let project = v.clone();
            list = list.child(
                item(("search-project", i), false, cx, move |s, w, cx| {
                    let v = project.clone();
                    s.guard(w, cx, move |s, _, cx| s.choose_project(v, cx))
                })
                .child(Icon::new(IconName::Folder))
                .child(v.name.clone()),
            );
            count += 1
        }
        for (i, v) in self
            .shell
            .dashboard
            .history
            .iter()
            .enumerate()
            .filter(|(_, v)| matches(&v.path))
        {
            let path = v.path.clone();
            list = list.child(
                item(("search-package", i), false, cx, move |s, _, cx| {
                    s.browse(path.clone(), cx)
                })
                .child(Icon::new(IconName::Inbox))
                .child(v.path.clone()),
            );
            count += 1
        }
        panel(p)
            .flex_1()
            .child(muted(
                p,
                l.t(
                    "搜索页面、项目和最近打开的 package",
                    "Search pages, projects and recent packages",
                ),
            ))
            .child(Input::new(input))
            .when(count == 0, |d| {
                d.child(muted(p, l.t("无匹配结果", "No matches")))
            })
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{Page, adjacent};
    #[test]
    fn tabs_cycle_in_both_directions() {
        let pages = [Page::Overview, Page::Workflow, Page::Files];
        assert_eq!(adjacent(&pages, Page::Files, false), Page::Overview);
        assert_eq!(adjacent(&pages, Page::Overview, true), Page::Files);
        assert_eq!(adjacent(&pages, Page::Workflow, true), Page::Overview);
        assert_eq!(adjacent(&[], Page::Overview, false), Page::Overview)
    }
}
