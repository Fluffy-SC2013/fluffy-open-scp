use super::*;
impl Studio {
    pub(super) fn region_links(&self, p: Palette, cx: &Context<Self>) -> AnyElement {
        let l = self.language;
        let b = &self.shell.browser;
        let Some(v) = &b.current else {
            return div().into_any_element();
        };
        if !b.regions.is_empty() {
            let id = v.package.package_id;
            let mut regions = row()
                .id("regions")
                .flex_wrap()
                .flex_none()
                .max_h(px(104.))
                .overflow_y_scroll()
                .child(muted(p, l.t("地区", "Regions")));
            for (i, region) in b.regions.iter().enumerate() {
                let group = region.group;
                let label = if l.0 {
                    &region.display_name_en
                } else {
                    &region.display_name
                };
                let name = label.clone().unwrap_or_else(|| region.numeric_id.clone());
                regions = regions.child(ctl(
                    ("region", i),
                    name.clone(),
                    false,
                    cx,
                    move |s, w, cx| {
                        let name = name.clone();
                        s.confirm_view(w, cx, move |s, cx| {
                            let Some(app) = s.shell.services.clone() else {
                                return;
                            };
                            s.request(
                                false,
                                move || {
                                    let file = app
                                        .package(id)
                                        .map_err(|e| anyhow::anyhow!(error_text(e)))?;
                                    document::Document::region(&file, group, name).map(Loaded::Doc)
                                },
                                cx,
                            )
                        })
                    },
                ))
            }
            return regions.into_any_element();
        }
        div().into_any_element()
    }
    pub(super) fn export_links(&self, mut right: Div, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let b = &self.shell.browser;
        if let Some(t) = &b.selected {
            if b.formats {
                let mut formats = row().flex_wrap();
                for (i, format) in [
                    Format::Raw,
                    Format::Obj,
                    Format::Glb,
                    Format::Png,
                    Format::Jpg,
                    Format::Gif,
                    Format::Tga,
                    Format::Dds,
                    Format::Wav,
                    Format::Mp3,
                    Format::Ogg,
                    Format::Flac,
                    Format::Vp6,
                    Format::Mp4,
                ]
                .into_iter()
                .enumerate()
                {
                    if !media::show_format(t.type_id, format) {
                        continue;
                    }
                    let ext = format!("{format:?}").to_ascii_lowercase();
                    formats = formats.child(ctl(
                        ("format", i),
                        ext.to_uppercase(),
                        false,
                        cx,
                        move |s, _, cx| s.export_file(format, &ext, cx),
                    ))
                }
                right = right.child(formats)
            }
        }
        if let Some(v) = &b.export {
            right = right.child(muted(
                p,
                format!(
                    "{}   {}   {}",
                    match v.phase.as_str() {
                        "succeeded" => l.t("已导出", "Exported"),
                        "failed" => l.t("导出失败", "Export failed"),
                        "queued" => l.t("等待导出", "Queued"),
                        _ => l.t("导出中", "Exporting"),
                    },
                    v.output_path,
                    v.error.as_deref().unwrap_or_default()
                ),
            ))
        }
        right
    }
}

