//! MapProjectWorkbench.vue and SceneWorkbenchLayout.vue. The viewport is the
//! same native surface for selection, preview, painting and route editing.
use super::*;
use crate::ui::{Action, Editor, map_palette};
use std::collections::HashSet;

#[derive(Default)]
pub(in crate::ui::shell) struct Workspace {
    width: std::rc::Rc<std::cell::Cell<f32>>,
    toolbar: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
    collapsed: HashSet<String>,
    expanded: HashSet<String>,
    pub(super) preview: Option<(String, Preview)>,
    pub(in crate::ui::shell) picker: bool,
    split: Option<(bool, Pixels, f32)>,
    sizes: Option<[f32; 2]>,
}
pub(super) enum Preview {
    Loading,
    Image(Arc<RenderImage>),
    Text(String),
    Unsupported,
}
impl Workspace {
    fn open(&self, path: &str) -> bool {
        if path.contains('/') {
            self.expanded.contains(path)
        } else {
            !self.collapsed.contains(path)
        }
    }
    fn toggle(&mut self, path: &str) {
        let set = if path.contains('/') {
            &mut self.expanded
        } else {
            &mut self.collapsed
        };
        if !set.remove(path) {
            set.insert(path.to_owned());
        }
    }
    fn sizes(&self) -> [f32; 2] {
        self.sizes.unwrap_or([0.17, 0.26])
    }
}
fn view(s: &mut Studio) -> &mut Workspace {
    &mut s.shell.project.map_scene
}

