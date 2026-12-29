use super::*;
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
            (Page::Editor, IconName::Map),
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
    row()
        .id(id)
        .size(px(27.))
        .justify_center()
        .rounded_sm()
        .cursor_pointer()
        .text_color(rgb(p.muted))
        .hover(move |d| d.bg(rgb(p.hover)).text_color(rgb(p.ink)))
        .child(Icon::new(name).size(px(16.)))
        .on_click(cx.listener(move |s, _, w, cx| f(s, w, cx)))
}
impl Studio {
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
                    .child(symbol("menu", IconName::Menu, p, cx, |s, _, cx| {
                        s.shell.compact = !s.shell.compact;
                        cx.notify()
                    }))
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
                    .child(Icon::new(IconName::Menu).size(px(15.)))
                    .when(!compact, |d| d.child(l.t(zh, en))),
                );
                if !self.shell.navigation.more {
                    continue;
                }
            } else if i > 0 && !compact {
                list = list.child(
                    muted(p, l.t(zh, en))
                        .font_weight(FontWeight::SEMIBOLD)
                        .opacity(0.77)
                        .px_2()
                        .mt_4()
                        .mb_2()
                        .flex_none(),
                )
            }
            for (page, name) in pages {
                let page = *page;
                let active = page == self.shell.page;
                list = list.child(
                    item(("nav", page as usize), active, cx, move |s, w, cx| {
                        s.go(page, w, cx)
                    })
                    .h(px(34.))
                    .text_color(rgb(if active { p.ink } else { p.muted }))
                    .child(Icon::new(name.clone()).size(px(16.)))
                    .when(!compact, |d| d.child(page.title(l))),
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
                    s.shell
                        .tabs
                        .retain(|page| *page == s.shell.page || *page == Page::Overview);
                    cx.notify()
                },
            ))
            .child(symbol("close-tabs", IconName::Delete, p, cx, |s, w, cx| {
                if !s.shell.working && !s.busy {
                    s.shell.tabs.retain(|page| *page == Page::Overview);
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
