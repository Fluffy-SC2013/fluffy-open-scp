//! RW4 inspector: selection is a section number, not a mesh ordinal.
//! Use the same bounded reads as package_service::rw4_section_detail.
use super::*;
use deck::{pair, title, toolbar};
use gpui::{Animation, AnimationExt};
use gpui_component::Sizable;
use resource_preview::Preview;
use workspace::number;

pub(super) struct Sections {
    pub(super) source: package::Rw4PreviewData,
    open: Option<u32>,
    failure: Option<String>,
    detail: Option<(package::Rw4SectionDetail, Option<Preview>)>,
}
fn label(ty: u32, name: Option<&str>) -> String {
    name.map(str::to_string)
        .unwrap_or_else(|| format!("0x{ty:X}"))
}
impl Sections {
    pub(super) fn new(source: package::Rw4PreviewData) -> Self {
        Self {
            source,
            open: None,
            failure: None,
            detail: None,
        }
    }
    pub(super) fn image_mut(&mut self) -> Option<&mut Preview> {
        self.detail.as_mut()?.1.as_mut()
    }
    pub(super) fn release(&mut self, cx: &mut Context<Studio>) {
        self.open = None;
        self.failure = None;
        if let Some((_, Some(Preview::Image { image, .. }))) = self.detail.take() {
            resource_preview::release_image(image, cx)
        }
    }
    pub(super) fn display(
        &self,
        p: Palette,
        cx: &Context<Studio>,
        _browser: &Browser,
        scroll_state: UniformListScrollHandle,
    ) -> Div {
        let l = p.language;
        let owner = cx.weak_entity();
        let count = self.source.sections.len();
        let head = row()
            .px(px(10.))
            .h(px(34.))
            .flex_none()
            .border_b_1()
            .border_color(rgb(p.line))
            .child(
                muted(p, l.t("编号", "Number"))
                    .text_size(px(11.))
                    .w(px(56.))
                    .flex_none(),
            )
            .child(
                muted(p, l.t("类型码", "Type Code"))
                    .text_size(px(11.))
                    .flex_1(),
            )
            .child(muted(p, l.t("大小", "Size")).text_size(px(11.)));
        let table = stack()
            .w_full()
            .h(px((count as f32 * 38. + 36.).clamp(240., 420.)))
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(3.))
            .overflow_hidden()
            .child(head);
        let table = if count == 0 {
            table.child(
                muted(p, l.t("暂无可用的预览。", "No preview available."))
                    .py(px(26.))
                    .text_center(),
            )
        } else {
            table.child(
                uniform_list("rw4-sections", count, move |range, _, cx| {
                    let Some(entity) = owner.upgrade() else {
                        return vec![];
                    };
                    let Some(deck::ContentView::Sections(state)) =
                        &entity.read(cx).shell.browser.deck.content
                    else {
                        return vec![];
                    };
                    range
                        .filter_map(|i| {
                            let section = state.source.sections.get(i)?;
                            let n = section.number;
                            let name = label(section.type_code, section.type_name.as_deref());
                            let owner = owner.clone();
                            Some(
                                row()
                                    .id(("rw4-row", i))
                                    .debug_selector(move || format!("rw4-section-{n}").into())
                                    .h(px(38.))
                                    .w_full()
                                    .px(px(10.))
                                    .border_b_1()
                                    .border_color(rgb(p.line))
                                    .cursor_pointer().map(crate::ui::pressable)
                                    .hover(move |d| d.bg(rgb(p.hover)))
                                    .child(
                                        muted(p, format!("#{n}"))
                                            .text_color(rgb(p.primary))
                                            .font_family("Consolas")
                                            .w(px(56.))
                                            .flex_none(),
                                    )
                                    .child(
                                        row()
                                            .gap(px(6.))
                                            .min_w_0()
                                            .flex_1()
                                            .overflow_hidden()
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_size(px(12.))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .child(name),
                                            )
                                            .when(section.type_name.is_some(), |d| {
                                                d.child(
                                                    muted(p, label(section.type_code, None))
                                                        .font_family("Consolas")
                                                        .text_size(px(11.))
                                                        .flex_none(),
                                                )
                                            }),
                                    )
                                    .child(
                                        muted(p, format!("{} B", number(section.size as usize)))
                                            .flex_none(),
                                    )
                                    .on_click(move |_, w, cx| {
                                        let _ = owner.update(cx, |s, cx| {
                                            s.focus.focus(w);
                                            s.open_rw4_section(n, cx)
                                        });
                                    }),
                            )
                        })
                        .collect()
                })
                .flex_1()
                .min_h_0()
                .w_full()
                .track_scroll(scroll_state),
            )
        };
        stack()
            .flex_1()
            .p(px(10.))
            .gap(px(10.))
            .child(
                row()
                    .flex_none()
                    .gap(px(10.))
                    .child(muted(p, self.source.file_type.clone()))
                    .child(muted(
                        p,
                        format!("{} {}", number(count), l.t("个分段", "sections")),
                    )),
            )
            .child(table)
    }
}