fn file_preview(a: &Services, project: String, path: &str, root: &std::path::Path) -> Preview {
    use image::{Frame, ImageReader};
    if matches!(
        path.rsplit('.')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "png" | "jpeg" | "jpg"
    ) {
        let load = || {
            let path = openscp_project::safe_path(root, path).ok()?;
            let mut r = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(8192);
            limits.max_image_height = Some(8192);
            r.limits(limits);
            let image = r.decode().ok()?.thumbnail(1920, 1920);
            let mut rgba = image.into_rgba8();
            for p in rgba.pixels_mut() {
                p.0.swap(0, 2)
            }
            Some(Preview::Image(Arc::new(RenderImage::new(vec![
                Frame::new(rgba),
            ]))))
        };
        return load().unwrap_or(Preview::Unsupported);
    }
    a.block_on(code_read_text(
        &a.state,
        CodePathRequest {
            project,
            relative_path: path.into(),
        },
    ))
    .map_or(Preview::Unsupported, |v| Preview::Text(v.content))
}
impl Studio {
    fn open_terrain_source(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.busy || self.shell.working {
            return;
        }
        if path == "package.json" {
            view(self).preview = None;
            if self.shell.page == Page::Editor {
                self.open_editor_tab(Tab::Package, cx)
            } else {
                if self.shell.flow.show_images {
                    self.show_artwork(cx);
                }
                if !self.shell.flow.show_images {
                    self.city_tab(Tab::Package, false, cx)
                }
            }
            return;
        }
        let Some(pr) = self.shell.project.selected.as_ref() else {
            return;
        };
        let id = pr.id;
        let Some(root) = pr.folder_path.as_ref().map(PathBuf::from) else {
            return;
        };
        let project = pr.rel_path.clone();
        let path = path.to_owned();
        if let Some(v) = self.viewport.as_mut() {
            v.hide()
        }
        view(self).preview = Some((path.clone(), Preview::Loading));
        view(self).picker = false;
        self.service(
            cx,
            move |a| Ok((file_preview(a, project, &path, &root), path)),
            move |s, (content, path), cx| {
                if s.shell
                    .project
                    .selected
                    .as_ref()
                    .is_some_and(|pr| pr.id == id)
                    && view(s).preview.as_ref().is_some_and(|(p, _)| *p == path)
                {
                    view(s).preview = Some((path, content));
                    cx.notify()
                }
            },
        )
    }
    pub(super) fn map_file_panel(&self, p: Palette, cx: &Context<Self>) -> Option<Div> {
        let (path, content) = self.shell.project.map_scene.preview.as_ref()?;
        let l = p.language;
        let bar = row()
            .px_3()
            .h(px(36.))
            .border_b_1()
            .border_color(rgb(p.line))
            .flex_none()
            .child(div().flex_1().min_w_0().truncate().child(path.clone()))
            .child(
                ctl(
                    "close-map-file",
                    l.t("返回地图", "Back to map"),
                    false,
                    cx,
                    |s, _, cx| {
                        view(s).preview = None;
                        cx.notify()
                    },
                )
                .debug_selector(|| "studio-map-file-back".into()),
            );
        let mut pane = stack().flex_1().size_full().overflow_hidden().child(bar);
        pane = match content {
            Preview::Loading => pane.child(muted(p, l.t("正在读取…", "Reading…")).p_3()),
            Preview::Unsupported => pane.child(
                muted(
                    p,
                    l.t("无法预览此文件", "No preview available for this file"),
                )
                .p_3(),
            ),
            Preview::Image(pixels) => pane.child(
                img(pixels.clone())
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .object_fit(ObjectFit::Contain),
            ),
            Preview::Text(text) => {
                let lines = Arc::new(text.lines().map(str::to_owned).collect::<Vec<_>>());
                pane.child(
                    uniform_list("map-readonly", lines.len(), move |range, _, _| {
                        range
                            .map(|i| {
                                row()
                                    .h(px(21.))
                                    .font_family("Consolas")
                                    .text_size(px(13.))
                                    .whitespace_nowrap()
                                    .child(muted(p, format!("{}", i + 1)).w(px(45.)).text_right())
                                    .child(lines[i].clone())
                            })
                            .collect()
                    })
                    .flex_1(),
                )
            }
        };
        Some(pane)
    }
    pub(super) fn map_project_tree(&self, p: Palette, cx: &Context<Self>) -> Div {
        let scene = &self.shell.project.map_scene;
        let files = &self.shell.project.entries;
        let mut list = scroll("map-project-files").gap_0().w_full();
        let fallback = CodeTreeNode {
            kind: "file".into(),
            name: "package.json".into(),
            relative_path: "package.json".into(),
            children: vec![],
            size: None,
        };
        let mut items: Vec<_> = files.iter().collect();
        if !files.iter().any(|n| n.relative_path == "package.json") {
            items.push(&fallback)
        }
        let mut skip = None::<String>;
        for (i, n) in items.into_iter().enumerate() {
            let path = n.relative_path.replace('\\', "/");
            if skip.as_ref().is_some_and(|dir| path.starts_with(dir)) {
                continue;
            }
            skip = None;
            let folder = n.kind == "folder";
            let open = folder && scene.open(&path);
            if folder && !open {
                skip = Some(format!("{path}/"));
            }
            let depth = path.matches('/').count();
            let package = path == "package.json";
            let selected = scene.preview.as_ref().map_or(
                package
                    && self.shell.page == Page::Develop
                    && self.shell.flow.cities.as_ref().is_some_and(|a| !a.welcome),
                |(file, _)| file == &path,
            );
            let key = if package {
                "studio-map-file-package".to_string()
            } else {
                format!("map-tree-{path}")
            };
            let mut line = item(("map-source", i), selected, cx, move |s, _, cx| {
                if folder {
                    view(s).toggle(&path);
                    cx.notify()
                } else {
                    s.open_terrain_source(&path, cx)
                }
            })
            .debug_selector(move || key.clone())
            .h(px(28.))
            .pl(px(14. + 13. * depth as f32))
            .pr_3()
            .gap_1()
            .text_size(px(13.))
            .when(folder, |d| {
                d.text_color(rgb(p.muted)).font_weight(FontWeight::SEMIBOLD)
            });
            if !folder && n.name.ends_with(".json") {
                line = line.child(div().flex_none().font_family("Consolas").child("{}"))
            } else {
                line = line.child(
                    Icon::new(if open {
                        IconName::FolderOpen
                    } else if folder {
                        IconName::Folder
                    } else {
                        IconName::File
                    })
                    .size(px(13.)),
                )
            }
            line = line.child(div().flex_1().min_w_0().truncate().child(n.name.clone()));
            if !folder && let Some(v) = n.size {
                let size = if v > 1_048_576 {
                    format!("{:.1}M", v as f64 / 1048576.)
                } else {
                    format!("{}K", v.div_ceil(1024))
                };
                line = line.child(muted(p, size).flex_none().text_size(px(11.)));
            }
            list = list.child(line);
        }
        stack()
            .debug_selector(|| "map-project-tree".into())
            .flex_none()
            .h_full()
            .w(relative(scene.sizes()[0]))
            .overflow_hidden()
            .bg(rgb(p.surface))
            .border_r_1()
            .border_color(rgb(p.line))
            .child(
                row()
                    .h(px(35.))
                    .flex_none()
                    .px_2()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(
                        muted(p, p.language.t("项目文件", "Project files"))
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
            )
            .child(list)
    }
    pub(in crate::ui::shell) fn close_terrain_overlay(&mut self, cx: &mut Context<Self>) -> bool {
        if self.project_terrain
            && self.shell.page == Page::Develop
            && self.focus_view
            && self.shell.project.kind_name == "map"
        {
            self.focus_view = false;
            cx.notify();
            return true;
        }
        if !self.project_terrain || self.shell.page != Page::Editor {
            return false;
        }
        if view(self).picker {
            view(self).picker = false;
        } else if view(self).preview.take().is_none() {
            if !self.focus_view {
                return false;
            }
            self.focus_view = false;
        }
        cx.notify();
        true
    }
    fn map_toolbar(&self, ed: &Editor, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let name = self
            .shell
            .flow
            .cities
            .as_ref()
            .and_then(|a| a.metadata["name"].as_str())
            .filter(|v| !v.is_empty())
            .unwrap_or(&ed.doc.name);
        let dirty = ed.changed();
        row()
            .flex_none()
            .h(px(38.))
            .px_3()
            .gap_2()
            .bg(rgb(p.surface))
            .border_y_1()
            .border_color(rgb(p.line))
            .child(Icon::default().path("lucide/Map.svg").size(px(15.)))
            .child(heading(name.to_owned()).min_w_0().truncate())
            .when(dirty, |d| d.child(muted(p, l.t("未保存", "Unsaved"))))
            .child(div().flex_1())
            .children(self.map_settings_link(cx))
            .child(
                ctl(
                    "map-height-import",
                    l.t("导入灰度图", "Import heightmap"),
                    false,
                    cx,
                    |s, _, cx| {
                        if s.changed() {
                            s.failed = Some(
                                s.language
                                    .t(
                                        "请先保存地形和路网修改。",
                                        "Save terrain and route changes first.",
                                    )
                                    .into(),
                            );
                            cx.notify()
                        } else if !s.busy && !s.shell.working && s.shell.flow.cities.is_some() {
                            s.import_graymap(cx)
                        }
                    },
                )
                .debug_selector(|| "studio-map-import".into())
                .h(px(28.))
                .px_2()
                .text_size(px(12.))
                .font_weight(FontWeight::NORMAL),
            )
            .child(
                ctl("map-save", l.t("保存", "Save"), dirty, cx, |s, w, cx| {
                    if s.changed() {
                        s.action(Action::Save(false), w, cx)
                    }
                })
                .child(Icon::default().path("lucide/Save.svg").size(px(13.)))
                .flex_row_reverse()
                .gap_1()
                .h(px(28.))
                .px_2()
                .text_size(px(12.))
                .font_weight(FontWeight::NORMAL)
                .when(!dirty, |d| {
                    d.cursor_default().bg(rgb(p.hover)).text_color(rgb(p.muted))
                })
                .debug_selector(|| "studio-map-save".into()),
            )
    }
}

fn divider(right: bool, p: Palette, cx: &Context<Studio>) -> Stateful<Div> {
    div()
        .id(if right {
            "map-divider-right"
        } else {
            "map-divider-left"
        })
        .w(px(4.))
        .flex_none()
        .h_full()
        .bg(rgb(p.side))
        .hover(move |d| d.bg(rgb(p.brand)))
        .cursor(CursorStyle::ResizeLeftRight)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                let state = view(s);
                state.split = Some((right, e.position.x, state.sizes()[right as usize]));
                cx.stop_propagation()
            }),
        )
}
fn clip(slot: usize, cx: &Context<Studio>) -> impl IntoElement {
    let weak = cx.weak_entity();
    canvas(
        |_, _, _| (),
        move |b, _, w, cx| {
            let _ = weak.update(cx, |s, _| {
                if let Some(v) = &mut s.viewport {
                    v.layer(slot, Some(b), w.scale_factor())
                }
            });
        },
    )
    .absolute()
    .inset_0()
}
fn layer_name(i: usize, l: Locale) -> &'static str {
    match i {
        0 => l.t("森林", "Forest"),
        1 => l.t("地下水", "Groundwater"),
        2 => l.t("煤炭", "Coal"),
        3 => l.t("矿石", "Ore"),
        4 => l.t("石油", "Oil"),
        5 => l.t("土壤", "Soil"),
        6 => l.t("辐射", "Radiation"),
        7 => l.t("地面污染", "Ground pollution"),
        8 => l.t("风力强度", "Wind speed"),
        9 => l.t("风向", "Wind direction"),
        _ => l.t("无", "None"),
    }
}
impl Studio {
    fn preview_field(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        view(self).picker = false;
        let Some(ed) = self.editor.as_mut() else {
            return;
        };
        ed.geometry_dirty |= ed.map_preview == Some(9) || index == Some(9);
        ed.map_preview = index;
        ed.sync_map_preview();
        cx.notify()
    }
    fn preview_tools(&self, ed: &Editor, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let current = ed.map_preview;
        let mut bar = row()
            .absolute()
            .top(px(8.))
            .right(px(8.))
            .h(px(34.))
            .max_w_full()
            .px_2()
            .gap_2()
            .occlude()
            .rounded(px(5.))
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .debug_selector(|| "map-scene-tools".into())
            .child(clip(1, cx))
            .child(
                muted(p, l.t("资源图层", "Resource layer"))
                    .min_w_0()
                    .truncate(),
            )
            .child(
                row()
                    .id("terrain-layer")
                    .debug_selector(|| "map-scene-layer".into())
                    .w(px(106.))
                    .min_w_0()
                    .h_full()
                    .justify_between()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(layer_name(current.unwrap_or(usize::MAX), l)),
                    )
                    .child(Icon::new(IconName::ChevronDown).size(px(13.)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        let data = view(s);
                        data.picker = !data.picker;
                        cx.notify()
                    })),
            )
            .child(div().w(px(1.)).h(px(15.)).bg(rgb(p.line)))
            .child(
                row()
                    .id("terrain-undo")
                    .debug_selector(|| "map-scene-undo".into())
                    .gap_1()
                    .text_size(px(12.))
                    .text_color(rgb(p.muted))
                    .child(Icon::default().path("lucide/Undo2.svg").size(px(14.)))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(l.t("撤销上一笔", "Undo stroke")),
                    )
                    .when(!ed.can_undo(), |d| d.opacity(0.65))
                    .when(ed.can_undo(), |d| {
                        d.cursor_pointer()
                            .hover(move |d| d.text_color(rgb(p.ink)))
                            .on_click(cx.listener(|s, _, w, cx| s.action(Action::Undo, w, cx)))
                    }),
            )
            .child(
                row()
                    .id("terrain-fit")
                    .debug_selector(|| "map-scene-reset".into())
                    .cursor_pointer()
                    .flex_none()
                    .h_full()
                    .child(Icon::default().path("lucide/RotateCcw.svg").size(px(14.)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        if let Some(ed) = &mut s.editor {
                            ed.camera.frame_map(&ed.doc);
                            ed.geometry_dirty = true;
                            cx.notify()
                        }
                    })),
            );
        if self.shell.project.map_scene.picker {
            let mut menu = stack()
                .id("scene-layer-options")
                .absolute()
                .top(px(36.))
                .left(px(52.))
                .w(px(150.))
                .max_h(px(242.))
                .p_1()
                .bg(rgb(p.surface))
                .border_1()
                .border_color(rgb(p.line))
                .rounded(px(4.))
                .occlude()
                .overflow_y_scroll()
                .on_mouse_down_out(cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    if let Some(bounds) = s.shell.project.map_scene.toolbar.get()
                        && bounds.contains(&e.position)
                    {
                        return;
                    }
                    view(s).picker = false;
                    cx.notify()
                }));
            for value in [
                None,
                Some(0),
                Some(1),
                Some(2),
                Some(3),
                Some(4),
                Some(5),
                Some(9),
                Some(8),
                Some(6),
                Some(7),
            ] {
                let n = value.unwrap_or(99);
                menu = menu.child(
                    item(
                        ("terrain-field", n),
                        current == value,
                        cx,
                        move |s, _, cx| s.preview_field(value, cx),
                    )
                    .debug_selector(move || format!("map-scene-field-{n}").into())
                    .h(px(26.))
                    .child(layer_name(n, l)),
                )
            }
            bar = bar.child(menu.child(clip(3, cx)));
        }
        let area = self.shell.project.map_scene.toolbar.clone();
        bar.child(
            canvas(move |b, _, _| area.set(Some(b)), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        )
    }
    pub(in crate::ui) fn terrain_workbench(
        &self,
        ed: &Editor,
        viewport: Stateful<Div>,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let map = ed.map().unwrap();
        let l = p.language;
        let scene = &self.shell.project.map_scene;
        let [_, right] = scene.sizes();
        let area = scene.width.clone();
        let mut body = div()
            .flex()
            .relative()
            .min_h_0()
            .flex_1()
            .w_full()
            .border_x_1()
            .border_color(rgb(p.line))
            .overflow_hidden()
            .child(
                canvas(
                    move |b, _, _| area.set(f32::from(b.size.width)),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                let state = view(s);
                if let Some((r, start, initial)) = state.split {
                    if e.pressed_button != Some(MouseButton::Left) {
                        state.split = None;
                        return;
                    }
                    let mut sizes = state.sizes();
                    let step = f32::from(e.position.x - start) / state.width.get().max(1.);
                    sizes[r as usize] = (initial + if r { -step } else { step })
                        .clamp(0., (0.9 - sizes[(!r) as usize]).max(0.));
                    state.sizes = Some(sizes);
                    cx.notify()
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|s, _, _, _| view(s).split = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, _, _, _| view(s).split = None),
            )
            .child(self.map_project_tree(p, cx))
            .child(divider(false, p, cx));
        let center = if let Some(file) = self.map_file_panel(p, cx) {
            file
        } else {
            let badge = |text: String, slot| {
                row()
                    .px_2()
                    .h(px(23.))
                    .min_w_0()
                    .rounded(px(3.))
                    .occlude()
                    .bg(rgb(p.surface))
                    .border_1()
                    .border_color(rgb(p.line))
                    .text_color(rgb(p.muted))
                    .text_size(px(11.))
                    .child(div().min_w_0().truncate().child(text))
                    .child(clip(slot, cx))
            };
            let km = map.meters() / 1000.;
            let near = ed.doc.extent / ed.doc.size[0] as f32;
            let side = l.t(
                "km 见方（居中范围边长 4096 m）",
                "km square (4096 m center)",
            );
            let scale = if l.0 {
                format!("16.0 m/sample · near {near:.1} m/cell")
            } else {
                format!("16.0 m/采样 · 近处 {near:.1} m/格")
            };
            div()
                .relative()
                .flex()
                .min_w_0()
                .flex_1()
                .h_full()
                .bg(rgb(0x0b0f16))
                .overflow_hidden()
                .debug_selector(|| "studio-map-canvas".into())
                .child(viewport)
                .child(world_labels(ed, l, cx))
                .child(
                    row()
                        .absolute()
                        .bottom(px(8.))
                        .right(px(8.))
                        .gap_1()
                        .max_w_full()
                        .child(badge(format!("{km:.1} {side}"), 2))
                        .child(badge(scale, 4)),
                )
                .child(self.preview_tools(ed, p, cx))
        };
        body = body.child(center).child(divider(true, p, cx)).child(
            stack()
                .w(relative(right))
                .flex_none()
                .h_full()
                .border_l_1()
                .border_color(rgb(p.line))
                .overflow_hidden()
                .debug_selector(|| "map-scene-inspector".into())
                .child(map_palette::controls(ed, map, l, cx)),
        );
        stack()
            .flex_1()
            .size_full()
            .bg(rgb(p.surface))
            .text_color(rgb(p.ink))
            .child(self.map_toolbar(ed, p, cx))
            .child(body)
    }
}

