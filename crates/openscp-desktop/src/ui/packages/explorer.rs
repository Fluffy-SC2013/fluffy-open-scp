//! Source file analysis. Keep controls outside the scrollable panes.
use super::*;
use gpui_component::{
    Sizable,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
    tooltip::Tooltip,
};
use workspace::{basename, display_path, number};
use guide::Spot;

pub(super) fn blank(p: Palette, title: &'static str, detail: &'static str) -> Div {
    stack()
        .flex_1()
        .p_4()
        .gap_1()
        .justify_center()
        .items_center()
        .text_center()
        .when(!title.is_empty(), |d| d.child(heading(title)))
        .child(muted(p, detail))
}
pub(super) fn small_button(
    id: impl Into<ElementId>,
    icon: IconName,
    tip: &'static str,
    p: Palette,
    cx: &Context<Studio>,
    f: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id)
        .size(px(24.))
        .flex_none()
        .justify_center()
        .rounded(px(4.))
        .cursor_pointer().map(crate::ui::pressable)
        .text_color(rgb(p.muted))
        .hover(move |d| d.bg(rgb(p.hover)).text_color(rgb(p.ink)))
        .child(Icon::new(icon).size(px(14.)))
        .tooltip(move |w, cx| Tooltip::new(tip).rounded(crate::ui::control_radius()).build(w, cx))
        .on_click(cx.listener(move |s, _, w, cx| {
            cx.stop_propagation();
            f(s, w, cx)
        }))
}
fn strip(
    id: &'static str,
    handle: &ScrollHandle,
    items: impl IntoIterator<Item = impl IntoElement>,
    p: Palette,
    cx: &Context<Studio>,
) -> Div {
    let arrow = |right: bool| {
        let handle = handle.clone();
        let (icon, label) = if right {
            (
                IconName::ChevronRight,
                p.language.t("向右滚动", "Scroll right"),
            )
        } else {
            (
                IconName::ChevronLeft,
                p.language.t("向左滚动", "Scroll left"),
            )
        };
        small_button((id, right as usize), icon, label, p, cx, move |_, _, cx| {
            let shift = if right { -168. } else { 168. };
            let x = (handle.offset().x + px(shift))
                .min(px(0.))
                .max(-handle.max_offset().width);
            handle.set_offset(point(x, px(0.)));
            cx.notify()
        })
    };
    row()
        .gap_0()
        .h(px(40.))
        .flex_none()
        .border_b_1()
        .border_color(rgb(p.line))
        .overflow_hidden()
        .when(handle.offset().x < px(0.), |d| d.child(arrow(false)))
        .child(
            row()
                .gap_0()
                .id(id)
                .h_full()
                .flex_1()
                .min_w_0()
                .overflow_x_scroll()
                .track_scroll(handle)
                .children(items),
        )
        .when(-handle.offset().x < handle.max_offset().width, |d| {
            d.child(arrow(true))
        })
}
impl Studio {
    fn package_toolbar(&self, p: Palette, cx: &Context<Self>) -> Div {
        let ws = &self.shell.browser.workspace;
        let l = self.language;
        let root = ws
            .root
            .as_deref()
            .map(display_path)
            .unwrap_or_else(|| l.t("还没有选择文件夹", "No folder selected").into());
        let modes = [
            l.t("选择文件夹", "Choose folder"),
            l.t("使用默认目录", "Use default directory"),
        ];
        let mode = ws.default_import as usize;
        let owner = cx.weak_entity();
        let choose = Button::new("package-import-mode").map(crate::ui::pressable)
            .small()
            .label(modes[mode])
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for (i, name) in modes.into_iter().enumerate() {
                    let owner = owner.clone();
                    menu = menu.item(PopupMenuItem::new(name).checked(i == mode).on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |s, cx| {
                                s.shell.browser.workspace.default_import = i == 1;
                                cx.notify()
                            });
                        },
                    ));
                }
                let owner = owner.clone();
                menu.separator().item(
                    PopupMenuItem::new(l.t("打开 package", "Open package"))
                        .icon(IconName::File)
                        .on_click(move |_, _, cx| {
                            let _ = owner.update(cx, |s, cx| s.pick_package(cx));
                        }),
                )
            });
        row()
            .flex_none()
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(crate::ui::control_radius())
            .px_3()
            .py_2()
            .child(
                Icon::new(IconName::FolderOpen)
                    .size(px(17.))
                    .text_color(rgb(p.brand)),
            )
            .child(
                stack()
                    .id("package-root")
                    .flex_1()
                    .overflow_hidden()
                    .child(
                        row().min_w_0().flex_none().child(
                            path_text(p, "package-root-path", &root)
                                .font_family("Consolas")
                                .font_weight(FontWeight::SEMIBOLD),
                        ),
                    )
                    .child(muted(p, l.t("本地实时数据", "Live local data")).truncate())
                    .tooltip(move |w, cx| Tooltip::new(root.clone()).rounded(crate::ui::control_radius()).build(w, cx)),
            )
            .child(choose)
            .child(
                ctl(
                    "package-import",
                    l.t("导入", "Import"),
                    false,
                    cx,
                    |s, _, cx| s.import_folder(cx),
                )
                .map(|d| self.shell.browser.mark(Spot::Import, d))
                .flex_row_reverse()
                .child(Icon::new(IconName::FolderOpen).size(px(14.))),
            )
            .child(
                ctl(
                    "package-refresh",
                    l.t("刷新", "Refresh"),
                    false,
                    cx,
                    |s, _, cx| s.load_package_tree(s.shell.browser.workspace.root.clone(), cx),
                )
                .debug_selector(|| "package-refresh".into())
                .flex_row_reverse()
                .child(Icon::new(IconName::Redo).size(px(14.))),
            )
            .child(
                ctl(
                    "package-guide",
                    l.t("示教", "Tour"),
                    true,
                    cx,
                    Self::start_package_guide,
                )
                .debug_selector(|| "package-guide".into())
                .flex_row_reverse()
                .gap(px(6.))
                .child(Icon::default().path("lucide/Lightbulb.svg").size(px(14.))),
            )
    }
    fn package_tree(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let ws = &self.shell.browser.workspace;
        let panel = stack()
            .h_full()
            .overflow_hidden()
            .flex_none()
            .w(relative(ws.sizes[0]))
            .bg(rgb(p.side))
            .child(
                row()
                    .px_3()
                    .h(px(35.))
                    .flex_none()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(
                        muted(p, l.t("文件树", "File tree"))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(11.)),
                    ),
            );
        if ws.tree.visible.is_empty() {
            return panel.child(if self.shell.working {
                blank(p, "", l.t("正在读取…", "Loading…"))
            } else {
                blank(
                    p,
                    l.t("还没有选择文件夹", "No folder selected"),
                    l.t(
                        "从顶部导入菜单选择一个文件夹。",
                        "Choose a folder from the import menu above.",
                    ),
                )
            });
        }
        let owner = cx.weak_entity();
        panel.child(
            uniform_list(
                "package-tree",
                ws.tree.visible.len(),
                move |range, _, cx| {
                    let Some(entity) = owner.upgrade() else {
                        return vec![];
                    };
                    let b = &entity.read(cx).shell.browser;
                    let tree = &b.workspace.tree;
                    range
                        .filter_map(|i| {
                            let index = *tree.visible.get(i)?;
                            let n = tree.nodes.get(index)?;
                            let folder = n.folder.is_some();
                            let open = n.expanded;
                            let can_open = folder
                                || n.name
                                    .rsplit_once('.')
                                    .is_some_and(|(_, e)| e.eq_ignore_ascii_case("package"));
                            let selected = !folder
                                && b.current.as_ref().is_some_and(|v| {
                                    workspace::same_path(&v.package.path, &n.path)
                                });
                            let tip = display_path(&n.path);
                            let owner = owner.clone();
                            Some(
                                row()
                                    .gap_1()
                                    .id(("tree-node", index))
                                    .map(|d| b.mark(Spot::File(index), d))
                                    .w_full()
                                    .h(px(27.))
                                    .pr_2()
                                    .pl(px(10. + 14. * n.depth as f32))
                                    .text_size(px(12.))
                                    .overflow_hidden()
                                    .text_color(rgb(if !can_open { p.muted } else { p.ink }))
                                    .when(selected, |d| d.bg(rgb(p.active)))
                                    .when(can_open, |d| {
                                        d.cursor_pointer().map(crate::ui::pressable).hover(move |d| {
                                            d.bg(rgb(if selected { p.active } else { p.hover }))
                                        })
                                    })
                                    .child(div().w(px(12.)).flex_none().when(folder, |d| {
                                        d.child(
                                            Icon::new(if open {
                                                IconName::ChevronDown
                                            } else {
                                                IconName::ChevronRight
                                            })
                                            .size(px(12.)),
                                        )
                                    }))
                                    .child(
                                        Icon::new(if !folder {
                                            IconName::File
                                        } else if open {
                                            IconName::FolderOpen
                                        } else {
                                            IconName::Folder
                                        })
                                        .size(px(14.))
                                        .text_color(rgb(if selected { p.brand } else { p.muted })),
                                    )
                                    .child(
                                        div().flex_1().min_w_0().truncate().child(n.name.clone()),
                                    )
                                    .when_some(n.folder, |d, count| {
                                        d.child(
                                            muted(p, number(count))
                                                .text_size(px(11.))
                                                .px_1()
                                                .bg(rgb(p.hover))
                                                .rounded(px(4.)),
                                        )
                                    })
                                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).rounded(crate::ui::control_radius()).build(w, cx))
                                    .on_click(move |_, _, cx| {
                                        if !can_open {
                                            return;
                                        }
                                        let _ = owner.update(cx, |s, cx| {
                                            let tree = &mut s.shell.browser.workspace.tree;
                                            let Some(node) = tree.nodes.get_mut(index) else {
                                                return;
                                            };
                                            if node.folder.is_some() {
                                                node.expanded = !node.expanded;
                                                tree.refresh();
                                                cx.notify();
                                            } else {
                                                let path = node.path.clone();
                                                s.browse(path, cx);
                                            }
                                        });
                                    }),
                            )
                        })
                        .collect()
                },
            )
            .w_full()
            .flex_1()
            .min_h_0()
            .track_scroll(ws.tree_scroll.clone()),
        )
    }
    fn package_tabs(&self, p: Palette, cx: &Context<Self>) -> Div {
        let b = &self.shell.browser;
        let ws = &b.workspace;
        let l = self.language;
        if ws.tabs.is_empty() {
            return row()
                .h(px(40.))
                .flex_none()
                .px_3()
                .bg(rgb(p.side))
                .border_b_1()
                .border_color(rgb(p.line))
                .child(
                    muted(
                        p,
                        l.t(
                            "从左侧选择文件夹，然后打开一个 package。",
                            "Choose a folder on the left, then open a package.",
                        ),
                    )
                    .truncate(),
                );
        }
        let items = ws.tabs.iter().enumerate().map(|(i, tab)| {
            let title = display_path(&tab.initial.package.path);
            let handle = tab.id();
            let active = b
                .current
                .as_ref()
                .is_some_and(|v| v.package.package_id == handle);
            row()
                .gap_1()
                .id(("pkg-tab", i))
                .map(|d| b.mark(Spot::Tab(i), d))
                .h_full()
                .flex_none()
                .max_w(px(210.))
                .pl_2()
                .pr_1()
                .cursor_pointer().map(crate::ui::pressable)
                .border_b_2()
                .border_color(rgb(if active { p.primary } else { p.side }))
                .text_size(px(12.))
                .bg(rgb(if active { p.surface } else { p.side }))
                .hover(move |d| d.bg(rgb(p.hover)))
                .child(
                    Icon::new(IconName::File)
                        .size(px(14.))
                        .text_color(rgb(if active { p.brand } else { p.muted })),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(basename(&title).to_owned()),
                )
                .child(small_button(
                    ("close-tab", i),
                    IconName::Close,
                    l.t("关闭", "Close"),
                    p,
                    cx,
                    move |s, _, cx| s.close_package_tab(handle, cx),
                ))
                .tooltip(move |w, cx| Tooltip::new(title.clone()).rounded(crate::ui::control_radius()).build(w, cx))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if !active {
                        s.activate_browser(handle, false, cx)
                    } else if s.shell.browser.guide.is_some() {
                        s.shell.browser.guided_opened();
                        cx.notify();
                    }
                }))
        });
        strip("open-packages", &ws.packages, items, p, cx).bg(rgb(p.side))
    }
    fn package_center(&self, p: Palette, cx: &Context<Self>) -> Div {
        let b = &self.shell.browser;
        let l = self.language;
        let panel = stack()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .child(self.package_tabs(p, cx));
        let Some(v) = &b.current else {
            return panel.child(blank(
                p,
                l.t("选择一个 package", "Select a package"),
                l.t(
                    "package 会在这里以独立 Tab 打开。",
                    "Packages open here as independent tabs.",
                ),
            ));
        };
        let path = display_path(&v.package.path);
        let selected = b.filter;
        let types = std::iter::once((None, l.t("全部", "All").to_owned(), v.resources.total))
            .chain(v.resources.type_counts.iter().map(|item| {
                (
                    Some(item.type_id),
                    rows::type_name(item.type_id, &item.name, l),
                    item.count,
                )
            }))
            .enumerate()
            .map(|(i, (kind, name, count))| {
                let active = selected == kind;
                row()
                    .id(("pkg-type", i))
                    .map(|d| b.mark(Spot::Property(i), d))
                    .h_full()
                    .flex_none()
                    .gap_1()
                    .px_2()
                    .cursor_pointer().map(crate::ui::pressable)
                    .text_size(px(12.))
                    .text_color(rgb(if active { p.brand } else { p.ink }))
                    .border_b_2()
                    .border_color(rgb(if active { p.primary } else { p.surface }))
                    .hover(move |d| d.bg(rgb(p.hover)))
                    .child(name)
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(if active { p.brand } else { p.muted }))
                            .px_1()
                            .rounded(crate::ui::control_radius())
                            .bg(rgb(if active { p.active } else { p.side }))
                            .child(number(count)),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if !active {
                            s.page_resources(0, kind, cx)
                        } else if s.shell.browser.guide.is_some() {
                            s.shell.browser.guided_filtered();
                            cx.notify();
                        }
                    }))
            });
        panel.child(row().flex_none().px_3().py_2().border_b_1().border_color(rgb(p.line))
            .child(stack().id("package-path").flex_1().overflow_hidden()
                .child(heading(basename(&path).to_owned()).truncate())
                .child(muted(p,format!("{} {} · {}",number(v.package.entry_count),l.t("资源","resources"),v.package.kind)).truncate())
                .tooltip(move|w,cx|Tooltip::new(path.clone()).rounded(crate::ui::control_radius()).build(w,cx)))
            .child(small_button("package-statistics",IconName::ChartPie,l.t("统计","Statistics"),p,cx,|s,_,cx|s.stats(cx)))
            .child(row().gap_1().flex_none().child(div().size(px(6.)).rounded(gpui::px(2.)).bg(rgb(if self.shell.working{p.brand}else{0x35b876})))
                .child(muted(p,if self.shell.working{l.t("正在读取…","Loading…")}else{l.t("就绪","Ready")}))))
            .child(b.mark(Spot::MissingType, strip("package-types",&b.workspace.categories,types,p,cx)))
            .child(div().px_3().py_2().flex_none().child(row().relative().border_1().border_color(rgb(p.line))
                .map(|d| b.mark(Spot::Search, d))
                .bg(rgb(p.bg)).rounded(px(4.)).h(px(30.)).overflow_hidden()
                .when(val(&b.query,cx).is_empty(),|d|d.child(muted(p,l.t("搜索 TGI 或语义名称（如 0x2f4e681b、greatworks，不区分大小写）","Search TGI or semantic name (e.g. 0x2f4e681b, greatworks, case-insensitive)"))
                    .absolute().left(px(31.)).right(px(9.)).truncate()))
                .child(Input::new(&b.query).cleanable(true).prefix(Icon::new(IconName::Search)).small().appearance(false))))
            .child(self.package_rows(p,cx))
    }
    pub(in crate::ui::shell) fn packages_view(
        &self,
        p: Palette,
        w: &mut Window,
        cx: &Context<Self>,
    ) -> Div {
        let b = &self.shell.browser;
        let l = self.language;
        let bounds = b.workspace.bounds.clone();
        let divider = |i: usize| {
            row()
                .id(("package-divider", i))
                .w(px(5.))
                .flex_none()
                .h_full()
                .justify_center()
                .cursor(CursorStyle::ResizeLeftRight)
                .hover(move |d| d.bg(rgb(p.active)))
                .child(
                    div()
                        .h_full()
                        .w(px(1.))
                        .bg(rgb(if b.workspace.resizing == Some(i) {
                            p.primary
                        } else {
                            p.line
                        })),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, _, _, cx| {
                        s.shell.browser.workspace.resizing = Some(i);
                        cx.notify()
                    }),
                )
        };
        stack()
            .relative()
            .flex_1()
            .size_full()
            .p_4()
            .gap_4()
            .overflow_hidden()
            .text_color(rgb(p.ink))
            .child(
                stack()
                    .flex_none()
                    .gap_1()
                    .child(heading(Page::Packages.title(l)).text_size(px(18.)))
                    .child(muted(
                        p,
                        l.t(
                            "像 IDE 一样浏览SimCityData 文件夹、package 和资源。",
                            "Browse game folders, packages, and resources like an IDE.",
                        ),
                    )),
            )
            .child(self.package_toolbar(p, cx))
            .child(
                row()
                    .relative()
                    .id("package-workspace")
                    .gap_0()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.surface))
                    .rounded(crate::ui::control_radius())
                    .child(
                        canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(self.package_tree(p, cx))
                    .child(divider(0))
                    .child(self.package_center(p, cx))
                    .child(divider(1))
                    .child(
                        self.package_detail(p, cx)
                            .map(|d| b.mark(Spot::Details, d))
                            .h_full()
                            .flex_none()
                            .w(relative(b.workspace.sizes[1]))
                            .overflow_hidden(),
                    )
                    .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                        let ws = &mut s.shell.browser.workspace;
                        if ws.resizing.is_some() {
                            ws.resize(e.position.x);
                            cx.notify()
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|s, _, _, cx| s.finish_resize(cx)),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|s, _, _, cx| s.finish_resize(cx)),
                    ),
            )
            .children(self.guide_overlay(w, cx))
            .when(b.notes.is_some(), |d| {
                d.child(self.package_note_sheet(p, w, cx))
            })
    }
}