fn sheet_width(width: f32) -> f32 {
    (width * 0.38).clamp(420., 760.).min(width.max(0.))
}

fn bounds(min: Option<[f32; 3]>, max: Option<[f32; 3]>) -> String {
    let Some((min, max)) = min.zip(max) else {
        return "—".into();
    };
    let pos = |[x, y, z]: [f32; 3]| format!("({x:.2}, {y:.2}, {z:.2})");
    format!("{} – {}", pos(min), pos(max))
}

impl Studio {
    fn rw4_section(&self) -> Option<&Sections> {
        let b = &self.shell.browser;
        if self.shell.page != Page::Packages
            || !b.workspace.preview_mode
            || self.asset_viewer_open()
        {
            return None;
        }
        let deck::ContentView::Sections(state) = b.deck.content.as_ref()? else {
            return None;
        };
        state.open.map(|_| state)
    }
    pub(super) fn rw4_section_open(&self) -> bool {
        self.rw4_section().is_some()
    }
    pub(in crate::ui::shell) fn rw4_section_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.rw4_section_open() {
            return false;
        }
        if e.keystroke.key == "escape"
            || (e.keystroke.key == "w"
                && (e.keystroke.modifiers.control || e.keystroke.modifiers.platform))
        {
            self.close_rw4_section(cx);
            w.prevent_default();
            cx.stop_propagation();
        } else if self.rw4_section().is_some_and(|state| {
            matches!(
                state.detail.as_ref(),
                Some((_, Some(Preview::Image { .. })))
            )
        }) {
            self.preview_image_key(e, cx);
        }
        e.keystroke.key != "f11"
    }
    fn close_rw4_section(&mut self, cx: &mut Context<Self>) {
        let deck = &mut self.shell.browser.deck;
        let Some(deck::ContentView::Sections(state)) = &mut deck.content else {
            return;
        };
        state.release(cx);
        deck.generation = deck.generation.wrapping_add(1);
        deck.reset_image(cx);
        deck.loading = None;
        if let Some(view) = deck.model.take() {
            view.release(cx)
        }
        cx.notify()
    }
    pub(in crate::ui::shell) fn rw4_section_overlay(
        &self,
        p: Palette,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let state = self.rw4_section()?;
        let n = state.open?;
        let width = sheet_width(f32::from(w.viewport_size().width));
        let l = p.language;
        let mut caption = stack().flex_1();
        if let Some((detail, _)) = &state.detail {
            caption = caption
                .child(title(p, label(detail.type_code, detail.type_name.as_deref())).truncate())
                .child(muted(
                    p,
                    format!(
                        "#{} · {} {} · {} {} B",
                        n,
                        l.t("偏移", "Offset"),
                        number(detail.pos as usize),
                        l.t("大小", "Size"),
                        number(detail.size as usize)
                    ),
                ));
        } else {
            caption = caption.child(title(
                p,
                format!("{} #{n}", l.t("分段详情", "Section detail")),
            ));
        }
        let close = row()
            .id("rw4-close")
            .debug_selector(|| "rw4-close".into())
            .size(px(28.))
            .justify_center()
            .rounded(px(3.))
            .cursor_pointer().map(crate::ui::pressable)
            .hover(move |d| d.bg(rgb(p.hover)))
            .child(Icon::new(IconName::Close).small())
            .tooltip(move |w, cx| {
                gpui_component::tooltip::Tooltip::new(l.t("关闭", "Close")).rounded(crate::ui::control_radius()).build(w, cx)
            })
            .on_click(cx.listener(|s, _, _, cx| s.close_rw4_section(cx)));
        let mut panel = stack()
            .w(px(width))
            .h_full()
            .bg(rgb(p.surface))
            .border_l_1()
            .border_color(rgb(p.line))
            .occlude()
            .debug_selector(|| "rw4-sheet".into())
            .child(
                row()
                    .p(px(16.))
                    .items_start()
                    .flex_none()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(caption)
                    .child(close),
            );
        if let Some(error) = &state.failure {
            panel = panel.child(
                stack()
                    .p_4()
                    .gap_2()
                    .items_start()
                    .child(
                        muted(p, l.t("分段详情加载失败", "Failed to load section details"))
                            .text_color(rgb(p.danger)),
                    )
                    .child(muted(p, error.clone()))
                    .child(ctl(
                        "rw4-retry",
                        l.t("重试", "Retry"),
                        false,
                        cx,
                        move |s, _, cx| s.open_rw4_section(n, cx),
                    )),
            );
        } else if let Some((d, preview)) = &state.detail {
            panel = panel.child(self.rw4_section_body(d, preview.as_ref(), p, cx));
        } else {
            panel = panel.child(stack().flex_1().child(startup_loading(
                "rw4-loading",
                p,
                l.t("正在读取分段…", "Loading section…"),
            )));
        }
        let backdrop = div()
            .absolute()
            .inset_0()
            .bg(rgba(0x04050a73))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| {
                    cx.stop_propagation();
                    s.close_rw4_section(cx)
                }),
            );
        let sheet = div().absolute().inset_0().overflow_hidden().occlude();
        let pane = div().size_full().flex().justify_end().child(panel);
        if !motion::motion_enabled() {
            return Some(sheet.child(backdrop).child(pane));
        }
        Some(
            sheet
                .child(backdrop.with_animation(
                    "rw4-fade",
                    Animation::new(Duration::from_millis(280)),
                    |el, t| el.opacity(motion::ease(t)),
                ))
                .child(pane.with_animation(
                    "rw4-enter",
                    Animation::new(Duration::from_millis(320)),
                    move |el, t| el.relative().left(px(width * (1. - motion::ease(t)))),
                )),
        )
    }
    fn rw4_section_body(
        &self,
        d: &package::Rw4SectionDetail,
        preview: Option<&Preview>,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let b = &self.shell.browser;
        let n = d.number;
        let l = p.language;
        let mut body = stack().flex_1().p(px(12.)).gap(px(10.)).text_size(px(12.));
        if let Some(m) = &d.mesh {
            let mut tools = toolbar(p);
            let viewing = b.deck.loading.is_some() || b.deck.model.is_some();
            if m.exportable {
                if !viewing {
                    tools = tools.child(ctl(
                        "rw4-3d",
                        l.t("查看模型", "View model"),
                        false,
                        cx,
                        move |s, _, cx| s.view_section_mesh(n, cx),
                    ));
                }
                tools = tools.children(["obj", "glb"].into_iter().enumerate().map(|(i, ext)| {
                    ctl(
                        ("rw4-mesh-export", i),
                        format!("{} {}", l.t("导出", "Export"), ext.to_uppercase()),
                        false,
                        cx,
                        move |s, _, cx| s.save_section(n, ext, cx),
                    )
                }));
                body = body.child(tools);
            }
            body = body.child(
                stack()
                    .flex_none()
                    .gap_1()
                    .child(pair(
                        p,
                        l.t("三角形", "Triangles"),
                        number(m.decoded_triangles),
                    ))
                    .child(pair(p, l.t("顶点", "Vertices"), number(m.decoded_vertices)))
                    .child(pair(
                        p,
                        l.t("包围盒", "Bounds"),
                        bounds(m.bounds_min, m.bounds_max),
                    ))
                    .child(pair(
                        p,
                        l.t("可导出", "Exportable"),
                        if m.exportable {
                            l.t("是", "Yes")
                        } else {
                            l.t("否", "No")
                        },
                    )),
            );
            if viewing {
                body = body.child(self.package_model(p, cx));
            }
            return body;
        }
        if let (Some(image), Some(texture)) = (preview, &d.texture) {
            return body
                .child(
                    toolbar(p).children(["png", "jpg", "tga", "dds"].into_iter().enumerate().map(
                        |(i, ext)| {
                            ctl(
                                ("rw4-tex-export", i),
                                format!("{} {}", l.t("导出", "Export"), ext.to_uppercase()),
                                false,
                                cx,
                                move |s, _, cx| s.save_section(n, ext, cx),
                            )
                        },
                    )),
                )
                .child(image.display(p, cx, b))
                .child(pair(
                    p,
                    l.t("大小", "Size"),
                    format!("{} × {}", texture.width, texture.height),
                ))
                .child(pair(p, "Mip", texture.mip_count));
        }
        body.child(muted(p, l.t("原始字节", "Raw bytes"))).child(
            scroll("rw4-dump")
                .overflow_x_scroll()
                .p_2()
                .bg(rgb(p.bg))
                .rounded(px(3.))
                .child(
                    div()
                        .whitespace_nowrap()
                        .font_family("Consolas")
                        .child(d.hex_dump.clone().unwrap_or_default()),
                ),
        )
    }
    fn view_section_mesh(&mut self, n: u32, cx: &mut Context<Self>) {
        let Some((package_id, tgi)) = self.shell.browser.selected() else {
            return;
        };
        self.show_package_model(
            package::LodModelRef { package_id, tgi },
            Some(n),
            format!("Mesh #{n}"),
            cx,
        );
    }
    fn open_rw4_section(&mut self, number: u32, cx: &mut Context<Self>) {
        let Some((package_id, tgi)) = self.shell.browser.selected() else {
            return;
        };
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let deck = &mut self.shell.browser.deck;
        let Some(deck::ContentView::Sections(state)) = &mut deck.content else {
            return;
        };
        state.release(cx);
        state.open = Some(number);
        deck.reset_image(cx);
        deck.generation = deck.generation.wrapping_add(1);
        let token = deck.generation;
        cx.notify();
        let task = preview_job::spawn(cx, preview_job::READ, self.shell.browser.selected.as_ref(), move || {
            let a = &app;
            let mut d = a.block_on(package::read_rw4_section_detail(
                &a.state,
                package::Rw4SectionRequest {
                    package_id,
                    tgi,
                    number,
                },
            ))?;
            let preview = d
                .texture
                .as_ref()
                .map(|t| resource_preview::png(&t.png_base64))
                .transpose()?;
            if let Some(t) = &mut d.texture {
                t.png_base64 = String::new();
            }
            let mesh = d
                .mesh
                .as_mut()
                .is_some_and(|m| m.obj_base64.take().is_some() && m.exportable);
            Ok::<_, CommandError>((d, preview, mesh))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let deck = &mut s.shell.browser.deck;
                if token != deck.generation {
                    return;
                }
                let Some(deck::ContentView::Sections(state)) = &mut deck.content else {
                    return;
                };
                if state.open != Some(number) {
                    return;
                }
                match result {
                    Ok((d, preview, mesh)) => {
                        state.detail = Some((d, preview));
                        if mesh && s.shell.page == Page::Packages {
                            s.view_section_mesh(number, cx);
                        }
                    }
                    Err(e) => state.failure = Some(error_text(e)),
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn save_section(&mut self, number: u32, ext: &'static str, cx: &mut Context<Self>) {
        let Some((id, tgi)) = self.shell.browser.selected() else {
            return;
        };
        let name = format!("0x{:08X}-{number}.{ext}", tgi.instance);
        let pick =
            crate::ui::path_dialog::save(cx, &std::env::current_dir().unwrap_or_default(), Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = pick.await else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                s.service(
                    cx,
                    move |a| {
                        let file = a.package(id)?;
                        let entry = file
                            .entry(tgi.into())
                            .ok_or_else(|| support::invalid("entry.index"))?;
                        if u64::from(entry.decompressed_size) > package::RESOURCE_DECOMPRESSED_MAX {
                            return Err(support::invalid("input.size"));
                        }
                        let bytes = file.read(entry).map_err(support::invalid)?;
                        let out = section_bytes(&bytes, number, ext).map_err(support::invalid)?;
                        save_new(&path, &out).map_err(support::invalid)
                    },
                    |s, _, _| s.saved = true,
                )
            });
        })
        .detach()
    }
}
pub(super) fn save_new(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create_new(path)?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    if result.is_err() {
        drop(file);
        let _ = std::fs::remove_file(path);
    }
    result
}
fn section_bytes(bytes: &[u8], number: u32, ext: &str) -> anyhow::Result<Vec<u8>> {
    use sc_exporter::TextureOutputFormat as T;
    let file = rw4::Rw4File::parse(bytes)?;
    if matches!(ext, "obj" | "glb") {
        let mesh = file.decode_mesh(bytes, number)?;
        anyhow::ensure!(mesh.is_exportable(), "mesh.unsupported");
        if ext == "obj" {
            return Ok(sc_exporter::export_obj(&mesh).into_bytes());
        }
        let skeleton = file
            .sections_of_type(rw4::SectionType::RW4_SKELETON)
            .next()
            .map(|s| file.decode_skeleton(bytes, s.number))
            .transpose()?;
        let mut animations = Vec::new();
        for section in file.sections_of_type(rw4::SectionType::ANIM) {
            let anim = file.decode_anim(bytes, section.number)?;
            if skeleton
                .as_ref()
                .is_none_or(|s| s.hierarchy.id == anim.skeleton_id)
            {
                animations.push(anim)
            }
        }
        Ok(sc_exporter::export_glb(&mesh, skeleton.as_ref(), &animations).bytes)
    } else {
        let tex = file.decode_texture(bytes, number)?;
        anyhow::ensure!(
            u64::from(tex.width) * u64::from(tex.height) * 4 <= package::RESOURCE_DECOMPRESSED_MAX
                && tex.blob.len() as u64 <= package::RESOURCE_DECOMPRESSED_MAX,
            "texture.size"
        );
        let f = match ext {
            "jpg" => T::Jpg,
            "dds" => T::Dds,
            "tga" => T::Tga,
            "png" => T::Png,
            _ => anyhow::bail!("format.unsupported"),
        };
        Ok(sc_exporter::export_texture(&tex, f)?)
    }
}

