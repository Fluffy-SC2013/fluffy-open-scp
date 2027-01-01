use super::*;
use gpui_component::{
    menu::{ContextMenuExt, PopupMenuItem},
    tooltip::Tooltip,
};
#[derive(Clone, Copy)]
enum Target {
    Page(Page),
    Project(usize),
    Package(usize),
}
pub(in crate::ui) struct Navigation {
    pub(in crate::ui) searching: bool,
    selected: usize,
    pointer: Option<Point<Pixels>>,
    results: ScrollHandle,
    pub back: Page,
    pub query: Entity<InputState>,
}
impl Navigation {
    pub fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let query = field(w, cx, "");
        cx.subscribe(
            &query,
            |s, _, event: &gpui_component::input::InputEvent, cx| {
                if matches!(event, gpui_component::input::InputEvent::Change) {
                    s.shell.navigation.selected = 0;
                    s.shell.navigation.results.set_offset(point(px(0.), px(0.)));
                }
                cx.notify()
            },
        )
        .detach();
        Self {
            back: Page::Overview,
            searching: false,
            selected: 0,
            pointer: None,
            results: ScrollHandle::new(),
            query,
        }
    }
}
type Section = (&'static str, &'static str, &'static [(Page, IconName)]);
const SECTIONS: &[Section] = &[
    (
        "",
        "",
        &[
            (Page::Overview, IconName::LayoutDashboard),
            (Page::Settings, IconName::Settings),
        ],
    ),
    (
        "资源浏览",
        "Resources",
        &[
            (Page::Packages, IconName::Inbox),
            (Page::Maps, IconName::Map),
        ],
    ),
    (
        "工作区",
        "Workspace",
        &[
            (Page::Projects, IconName::Building2),
            (Page::Runtime, IconName::SquareTerminal),
        ],
    ),
    (
        "知识库",
        "Knowledge",
        &[
            (Page::Docs, IconName::GalleryVerticalEnd),
            (Page::Notes, IconName::File),
            (Page::Knowledge, IconName::File),
            (Page::Rendering, IconName::Frame),
            (Page::Engine, IconName::Globe),
        ],
    ),
    ("支持", "Support", &[(Page::Feedback, IconName::GitHub)]),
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
        "events" => l.t("通知", "Notifications"),
        "full-screen" => l.t("切换全屏", "Toggle full screen"),
        "settings" => Page::Settings.title(l),
        "close-others" => l.t("关闭其他页签", "Close other tabs"),
        "close-tabs" => l.t("关闭所有页签", "Close all tabs"),
        _ => unreachable!("navigation icon without an accessible name"),
    };
    row()
        .id(id)
        .tooltip(move |w, cx| Tooltip::new(tip).rounded(crate::ui::control_radius()).build(w, cx))
        .size(px(28.))
        .flex_none()
        .justify_center()
        .rounded_sm()
        .cursor_pointer().map(crate::ui::pressable)
        .text_color(rgb(p.muted))
        .hover(move |d| d.bg(rgb(p.hover)).text_color(rgb(p.ink)))
        .child(match id {
            "close-tabs" => Icon::default().path("lucide/Trash2.svg").size(px(14.)),
            "close-others" => Icon::default().path("lucide/ListFilter.svg").size(px(14.)),
            "full-screen" => Icon::default()
                .path(if matches!(name, IconName::Minimize) {
                    "lucide/Shrink.svg"
                } else {
                    "lucide/Expand.svg"
                })
                .size(px(16.)),
            _ => Icon::new(name).size(px(16.)),
        })
        .on_click(cx.listener(move |s, _, w, cx| f(s, w, cx)))
}
fn nav_icon(page: Page, fallback: IconName) -> Icon {
    let name = match page {
        Page::Overview => "LayoutDashboard",
        Page::Docs => "Layers",
        Page::Notes => "StickyNote",
        Page::Packages => "Package",
        Page::Projects => "Rocket",
        Page::Maps => "Map",
        Page::Raster | Page::Rendering => "Image",
        Page::Runtime => "Activity",
        Page::Settings => "Settings",
        Page::Knowledge => "FilePen",
        Page::Engine => "Boxes",
        Page::Feedback => "MessageSquare",
        _ => return Icon::new(fallback),
    };
    Icon::default().path(format!("lucide/{name}.svg"))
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
        if self.is_project_detail(page) {
            return self.shell.flow.changed(cx)
                || (self.is_project_detail(Page::Editor) && self.changed())
                || (self.shell.project.camera && self.shell.camera.changed(cx));
        }
        match page {
            Page::Develop => self.shell.flow.changed(cx),
            Page::Raster => self.shell.tools.raster_dirty(),
            Page::Editor => self.changed(),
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
                    || protect_text && matches!(page, Page::Docs | Page::Notes)
            })
            .collect();
        if let Some(i) = self.shell.tabs.iter().position(|v| *v == self.shell.page) {
            self.shell.tab_scroll.scroll_to_item(i)
        }
        cx.notify()
    }
    pub(super) fn close_tab(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        if page == Page::Overview
            || self.changed_tab(page, cx)
            || (matches!(page, Page::Docs | Page::Notes)
                && self.shell.text_changed(cx))
        {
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
            .gap(px(2.))
            .overflow_x_scroll()
            .track_scroll(&self.shell.tab_scroll)
            .flex_1()
            .min_w_0();
        let closable = |page: Page| {
            page != Page::Overview
                && !self.changed_tab(page, cx)
                && !(matches!(page, Page::Docs | Page::Notes)
                    && self.shell.text_changed(cx))
        };
        for (idx, &page) in self.shell.tabs.iter().enumerate() {
            let owner = cx.weak_entity();
            let left = self.shell.tabs[..idx].iter().any(|v| closable(*v));
            let right = self.shell.tabs[idx + 1..].iter().any(|v| closable(*v));
            let actions = [
                (l.t("重新加载", "Reload"), true),
                (l.t("关闭当前页签", "Close tab"), closable(page)),
                (l.t("关闭左侧页签", "Close tabs to the left"), left),
                (l.t("关闭右侧页签", "Close tabs to the right"), right),
                (l.t("关闭其他页签", "Close other tabs"), left || right),
                (
                    l.t("关闭全部页签", "Close all tabs"),
                    left || right || closable(page),
                ),
            ];
            let selected = self.shell.page == page;
            let dirty = self.changed_tab(page, cx);
            let title = self.route_title(page, l);
            let tip = if dirty {
                format!("{}  ·  {}", title, l.t("未保存", "Unsaved"))
            } else {
                title.to_owned()
            };
            tabs = tabs.child(
                row()
                    .id(("tab", page as usize))
                    .relative()
                    .max_w(px(220.))
                    .gap(px(8.))
                    .h(px(30.))
                    .px(px(12.))
                    .cursor_pointer().map(crate::ui::pressable)
                    .flex_none()
                    .text_size(px(12.))
                    .text_color(rgb(if selected { p.ink } else { p.muted }))
                    .when(selected, |tab| tab.font_weight(FontWeight::SEMIBOLD))
                    .hover(move |tab| tab.bg(rgb(p.hover)).text_color(rgb(p.ink)))
                    .child(div().min_w_0().truncate().child(title))
                    .when(selected, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left(px(6.))
                                .right(px(6.))
                                .h(px(2.))
                                .rounded(px(2.))
                                .bg(rgb(p.primary)),
                        )
                    })
                    .when(dirty, |tab| {
                        tab.child(div().rounded(gpui::px(2.)).size(px(6.)).bg(rgb(p.brand)))
                    })
                    .when(page != Page::Overview, |tab| {
                        tab.child(
                            div()
                                .id(("close-tab", page as usize))
                                .flex()
                                .justify_center()
                                .items_center()
                                .size(px(20.))
                                .rounded_sm()
                                .text_color(rgb(p.muted))
                                .hover(move |d| d.bg(rgb(p.active)).text_color(rgb(p.ink)))
                                .child(Icon::new(IconName::Close).size(px(11.)))
                                .tooltip(move |w, cx| {
                                    Tooltip::new(l.t("关闭页签  ·  Ctrl W", "Close tab  ·  Ctrl W")).rounded(crate::ui::control_radius())
                                        .build(w, cx)
                                })
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    cx.stop_propagation();
                                    s.close_tab(page, w, cx)
                                })),
                        )
                    })
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).rounded(crate::ui::control_radius()).build(w, cx))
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
                    }))
                    .context_menu(move |mut menu, _, _| {
                        for (op, (text, enabled)) in actions.iter().copied().enumerate() {
                            let owner = owner.clone();
                            if op == 1 {
                                menu = menu.separator();
                            }
                            menu = menu.item(PopupMenuItem::new(text).disabled(!enabled).on_click(
                                move |_, w, cx| {
                                    let _ = owner.update(cx, |s, cx| {
                                        let Some(index) =
                                            s.shell.tabs.iter().position(|v| *v == page)
                                        else {
                                            return;
                                        };
                                        match op {
                                            0 => s.go(page, w, cx),
                                            1 => s.close_tab(page, w, cx),
                                            2 | 3 => {
                                                let targets = if op == 2 {
                                                    s.shell.tabs[..index].to_vec()
                                                } else {
                                                    s.shell.tabs[index + 1..].to_vec()
                                                };
                                                s.go(page, w, cx);
                                                for tab in targets {
                                                    s.close_tab(tab, w, cx)
                                                }
                                            }
                                            4 => {
                                                s.go(page, w, cx);
                                                s.keep_tabs(true, cx);
                                            }
                                            _ => {
                                                s.keep_tabs(false, cx);
                                                s.go(Page::Overview, w, cx);
                                            }
                                        }
                                    });
                                },
                            ));
                        }
                        menu
                    }),
            );
        }
        tabs
    }
    pub(super) fn title_bar(&self, p: Palette, w: &Window, cx: &Context<Self>) -> Div {
        let l = self.language;
        let narrow = w.viewport_size().width <= px(720.);
        row()
            .h(px(36.))
            .w_full()
            .flex_none()
            .gap_0()
            .pl(px(if narrow { 12. } else { 16. }))
            .bg(rgb(p.surface))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(symbol("menu", IconName::Menu, p, cx, |s, _, cx| {
                s.shell.compact = !s.shell.compact;
                cx.notify()
            }))
            .child(
                row()
                    .id("home")
                    .ml(px(6.))
                    .gap(px(8.))
                    .flex_none()
                    .cursor_pointer().map(crate::ui::pressable)
                    .child(img(startup::logo()).size(px(25.)))
                    .when(!narrow, |d| {
                        d.child(div().font_weight(FontWeight::SEMIBOLD).child("OpenSCP"))
                    })
                    .on_click(cx.listener(|s, _, w, cx| s.go(Page::Overview, w, cx))),
            )
            .child(
                row()
                    .id("drag-region")
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    // Keep the shell's focus handler from cancelling Windows'
                    // native caption drag and double-click in WM_NCLBUTTONDOWN.
                    .occlude()
                    .debug_selector(|| "title-drag".into())
                    .window_control_area(WindowControlArea::Drag)
                    .when(!narrow, |d| {
                        d.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .pl(px(12.))
                                .ml(px(13.))
                                .border_l_1()
                                .border_color(rgb(p.line))
                                .text_color(rgb(p.muted))
                                .child(self.route_title(self.shell.page, l)),
                        )
                    }),
            )
            .child(
                row()
                    .flex_none()
                    .gap(px(if narrow { 2. } else { 6. }))
                    .child(
                        row()
                            .id("find")
                            .h(px(28.))
                            .justify_center()
                            .gap(px(7.))
                            .cursor_pointer().map(crate::ui::pressable)
                            .rounded(px(3.))
                            .text_color(rgb(p.muted))
                            .hover(move |d| d.bg(rgb(p.hover)).text_color(rgb(p.ink)))
                            .child(Icon::new(IconName::Search).size(px(16.)))
                            .when(narrow, |d| d.w(px(28.)))
                            .when(!narrow, |d| {
                                d.mr(px(5.))
                                    .px(px(8.))
                                    .border_1()
                                    .border_color(rgb(p.line))
                                    .child(l.t("搜索", "Search"))
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .px(px(4.))
                                            .rounded(px(4.))
                                            .bg(rgb(p.hover))
                                            .border_1()
                                            .border_color(rgb(p.line))
                                            .child("Ctrl K"),
                                    )
                            })
                            .on_click(cx.listener(|s, _, w, cx| s.show_search(w, cx))),
                    )
                    .child(
                        row()
                            .id("language")
                            .px(px(9.))
                            .h(px(28.))
                            .cursor_pointer().map(crate::ui::pressable)
                            .rounded(px(3.))
                            .text_color(rgb(p.muted))
                            .font_weight(FontWeight::SEMIBOLD)
                            .hover(move |d| d.bg(rgb(p.hover)).text_color(rgb(p.ink)))
                            .child(l.t("EN", "中"))
                            .on_click(cx.listener(|s, _, _, cx| s.change_language(cx))),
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
                    .child(
                        symbol("events", IconName::Bell, p, cx, |s, _, cx| {
                            s.shell.notices.toggle();
                            cx.notify()
                        })
                        .relative()
                        .when(self.shell.notices.unread() > 0, |d| {
                            let n = self.shell.notices.unread();
                            d.child(
                                div()
                                    .absolute()
                                    .right_0()
                                    .top_0()
                                    .px(px(3.))
                                    .text_size(px(10.))
                                    .line_height(px(14.))
                                    .rounded(gpui::px(2.))
                                    .bg(rgb(0xef4444))
                                    .text_color(rgb(0xffffff))
                                    .child(if n > 9 {
                                        "9+".to_owned()
                                    } else {
                                        n.to_string()
                                    }),
                            )
                        }),
                    )
                    .child(symbol(
                        "full-screen",
                        if w.is_fullscreen() {
                            IconName::Minimize
                        } else {
                            IconName::Maximize
                        },
                        p,
                        cx,
                        |_, w, _| w.toggle_fullscreen(),
                    ))
                    .child(symbol("settings", IconName::Settings, p, cx, |s, w, cx| {
                        s.go(Page::Settings, w, cx)
                    })),
            )
            .child(window_controls::controls(p, w, cx))
    }
    pub(super) fn sidebar(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        // SidebarNav.vue uses its own hover and active colors. Resolve the CSS
        // brand alpha against the actual sidebar instead of the surface.
        let (selected, hover, foreground) = if p.dark {
            (0x0e2f5d, p.hover, p.ink)
        } else {
            (0xe3effe, 0xedf3f7, 0x0757bb)
        };
        let mut list = scroll("navigation").gap_0().pt(px(15.));
        for (i, &(zh, en, pages)) in SECTIONS.iter().enumerate() {
            if i > 0 {
                list = list.child(
                    div()
                        .text_color(rgb(if p.dark { 0x78899f } else { 0x52667d }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(11.))
                        .line_height(px(18.))
                        .px(px(8.))
                        .mt(px(if i == 1 { 18. } else { 16. }))
                        .mb(px(7.))
                        .flex_none()
                        .child(l.t(zh, en).to_uppercase()),
                )
            }
            for (page, name) in pages {
                let page = *page;
                let active = page == self.shell.page;
                list = list.child(
                    list_item(
                        ("nav", page as usize),
                        active,
                        Palette {
                            active: selected,
                            hover,
                            brand: foreground,
                            ink: if active { foreground } else { p.ink },
                            ..p
                        },
                        cx,
                        move |s, w, cx| {
                            if page != s.shell.page {
                                s.go(page, w, cx)
                            }
                        },
                    )
                    .h(px(34.))
                    .px(px(8.))
                    .gap(px(8.))
                    .rounded(px(3.))
                    .text_color(rgb(if active { foreground } else { p.muted }))
                    .child(nav_icon(page, name.clone()).size(px(16.)))
                    .child(div().min_w_0().truncate().child(page.title(l))),
                );
            }
        }
        stack()
            .h_full()
            .w(px(244.))
            .flex_none()
            .border_r_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.side))
            .px(px(8.))
            .py(px(12.))
            .child(list)
    }
    pub(super) fn tab_actions(&self, p: Palette, cx: &Context<Self>) -> Div {
        row()
            .border_l_1()
            .border_color(rgb(p.line))
            .px(px(8.))
            .gap(px(2.))
            .flex_none()
            .child(symbol(
                "close-others",
                IconName::SortDescending,
                p,
                cx,
                |s, _, cx| {
                    s.keep_tabs(true, cx);
                },
            ))
            .child(symbol("close-tabs", IconName::Delete, p, cx, |s, w, cx| {
                s.keep_tabs(false, cx);
                s.go(Page::Overview, w, cx)
            }))
    }
    pub(super) fn show_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let nav = &mut self.shell.navigation;
        nav.back = self.shell.page;
        self.shell.notices.open = false;
        nav.searching = true;
        nav.pointer = Some(w.mouse_position());
        nav.selected = 0;
        nav.results.set_offset(point(px(0.), px(0.)));
        nav.query.update(cx, |v, cx| {
            v.set_value("", w, cx);
            v.set_placeholder(
                self.language
                    .t("搜索页面和快捷操作…", "Search pages and quick actions…"),
                w,
                cx,
            );
            v.focus(w, cx)
        });
        cx.notify()
    }
    fn results(&self, cx: &App) -> Vec<(Target, String, String)> {
        let q = val(&self.shell.navigation.query, cx).trim().to_lowercase();
        let matches = |v: &str| q.is_empty() || v.to_lowercase().contains(&q);
        let mut list = Vec::new();
        for (_, _, pages) in SECTIONS {
            for (page, _) in *pages {
                let route = match page {
                    Page::Overview => "/",
                    Page::Docs => "/workspace",
                    Page::Notes => "/notes",
                    Page::Packages => "/packages",
                    Page::Projects => "/studio",
                    Page::Maps => "/studio/map",
                    Page::Runtime => "/runtime-observer",
                    Page::Settings => "/settings",
                    Page::Knowledge => "/knowledge/file-types",
                    Page::Rendering => "/knowledge/rendering",
                    Page::Engine => "/knowledge/engine",
                    Page::Feedback => "/feedback",
                    _ => continue,
                };
                if matches(route)
                    || matches(page.title(Locale(true)))
                    || matches(page.title(Locale(false)))
                {
                    list.push((
                        Target::Page(*page),
                        page.title(self.language).to_owned(),
                        route.to_owned(),
                    ))
                }
            }
        }
        for (idx, v) in self
            .shell
            .desk
            .projects
            .iter()
            .enumerate()
            .filter(|(_, v)| matches(&v.name))
            .take(20)
        {
            list.push((Target::Project(idx), v.name.clone(), v.rel_path.clone()));
        }
        for (idx, v) in self
            .shell
            .dashboard
            .history
            .iter()
            .enumerate()
            .filter(|(_, v)| matches(&v.path))
            .take(20)
        {
            list.push((
                Target::Package(idx),
                v.path
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or(&v.path)
                    .to_owned(),
                v.path.clone(),
            ));
        }
        list
    }
    fn choose_result(&mut self, target: Target, w: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_search(w, cx);
        match target {
            Target::Page(page) => self.go(page, w, cx),
            Target::Project(i) => {
                if let Some(project) = self.shell.desk.projects.get(i).cloned() {
                    self.guard(w, cx, move |s, _, cx| s.choose_project(project.clone(), cx));
                }
            }
            Target::Package(i) => {
                if let Some(pkg) = self.shell.dashboard.history.get(i) {
                    self.browse(pkg.path.clone(), cx)
                }
            }
        }
    }
    fn dismiss_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.shell.navigation.searching = false;
        self.focus.focus(w);
        cx.notify()
    }
    pub(super) fn command_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        if key == "escape" {
            self.dismiss_search(w, cx);
            cx.stop_propagation();
            return;
        }
        if !matches!(key, "up" | "down" | "enter") {
            return;
        }
        cx.stop_propagation();
        let results = self.results(cx);
        let nav = &mut self.shell.navigation;
        match key {
            "up" => nav.selected = nav.selected.saturating_sub(1),
            "down" => nav.selected = (nav.selected + 1).min(results.len().saturating_sub(1)),
            _ => {
                if let Some((target, _, _)) = results.get(nav.selected) {
                    self.choose_result(*target, w, cx)
                }
                return;
            }
        }
        nav.results.scroll_to_item(nav.selected);
        cx.notify()
    }
    pub(super) fn command_overlay(&self, p: Palette, w: &Window, cx: &Context<Self>) -> Div {
        let l = self.language;
        let nav = &self.shell.navigation;
        let results = self.results(cx);
        let width = px(640.).min(w.viewport_size().width - px(32.));
        let text_width = width - px(34.); // panel border, list and row padding
        let subtle = rgb(if p.dark { 0x78899f } else { 0x52667d });
        let mut list = scroll("search-results")
            .w_full()
            .track_scroll(&nav.results)
            .p(px(8.))
            .gap_0();
        if results.is_empty() {
            list = list.child(
                div()
                    .w_full()
                    .text_color(rgb(p.muted))
                    .child(l.t("没有匹配的页面", "No matching pages"))
                    .py(px(26.))
                    .text_center(),
            )
        }
        for (i, (target, name, path)) in results.into_iter().enumerate() {
            list = list.child(
                stack()
                    .id(("command", i))
                    .w_full()
                    .flex_none()
                    .p(px(8.))
                    .gap(px(3.))
                    .rounded(px(3.))
                    .cursor_pointer().map(crate::ui::pressable)
                    .when(nav.selected == i, |d| d.bg(rgb(p.hover)))
                    .child(command_line(name, text_width, true, cx))
                    .child(command_line(path, text_width, false, cx).text_color(subtle))
                    // Opening or scrolling the palette under a stationary mouse
                    // must not steal the first match or the keyboard selection.
                    .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                        let nav = &mut s.shell.navigation;
                        if nav.pointer.replace(e.position) != Some(e.position) && nav.selected != i
                        {
                            nav.selected = i;
                            cx.notify()
                        }
                    }))
                    .on_click(cx.listener(move |s, _, w, cx| s.choose_result(target, w, cx))),
            );
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .pt((w.viewport_size().height * 0.14).min(px(120.)))
            .bg(rgba(0x06091573))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| s.dismiss_search(w, cx)),
            )
            .child(
                panel(p)
                    .w(width)
                    .rounded(px(4.))
                    .h(px(480.).min(w.viewport_size().height - px(80.)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .shadow_lg()
                    .p_0()
                    .gap_0()
                    .overflow_hidden()
                    .child(
                        row()
                            .px(px(15.))
                            .py(px(13.))
                            .border_b_1()
                            .border_color(rgb(p.line))
                            .child(Icon::new(IconName::Search).size(px(18.)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&nav.query).appearance(false).h(px(18.))),
                            ),
                    )
                    .child(list)
                    .child(
                        muted(
                            p,
                            l.t(
                                "使用上下方向键选择，按 Enter 跳转",
                                "Use arrow keys to select and Enter to navigate",
                            ),
                        )
                        .border_t_1()
                        .border_color(rgb(p.line))
                        .text_color(subtle)
                        .flex_none()
                        .py(px(8.))
                        .px(px(15.)),
                    ),
            )
    }
}

