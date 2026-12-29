use super::*;
#[path = "media.rs"]
mod media;
#[path = "property.rs"]
mod property;
#[path = "resource_preview.rs"]
mod resource_preview;
use package::{ExportFormat as Format, TgiDto as Tgi};
pub(super) struct Browser {
    edit: Option<property::PropertyDraft>,
    preview: Option<resource_preview::Preview>,
    media: Option<media::Panel>,
    regions: Vec<sc_properties::region_map::RegionSummary>,
    files: Vec<PackageFile>,
    pub(super) current: Option<package::OpenPackageResponse>,
    query: Entity<InputState>,
    filter: Option<u32>,
    selected: Option<Tgi>,
    pub(super) hex: Option<package::ResourceBytes>,
    props: Option<package::PropertyPreviewData>,
    stats: Option<service::stats::PackageStatisticsResponse>,
    formats: bool,
    export: Option<package::ExportStatus>,
}
impl Browser {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        Self {
            edit: None,
            preview: None,
            media: None,
            regions: vec![],
            files: vec![],
            current: None,
            query: field(w, cx, ""),
            filter: None,
            selected: None,
            hex: None,
            props: None,
            stats: None,
            formats: false,
            export: None,
        }
    }
    fn clear(&mut self, cx: &mut Context<Studio>) {
        if let Some(media) = self.media.take() {
            media.release(cx)
        }
        if let Some(resource_preview::Preview::Image { image, .. }) = self.preview.take() {
            cx.defer(move |cx| cx.drop_image(image, None));
        }
        self.hex = None;
        self.props = None;
        self.stats = None;
        self.formats = false
    }
    fn selected(&self) -> Option<(u64, Tgi)> {
        Some((
            self.current.as_ref()?.package.package_id,
            self.selected.clone()?,
        ))
    }
}
fn collect_files(folders: Vec<GameFolder>, out: &mut Vec<PackageFile>) {
    for f in folders {
        out.extend(f.files);
        collect_files(f.children, out)
    }
}
fn key(t: &Tgi) -> String {
    format!("{:08X} · {:08X} · {:08X}", t.type_id, t.group, t.instance)
}
impl Studio {
    pub(super) fn pick_package(&self, cx: &mut Context<Self>) {
        let q = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.language.t("打开资源包", "Open package").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = q.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |s, cx| s.browse(path.display().to_string(), cx));
            }
        })
        .detach()
    }
    pub(super) fn scan_packages(&mut self, cx: &mut Context<Self>) {
        if self.shell.browser.edit.is_some() {
            return;
        }
        if self.shell.browser.current.is_some() {
            let b = &self.shell.browser;
            return self.page_resources(0, b.filter, cx);
        }
        self.service(
            cx,
            |a| {
                a.block_on(async {
                    let mut files = vec![];
                    if let Some(root) = settings_get(&a.state).await?.game_data_path {
                        collect_files(list_game_tree(DirectoryRequest { root }).await?, &mut files);
                    }
                    Ok(files)
                })
            },
            |s, v, _| s.shell.browser.files = v,
        )
    }
    pub(super) fn browse(&mut self, path: String, cx: &mut Context<Self>) {
        if self.shell.working {
            return;
        }
        if self.shell.browser.property_changed(cx) {
            self.navigate(Page::Packages, cx);
            self.failed = Some(
                self.language
                    .t(
                        "请先导出或放弃当前属性修改。",
                        "Export or discard the current property edits first.",
                    )
                    .into(),
            );
            cx.notify();
            return;
        }
        self.shell.browser.edit = None;
        let raster = self.shell.page == Page::Raster;
        self.navigate(Page::Packages, cx);
        let old = self
            .shell
            .browser
            .current
            .as_ref()
            .map(|b| b.package.package_id);
        self.service(
            cx,
            move |a| {
                a.block_on(async {
                    let opened =
                        package::open_package(&a.state, package::OpenPackageRequest { path })
                            .await?;
                    if let Some(id) = old
                        && id != opened.package.package_id
                    {
                        package::close_package(&a.state, id).await?
                    }
                    let file = a.package(opened.package.package_id)?;
                    let regions = if file.entries().iter().any(|v| v.id.type_id == 0x03e4_21f0) {
                        sc_properties::region_map::list_regions(&file)
                    } else {
                        vec![]
                    };
                    Ok((opened, regions))
                })
            },
            move |s, (v, regions), cx| {
                let b = &mut s.shell.browser;
                b.clear(cx);
                b.regions = regions;
                b.current = Some(v);
                b.filter = None;
                b.selected = None;
                if raster {
                    s.page_resources(0, Some(studio_tools::RASTER), cx)
                }
            },
        )
    }
    pub(super) fn close_browser(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self
            .shell
            .browser
            .current
            .as_ref()
            .map(|v| v.package.package_id)
        else {
            return;
        };
        self.service(
            cx,
            move |a| a.block_on(package::close_package(&a.state, id)),
            |s, _, cx| {
                let b = &mut s.shell.browser;
                b.clear(cx);
                b.current = None;
                b.selected = None;
                b.filter = None;
                s.scan_packages(cx)
            },
        )
    }
    pub(super) fn page_resources(
        &mut self,
        offset: usize,
        filter: Option<u32>,
        cx: &mut Context<Self>,
    ) {
        let b = &self.shell.browser;
        let Some(v) = &b.current else { return };
        let request = package::ListResourcesRequest {
            package_id: v.package.package_id,
            offset: Some(offset),
            limit: Some(v.resources.limit),
            filter: Some(val(&b.query, cx)),
            type_id: filter,
        };
        self.service(
            cx,
            move |a| a.block_on(package::list_resources(&a.state, request)),
            move |s, v, _| {
                let b = &mut s.shell.browser;
                b.filter = filter;
                if let Some(current) = &mut b.current {
                    current.resources = v
                }
            },
        )
    }
    pub(super) fn inspect(&mut self, t: Tgi, offset: u64, props: bool, cx: &mut Context<Self>) {
        let Some(id) = self
            .shell
            .browser
            .current
            .as_ref()
            .map(|v| v.package.package_id)
        else {
            return;
        };
        if self.shell.working {
            return;
        }
        let b = &mut self.shell.browser;
        b.clear(cx);
        b.selected = Some(t.clone());
        if props {
            let lang = self.language.t("zh-CN", "en-US").to_owned();
            self.service(
                cx,
                move |a| {
                    a.block_on(package::read_property_preview(
                        &a.state,
                        package::ReadPropertyPreviewRequest {
                            package_id: id,
                            tgi: t,
                            lang: Some(lang),
                        },
                    ))
                },
                |s, v, _| s.shell.browser.props = Some(v),
            )
        } else {
            self.service(
                cx,
                move |a| {
                    let file = a.package(id)?;
                    let entry = file
                        .entry(t.clone().into())
                        .ok_or_else(|| support::invalid("resource.notFound"))?;
                    let size = if entry.compressed {
                        u64::from(entry.decompressed_size)
                    } else {
                        entry.stored_len()
                    };
                    let length = size
                        .saturating_sub(offset)
                        .min(package::RESOURCE_BYTES_MAX as u64)
                        as usize;
                    a.block_on(package::read_resource_bytes(
                        &a.state,
                        package::ReadResourceBytesRequest {
                            package_id: id,
                            tgi: t,
                            offset,
                            length,
                        },
                    ))
                },
                |s, v, _| s.shell.browser.hex = Some(v),
            )
        }
    }
    fn stats(&mut self, cx: &mut Context<Self>) {
        let Some(v) = &self.shell.browser.current else {
            return;
        };
        let paths = vec![v.package.path.clone()];
        self.service(
            cx,
            move |a| {
                a.block_on(service::stats::package_statistics(
                    a.handle(),
                    service::stats::PackageStatisticsRequest { paths },
                ))
            },
            |s, v, cx| {
                let b = &mut s.shell.browser;
                b.clear(cx);
                b.stats = Some(v);
                b.selected = None
            },
        )
    }
    pub(super) fn note(&mut self, cx: &mut Context<Self>) {
        let b = &self.shell.browser;
        let (Some(v), Some(t)) = (&b.current, &b.selected) else {
            return;
        };
        self.open_note(
            service::ResourceAnnotation {
                id: 0,
                package_path: v.package.path.clone(),
                type_id: t.type_id,
                group_id: t.group,
                instance: t.instance,
                title: key(t),
                topic: self.language.t("资源", "Resource").into(),
                content: String::new(),
                created_at: 0,
                updated_at: 0,
            },
            cx,
        )
    }
    fn viewport_resource(&mut self, cx: &mut Context<Self>) {
        let Some((id, t)) = self.shell.browser.selected() else {
            return;
        };
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        self.request(
            false,
            move || {
                let file = app
                    .package(id)
                    .map_err(|e| anyhow::anyhow!(error_text(e)))?;
                let t: dbpf::ResourceId = t.into();
                let i = file
                    .entries()
                    .iter()
                    .position(|v| v.id == t)
                    .ok_or_else(|| anyhow::anyhow!("entry.index"))?;
                document::entry_with_state(&file, i, Some(&app.state)).map(Loaded::Doc)
            },
            cx,
        )
    }
    fn export_file(&mut self, format: Format, ext: &str, cx: &mut Context<Self>) {
        let Some(media::Target {
            package_id,
            tgi,
            media_id,
        }) = self.shell.browser.export_target(format)
        else {
            self.failed = Some(
                self.language
                    .t(
                        "请先在音频预览中选择音源。",
                        "Select a source in the audio preview first.",
                    )
                    .into(),
            );
            cx.notify();
            return;
        };
        let suffix = media_id.map(|id| format!("-{id:08X}")).unwrap_or_default();
        let name = format!(
            "{:08X}-{:08X}-{:08X}{suffix}.{ext}",
            tgi.type_id, tgi.group, tgi.instance
        );
        let path =
            cx.prompt_for_new_path(&std::env::current_dir().unwrap_or_default(), Some(&name));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(file))) = path.await {
                let req = package::ExportRequest {
                    package_id,
                    tgi,
                    format,
                    output_path: file.display().to_string(),
                    media_id,
                };
                let _ = this.update(cx, |s, cx| {
                    s.service(
                        cx,
                        move |a| a.block_on(package::export(&a.state, req)),
                        |s, v, cx| {
                            s.shell.browser.formats = false;
                            s.watch_export(v.job_id, cx)
                        },
                    )
                });
            }
        })
        .detach()
    }
    fn watch_export(&self, id: u64, cx: &mut Context<Self>) {
        let Some(a) = self.shell.services.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            loop {
                let app = a.clone();
                let r = cx
                    .background_executor()
                    .spawn(async move { app.block_on(package::export_status(&app.state, id)) })
                    .await;
                let done = r
                    .as_ref()
                    .map_or(true, |v| matches!(v.phase.as_str(), "succeeded" | "failed"));
                if this
                    .update(cx, |s, cx| {
                        match r {
                            Ok(v) => s.shell.browser.export = Some(v),
                            Err(e) => s.failed = Some(error_text(e)),
                        }
                        cx.notify()
                    })
                    .is_err()
                    || done
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
            }
        })
        .detach();
    }
    pub(super) fn packages_view(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let b = &self.shell.browser;
        if b.edit.is_some() {
            return self.property_view(p, cx);
        }
        let mut top = row().child(ctl(
            "open-package",
            l.t("打开资源包", "Open package"),
            true,
            cx,
            |s, _, cx| s.pick_package(cx),
        ));
        let Some(v) = &b.current else {
            let mut files = scroll("packages-list");
            for (i, f) in b.files.iter().enumerate() {
                let path = f.path.clone();
                files = files.child(
                    item(("package", i), false, cx, move |s, _, cx| {
                        s.browse(path.clone(), cx)
                    })
                    .h(px(48.))
                    .child(
                        stack()
                            .flex_1()
                            .child(heading(f.name.clone()))
                            .child(muted(p, f.path.clone()).truncate()),
                    )
                    .child(muted(p, format!("{:.2} MiB", f.size as f64 / 1048576.))),
                )
            }
            if b.files.is_empty() {
                files = files.child(muted(
                    p,
                    l.t(
                        "打开本地资源包，或在设置中选择游戏数据目录。",
                        "Open a local package or select a game data folder in Settings.",
                    ),
                ))
            }
            return panel(p).flex_1().child(top).child(files);
        };
        let r = &v.resources;
        let filter = b.filter;
        top = top
            .child(ctl(
                "close-package",
                l.t("关闭", "Close"),
                false,
                cx,
                |s, _, cx| s.close_browser(cx),
            ))
            .child(muted(p, v.package.path.clone()).flex_1().truncate())
            .child(ctl(
                "stats",
                l.t("统计", "Statistics"),
                false,
                cx,
                |s, _, cx| s.stats(cx),
            ));
        let mut left = panel(p).w(px(328.)).flex_none().p_3().gap_2().child(
            row()
                .child(div().flex_1().child(Input::new(&b.query)))
                .child(ctl(
                    "query",
                    l.t("检索", "Search"),
                    false,
                    cx,
                    move |s, _, cx| s.page_resources(0, filter, cx),
                )),
        );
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
            left = left.child(regions)
        }
        let mut types = row()
            .id("types")
            .flex_wrap()
            .flex_none()
            .max_h(px(104.))
            .overflow_y_scroll()
            .child(ctl(
                "all-types",
                l.t("全部", "All"),
                filter.is_none(),
                cx,
                |s, _, cx| s.page_resources(0, None, cx),
            ));
        for (i, t) in r.type_counts.iter().enumerate() {
            let id = t.type_id;
            types = types.child(ctl(
                ("type", i),
                format!("{} · {}", t.name, t.count),
                filter == Some(id),
                cx,
                move |s, _, cx| s.page_resources(0, Some(id), cx),
            ))
        }
        let mut list = scroll("entries");
        for (i, e) in r.items.iter().enumerate() {
            let t = e.tgi.clone();
            list = list.child(
                item(
                    ("resource", i),
                    b.selected.as_ref().is_some_and(|v| key(v) == key(&t)),
                    cx,
                    move |s, _, cx| {
                        s.inspect(
                            t.clone(),
                            0,
                            t.type_id == sc_properties::PROPERTY_RESOURCE_TYPE,
                            cx,
                        )
                    },
                )
                .text_size(px(12.))
                .font_family("Consolas")
                .child(key(&e.tgi)),
            )
        }
        let prev = r.offset.saturating_sub(r.limit);
        let next = r.offset + r.items.len();
        left = left.child(types).child(list).child(
            row()
                .justify_between()
                .child(ctl("prev", "‹", false, cx, move |s, _, cx| {
                    s.page_resources(prev, filter, cx)
                }))
                .child(muted(
                    p,
                    format!("{}–{} / {}", (r.offset + 1).min(r.total), next, r.total),
                ))
                .when(next < r.total, |d| {
                    d.child(ctl("next", "›", false, cx, move |s, _, cx| {
                        s.page_resources(next, filter, cx)
                    }))
                }),
        );
        let mut right = panel(p).flex_1().overflow_hidden();
        if let Some(t) = &b.selected {
            let a = t.clone();
            let c = t.clone();
            let view =
                (t.type_id == studio_tools::RASTER).then_some(rw4::raster::RasterView::Quantized);
            right = right.child(heading(key(t))).child(
                row()
                    .flex_wrap()
                    .child(ctl(
                        "hex",
                        l.t("字节", "Hex"),
                        false,
                        cx,
                        move |s, _, cx| s.inspect(a.clone(), 0, false, cx),
                    ))
                    .child(ctl(
                        "preview-text",
                        l.t("文本", "Text"),
                        matches!(b.preview, Some(resource_preview::Preview::Text { .. })),
                        cx,
                        |s, _, cx| s.preview_resource(true, None, cx),
                    ))
                    .child(ctl(
                        "preview-image",
                        l.t("图像", "Image"),
                        matches!(b.preview, Some(resource_preview::Preview::Image { .. })),
                        cx,
                        move |s, _, cx| s.preview_resource(false, view, cx),
                    ))
                    .when(t.type_id == sc_properties::PROPERTY_RESOURCE_TYPE, |d| {
                        d.child(ctl(
                            "prop",
                            l.t("属性", "Properties"),
                            false,
                            cx,
                            move |s, _, cx| s.inspect(c.clone(), 0, true, cx),
                        ))
                    })
                    .when(media::supported(t.type_id), |d| {
                        d.child(ctl(
                            "preview-media",
                            if t.type_id == 0x3768_40D7 {
                                l.t("视频", "Video")
                            } else {
                                l.t("音频", "Audio")
                            },
                            b.media.is_some(),
                            cx,
                            |s, w, cx| s.open_media(w, cx),
                        ))
                    })
                    .when(!media::supported(t.type_id), |d| {
                        d.child(ctl(
                            "graphics",
                            l.t("在视图中打开", "Viewport"),
                            true,
                            cx,
                            |s, w, cx| s.confirm_view(w, cx, |s, cx| s.viewport_resource(cx)),
                        ))
                    })
                    .child(ctl(
                        "annotate",
                        l.t("批注", "Annotate"),
                        false,
                        cx,
                        |s, w, cx| s.guard(w, cx, |s, _, cx| s.note(cx)),
                    ))
                    .child(ctl(
                        "export",
                        l.t("导出", "Export"),
                        false,
                        cx,
                        |s, _, cx| {
                            s.shell.browser.formats = !s.shell.browser.formats;
                            cx.notify()
                        },
                    )),
            );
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
        if let Some(media) = &b.media {
            return stack().flex_1().gap_3().child(top).child(
                div()
                    .flex()
                    .gap_2()
                    .flex_1()
                    .min_h_0()
                    .child(left)
                    .child(right.child(media.display(p, cx))),
            );
        }
        if let Some(preview) = &b.preview {
            return stack().flex_1().gap_3().child(top).child(
                div()
                    .flex()
                    .gap_2()
                    .flex_1()
                    .min_h_0()
                    .child(left)
                    .child(right.child(preview.display(p, cx))),
            );
        }
        let mut details = scroll("details").overflow_x_scroll();
        if let Some(data) = &b.hex {
            let a = data.tgi.clone();
            let c = a.clone();
            let prev = data
                .offset
                .saturating_sub(package::RESOURCE_BYTES_MAX as u64);
            let next = data.offset + data.bytes.len() as u64;
            right = right.child(
                row()
                    .when(data.offset > 0, |d| {
                        d.child(ctl("hex-prev", "‹", false, cx, move |s, _, cx| {
                            s.inspect(a.clone(), prev, false, cx)
                        }))
                    })
                    .child(muted(
                        p,
                        format!("{}–{next} / {} B", data.offset, data.total_length),
                    ))
                    .when(next < data.total_length, |d| {
                        d.child(ctl("hex-next", "›", false, cx, move |s, _, cx| {
                            s.inspect(c.clone(), next, false, cx)
                        }))
                    }),
            );
            for (i, bytes) in data.bytes.chunks(16).enumerate() {
                let value = bytes
                    .iter()
                    .map(|n| format!("{n:02X}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                details = details.child(
                    div()
                        .font_family("Consolas")
                        .whitespace_nowrap()
                        .flex_none()
                        .text_size(px(13.))
                        .child(format!("{:08X}   {value}", data.offset + i as u64 * 16)),
                )
            }
        } else if let Some(data) = &b.props {
            right = right.child(row().child(ctl(
                "edit-properties",
                l.t("编辑属性", "Edit properties"),
                true,
                cx,
                |s, w, cx| s.edit_properties(w, cx),
            )));
            for e in &data.entries {
                details = details.child(
                    stack()
                        .py_1()
                        .gap_1()
                        .child(heading(
                            e.name.clone().unwrap_or_else(|| format!("{:08X}", e.hash)),
                        ))
                        .child(muted(p, format!("{} · {}", e.type_name, e.value))),
                )
            }
        } else if let Some(stats) = &b.stats {
            for e in &stats.extensions {
                details = details.child(
                    row()
                        .justify_between()
                        .child(e.ext.clone())
                        .child(muted(p, format!("{}   ·   {} B", e.count, e.stored_size))),
                )
            }
        } else {
            details = details.child(muted(
                p,
                l.t("选择一个资源查看内容", "Select a resource to inspect it"),
            ))
        }
        stack().flex_1().gap_3().child(top).child(
            div()
                .flex()
                .gap_2()
                .flex_1()
                .min_h_0()
                .child(left)
                .child(right.child(details)),
        )
    }
}