#[cfg(test)]
mod tests {
    use super::{bounds, label, sheet_width};

    #[test]
    fn rw4_sheet_follows_section_names_and_viewport_breakpoints() {
        assert_eq!(label(0xAB, None), "0xAB");
        assert_eq!(label(0xAB, Some("Mesh")), "Mesh");
        assert_eq!(bounds(None, Some([0.; 3])), "—");
        assert_eq!(
            bounds(Some([1., 2., 3.]), Some([4., 5., 6.])),
            "(1.00, 2.00, 3.00) – (4.00, 5.00, 6.00)"
        );
        assert_eq!(sheet_width(330.), 330.);
        assert_eq!(sheet_width(1024.), 420.);
        assert_eq!(sheet_width(1500.), 570.);
        assert_eq!(sheet_width(2400.), 760.);
    }

    #[cfg(all(feature = "overview-tests", feature = "shell-smoke", debug_assertions))]
    #[test]
    fn rw4_sheet_escape_and_close_keep_the_underlying_section_table() {
        use super::{Locale, Page, Palette, Sections, Studio, apply_controls, deck, package};
        use gpui::{AppContext, TestAppContext, px, size};
        let mut test = TestAppContext::single();
        test.update(|cx| {
            gpui_component::init(cx);
            apply_controls(Palette::new(Locale(false), true), cx);
        });
        let mut handle = None;
        let (_, cx) = test.add_window_view(|w, cx| {
            let view = cx.new(|cx| {
                let mut s = Studio::new(w, cx);
                s.smoke = true;
                s.shell.working = true;
                s.shell.page = Page::Packages;
                s.shell.browser.workspace.preview_mode = true;
                s.shell.browser.deck.content = Some(deck::ContentView::Sections(Sections::new(
                    package::Rw4PreviewData {
                        file_type: "Model".into(),
                        sections: vec![package::Rw4SectionDto {
                            number: 7,
                            type_name: Some("Mesh".into()),
                            type_code: 0x20009,
                            size: 380,
                        }],
                    },
                )));
                s
            });
            handle = Some(view.clone());
            gpui_component::Root::new(view, w, cx)
        });
        let owner = handle.unwrap();
        cx.simulate_resize(size(px(1500.), px(860.)));
        for escape in [true, false] {
            cx.update(|w, cx| {
                owner.update(cx, |s, cx| {
                    let Some(deck::ContentView::Sections(state)) =
                        &mut s.shell.browser.deck.content
                    else {
                        panic!()
                    };
                    state.open = Some(7);
                    state.failure = Some("test".into());
                    s.focus.focus(w);
                    cx.notify();
                })
            });
            cx.run_until_parked();
            let sheet = cx.debug_bounds("rw4-sheet").unwrap();
            assert_eq!(sheet.size.width, px(570.));
            if escape {
                cx.simulate_keystrokes("escape")
            } else {
                let center = cx.debug_bounds("rw4-close").unwrap().center();
                cx.simulate_click(center, Default::default());
            }
            cx.run_until_parked();
            cx.update(|_, cx| {
                let s = owner.read(cx);
                assert!(!s.rw4_section_open());
                let Some(deck::ContentView::Sections(state)) = &s.shell.browser.deck.content else {
                    panic!()
                };
                assert_eq!(state.source.sections[0].number, 7);
                assert!(state.detail.is_none() && state.failure.is_none());
            });
        }
    }
}
