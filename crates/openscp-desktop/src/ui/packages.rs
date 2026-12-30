#[cfg(all(
    test,
    feature = "overview-tests",
    feature = "shell-smoke",
    debug_assertions
))]
#[path = "packages/headless.rs"]
mod headless;
use super::*;
#[path = "packages/deck.rs"]
mod deck;
#[path = "packages/effect.rs"]
mod effect;
#[path = "packages/font.rs"]
mod font;
#[path = "packages/asset_scene.rs"]
mod asset_scene;
#[path = "packages/model_loading.rs"]
mod model_loading;
#[path = "packages/model.rs"]
mod model;
#[path = "packages/properties.rs"]
mod properties;
#[path = "packages/sections.rs"]
mod sections;
#[path = "packages/source.rs"]
mod source;

#[path = "packages/inspect.rs"]
mod details;
#[path = "packages/explorer.rs"]
mod explorer;
#[path = "packages/mesh.rs"]
mod mesh;
#[path = "packages/notes.rs"]
mod notes;
#[path = "packages/rows.rs"]
mod rows;
#[path = "packages/workspace.rs"]
mod workspace;
use workspace::Workspace;
#[path = "media.rs"]
mod media;
#[path = "property.rs"]
mod property;
#[path = "resource_preview.rs"]
mod resource_preview;
use package::{ExportFormat as Format, TgiDto as Tgi};
pub(super) struct Browser {
    notes: Option<notes::Sheet>,
    edit: Option<property::PropertyDraft>,
    deck: deck::Deck,
    preview: Option<resource_preview::Preview>,
    media: Option<media::Panel>,
    regions: Vec<sc_properties::region_map::RegionSummary>,
    workspace: Workspace,
    pub(super) current: Option<package::OpenPackageResponse>,
    code_focus: FocusHandle,
    query: Entity<InputState>,
    effect_query: Entity<InputState>,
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
        let query = field(w, cx, "");
        cx.subscribe(
            &query,
            |s, _, event: &gpui_component::input::InputEvent, cx| {
                if matches!(event, gpui_component::input::InputEvent::Change) {
                    s.defer_package_query(cx);
                }
            },
        )
        .detach();
        let effect_query = field(w, cx, "");
        cx.subscribe(
            &effect_query,
            |_, _, _: &gpui_component::input::InputEvent, cx| cx.notify(),
        )
        .detach();
        Self {
            code_focus: cx.focus_handle(),
            effect_query,
            notes: None,
            edit: None,
            deck: Default::default(),
            preview: None,
            media: None,
            regions: vec![],
            workspace: Workspace::new(),
            current: None,
            query,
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
        self.deck.release(cx);
        self.hex = None;
        self.props = None;
        self.stats = None;
        self.workspace.mesh_targets = None;
        self.formats = false
    }
    fn selected(&self) -> Option<(u64, Tgi)> {
        Some((
            self.current.as_ref()?.package.package_id,
            self.selected.clone()?,
        ))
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
        if let Some(id) = self.shell.browser.workspace.handle(&path) {
            self.activate_browser(id, raster, cx);
            return;
        }
        self.service(
            cx,
            move |a| {
                a.block_on(async {
                    // The prop editor and the file explorer share one pool. Follow
                    // stores/gamePackages.ts: evict editor-only registrations solely
                    // when an attempted open reaches the package limit.
                    let open = || {
                        package::open_package(
                            &a.state,
                            package::OpenPackageRequest { path: path.clone() },
                        )
                    };
                    let opened = match open().await {
                        Err(e)
                            if e.code == "limit_exceeded"
                                && e.message.contains("too many open packages") =>
                        {
                            let _ = package::release_prop_model_packages(&a.state).await;
                            open().await?
                        }
                        other => other?,
                    };
                    let file = a.package(opened.package.package_id)?;
                    let regions = if file.entries().iter().any(|v| v.id.type_id == 0x03e4_21f0) {
                        sc_properties::region_map::list_regions(&file)
                    } else {
                        vec![]
                    };
                    let codecs = file
                        .entries()
                        .iter()
                        .any(|v| media::supported(v.id.type_id))
                        .then(media::Codecs::detect);
                    Ok((opened, regions, codecs))
                })
            },
            move |s, (v, regions, codecs), cx| {
                if let Some(codecs) = codecs {
                    s.shell.browser.workspace.codecs = codecs;
                }
                let id = v.package.package_id;
                s.shell.browser.workspace.remember(v, regions);
                s.activate_browser(id, raster, cx)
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
            move |s, v, cx| {
                let b = &mut s.shell.browser;
                b.filter = filter;
                if let Some(current) = &mut b.current {
                    current.resources = v;
                    b.workspace.rows = UniformListScrollHandle::new();
                    s.browser_names(cx)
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
        let unsupported = b.selected.as_ref() == Some(&t) && b.deck.unsupported;
        let props = props && b.can_preview(&t);
        b.clear(cx);
        b.deck.unsupported = unsupported;
        b.selected = Some(t.clone());
        b.workspace.preview_mode = props;
        b.workspace.hex_scroll = UniformListScrollHandle::new();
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
                |s, v, cx| s.present_property(v, cx),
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
                    if size == 0 {
                        return Ok(package::ResourceBytes {
                            package_id: id,
                            tgi: t,
                            offset: 0,
                            total_length: 0,
                            bytes: Vec::new(),
                        });
                    }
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
                |s, v, cx| {
                    let empty = v.total_length == 0;
                    s.shell.browser.hex = Some(v);
                    if empty {
                        s.shell.browser.deck.unsupported = true
                    } else {
                        s.package_hex_actions(cx)
                    }
                },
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
        self.browser_note(v.package.path.clone(), t.clone(), cx)
    }
    fn browser_note(&mut self, path: String, t: Tgi, cx: &mut Context<Self>) {
        self.open_note(
            service::ResourceAnnotation {
                id: 0,
                package_path: path,
                type_id: t.type_id,
                group_id: t.group,
                instance: t.instance,
                title: key(&t),
                topic: self.language.t("资源", "Resource").into(),
                content: String::new(),
                created_at: 0,
                updated_at: 0,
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
}
