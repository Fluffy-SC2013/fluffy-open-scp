//! RW4 inspector: selection is a section number, not a mesh ordinal.
//! Use the same bounded reads as package_service::rw4_section_detail.
use super::*;
use deck::{pair, title, toolbar};
use resource_preview::Preview;
use workspace::{number, size};

pub(super) struct Sections {
    pub(super) source: package::Rw4PreviewData,
    detail: Option<(package::Rw4SectionDetail, Option<Preview>)>,
}
fn label(ty: u32, name: Option<&str>) -> String {
    name.map(str::to_string)
        .unwrap_or_else(|| format!("0x{ty:08X}"))
}
impl Sections {
    pub(super) fn new(source: package::Rw4PreviewData) -> Self {
        Self {
            source,
            detail: None,
        }
    }
    pub(super) fn image_mut(&mut self) -> Option<&mut Preview> {
        self.detail.as_mut()?.1.as_mut()
    }
    pub(super) fn release(&mut self, cx: &mut Context<Studio>) {
        if let Some((_, Some(Preview::Image { image, .. }))) = self.detail.take() {
            resource_preview::release_image(image, cx)
        }
    }
    pub(super) fn display(
        &self,
        p: Palette,
        cx: &Context<Studio>,
        browser: &Browser,
        scroll_state: UniformListScrollHandle,
    ) -> Div {
        let l = p.language;
        let owner = cx.weak_entity();
        let Some((d, preview)) = &self.detail else {
            return stack()
                .flex_1()
                .child(
                    toolbar(p)
                        .child(title(p, format!("RW4 · {}", self.source.file_type)))
                        .child(muted(
                            p,
                            format!(
                                "{}  {}",
                                l.t("分段", "Sections"),
                                number(self.source.sections.len())
                            ),
                        )),
                )
                .child(
                    row()
                        .px_2()
                        .h(px(30.))
                        .flex_none()
                        .bg(rgb(p.surface))
                        .child(muted(p, "#").w(px(36.)))
                        .child(muted(p, l.t("类型", "Type")).flex_1())
                        .child(muted(p, l.t("大小", "Size"))),
                )
                .child(
                    uniform_list(
                        "rw4-sections",
                        self.source.sections.len(),
                        move |range, _, cx| {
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
                                    let name =
                                        label(section.type_code, section.type_name.as_deref());
                                    let owner = owner.clone();
                                    Some(
                                        row()
                                            .id(("rw4-row", i))
                                            .h(px(34.))
                                            .w_full()
                                            .px_2()
                                            .border_b_1()
                                            .border_color(rgb(p.line))
                                            .cursor_pointer()
                                            .hover(move |d| d.bg(rgb(p.hover)))
                                            .child(muted(p, n.to_string()).w(px(36.)).flex_none())
                                            .child(div().flex_1().min_w_0().truncate().child(name))
                                            .child(
                                                muted(p, size(u64::from(section.size))).flex_none(),
                                            )
                                            .on_click(move |_, _, cx| {
                                                let _ = owner
                                                    .update(cx, |s, cx| s.open_rw4_section(n, cx));
                                            }),
                                    )
                                })
                                .collect()
                        },
                    )
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .track_scroll(scroll_state),
                );
        };
        let n = d.number;
        let mut body = stack()
            .flex_1()
            .child(
                toolbar(p)
                    .child(ctl(
                        "rw4-back",
                        l.t("分段列表", "Sections"),
                        false,
                        cx,
                        |s, _, cx| {
                            let deck = &mut s.shell.browser.deck;
                            if let Some(deck::ContentView::Sections(state)) = &mut deck.content {
                                state.release(cx);
                                deck.zoom = None;
                            }
                            cx.notify()
                        },
                    ))
                    .child(title(
                        p,
                        format!("#{n} · {}", label(d.type_code, d.type_name.as_deref())),
                    )),
            )
            .child(
                muted(
                    p,
                    format!(
                        "0x{:08X}   ·   {}    @ 0x{:08X}",
                        d.type_code,
                        size(u64::from(d.size)),
                        d.pos
                    ),
                )
                .flex_none()
                .px_2()
                .py_1(),
            );
        if let Some(m) = &d.mesh {
            if m.exportable {
                body = body.child(
                    toolbar(p)
                        .child(ctl(
                            "rw4-3d",
                            l.t("查看模型", "View model"),
                            true,
                            cx,
                            move |s, _, cx| {
                                let Some((package_id, tgi)) = s.shell.browser.selected() else {
                                    return;
                                };
                                s.show_package_model(
                                    package::LodModelRef { package_id, tgi },
                                    Some(n),
                                    format!("Mesh #{n}"),
                                    cx,
                                )
                            },
                        ))
                        .children(["obj", "glb"].into_iter().enumerate().map(|(i, ext)| {
                            ctl(
                                ("rw4-mesh-export", i),
                                format!("{} {}", l.t("导出", "Export"), ext.to_uppercase()),
                                false,
                                cx,
                                move |s, _, cx| s.save_section(n, ext, cx),
                            )
                        })),
                );
            }
            let coord = |b: Option<[f32; 3]>| {
                b.map(|p| format!("{:.2}, {:.2}, {:.2}", p[0], p[1], p[2]))
                    .unwrap_or_else(|| "—".into())
            };
            return body.child(
                scroll("rw4-mesh-detail")
                    .px_3()
                    .child(pair(
                        p,
                        l.t("三角形", "Triangles"),
                        number(m.decoded_triangles),
                    ))
                    .child(pair(p, l.t("顶点", "Vertices"), number(m.decoded_vertices)))
                    .child(pair(p, l.t("最小边界", "Minimum"), coord(m.bounds_min)))
                    .child(pair(p, l.t("最大边界", "Maximum"), coord(m.bounds_max)))
                    .when(!m.exportable, |d| {
                        d.child(muted(
                            p,
                            l.t("此网格无法导出。", "This mesh cannot be exported."),
                        ))
                    }),
            );
        }
        if let Some(image) = preview {
            return body
                .child(
                    toolbar(p).children(["png", "jpg", "tga", "dds"].into_iter().enumerate().map(
                        |(i, ext)| {
                            ctl(
                                ("rw4-tex-export", i),
                                ext.to_uppercase(),
                                false,
                                cx,
                                move |s, _, cx| s.save_section(n, ext, cx),
                            )
                        },
                    )),
                )
                .child(image.display(p, cx, browser));
        }
        body.child(
            scroll("rw4-dump").overflow_x_scroll().p_2().child(
                div()
                    .whitespace_nowrap()
                    .font_family("Consolas")
                    .child(d.hex_dump.clone().unwrap_or_default()),
            ),
        )
    }
}
impl Studio {
    fn open_rw4_section(&mut self, number: u32, cx: &mut Context<Self>) {
        let Some((package_id, tgi)) = self.shell.browser.selected() else {
            return;
        };
        let token = self.shell.browser.deck.generation;
        self.service(
            cx,
            move |a| {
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
                if let Some(m) = &mut d.mesh {
                    m.obj_base64 = None
                }
                Ok((d, preview))
            },
            move |s, data, cx| {
                let deck = &mut s.shell.browser.deck;
                if token == deck.generation
                    && let Some(deck::ContentView::Sections(state)) = &mut deck.content
                {
                    state.release(cx);
                    state.detail = Some(data);
                }
            },
        )
    }
    fn save_section(&mut self, number: u32, ext: &'static str, cx: &mut Context<Self>) {
        let Some((id, tgi)) = self.shell.browser.selected() else {
            return;
        };
        let name = format!("0x{:08X}-{number}.{ext}", tgi.instance);
        let pick =
            cx.prompt_for_new_path(&std::env::current_dir().unwrap_or_default(), Some(&name));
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
