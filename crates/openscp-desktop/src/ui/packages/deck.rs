//! Type routing follows src/api/data-source.ts::tauriPreview. The right pane
//! owns its own read generation: selecting a new item cannot replace a project
//! document, or install a late result on a different package.
use super::*;
use resource_preview::Preview;
use workspace::number;

#[derive(Default)]
pub(super) struct Deck {
    pub(super) content: Option<ContentView>,
    pub(super) prop: properties::State,
    pub(super) channels: Vec<Preview>,
    pub(super) model: Option<model::Panel>,
    pub(super) loading: Option<model_loading::Loading>,
    pub(super) error: Option<String>,
    pub(super) busy: bool,
    pub(super) unsupported: bool,
    pub(super) generation: u64,
    pub(super) reader: source::Reader,
    pub(super) zoom: Option<f32>,
    pub(super) rotation: resource_preview::Rotation,
    pub(super) meshes: bool,
    pub(super) textures: bool,
    pub(super) sections_scroll: UniformListScrollHandle,
}
impl Deck {
    pub(super) fn release(&mut self, cx: &mut Context<Studio>) {
        self.reset_image(cx);
        self.prop.release(cx);
        for old in self.channels.drain(..) {
            if let Preview::Image { image, .. } = old {
                resource_preview::release_image(image, cx)
            }
        }
        if let Some(m) = self.model.take() {
            m.release(cx)
        }
        match self.content.take() {
            Some(ContentView::Sections(mut s)) => s.release(cx),
            Some(ContentView::Effect(mut e)) => e.release(cx),
            _ => {}
        }
        *self = Self {
            generation: self.generation.wrapping_add(1),
            ..Default::default()
        };
    }
}
pub(super) enum ContentView {
    Sections(sections::Sections),
    Erz(package::ErzPreviewData),
    Eco(package::EcoGamePreviewData),
    Effect(effect::Directory),
    Font(super::font::Specimen),
}
enum Read {
    Standard(Preview),
    Structured(ContentView),
    Property(package::PropertyPreviewData),
    Unsupported(package::ResourceBytes),
}
#[derive(Debug, PartialEq, Eq)]
enum Kind {
    Property,
    Model,
    Image,
    Generic,
    Raster,
    Erz,
    Eco,
    Effect,
    Font,
    Text,
    Shader,
    Probe,
    Media,
}
fn kind(t: u32) -> Kind {
    match t {
        rows::PROP => Kind::Property,
        rows::RW4 => Kind::Model,
        0x2f7d0004 | 0x3f8662ea | 0x2f7d0007 => Kind::Image,
        0x2f7d0006 | 0x02393756 | 0x03e421ec | 0x03e421ed | 0x03e421f0 => Kind::Generic,
        studio_tools::RASTER => Kind::Raster,
        0x08068aeb => Kind::Erz,
        0x08068aed | 0x08068aee => Kind::Eco,
        0xea5118b0 => Kind::Effect,
        0x276ca4b9 => Kind::Font,
        shader::TYPE => Kind::Shader,
        t if rows::text_type(t) => Kind::Text,
        t if media::supported(t) => Kind::Media,
        _ => Kind::Probe,
    }
}
pub(super) fn exportable(t: u32, f: Format) -> bool {
    if matches!(f, Format::Raw) {
        return true;
    }
    match kind(t) {
        Kind::Model => matches!(
            f,
            Format::Obj | Format::Glb | Format::Png | Format::Jpg | Format::Tga | Format::Dds
        ),
        Kind::Image => matches!(f, Format::Png | Format::Jpg | Format::Gif),
        Kind::Media => media::show_format(t, f),
        _ => false,
    }
}
const FORMATS: [Format; 14] = [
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
];
fn available(t: u32, total: Option<u64>, mesh: bool, texture: bool, source: bool) -> Vec<Format> {
    if !total.is_some_and(|n| n > 0 && n <= package::RESOURCE_DECOMPRESSED_MAX) {
        return Vec::new();
    }
    FORMATS
        .into_iter()
        .filter(|&format| {
            exportable(t, format)
                && match (t, format) {
                    (_, Format::Raw) => true,
                    (rows::RW4, Format::Obj | Format::Glb) => mesh,
                    (rows::RW4, _) => texture,
                    (0x0a4d8d09, _) => source,
                    _ => true,
                }
        })
        .collect()
}
impl Browser {
    pub(super) fn package_formats(&self) -> Vec<Format> {
        let Some((_, t)) = self.selected() else {
            return Vec::new();
        };
        let size = self.hex.as_ref().map(|v| v.total_length).or_else(|| {
            self.current
                .as_ref()?
                .resources
                .items
                .iter()
                .find(|r| r.tgi == t)
                .map(|r| {
                    if r.compressed {
                        r.decompressed_size
                    } else {
                        r.stored_size
                    }
                })
        });
        let mut formats = available(
            t.type_id,
            size,
            self.deck.meshes,
            self.deck.textures,
            self.export_target(Format::Wav).is_some(),
        );
        formats.retain(|&f| self.workspace.codecs.export(f));
        formats
    }
}
impl Deck {
    pub(super) fn rw4_flags(&mut self, v: &package::Rw4PreviewData) {
        self.meshes = v
            .sections
            .iter()
            .any(|s| s.type_code == rw4::SectionType::MESH && s.size > 0);
        self.textures = v
            .sections
            .iter()
            .any(|s| s.type_code == rw4::SectionType::TEXTURE && s.size > 0);
    }
}
impl Studio {
    pub(super) fn package_hex_actions(&mut self, cx: &mut Context<Self>) {
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let b = &self.shell.browser;
        let Some((package_id, tgi)) = b.selected() else {
            return;
        };
        if tgi.type_id != rows::RW4 && !(tgi.type_id == rows::PROP && b.workspace.unit) {
            return;
        }
        let token = b.deck.generation;
        let job = preview_job::spawn(cx, preview_job::READ, b.selected.as_ref(), move || {
            Ok(if tgi.type_id == rows::RW4 {
                (
                    app.block_on(package::read_rw4_preview(
                        &app.state,
                        package::ReadResourceDataRequest { package_id, tgi },
                    ))
                    .ok(),
                    Vec::new(),
                )
            } else {
                let lods = app
                    .block_on(package::read_lot_editor_session(
                        &app.state,
                        package::LotEditorSessionRequest { package_id, tgi },
                    ))
                    .ok()
                    .map(|s| {
                        s.model_lods
                            .into_iter()
                            .enumerate()
                            .filter_map(|(i, m)| m.map(|m| (format!("LOD{}", i + 1), m)))
                            .collect()
                    })
                    .unwrap_or_default();
                (None, lods)
            })
        });
        cx.spawn(async move |this, cx| {
            let Ok((rw4, lods)) = job.await else { return };
            let _ = this.update(cx, |s, cx| {
                let d = &mut s.shell.browser.deck;
                if d.generation != token {
                    return;
                }
                if let Some(v) = rw4 {
                    d.rw4_flags(&v)
                }
                d.prop.models = lods;
                cx.notify()
            });
        })
        .detach();
    }
}
fn binary_fallback(package_id: u64, tgi: Tgi, mut bytes: Vec<u8>) -> Read {
    let total_length = bytes.len() as u64;
    bytes.truncate(package::RESOURCE_BYTES_MAX);
    bytes.shrink_to_fit();
    Read::Unsupported(package::ResourceBytes {
        package_id,
        tgi,
        offset: 0,
        total_length,
        bytes,
    })
}
fn preview_allowed(size: Option<u64>, unsupported: bool) -> bool {
    !unsupported && size != Some(0)
}
impl Browser {
    pub(super) fn unsupported_resource(&mut self, hex: package::ResourceBytes) {
        self.deck.unsupported = true;
        self.workspace.preview_mode = false;
        self.workspace.hex_scroll = UniformListScrollHandle::new();
        self.hex = Some(hex);
    }
    pub(super) fn can_preview(&self, t: &Tgi) -> bool {
        let same = self.selected.as_ref() == Some(t);
        let length = self
            .hex
            .as_ref()
            .filter(|v| v.tgi == *t)
            .map(|v| v.total_length)
            .or_else(|| {
                let row = self
                    .current
                    .as_ref()?
                    .resources
                    .items
                    .iter()
                    .find(|r| r.tgi == *t)?;
                Some(if row.compressed {
                    row.decompressed_size
                } else {
                    row.stored_size
                })
            });
        self.workspace.codecs.preview(t.type_id)
            && preview_allowed(length, same && self.deck.unsupported)
    }
}
fn read(a: &Services, package_id: u64, tgi: Tgi, l: Locale) -> Result<Read, CommandError> {
    let tag = kind(tgi.type_id);
    match read_preview(a, package_id, tgi.clone(), l) {
        Err(error)
            if matches!(
                tag,
                Kind::Generic | Kind::Raster | Kind::Eco | Kind::Erz | Kind::Shader
            ) =>
        {
            // Mirror tauriPreview: preserve the selected resource and allow
            // byte inspection when the format-specific decoder rejects it.
            read_hex_page(a, package_id, tgi, 0)
                .map(Read::Unsupported)
                .map_err(|_| error)
        }
        other => other,
    }
}
fn read_preview(a: &Services, package_id: u64, tgi: Tgi, l: Locale) -> Result<Read, CommandError> {
    let request = || package::ReadResourceDataRequest {
        package_id,
        tgi: tgi.clone(),
    };
    let tag = kind(tgi.type_id);
    Ok(match tag {
        Kind::Property => Read::Property(a.block_on(package::read_property_preview(
            &a.state,
            package::ReadPropertyPreviewRequest {
                package_id,
                tgi,
                lang: Some(l.t("zh-CN", "en-US").into()),
            },
        ))?),
        Kind::Model => Read::Structured(ContentView::Sections(sections::Sections::new(
            a.block_on(package::read_rw4_preview(&a.state, request()))?,
        ))),
        Kind::Generic => {
            let v = a.block_on(package::read_image_preview(
                &a.state,
                package::RasterPreviewRequest {
                    package_id,
                    tgi,
                    channel: None,
                },
            ))?;
            Read::Standard(resource_preview::png(&v.png_base64)?)
        }
        Kind::Erz => Read::Structured(ContentView::Erz(
            a.block_on(package::read_erz_preview(&a.state, request()))?,
        )),
        Kind::Eco => Read::Structured(ContentView::Eco(
            a.block_on(package::read_ecogame_preview(&a.state, request()))?,
        )),
        Kind::Effect => Read::Structured(ContentView::Effect(effect::Directory::read(
            a, package_id, tgi,
        )?)),
        Kind::Media => return Err(support::invalid("media.preview")),
        _ => {
            let pkg = a.package(package_id)?;
            let row = pkg
                .entry(tgi.clone().into())
                .ok_or_else(|| support::invalid("resource.notFound"))?;
            let total = if row.compressed {
                u64::from(row.decompressed_size)
            } else {
                row.stored_len()
            };
            if matches!(tag, Kind::Text | Kind::Probe) && total > 8 * 1024 * 1024 {
                return match source::read_large(
                    pkg.clone(),
                    row,
                    tgi.type_id,
                    matches!(tag, Kind::Probe),
                )? {
                    Ok(preview) => Ok(Read::Standard(preview)),
                    Err(bytes) => Ok(Read::Unsupported(package::ResourceBytes {
                        package_id,
                        tgi,
                        offset: 0,
                        total_length: total,
                        bytes,
                    })),
                };
            }
            if total > package::RESOURCE_DATA_MAX {
                return Err(support::invalid("input.size"));
            }
            let bytes = pkg.read(row).map_err(support::invalid)?;
            if bytes.is_empty() {
                return Ok(binary_fallback(package_id, tgi, bytes));
            }
            match tag {
                Kind::Image => Read::Standard(resource_preview::preview_image(&bytes, None)?),
                Kind::Raster => Read::Standard(resource_preview::preview_image(
                    &bytes,
                    Some(rw4::raster::RasterView::Quantized),
                )?),
                Kind::Font => {
                    Read::Structured(ContentView::Font(super::font::Specimen::read(&bytes)?))
                }
                Kind::Shader => match shader::Family::of(tgi.group).and_then(|family| {
                    family
                        .decode(&bytes)
                        .map(|text| source::Source::shader(family, text))
                }) {
                    Some(src) => Read::Standard(Preview::Text(Box::new(src))),
                    None => binary_fallback(package_id, tgi, bytes),
                },
                Kind::Text => Read::Standard(resource_preview::text_bytes(tgi.type_id, &bytes)?),
                _ if resource_preview::looks_text(&bytes) => {
                    Read::Standard(resource_preview::text_bytes(tgi.type_id, &bytes)?)
                }
                _ => binary_fallback(package_id, tgi, bytes),
            }
        }
    })
}
impl Studio {
    pub(super) fn load_package_preview(&mut self, cx: &mut Context<Self>) {
        let Some((id, t)) = self.shell.browser.selected() else {
            return;
        };
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let l = self.language;
        let deck = &mut self.shell.browser.deck;
        deck.busy = true;
        deck.error = None;
        let token = deck.generation;
        let task = preview_job::spawn(cx, preview_job::READ, self.shell.browser.selected.as_ref(), move || {
            read(&app, id, t, l)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                let b = &mut s.shell.browser;
                if b.deck.generation != token {
                    return;
                }
                b.deck.busy = false;
                match result {
                    Ok(Read::Standard(v)) => b.preview = Some(v),
                    Ok(Read::Structured(v)) => {
                        if let ContentView::Sections(data) = &v {
                            b.deck.rw4_flags(&data.source);
                        }
                        b.deck.content = Some(v);
                        s.probe_model_export(cx);
                    }
                    Ok(Read::Property(v)) => s.present_property(v, cx),
                    Ok(Read::Unsupported(hex)) => b.unsupported_resource(hex),
                    Err(e) => b.deck.error = Some(error_text(e)),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
    pub(super) fn package_preview_status(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let deck = &self.shell.browser.deck;
        if deck.busy {
            return explorer::blank(p, "", l.t("正在读取…", "Loading…"));
        }
        let fallback = if deck.error.is_some() {
            l.t("预览失败", "Preview failed")
        } else {
            l.t("此类型没有专用预览。", "No preview for this resource type.")
        };
        explorer::blank(p, fallback, "")
            .gap_2()
            .when_some(deck.error.clone(), |d, e| {
                d.child(crate::ui::feedback::banner(p, &e))
            })
            .when(!self.shell.working, |d| {
                d.child(ctl(
                    "pkg-retry",
                    l.t("重试", "Retry"),
                    false,
                    cx,
                    |s, w, cx| {
                        if let Some((_, t)) = s.shell.browser.selected() {
                            s.resource_preview(t, w, cx)
                        }
                    },
                ))
            })
    }
}
pub(super) fn pair(p: Palette, label: impl Into<SharedString>, value: impl ToString) -> Div {
    row()
        .flex_none()
        .w_full()
        .items_start()
        .py_1()
        .border_b_1()
        .border_color(rgb(p.line))
        .child(muted(p, label).w(relative(0.4)).flex_none())
        .child(div().min_w_0().flex_1().child(value.to_string()))
}
pub(super) fn title(p: Palette, label: impl Into<SharedString>) -> Div {
    heading(label)
        .flex_none()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(rgb(p.ink))
        .py_1()
}
pub(super) fn toolbar(p: Palette) -> Div {
    row()
        .flex_none()
        .flex_wrap()
        .gap_1()
        .px_2()
        .py_1()
        .border_b_1()
        .border_color(rgb(p.line))
}
pub(super) fn list_block(p: Palette, name: &str, lines: Vec<String>) -> Div {
    stack()
        .flex_none()
        .gap_1()
        .child(title(p, format!("{name}  ·  {}", number(lines.len()))))
        .child(
            div()
                .font_family("Consolas")
                .text_size(px(12.))
                .child(lines.join("\n")),
        )
}
impl ContentView {
    pub(super) fn display(&self, p: Palette, cx: &Context<Studio>, b: &Browser) -> Div {
        let l = p.language;
        let warning = if p.dark { 0xfebd05 } else { 0x955b01 };
        let notice = |msg: String| {
            muted(p, msg)
                .flex_none()
                .p_2()
                .rounded(px(3.))
                .border_1()
                .border_color(rgb(warning))
                .text_color(rgb(warning))
        };
        let stat = |label: &'static str, value: String, hint: &'static str| {
            panel(p)
                .min_w(px(136.))
                .flex_1()
                .gap(px(4.))
                .p_2()
                .child(muted(p, label))
                .child(heading(value).text_size(px(16.)).font_family("Consolas"))
                .when(!hint.is_empty(), |d| d.child(muted(p, hint)))
        };
        let grid = || row().w_full().flex_none().flex_wrap().items_start().gap_2();
        let list = scroll("package-detail-list").px_3().py_2().gap_3();
        let body = match self {
            Self::Sections(s) => {
                return s.display(p, cx, b, b.deck.sections_scroll.clone());
            }
            Self::Effect(e) => return e.display(p, cx, &b.effect_query),
            Self::Font(f) => return f.display(p),
            Self::Erz(v) => {
                let n = |n: u32| number(n as usize);
                let summary = muted(
                    p,
                    format!(
                        "ERZ  {}.{} · {}   {} B",
                        v.layout_major,
                        v.layout_minor,
                        v.layout_record,
                        number(v.total_length)
                    ),
                );
                let mut view = list.child(grid().child(summary).when(v.layout_supported, |r| {
                    r.child(
                        muted(
                            p,
                            if v.exact {
                                l.t("完整解析", "Exact parse")
                            } else {
                                l.t("部分解析", "Partial parse")
                            },
                        )
                        .text_color(rgb(if v.exact {
                            if p.dark { 0x50dc64 } else { 0x005d43 }
                        } else {
                            warning
                        })),
                    )
                }));
                if !v.layout_supported {
                    view=view.child(notice(format!("{} {} · {}",l.t("旧版布局","Legacy record"),v.layout_record,l.t("仅解析文件头。请选择最新补丁包查看完整结构。","Only the header can be read. Select the latest patch for the full structure."))));
                } else {
                    view = view.child(
                        grid()
                            .child(stat(
                                l.t("规则（unitRule 编译产物）", "Compiled unitRule"),
                                n(v.rule_count),
                                l.t(
                                    "条件、动作、路由字段组与 12 B 子条目",
                                    "Condition, action and routing groups with 12 B sub-entries",
                                ),
                            ))
                            .child(stat(
                                l.t("段 A 记录（tag 5）", "Section A (tag 5)"),
                                n(v.rec_a_count),
                                l.t("18×u32 定长记录", "Fixed 18×u32 records"),
                            ))
                            .child(stat(
                                l.t("段 B 记录（tag 8）", "Section B (tag 8)"),
                                n(v.rec_b_count),
                                "10×u32 + 4×u64 + 8×u32",
                            ))
                            .child(stat(
                                l.t("段 C 记录（tag 2）", "Section C (tag 2)"),
                                n(v.rec_c_count),
                                l.t(
                                    "变长记录（哈希 + f32 三数组）",
                                    "Variable records with hashes and f32 triples",
                                ),
                            ))
                            .child(stat(
                                l.t("常量表（set 语句）", "Constants (set)"),
                                number(v.constant_count),
                                l.t(
                                    "set Name Value 编译后的哈希和值",
                                    "Hash and value pairs compiled from set Name Value",
                                ),
                            ))
                            .child(stat(
                                l.t("D 段子对象 / 条目", "D objects / entries"),
                                format!("{} / {}", n(v.d_objects), n(v.d_entries)),
                                l.t(
                                    "每个条目 20 B，顺序对应常量表",
                                    "20 B per entry in constant table order",
                                ),
                            ))
                            .child(stat(
                                l.t("E 段子对象 / 条目", "E objects / entries"),
                                format!("{} / {}", n(v.e_objects), n(v.e_entries)),
                                l.t(
                                    "与 D 段同布局的第二序列",
                                    "Second sequence using the section D layout",
                                ),
                            ))
                            .child(stat(
                                l.t("尾部数据池", "Trailing pool"),
                                format!("{} B", number(v.blob_length as usize)),
                                l.t(
                                    "telemetry、uiEvent 等符号名",
                                    "Symbol names including telemetry and uiEvent",
                                ),
                            )),
                    );
                }
                if !v.constants.is_empty() {
                    let shown = v.constants.len().min(64);
                    view = view
                        .child(title(
                            p,
                            format!(
                                "{}  ·  {shown} / {}",
                                l.t("常量表", "Constants"),
                                number(v.constant_count)
                            ),
                        ))
                        .child(pair(p, l.t("哈希", "Hash"), l.t("值", "Value")))
                        .child(
                            stack().flex_none().font_family("Consolas").children(
                                v.constants
                                    .iter()
                                    .take(shown)
                                    .map(|c| pair(p, format!("0x{:08X}", c.hash), c.value)),
                            ),
                        );
                    if shown < v.constant_count {
                        view = view.child(muted(
                            p,
                            format!(
                                "{} {} {}",
                                l.t("其余", "See the remaining"),
                                number(v.constant_count - shown),
                                l.t("项请在 Hex 中查看", "entries in Hex")
                            ),
                        ));
                    }
                }
                view.when(!v.strings.is_empty(), |d| {
                    d.child(list_block(p, l.t("字符串", "Strings"), v.strings.clone()))
                })
            }
            Self::Eco(v) => {
                let opt = |v: Option<usize>| v.map(number).unwrap_or_else(|| "—".into());
                list.child(grid().child(muted(p,v.type_name.clone())).child(muted(p,format!("{} B",number(v.total_length as usize))))
                     .when_some(v.decompressed_length,|d,n|d.child(muted(p,format!("{} B {}",number(n as usize),l.t("解压后","unpacked"))))))
                  .when_some(v.version,|d,version|d.child(grid()
                    .child(stat(l.t("版本","Version"),version.to_string(),""))
                    .child(stat(l.t("环境","Environment"),v.environment.map(|x|format!("0x{x:08X}")).unwrap_or_else(||"—".into()),""))
                    .child(stat(l.t("地图","Maps"),opt(v.map_count),""))
                    .child(stat(l.t("单位","Units"),opt(v.unit_count),""))
                    .child(stat(l.t("路径曲线","Curves"),opt(v.curve_count),""))))
                  .when_some(v.error.clone(),|d,e|d.child(notice(e)))
                  .when(!v.table_words.is_empty(),|d|d.child(title(p,l.t("状态表原始字段","Raw state table words"))).child(
                      div().font_family("Consolas").text_size(px(12.)).child(v.table_words.iter().map(|x|format!("0x{x:08X}")).collect::<Vec<_>>().join(" "))))
                  .when(!v.exact,|d|d.child(notice(l.t("这是有界结构预览，未知字段以原始大端字显示。","Partial structure preview. Unknown fields are shown as raw big-endian words.").into())))
            }
        };
        stack().flex_1().child(body)
    }
}
#[cfg(test)]
mod tests {
    use super::{Format, Kind, available, exportable, kind, package, rows};
    #[test]
    fn binary_fallback_is_scoped_and_keeps_first_hex_page() {
        let tgi = package::TgiDto {
            type_id: 0xdeadbeef,
            group: 0,
            instance: 1,
        };
        let len = package::RESOURCE_BYTES_MAX + 31;
        let super::Read::Unsupported(bytes) =
            super::binary_fallback(7, tgi.clone(), vec![0xfe; len])
        else {
            panic!()
        };
        assert_eq!(bytes.package_id, 7);
        assert_eq!(bytes.tgi, tgi);
        assert_eq!(bytes.bytes.len(), package::RESOURCE_BYTES_MAX);
        assert_eq!(bytes.total_length, len as u64);
        assert!(!super::preview_allowed(Some(0), false));
        assert!(!super::preview_allowed(Some(bytes.total_length), true));
        assert!(super::preview_allowed(Some(bytes.total_length), false));
        assert!(super::preview_allowed(None, false));
    }
    #[test]
    fn hide_empty_and_inapplicable_actions() {
        for bytes in [None, Some(0), Some(package::RESOURCE_DECOMPRESSED_MAX + 1)] {
            assert!(available(rows::RW4, bytes, true, true, true).is_empty());
        }
        let options = |t, m, x, a| available(t, Some(128), m, x, a);
        assert!(matches!(
            options(rows::RW4, false, false, false).as_slice(),
            [Format::Raw]
        ));
        assert!(matches!(
            options(rows::RW4, true, false, false).as_slice(),
            [Format::Raw, Format::Obj, Format::Glb]
        ));
        assert!(matches!(
            options(rows::RW4, false, true, false).as_slice(),
            [
                Format::Raw,
                Format::Png,
                Format::Jpg,
                Format::Tga,
                Format::Dds
            ]
        ));
        assert!(matches!(
            options(0x0a4d8d09, false, false, false).as_slice(),
            [Format::Raw]
        ));
        assert!(options(0x0a4d8d09, false, false, true).len() > 1);
        assert!(matches!(
            options(0xdeadbeef, false, false, false).as_slice(),
            [Format::Raw]
        ));
    }
    #[test]
    fn type_routing_and_exports_match_the_service() {
        for (id, expected) in [
            (rows::PROP, Kind::Property),
            (rows::RW4, Kind::Model),
            (0x08068aeb, Kind::Erz),
            (0x08068aed, Kind::Eco),
            (0x08068aee, Kind::Eco),
            (0x276ca4b9, Kind::Font),
            (0xea5118b0, Kind::Effect),
            (0x2f7d0006, Kind::Generic),
            (0x02393756, Kind::Generic),
            (0x03e421ec, Kind::Generic),
            (0x03e421ed, Kind::Generic),
            (0x03e421f0, Kind::Generic),
            (0x3f8662ea, Kind::Image),
            (0x2f7d0007, Kind::Image),
            (0x08068aec, Kind::Text),
            (0x67771f5c, Kind::Text),
            (0x2c978db6, Kind::Text),
            (0xdd6233d6, Kind::Text),
            (0x0469a3f7, Kind::Shader),
            (0x024a0e52, Kind::Text),
            (0x0a4d8d09, Kind::Media),
            (0x2f7d0004, Kind::Image),
            (0x0a98eaf0, Kind::Text),
            (0x376840d7, Kind::Media),
            (0x0d9e5710, Kind::Media),
            (0x2f4e681c, Kind::Raster),
            (0xdeadbeef, Kind::Probe),
        ] {
            assert_eq!(kind(id), expected);
            assert!(exportable(id, Format::Raw));
        }
        assert!(exportable(rows::RW4, Format::Glb));
        assert!(!exportable(rows::PROP, Format::Obj));
        assert!(!exportable(rows::RW4, Format::Gif));
        assert!(!exportable(0x2f7d0004, Format::Dds));
    }
}