// GPUI 0.2.2 can cache an ellipsis from the initial zero-width flex
// measurement. Give both lines the final inner width before shaping.
fn command_label(text: String, width: Pixels, title: bool, cx: &App) -> SharedString {
    let mut face = font("Segoe UI");
    if title {
        face.weight = FontWeight::SEMIBOLD;
    }
    cx.text_system()
        .line_wrapper(face, px(if title { 13. } else { 12. }))
        .truncate_line(text.into(), width, "…", &mut Vec::new())
}
fn command_line(text: String, width: Pixels, title: bool, cx: &App) -> Div {
    div()
        .w(width)
        .h(px(18.))
        .flex_none()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_size(px(if title { 13. } else { 12. }))
        .when(title, |d| d.font_weight(FontWeight::SEMIBOLD))
        .child(command_label(text, width, title, cx))
}

#[cfg(all(feature = "shell-smoke", debug_assertions, windows))]
impl Studio {
    pub(super) fn verify_palette(&self, w: &Window, cx: &App) {
        let rows = self.results(cx);
        let menu_size = SECTIONS
            .iter()
            .map(|section| section.2.len())
            .sum::<usize>();
        assert!(rows.len() >= menu_size);
        let width = px(640.).min(w.viewport_size().width - px(32.)) - px(34.);
        for (i, (_, title, path)) in rows.into_iter().take(menu_size).enumerate() {
            assert_eq!(
                &**command_label(title.clone(), width, true, cx),
                title.as_str()
            );
            assert_eq!(
                &**command_label(path.clone(), width, false, cx),
                path.as_str()
            );
            assert!(
                self.shell
                    .navigation
                    .results
                    .bounds_for_item(i)
                    .unwrap()
                    .size
                    .width
                    >= width
            );
        }
        let clipped = command_label("D:/工程/SimCityData/".repeat(30), width, false, cx);
        assert!(clipped.starts_with("D:/工程/SimCityData/") && clipped.ends_with('…'));
        assert!(
            !SECTIONS
                .iter()
                .flat_map(|s| s.2)
                .any(|(page, _)| *page == Page::Editor)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{Page, adjacent};
    #[test]
    fn studio_menu_groups_and_palette_share_the_same_destinations() {
        let groups: Vec<_> = super::SECTIONS
            .iter()
            .map(|(name, _, pages)| (*name, pages.iter().map(|(p, _)| *p).collect::<Vec<_>>()))
            .collect();
        assert_eq!(
            groups,
            [
                ("", vec![Page::Overview, Page::Settings]),
                ("资源浏览", vec![Page::Packages, Page::Maps]),
                ("工作区", vec![Page::Projects, Page::Runtime]),
                (
                    "知识库",
                    vec![
                        Page::Docs,
                        Page::Notes,
                        Page::Knowledge,
                        Page::Rendering,
                        Page::Engine
                    ]
                ),
                ("支持", vec![Page::Feedback]),
            ]
        );
    }
    #[test]
    fn tabs_cycle_in_both_directions() {
        let pages = [Page::Overview, Page::Develop, Page::Files];
        assert_eq!(adjacent(&pages, Page::Files, false), Page::Overview);
        assert_eq!(adjacent(&pages, Page::Overview, true), Page::Files);
        assert_eq!(adjacent(&pages, Page::Develop, true), Page::Overview);
        assert_eq!(adjacent(&[], Page::Overview, false), Page::Overview)
    }
}