use explorer::{blank, small_button};
use workspace::{id, label, number, size};
impl Studio {
    pub(super) fn resource_preview(&mut self, t: Tgi, w: &mut Window, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        let b = &mut self.shell.browser;
        b.clear(cx);
        b.selected = Some(t.clone());
        b.workspace.preview_mode = true;
        match t.type_id {
            rows::PROP => self.inspect(t, 0, true, cx),
            kind if media::supported(kind) => self.open_media(w, cx),
            studio_tools::RASTER => {
                self.preview_resource(false, Some(rw4::raster::RasterView::Quantized), cx)
            }
            kind if rows::text_type(kind) => self.preview_resource(true, None, cx),
            _ => self.preview_resource(false, None, cx),
        }
    }
    pub(super) fn package_detail(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let b = &self.shell.browser;
        let right = stack().bg(rgb(p.side));
        if let Some(v) = &b.stats {
            return right
                .child(heading(l.t("资源统计", "Resource statistics")).p_3())
                .child(
                    scroll("pkg-stats")
                        .px_3()
                        .children(v.extensions.iter().map(|e| {
                            row()
                                .child(div().min_w_0().flex_1().truncate().child(e.ext.clone()))
                                .child(muted(p, number(e.count as usize)))
                                .child(muted(p, size(e.decompressed_size)))
                        })),
                );
        }
        let Some(t) = &b.selected else {
            return right.child(blank(
                p,
                "",
                l.t(
                    "资源详情将在右侧工作区显示。",
                    "Resource details appear in this workspace.",
                ),
            ));
        };
        let copied = b.workspace.copied == Some(id(t));
        let name = b
            .workspace
            .matches
            .get(&id(t))
            .or(b.workspace.selection_name.as_ref())
            .cloned()
            .unwrap_or_else(|| b.workspace.name(t));
        let preview = b.workspace.preview_mode;
        let tab = |mode: bool| {
            let t = t.clone();
            row()
                .id(("pkg-mode", mode as usize))
                .justify_center()
                .flex_1()
                .h_full()
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(if mode == preview { p.brand } else { p.muted }))
                .border_b_2()
                .border_color(rgb(if mode == preview { p.primary } else { p.side }))
                .hover(move |d| d.bg(rgb(p.hover)))
                .child(if mode {
                    l.t("预览", "Preview")
                } else {
                    "Hex"
                })
                .on_click(cx.listener(move |s, _, w, cx| {
                    if mode {
                        s.resource_preview(t.clone(), w, cx)
                    } else {
                        s.inspect(t.clone(), 0, false, cx)
                    }
                }))
        };
        let right = right
            .child(
                stack()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .child(row().child(heading(name).flex_1().truncate()).when(
                        t.type_id == rows::RW4 || t.type_id == rows::PROP && b.workspace.unit,
                        |d| {
                            d.child(
                                ctl(
                                    "pkg-mesh",
                                    l.t("导出 Mesh", "Export mesh"),
                                    false,
                                    cx,
                                    |s, _, cx| s.mesh_targets(cx),
                                )
                                .h(px(23.))
                                .child(Icon::new(IconName::ChevronDown).size(px(11.))),
                            )
                        },
                    ))
                    .child(
                        row()
                            .gap_1()
                            .child(
                                muted(p, label(t))
                                    .font_family("Consolas")
                                    .flex_1()
                                    .truncate(),
                            )
                            .child(small_button(
                                "pkg-copy",
                                if copied {
                                    IconName::Check
                                } else {
                                    IconName::Copy
                                },
                                if copied {
                                    l.t("已复制", "Copied")
                                } else {
                                    l.t("复制 TGI", "Copy TGI")
                                },
                                p,
                                cx,
                                |s, _, cx| {
                                    let Some((_, t)) = s.shell.browser.selected() else {
                                        return;
                                    };
                                    cx.write_to_clipboard(ClipboardItem::new_string(label(&t)));
                                    let tag = id(&t);
                                    s.shell.browser.workspace.copied = Some(tag);
                                    cx.spawn(async move |this, cx| {
                                        cx.background_executor()
                                            .timer(Duration::from_millis(1500))
                                            .await;
                                        let _ = this.update(cx, |s, cx| {
                                            if s.shell.browser.workspace.copied == Some(tag) {
                                                s.shell.browser.workspace.copied = None;
                                                cx.notify()
                                            }
                                        });
                                    })
                                    .detach();
                                    cx.notify();
                                },
                            ))
                            .child(small_button(
                                "pkg-export",
                                IconName::ExternalLink,
                                l.t("导出", "Export"),
                                p,
                                cx,
                                |s, _, cx| {
                                    let b = &mut s.shell.browser;
                                    b.formats = !b.formats;
                                    cx.notify()
                                },
                            )),
                    ),
            )
            .child(
                row()
                    .h(px(34.))
                    .gap_0()
                    .flex_none()
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(tab(false))
                    .child(tab(true)),
            );
        let right = self.export_links(right, p, cx).when_some(
            b.workspace.mesh_targets.as_ref(),
            |d, targets| {
                d.child(
                    row()
                        .px_2()
                        .py_1()
                        .flex_wrap()
                        .when(targets.is_empty(), |d| {
                            d.child(muted(p, l.t("没有可导出的网格", "No exportable meshes")))
                        })
                        .children(targets.iter().enumerate().map(|(i, (name, target))| {
                            let target = target.clone();
                            ctl(("pkg-lod", i), name.clone(), false, cx, move |s, _, cx| {
                                s.save_white_mesh(target.clone(), cx)
                            })
                        })),
                )
            },
        );
        let tools = row()
            .flex_none()
            .flex_wrap()
            .gap_1()
            .px_2()
            .py_1()
            .child(ctl(
                "pkg-view",
                l.t("视口", "Viewport"),
                false,
                cx,
                |s, w, cx| s.confirm_view(w, cx, |s, cx| s.viewport_resource(cx)),
            ))
            .when(preview, |d| {
                d.child(ctl(
                    "pkg-text",
                    l.t("文本", "Text"),
                    false,
                    cx,
                    |s, _, cx| s.preview_resource(true, None, cx),
                ))
                .child(ctl(
                    "pkg-image",
                    l.t("图像", "Image"),
                    false,
                    cx,
                    |s, _, cx| s.preview_resource(false, None, cx),
                ))
            })
            .when(t.type_id == rows::PROP, |d| {
                d.child(ctl(
                    "pkg-edit",
                    l.t("编辑属性", "Edit properties"),
                    false,
                    cx,
                    |s, w, cx| s.edit_properties(w, cx),
                ))
            })
            .child(small_button(
                "pkg-new-note",
                IconName::BookOpen,
                l.t("批注", "Notes"),
                p,
                cx,
                |s, w, cx| s.guard(w, cx, |s, _, cx| s.note(cx)),
            ));
        let body = if let Some(media) = &b.media {
            media.display(p, cx)
        } else if let Some(v) = &b.preview {
            v.display(p, cx)
        } else if let Some(v) = &b.props {
            self.property_summary(v, p, cx)
        } else if let Some(v) = &b.hex {
            self.hex_panel(v, p, cx)
        } else if self.shell.working {
            blank(p, "", l.t("正在读取…", "Loading…"))
        } else {
            blank(p, "", l.t("暂无可用的预览。", "No preview available."))
        };
        right.child(tools).child(body)
    }
    fn property_summary(
        &self,
        v: &package::PropertyPreviewData,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let owner = cx.weak_entity();
        stack()
            .flex_1()
            .px_2()
            .child(
                muted(
                    p,
                    format!(
                        "{} · {}",
                        p.language.t("属性", "Properties"),
                        number(v.claimed_count as usize)
                    ),
                )
                .py_1(),
            )
            .child(
                uniform_list("pkg-properties", v.entries.len(), move |range, _, cx| {
                    let Some(entity) = owner.upgrade() else {
                        return vec![];
                    };
                    let Some(v) = &entity.read(cx).shell.browser.props else {
                        return vec![];
                    };
                    range
                        .filter_map(|i| {
                            let e = v.entries.get(i)?;
                            let name = e
                                .name
                                .clone()
                                .unwrap_or_else(|| format!("0x{:08x}", e.hash));
                            Some(
                                stack()
                                    .h(px(44.))
                                    .justify_center()
                                    .border_b_1()
                                    .border_color(rgb(p.line))
                                    .child(
                                        row()
                                            .text_size(px(12.))
                                            .child(div().flex_1().truncate().child(name))
                                            .child(muted(p, e.type_name.clone()).truncate()),
                                    )
                                    .child(
                                        muted(p, e.value.clone())
                                            .truncate()
                                            .font_family("Consolas"),
                                    ),
                            )
                        })
                        .collect()
                })
                .w_full()
                .min_h_0()
                .flex_1(),
            )
    }
    fn hex_panel(&self, v: &package::ResourceBytes, p: Palette, cx: &Context<Self>) -> Div {
        let owner = cx.weak_entity();
        let l = self.language;
        let bytes = v.bytes.len();
        let prev = v.offset.saturating_sub(package::RESOURCE_BYTES_MAX as u64);
        let next = v.offset + bytes as u64;
        let page = |forward: bool| {
            let enabled = if forward {
                next < v.total_length
            } else {
                v.offset > 0
            };
            let offset = if forward { next } else { prev };
            let t = v.tgi.clone();
            small_button(
                ("pkg-hex-page", forward as usize),
                if forward {
                    IconName::ChevronRight
                } else {
                    IconName::ChevronLeft
                },
                if forward {
                    l.t("下一页", "Next")
                } else {
                    l.t("上一页", "Previous")
                },
                p,
                cx,
                move |s, _, cx| {
                    if enabled {
                        s.inspect(t.clone(), offset, false, cx)
                    }
                },
            )
            .when(!enabled, |d| d.opacity(0.42).cursor_default())
        };
        stack()
            .flex_1()
            .child(
                row()
                    .px_2()
                    .flex_none()
                    .child(page(false))
                    .child(
                        muted(
                            p,
                            format!(
                                "{:08X} – {:08X} / {}",
                                v.offset,
                                next.saturating_sub(1),
                                size(v.total_length)
                            ),
                        )
                        .flex_1()
                        .truncate(),
                    )
                    .child(page(true)),
            )
            .child(
                div()
                    .id("pkg-hex-scroll")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .overflow_x_scroll()
                    .child(
                        uniform_list("pkg-hex", bytes.div_ceil(16), move |range, _, cx| {
                            let Some(entity) = owner.upgrade() else {
                                return vec![];
                            };
                            let Some(v) = &entity.read(cx).shell.browser.hex else {
                                return vec![];
                            };
                            range
                                .filter_map(|i| {
                                    let line = hex_line(v.offset, &v.bytes, i)?;
                                    Some(
                                        div()
                                            .h(px(18.))
                                            .px_2()
                                            .text_size(px(11.))
                                            .font_family("Consolas")
                                            .whitespace_nowrap()
                                            .child(line),
                                    )
                                })
                                .collect()
                        })
                        .flex_none()
                        .h_full()
                        .w(px(530.))
                        .track_scroll(self.shell.browser.workspace.hex_scroll.clone()),
                    ),
            )
    }
}
pub(super) fn hex_line(offset: u64, bytes: &[u8], i: usize) -> Option<String> {
    use std::fmt::Write;
    let start = i.checked_mul(16)?;
    let line = bytes.get(start..bytes.len().min(start.saturating_add(16)))?;
    if line.is_empty() {
        return None;
    }
    let mut text = format!("{:08X}  ", offset + start as u64);
    for b in line {
        write!(text, "{b:02x} ").unwrap();
    }
    text.extend(std::iter::repeat_n(' ', 1 + 3 * (16 - line.len())));
    text.extend(line.iter().map(|&b| {
        if (32..=126).contains(&b) {
            b as char
        } else {
            '.'
        }
    }));
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::hex_line;
    #[test]
    fn package_hex_scroll_row_boundaries() {
        let mut bytes = vec![0; 16];
        bytes.extend([31, 32, 65, 126, 127, 255]);
        let row = hex_line(0xAFF0, &bytes, 1).unwrap();
        assert!(row.starts_with("0000B000  1f 20 41 7e 7f ff"));
        assert_eq!(&row[59..], ". A~..");
        assert!(hex_line(0, &bytes, 2).is_none());
        assert!(hex_line(0, &[], 0).is_none());
    }
}