/// Draw the city and scale text at the projection used by the presented
/// frame. Clipping the small glyph rectangles keeps DX12 on the swap chain.
fn world_labels(ed: &Editor, l: Locale, cx: &Context<Studio>) -> impl IntoElement {
    use crate::edit::map_axes;
    let camera = ed.camera;
    let span = ed.doc.extent;
    let mut labels = Vec::new();
    if ed.map_layers[0]
        && let Some(map) = ed.map()
    {
        for (i, [x, y, _, _]) in map.city_boxes().enumerate() {
            let zh = map.city_names().nth(i);
            let en = map.city_names_en().nth(i);
            let name = if l.0 {
                en.filter(|s| !s.is_empty()).or(zh)
            } else {
                zh.filter(|s| !s.is_empty()).or(en)
            };
            if let Some(name) = name.filter(|s| !s.is_empty()) {
                labels.push((
                    Vec3::new(x, y, 214.),
                    name.replace(['\r', '\n'], " "),
                    12.,
                    0xffe9a8,
                ))
            }
        }
    }
    if camera.perspective {
        for (start, axis, tick) in map_axes(span) {
            let count = (span / 2048.).floor() as u32;
            for i in 0..=count {
                if i == count || i % 2 == 0 {
                    let d = 2048. * i as f32;
                    labels.push((
                        (start + axis * d + tick * 320.).extend(20.),
                        format!("{:.0}m", d - span / 2.),
                        10.,
                        0x7cbcff,
                    ))
                }
            }
        }
    }
    let weak = cx.weak_entity();
    canvas(
        |_, _, _| (),
        move |b, _, w, cx| {
            let size = Vec2::new(b.size.width.into(), b.size.height.into());
            let proj = camera.matrix(size);
            let mut rects = vec![];
            for (world, text, font_size, color) in labels {
                let screen = proj * (world / span).extend(1.);
                if screen.w <= 0. {
                    continue;
                }
                let uv = screen.truncate().truncate() / screen.w * Vec2::new(0.5, -0.5)
                    + Vec2::splat(0.5);
                let center = b.origin + point(b.size.width * uv.x, b.size.height * uv.y);
                if !b.contains(&center) {
                    continue;
                }
                let run = TextRun {
                    len: text.len(),
                    font: w.text_style().font(),
                    color: rgb(color).into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = w
                    .text_system()
                    .shape_line(text.into(), px(font_size), &[run], None);
                let origin = center - point(line.width * 0.5, px(font_size * 0.65));
                let rect = Bounds::new(
                    origin - point(px(1.), px(1.)),
                    gpui::size(line.width + px(2.), px(font_size * 1.3 + 2.)),
                );
                if !b.contains(&rect.origin)
                    || !b.contains(&rect.bottom_right())
                    || rects
                        .iter()
                        .any(|other: &Bounds<Pixels>| other.intersects(&rect))
                {
                    continue;
                }
                let _ = line.paint(origin, px(font_size * 1.3), w, cx);
                rects.push(rect)
            }
            let _ = weak.update(cx, |s, _| {
                if let Some(v) = &mut s.viewport {
                    v.labels(&rects, w.scale_factor())
                }
            });
        },
    )
    .absolute()
    .inset_0()
}
