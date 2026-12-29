//! Standalone profiles and source catalogue from RasterEditor.vue.
use super::scope::{Sources, menu};
use super::*;
use base64::Engine as _;
use serde::Deserialize;
use serde_json::json;

const PROFILES: [&str; 3] = ["lot-mask", "decal-sign", "decal-graffiti"];
const SIGN: [[u32; 2]; 3] = [[256, 128], [128, 256], [128, 128]];
const GRAFFITI: [[u32; 2]; 3] = [[128, 64], [64, 128], [64, 64]];
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Source {
    tgi: package::TgiDto,
    owner: package::TgiDto,
    entry_index: Option<usize>,
    #[serde(default)]
    key: String,
}
fn tgi(v: &package::TgiDto) -> String {
    format!("{:08x}:{:08x}:{:08x}", v.type_id, v.group, v.instance)
}
pub(super) struct Panel {
    pub sources: Sources,
    profile: Option<usize>,
    catalogue: Vec<Source>,
    listed: bool,
    loading: bool,
    generation: u64,
    visible: Vec<usize>,
    query: Entity<InputState>,
    width: Entity<InputState>,
    height: Entity<InputState>,
    scroll: UniformListScrollHandle,
}
impl Panel {
    pub fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let query = field(w, cx, "");
        cx.subscribe(
            &query,
            |s, _, event: &gpui_component::input::InputEvent, cx| {
                if matches!(event, gpui_component::input::InputEvent::Change) {
                    s.shell.tools.raster.filter(cx);
                    cx.notify();
                }
            },
        )
        .detach();
        Self {
            sources: Default::default(),
            profile: None,
            catalogue: vec![],
            visible: vec![],
            generation: 0,
            loading: false,
            listed: false,
            scroll: UniformListScrollHandle::new(),
            query,
            width: field(w, cx, "64"),
            height: field(w, cx, "64"),
        }
    }
    fn filter(&mut self, cx: &App) {
        let query = val(&self.query, cx).to_ascii_lowercase();
        let needle = query.trim().trim_start_matches("0x");
        self.visible = self
            .catalogue
            .iter()
            .enumerate()
            .filter_map(|(i, e)| e.key.contains(needle).then_some(i))
            .collect();
        self.scroll = UniformListScrollHandle::new();
    }
    pub fn clear(&mut self, _cx: &mut Context<Studio>) {
        self.catalogue.clear();
        self.generation += 1;
        self.loading = false;
        self.visible.clear();
        self.listed = false;
        self.scroll = UniformListScrollHandle::new();
    }
}
fn catalogue(
    a: &Services,
    dir: String,
    path: String,
    profile: usize,
) -> Result<Vec<Source>, CommandError> {
    scope::acquire(a, dir, false, |scope| {
        let file = scope
            .packages
            .iter()
            .find(|f| f.path == path)
            .ok_or_else(|| support::invalid("package.notFound"))?;
        let list = a.block_on(service::raster_catalog::list_raster_catalog(
            &a.state,
            file.package_id,
            PROFILES[profile].to_owned(),
        ))?;
        let mut entries: Vec<Source> =
            serde_json::from_value(serde_json::to_value(list).map_err(support::invalid)?)
                .map_err(support::invalid)?;
        for e in &mut entries {
            let suffix = e.entry_index.map(|i| format!(" #{i}")).unwrap_or_default();
            e.key = format!("{} · {}{suffix}", tgi(&e.tgi), tgi(&e.owner));
        }
        Ok(entries)
    })
}
fn snapshot(
    profile: usize,
    name: String,
    size: [u32; 2],
    pixels: &[u8],
    mips: bool,
) -> serde_json::Value {
    json!({
        "format":"openscp.raster","schema_version":1,"profile":PROFILES[profile],"name":name,"source":null,
        "image":{"width":size[0],"height":size[1],"encoding":"rgba8-base64",
            "data":base64::engine::general_purpose::STANDARD.encode(pixels)},
        "parameters":null,"sampling":{"generateMips":mips,"metersPerPixel":0.75},
        "lot":{"colors":[[0,0,0,0],[255,0,0,0],[0,255,0,0],[0,0,255,0]],"baseTile":8,
          "borderColors":[[156,156,156],[156,156,156],[156,156,156],[156,156,156]],
          "borderPatternIndices":[0,0,0,0],"borderWidths":[0,0,0,0],"target":null},
        "decal":{"colors":["#ffffff","#ffffff","#ffffff","#ffffff"],
            "aspectRatio":size[0] as f64/size[1] as f64,"entryId":"","replaceInstance":"","atlas":null}
    })
}
impl Studio {
    fn raster_json(&self, cx: &mut Context<Self>) {
        let Some(profile) = self.shell.tools.raster.profile else {
            return;
        };
        let Some(ed) = &self.editor else {
            return;
        };
        let Content::Texture(pixels) = &ed.doc.content else {
            return;
        };
        let (name, size, bytes, mips) = (
            ed.doc.name.clone(),
            ed.doc.size,
            pixels.clone(),
            self.shell.tools.mips,
        );
        let q = cx.prompt_for_new_path(
            &std::env::current_dir().unwrap_or_default(),
            Some("texture.raster.json"),
        );
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = q.await else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                s.service(
                    cx,
                    move |_| {
                        let data = snapshot(profile, name, size, &bytes, mips);
                        std::fs::write(path, serde_json::to_vec(&data).map_err(support::invalid)?)
                            .map_err(support::invalid)
                    },
                    |s, _, _| s.saved = true,
                )
            });
        })
        .detach()
    }
    pub(super) fn raster_list(&mut self, cx: &mut Context<Self>) {
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let r = &mut self.shell.tools.raster;
        let (Some(profile), Some(path)) = (r.profile, r.sources.current()) else {
            return;
        };
        if r.loading {
            return;
        }
        let dir = r.sources.directory.clone();
        r.loading = true;
        let generation = r.generation;
        // Catalogue scanning can outlive a tab change; ignore stale rows and
        // allow the editor and directory selector to remain usable meanwhile.
        let task = cx
            .background_executor()
            .spawn(async move { catalogue(&app, dir, path, profile) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let r = &mut s.shell.tools.raster;
                if r.generation != generation {
                    return;
                }
                r.loading = false;
                match result {
                    Ok(items) => {
                        r.catalogue = items;
                        r.listed = true;
                        r.filter(cx);
                    }
                    Err(e) if s.shell.page == Page::Raster => s.failed = Some(error_text(e)),
                    Err(_) => {}
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    fn raster_entry(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let r = &self.shell.tools.raster;
        let Some(path) = r.sources.current() else {
            return;
        };
        let Some(source) = r.catalogue.get(index) else {
            return;
        };
        let id: dbpf::ResourceId = source.tgi.clone().into();
        self.confirm_view(w, cx, move |s, cx| {
            s.request(
                false,
                move || {
                    let pkg = dbpf::Package::open(PathBuf::from(path))?;
                    let idx = pkg
                        .entries()
                        .iter()
                        .position(|x| x.id == id)
                        .ok_or_else(|| anyhow::anyhow!("resource.notFound"))?;
                    document::entry(&pkg, idx).map(Loaded::Doc)
                },
                cx,
            )
        })
    }
    fn raster_blank(&mut self, [width, height]: [u32; 2], w: &mut Window, cx: &mut Context<Self>) {
        self.confirm_view(w, cx, move |s, cx| {
            s.request(
                false,
                move || {
                    document::Document::texture(
                        "texture.png".into(),
                        width,
                        height,
                        vec![0; (width * height * 4) as usize],
                    )
                    .map(Loaded::Doc)
                },
                cx,
            )
        })
    }
    pub(super) fn raster_source(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let r = &self.shell.tools.raster;
        let profile = r.profile;
        let enabled = profile.is_some()
            && self
                .editor
                .as_ref()
                .is_some_and(|e| matches!(e.doc.content, Content::Texture(_)));
        let prompt = l.t("选择 Raster 类型以开始", "Choose a Raster type to begin");
        let profiles = menu(
            "raster-purpose",
            vec![
                l.t("地面绘制", "Ground painting").into(),
                l.t("贴花绘制", "Decal painting").into(),
                l.t("涂鸦", "Graffiti").into(),
            ],
            profile,
            prompt,
            cx,
            |s, i, w, cx| {
                let r = &mut s.shell.tools.raster;
                r.profile = Some(i);
                r.query.update(cx, |input, cx| input.set_value("", w, cx));
                r.clear(cx);
                s.raster_list(cx);
                cx.notify()
            },
        );
        let top = stack().flex_1().child(
            row()
                .px_4()
                .py_2()
                .min_h(px(54.))
                .flex_wrap()
                .bg(rgb(p.surface))
                .border_b_1()
                .border_color(rgb(p.line))
                .child(muted(p, l.t("Raster 用途", "Raster purpose")))
                .child(profiles)
                .child(div().flex_1())
                .child(
                    ctl(
                        "raster-png",
                        l.t("无损 PNG", "Lossless PNG"),
                        false,
                        cx,
                        move |s, w, cx| {
                            if enabled {
                                s.action(Action::Save(true), w, cx)
                            }
                        },
                    )
                    .when(!enabled, |d| d.opacity(0.48).cursor_default()),
                )
                .child(
                    ctl(
                        "raster-json",
                        l.t("导出 JSON", "Export JSON"),
                        false,
                        cx,
                        move |s, _, cx| {
                            if enabled {
                                s.raster_json(cx)
                            }
                        },
                    )
                    .when(!enabled, |d| d.opacity(0.48).cursor_default()),
                )
                .child(
                    ctl(
                        "raster-package",
                        l.t("保存副本 .package", "Save copy .package"),
                        true,
                        cx,
                        move |s, _, cx| {
                            if enabled {
                                s.prompt_raster_export(cx)
                            }
                        },
                    )
                    .when(!enabled, |d| d.opacity(0.48).cursor_default()),
                )
                .child(self.source_actions(false, p, cx)),
        );
        let main = stack()
            .flex_1()
            .h_full()
            .gap_3()
            .items_center()
            .justify_center();
        let Some(profile) = profile else {
            return top.child(main.child(heading(prompt)));
        };
        let top = top.when(enabled, |d| {
            let tools = &self.shell.tools;
            let mut bar = row()
                .px_4()
                .py_1()
                .flex_wrap()
                .flex_none()
                .border_b_1()
                .border_color(rgb(p.line));
            if let Some(id) = self.editor.as_ref().and_then(|e| e.doc.raster_id) {
                bar = bar.child(muted(p, id.to_string()));
            } else {
                bar = bar
                    .child(muted(p, l.t("组 ID", "Group ID")))
                    .child(div().w(px(102.)).child(Input::new(&tools.group)))
                    .child(muted(p, l.t("实例 ID", "Instance ID")))
                    .child(div().w(px(102.)).child(Input::new(&tools.instance)));
            }
            d.child(
                bar.child(
                    Switch::new("copy-mips")
                        .checked(tools.mips)
                        .label(l.t("生成 mip 层级", "Generate mipmaps"))
                        .on_click(cx.listener(|s, v: &bool, _, cx| {
                            s.shell.tools.mips = *v;
                            cx.notify()
                        })),
                ),
            )
        });
        let sizes = match profile {
            1 => SIGN,
            2 => GRAFFITI,
            _ => [[64, 64], [128, 128], [256, 256]],
        };
        let names = [
            l.t("绘制 Lot 地面遮罩", "Paint a Lot ground mask"),
            l.t("绘制发光招牌", "Paint a lighted sign"),
            l.t("绘制墙面涂鸦", "Paint wall graffiti"),
        ];
        let main = main
            .child(
                Icon::new(IconName::Palette)
                    .size(px(24.))
                    .text_color(rgb(p.brand)),
            )
            .child(heading(names[profile]))
            .child(muted(
                p,
                l.t(
                    "选择原始资源或创建空白画布。",
                    "Choose a source or create a blank canvas.",
                ),
            ))
            .child(
                row()
                    .flex_wrap()
                    .justify_center()
                    .children(sizes.into_iter().enumerate().map(|(i, dims)| {
                        ctl(
                            ("raster-size", i),
                            format!("{} × {}", dims[0], dims[1]),
                            i == 0,
                            cx,
                            move |s, w, cx| s.raster_blank(dims, w, cx),
                        )
                    })),
            )
            .child(ctl(
                "raster-image",
                l.t("导入图片", "Import image"),
                false,
                cx,
                |s, w, cx| s.action(Action::Open(Open::Texture), w, cx),
            ))
            .when(enabled, |d| {
                d.child(ctl(
                    "resume-paint",
                    l.t("继续绘制", "Resume painting"),
                    true,
                    cx,
                    |s, w, cx| s.go(Page::Editor, w, cx),
                ))
            });
        let owner = cx.weak_entity();
        let sources = stack()
            .flex_none()
            .w(px(292.))
            .h_full()
            .p_3()
            .gap_2()
            .bg(rgb(p.surface))
            .border_r_1()
            .border_color(rgb(p.line))
            .child(heading(l.t("创建 / 载入副本", "Create / load copy")))
            .when(profile == 0, |d| {
                d.child(
                    row()
                        .child(muted(p, l.t("宽 px", "W px")))
                        .child(div().min_w_0().flex_1().child(Input::new(&r.width)))
                        .child(muted(p, l.t("高 px", "H px")))
                        .child(div().min_w_0().flex_1().child(Input::new(&r.height))),
                )
                .child(ctl(
                    "new-raster-size",
                    l.t("创建空白副本", "Create blank copy"),
                    false,
                    cx,
                    |s, w, cx| {
                        let r = &s.shell.tools.raster;
                        let size = |v: &Entity<InputState>| {
                            val(v, cx)
                                .trim()
                                .parse::<u32>()
                                .ok()
                                .filter(|n| (1..=4096).contains(n))
                        };
                        if let (Some(width), Some(height)) = (size(&r.width), size(&r.height)) {
                            s.raster_blank([width, height], w, cx)
                        } else {
                            s.failed = Some(
                                s.language
                                    .t(
                                        "宽高须为 1 到 4096 像素。",
                                        "Width and height must be between 1 and 4096 pixels.",
                                    )
                                    .into(),
                            );
                            cx.notify()
                        }
                    },
                ))
            })
            .child(muted(p, l.t("已打开的包", "Opened packages")))
            .child(menu(
                "raster-packages",
                r.sources.paths.iter().map(|v| scope::name(v)).collect(),
                Some(r.sources.selected),
                l.t("选择资源包", "Choose package"),
                cx,
                |s, i, _, cx| {
                    let r = &mut s.shell.tools.raster;
                    r.sources.selected = i;
                    r.clear(cx);
                    s.raster_list(cx);
                    cx.notify()
                },
            ))
            .child(ctl(
                "raster-catalogue",
                if r.loading {
                    l.t("正在读取资源…", "Reading resources…")
                } else {
                    l.t("读取资源目录", "Load catalogue")
                },
                false,
                cx,
                |s, _, cx| s.raster_list(cx),
            ))
            .child(
                row().child(muted(p, l.t("筛选 TGI", "Filter TGI"))).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&r.query).cleanable(true)),
                ),
            )
            .when(r.listed, |d| {
                d.child(muted(
                    p,
                    format!(
                        "{} / {} {}",
                        r.visible.len(),
                        r.catalogue.len(),
                        l.t("项", "entries")
                    ),
                ))
            })
            .child(
                uniform_list("raster-sources", r.visible.len(), move |range, _, cx| {
                    let Some(entity) = owner.upgrade() else {
                        return vec![];
                    };
                    let r = &entity.read(cx).shell.tools.raster;
                    range
                        .filter_map(|i| {
                            let i = *r.visible.get(i)?;
                            let e = r.catalogue.get(i)?;
                            let owner = owner.clone();
                            Some(
                                stack()
                                    .id(("raster-resource", i))
                                    .h(px(42.))
                                    .justify_center()
                                    .px_2()
                                    .cursor_pointer()
                                    .hover(move |d| d.bg(rgb(p.hover)))
                                    .child(div().text_size(px(12.)).child(tgi(&e.tgi)))
                                    .child(muted(
                                        p,
                                        format!(
                                            "{}{}",
                                            tgi(&e.owner),
                                            e.entry_index
                                                .map(|idx| format!(" #{idx}"))
                                                .unwrap_or_default()
                                        ),
                                    ))
                                    .on_click(move |_, w, cx| {
                                        let _ = owner.update(cx, |s, cx| s.raster_entry(i, w, cx));
                                    }),
                            )
                        })
                        .collect()
                })
                .track_scroll(r.scroll.clone())
                .flex_1()
                .min_h_0()
                .w_full(),
            );
        top.child(row().gap_0().flex_1().min_h_0().child(sources).child(main))
    }
}

#[cfg(test)]
mod tests {
    use super::{GRAFFITI, PROFILES, SIGN, snapshot};
    use base64::Engine as _;
    #[test]
    fn raster_profiles_export_lossless_mask_channels() {
        for (i, [w, h]) in [[64, 64], SIGN[0], GRAFFITI[0]].into_iter().enumerate() {
            let pixels = [0u8, 35, 193, 255].repeat((w * h) as usize);
            let v = snapshot(i, "测试".into(), [w, h], &pixels, true);
            assert_eq!(v["format"], "openscp.raster");
            assert_eq!(v["profile"], PROFILES[i]);
            assert_eq!(v["sampling"]["generateMips"], true);
            assert_eq!(v["image"]["encoding"], "rgba8-base64");
            assert_eq!(
                base64::engine::general_purpose::STANDARD
                    .decode(v["image"]["data"].as_str().unwrap())
                    .unwrap(),
                pixels
            );
        }
    }
}
