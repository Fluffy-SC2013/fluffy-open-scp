//! DecalDictionaryGallery.vue and DecalImageViewerSheet.vue.
//! Metadata is read once per dictionary. Only visible rows request pixels.
use super::*;
use gpui_component::{Sizable, input::InputEvent};
use package::{DecalDictionaryData as Dictionary, DecalEntryMeta as Entry};
use std::collections::HashMap;
use std::time::Duration;

#[path = "studio_gallery.rs"]
mod studio;
pub(in crate::ui::shell) use studio::ProjectGallery;
const BATCH: usize = 8;
const CACHE: usize = 64;
fn columns(width: f32) -> usize {
    if width >= 560. { 5 } else { 4 }
}
fn hex(v: Option<u32>) -> String {
    v.map_or_else(|| "—".into(), |n| format!("0x{n:08X}"))
}
fn vector(v: Option<[f32; 2]>) -> String {
    v.map_or_else(|| "—".into(), |[x, y]| format!("{x} × {y}"))
}
fn search_keys(e: &Entry) -> String {
    let mut keys = e.index.to_string();
    if let Some(k) = &e.id {
        keys.push_str(&format!(" {:08x}", k.instance))
    }
    if let Some(k) = &e.raster {
        keys.push_str(&format!(
            " {:08x} {:08x}:{:08x}:{:08x}",
            k.instance, k.type_id, k.group, k.instance
        ))
    }
    keys
}
fn matches(keys: &[String], text: &str) -> Vec<usize> {
    let lower = text.trim().to_ascii_lowercase();
    let needle = lower.strip_prefix("0x").unwrap_or(&lower);
    keys.iter()
        .enumerate()
        .filter_map(|(i, k)| k.contains(needle).then_some(i))
        .collect()
}
fn swatches(e: &Entry, side: f32) -> Div {
    row().gap(px(3.)).children(
        e.colors_rgba8
            .into_iter()
            .flatten()
            .map(move |[r, g, b, _]| {
                div()
                    .size(px(side))
                    .rounded(px(2.))
                    .bg(rgb(u32::from_be_bytes([0, r, g, b])))
            }),
    )
}
type Image = Result<Preview, String>;
fn read_images(
    app: &Services,
    package_id: u64,
    tgi: Tgi,
    indices: Vec<usize>,
) -> Vec<(usize, Image)> {
    let items = app.block_on(package::read_decal_images(
        &app.state,
        package::DecalImagesRequest {
            package_id,
            tgi,
            indices: indices.clone(),
        },
    ));
    let mut entries = match items {
        Ok(v) => v
            .into_iter()
            .map(|v| (v.index, v))
            .collect::<HashMap<_, _>>(),
        Err(e) => {
            let msg = error_text(e);
            return indices.into_iter().map(|i| (i, Err(msg.clone()))).collect();
        }
    };
    indices
        .into_iter()
        .map(|i| {
            let image = entries.remove(&i).ok_or_else(String::new).and_then(|v| {
                let png = v.png_base64.ok_or_else(|| v.error.unwrap_or_default())?;
                resource_preview::png(&png).map_err(error_text)
            });
            (i, image)
        })
        .collect()
}
fn drop_tile(img: Image, cx: &mut Context<Studio>) {
    if let Ok(Preview::Image { image, .. }) = img {
        resource_preview::release_image(image, cx)
    }
}
pub(in crate::ui::shell::packages) struct Gallery {
    data: Dictionary,
    keys: Vec<String>,
    filtered: Vec<usize>,
    visible: Vec<usize>,
    cache: HashMap<usize, Image>,
    busy: bool,
    cols: usize,
    input: Option<(Locale, Entity<InputState>)>,
    scroll: UniformListScrollHandle,
    selected: Option<usize>,
    stamp: Arc<()>,
}
impl Gallery {
    pub(super) fn from_data(data: Dictionary) -> Self {
        let keys = data.entries.iter().map(search_keys).collect::<Vec<_>>();
        let filtered = (0..keys.len()).collect();
        Self {
            data,
            keys,
            filtered,
            visible: vec![],
            cache: HashMap::new(),
            busy: false,
            cols: 4,
            input: None,
            scroll: UniformListScrollHandle::new(),
            selected: None,
            stamp: Arc::new(()),
        }
    }
    pub(super) fn read(
        a: &Services,
        package_id: u64,
        tgi: Tgi,
    ) -> Result<Dictionary, CommandError> {
        a.block_on(package::read_decal_dictionary(
            &a.state,
            package::DecalDictionaryRequest {
                package_id,
                tgi,
                metadata_only: false,
            },
        ))
    }
    pub(super) fn release(self, cx: &mut Context<Studio>) {
        for (_, img) in self.cache {
            drop_tile(img, cx)
        }
    }
    fn id(&self) -> Option<usize> {
        self.selected
            .and_then(|pos| self.filtered.get(pos))
            .map(|&i| self.data.entries[i].index)
    }
    pub(in crate::ui::shell::packages) fn image_mut(&mut self) -> Option<&mut Preview> {
        let id = self.id()?;
        self.cache.get_mut(&id)?.as_mut().ok()
    }
    fn next(&self) -> Vec<usize> {
        self.id()
            .into_iter()
            .chain(
                self.visible
                    .iter()
                    .copied()
                    .filter(|i| Some(*i) != self.id()),
            )
            .filter(|i| !self.cache.contains_key(i))
            .take(BATCH)
            .collect()
    }
    fn filter(&mut self, query: &str) {
        self.filtered = matches(&self.keys, query);
        self.selected = None;
        self.visible.clear();
        self.scroll = UniformListScrollHandle::new();
    }
    fn cell(&self, index: usize, p: Palette, owner: WeakEntity<Studio>) -> Div {
        let e = &self.data.entries[self.filtered[index]];
        let label = hex(e.id.as_ref().map(|k| k.instance));
        let img = self.cache.get(&e.index);
        let status = &e.raster_status;
        let mut dims = match (status.width, status.height) {
            (Some(w), Some(h)) => format!("{w}×{h}"),
            _ => "—".into(),
        };
        let mut thumb = row().justify_center().w_full().h(px(84.)).overflow_hidden();
        if let Some(Ok(Preview::Image { image, size, .. })) = img {
            dims = format!("{}×{}", size[0], size[1]);
            thumb = thumb.child(
                gpui::img(image.clone())
                    .w(px(size[0] as f32))
                    .h(px(size[1] as f32))
                    .max_w_full()
                    .max_h_full()
                    .object_fit(ObjectFit::Contain),
            );
        } else {
            thumb = thumb.child(
                Icon::default()
                    .path(if !status.decodable || matches!(img, Some(Err(_))) {
                        "lucide/TriangleAlert.svg"
                    } else {
                        "lucide/Image.svg"
                    })
                    .size(px(16.)),
            );
        }
        let n = e.index;
        let tile = stack()
            .id(("decal-cell", n))
            .debug_selector(move || format!("decal-cell-{n}"))
            .size_full()
            .items_center()
            .gap(px(3.))
            .px(px(5.))
            .py(px(6.))
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.surface))
            .cursor_pointer().map(crate::ui::pressable)
            .text_color(rgb(p.muted))
            .tab_index(0)
            .focus(|d| p.focused_control(d))
            .active(|d| d.border_color(rgb(p.ring)))
            .hover(move |d| d.bg(rgb(p.hover)))
            .child(thumb)
            .child(
                div()
                    .text_color(rgb(p.ink))
                    .max_w_full()
                    .font_family("Consolas")
                    .text_size(px(10.))
                    .line_height(px(14.))
                    .truncate()
                    .child(label.clone()),
            )
            .child(div().text_size(px(10.)).line_height(px(14.)).child(dims))
            .child(swatches(e, 9.))
            .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(label.clone()).rounded(crate::ui::control_radius()).build(w, cx))
            .on_click(move |_, _, cx| {
                let _ = owner.update(cx, |s, cx| s.decal_open(Some(index), cx));
            });
        div().flex_1().min_w_0().h_full().child(tile)
    }
    fn list(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let owner = cx.weak_entity();
        let count = self.filtered.len();
        let cols = self.cols;
        let list = uniform_list("decal-rows", count.div_ceil(cols), move |range, _, cx| {
            let Some(entity) = owner.upgrade() else {
                return vec![];
            };
            let Some(g) = entity.read(cx).shell.browser.deck.prop.atlas.as_ref() else {
                return vec![];
            };
            let visible = g
                .filtered
                .iter()
                .skip(range.start * cols)
                .take(range.len() * cols)
                .map(|&i| g.data.entries[i].index)
                .collect::<Vec<_>>();
            if g.visible != visible && !visible.is_empty() {
                let owner = owner.clone();
                let stamp = g.stamp.clone();
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |s, cx| {
                        if let Some(g) = &mut s.shell.browser.deck.prop.atlas
                            && Arc::ptr_eq(&stamp, &g.stamp)
                        {
                            g.visible = visible;
                            s.fetch_decals(cx)
                        }
                    });
                });
            }
            let Some(g) = entity.read(cx).shell.browser.deck.prop.atlas.as_ref() else {
                return vec![];
            };
            range
                .map(|i| {
                    let mut strip = row().gap(px(8.)).pb(px(8.)).h(px(154.)).w_full();
                    for j in i * cols..(i + 1) * cols {
                        strip = strip.child(if j < g.filtered.len() {
                            g.cell(j, p, owner.clone())
                        } else {
                            div().flex_1()
                        });
                    }
                    strip
                })
                .collect::<Vec<_>>()
        })
        .track_scroll(self.scroll.clone())
        .size_full();
        div().flex_1().min_h_0().max_h(px(420.)).child(list)
    }
    pub(super) fn view(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        let data = &self.data;
        let entries = &data.entries;
        let cols = self.cols;
        let reset = self.input.as_ref().is_none_or(|(lang, _)| lang.0 != l.0);
        let owner = cx.weak_entity();
        let stamp = self.stamp.clone();
        let measure = canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                let n = columns(f32::from(bounds.size.width));
                if n == cols && !reset {
                    return;
                }
                w.defer(cx, move |w, cx| {
                    let _ = owner.update(cx, |s, cx| {
                        let Some(g) = &mut s.shell.browser.deck.prop.atlas else {
                            return;
                        };
                        if !Arc::ptr_eq(&stamp, &g.stamp) {
                            return;
                        }
                        g.cols = n;
                        if g.input.as_ref().is_none_or(|(lang, _)| lang.0 != l.0) {
                            let value = g
                                .input
                                .as_ref()
                                .map(|(_, i)| val(i, cx))
                                .unwrap_or_default();
                            let input = cx.new(|cx| {
                                InputState::new(w, cx).default_value(value).placeholder(l.t(
                                    "按条目 ID、Raster instance 或 TGI 检索",
                                    "Search by entry ID, Raster instance or TGI",
                                ))
                            });
                            cx.subscribe(&input, |s, i, event: &InputEvent, cx| {
                                if matches!(event, InputEvent::Change)
                                    && let Some(g) = &mut s.shell.browser.deck.prop.atlas
                                {
                                    g.filter(&val(&i, cx));
                                    cx.notify();
                                }
                            })
                            .detach();
                            g.input = Some((l, input));
                        }
                        cx.notify()
                    });
                });
            },
        )
        .absolute()
        .inset_0();
        let mut body = stack()
            .relative()
            .flex_1()
            .gap(px(8.))
            .p(px(8.))
            .child(measure);
        let mut meta = row().flex_wrap().gap(px(10.));
        for (label, value) in [
            (
                l.t("材质", "Material"),
                hex(data.material.as_ref().map(|m| m.instance)),
            ),
            (l.t("纹理尺寸", "Texture size"), vector(data.texture_size)),
            (l.t("图集尺寸", "Atlas size"), vector(data.atlas_size)),
            (l.t("条目数", "Entries"), entries.len().to_string()),
        ] {
            meta = meta.child(
                stack()
                    .gap_0()
                    .child(muted(p, label).text_size(px(11.)))
                    .child(div().font_family("Consolas").child(value)),
            );
        }
        body = body.child(meta);
        for (show, message) in [
            (
                !data.uniform_arrays,
                l.t(
                    "条目数组长度不一致，部分字段可能缺失",
                    "Array lengths differ. Some entry fields may be missing.",
                ),
            ),
            (
                data.array_lengths.iter().any(|a| a.length.is_none()),
                l.t(
                    "部分条目字段（如 Color2–4）在字典中缺失",
                    "Some entry fields (such as Color2–4) are missing.",
                ),
            ),
        ] {
            if show {
                body = body.child(muted(p, message).text_color(rgb(p.danger)))
            }
        }
        if entries.is_empty() {
            return body.child(explorer::blank(
                p,
                l.t("贴花字典为空", "Empty decal dictionary"),
                l.t("此资源没有可显示的贴花条目", "No decal entries to show."),
            ));
        }
        let dec = entries.iter().filter(|e| e.raster_status.decodable).count();
        let ras = entries.iter().filter(|e| !e.raster_status.found).count();
        let colors = entries.iter().filter(|e| e.colors_rgba8.is_none()).count();
        body = body.child(
            muted(
                p,
                if l.0 {
                    format!("Decodable {dec} · Missing Raster {ras} · Missing colors {colors}")
                } else {
                    format!("可解码 {dec} · 缺 Raster {ras} · 缺颜色 {colors}")
                },
            )
            .text_size(px(11.)),
        );
        if let Some((_, input)) = &self.input {
            body = body.child(
                row()
                    .child(
                        div().min_w_0().flex_1().child(
                            Input::new(input)
                                .small()
                                .cleanable(true)
                                .prefix(Icon::new(IconName::Search)),
                        ),
                    )
                    .when(!val(input, cx).is_empty(), |d| {
                        d.child(muted(
                            p,
                            format!("{} / {}", self.filtered.len(), entries.len()),
                        ))
                    }),
            );
        }
        if self.filtered.is_empty() {
            body.child(explorer::blank(
                p,
                "",
                l.t("没有匹配的条目", "No matching entries"),
            ))
        } else {
            body.child(self.list(p, cx))
        }
    }
}
impl Studio {
    fn fetch_decals(&mut self, cx: &mut Context<Self>) {
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let b = &mut self.shell.browser;
        let Some((package_id, tgi)) = b.selected() else {
            return;
        };
        let Some(g) = &mut b.deck.prop.atlas else {
            return;
        };
        if g.busy {
            return;
        }
        let indices = g.next();
        if indices.is_empty() {
            return;
        }
        let stamp = g.stamp.clone();
        g.busy = true;
        let pending = indices.clone();
        let job = preview_job::spawn(cx, preview_job::READ, b.selected.as_ref(), move || {
            Ok(read_images(&app, package_id, tgi, indices))
        });
        cx.spawn(async move |this, cx| {
            let images = job.await.unwrap_or_else(|error| {
                let reason = error_text(error);
                pending.into_iter().map(|i| (i, Err(reason.clone()))).collect()
            });
            let _ = this.update(cx, |s, cx| {
                let Some(g) = &mut s.shell.browser.deck.prop.atlas else {
                    return;
                };
                if !Arc::ptr_eq(&stamp, &g.stamp) {
                    return;
                }
                g.busy = false;
                g.cache.extend(images);
                let keep = g.id();
                let stale = g
                    .cache
                    .keys()
                    .copied()
                    .filter(|k| Some(*k) != keep && !g.visible.contains(k))
                    .take(g.cache.len().saturating_sub(CACHE))
                    .collect::<Vec<_>>();
                for id in stale {
                    if let Some(img) = g.cache.remove(&id) {
                        drop_tile(img, cx)
                    }
                }
                cx.notify();
                s.fetch_decals(cx);
            });
        })
        .detach();
    }
    fn decal_open(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        if self.project_decal_viewer().is_some() {
            return self.studio_decal_open(index, cx);
        }
        let deck = &mut self.shell.browser.deck;
        let Some(g) = &mut deck.prop.atlas else {
            return;
        };
        if index.is_some_and(|i| i >= g.filtered.len()) {
            return;
        }
        g.selected = index;
        deck.reset_image(cx);
        if index.is_some() {
            self.fetch_decals(cx)
        }
        cx.notify()
    }
    pub(in crate::ui::shell) fn decal_viewer_key(
        &mut self,
        e: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let b = if self.shell.page == Page::Packages {
            &self.shell.browser
        } else if let Some(b) = self.project_decal_viewer() {
            b
        } else {
            return false;
        };
        let Some(index) = b.deck.prop.atlas.as_ref().and_then(|g| g.selected) else {
            return false;
        };
        match e.keystroke.key.as_str() {
            "escape" => self.decal_open(None, cx),
            "left" if index > 0 => self.decal_open(Some(index - 1), cx),
            "right" => self.decal_open(Some(index + 1), cx),
            _ => return self.preview_image_key(e, cx),
        }
        cx.stop_propagation();
        true
    }
    pub(in crate::ui::shell) fn decal_overlay(
        &self,
        p: Palette,
        cx: &Context<Self>,
    ) -> Option<Div> {
        use gpui::{Animation, AnimationExt};
        let b = if self.shell.page == Page::Packages {
            &self.shell.browser
        } else {
            self.project_decal_viewer()?
        };
        let g = b.deck.prop.atlas.as_ref()?;
        let index = g.selected?;
        let e = g.data.entries.get(*g.filtered.get(index)?)?;
        let l = p.language;
        let header = row()
            .h(px(50.))
            .px_3()
            .flex_none()
            .border_b_1()
            .border_color(rgb(p.line))
            .child(heading(l.t("贴花预览", "Decal preview")))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family("Consolas")
                    .truncate()
                    .child(hex(e.id.as_ref().map(|k| k.instance))),
            )
            .when(index == 0 && self.project_decal_viewer().is_some(), |d| {
                d.child(
                    row()
                        .size(px(24.))
                        .justify_center()
                        .opacity(0.35)
                        .child(Icon::new(IconName::ChevronLeft).size(px(14.))),
                )
            })
            .when(index > 0, |d| {
                d.child(explorer::small_button(
                    "decal-back",
                    IconName::ChevronLeft,
                    l.t("上一个", "Previous"),
                    p,
                    cx,
                    move |s, _, cx| s.decal_open(Some(index - 1), cx),
                ))
            })
            .child(muted(p, format!("{} / {}", index + 1, g.filtered.len())))
            .when(
                index + 1 == g.filtered.len() && self.project_decal_viewer().is_some(),
                |d| {
                    d.child(
                        row()
                            .size(px(24.))
                            .justify_center()
                            .opacity(0.35)
                            .child(Icon::new(IconName::ChevronRight).size(px(14.))),
                    )
                },
            )
            .when(index + 1 < g.filtered.len(), |d| {
                d.child(
                    explorer::small_button(
                        "decal-next",
                        IconName::ChevronRight,
                        l.t("下一个", "Next"),
                        p,
                        cx,
                        move |s, _, cx| s.decal_open(Some(index + 1), cx),
                    )
                    .debug_selector(|| "decal-next".into()),
                )
            })
            .child(
                explorer::small_button(
                    "decal-close",
                    IconName::Close,
                    l.t("关闭", "Close"),
                    p,
                    cx,
                    |s, _, cx| s.decal_open(None, cx),
                )
                .debug_selector(|| "decal-close".into()),
            );
        let meta = row()
            .flex_wrap()
            .gap_3()
            .child(
                stack().child(muted(p, "Raster")).child(
                    div()
                        .font_family("Consolas")
                        .child(hex(e.raster.as_ref().map(|k| k.instance))),
                ),
            )
            .child(
                stack()
                    .child(muted(p, l.t("宽高比", "Aspect ratio")))
                    .child(e.aspect_ratio.map_or_else(|| "—".into(), |a| a.to_string())),
            )
            .child(
                stack()
                    .gap_1()
                    .child(muted(p, l.t("四色", "Colors")))
                    .child(swatches(e, 18.)),
            );
        let body = match g.cache.get(&e.index) {
            Some(Ok(img)) => img.display(p, cx, b),
            Some(Err(msg)) => stack()
                .flex_1()
                .items_center()
                .justify_center()
                .child(muted(p, l.t("贴花预览不可用", "Decal preview unavailable")))
                .child(muted(p, msg.clone())),
            None if !e.raster_status.decodable && self.project_decal_viewer().is_some() => {
                explorer::blank(p, l.t("贴花预览不可用", "Decal preview unavailable"), "")
            }
            None => explorer::blank(p, "", l.t("正在解码…", "Decoding…")),
        };
        let sheet = stack()
            .relative()
            .debug_selector(|| "decal-sheet".into())
            .h_full()
            .w(px(860.))
            .max_w(relative(0.94))
            .occlude()
            .bg(rgb(p.surface))
            .border_l_1()
            .border_color(rgb(p.line))
            .child(header)
            .child(stack().p_3().gap_3().flex_1().child(meta).child(body));
        let sheet = if motion::motion_enabled() {
            sheet
                .with_animation(
                    "decal-slide",
                    Animation::new(Duration::from_millis(160)),
                    |d, v| d.left(px((1. - motion::ease(v)) * 860.)),
                )
                .into_any_element()
        } else {
            sheet.into_any_element()
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .flex()
                .justify_end()
                .bg(rgba(0x00000059))
                .child(div().absolute().inset_0().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, _, cx| {
                        cx.stop_propagation();
                        s.decal_open(None, cx)
                    }),
                ))
                .child(sheet),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Dictionary, Entry, Gallery, columns, matches, package, search_keys};
    fn dictionary(n: usize) -> Dictionary {
        let entries = (0..n)
            .map(|index| Entry {
                index,
                id: Some(package::DecalKeyDto {
                    instance: 0x1234abcd + index as u32,
                    type_id: 1,
                    group: 4,
                }),
                raster: Some(package::DecalKeyDto {
                    instance: 0xaabbcc00 + index as u32,
                    type_id: 2,
                    group: 5,
                }),
                aspect_ratio: Some(2.),
                colors: [None; 4],
                colors_rgba8: Some([[66, 0, 0, 255]; 4]),
                raster_status: package::DecalRasterStatus {
                    found: true,
                    width: Some(128),
                    height: Some(64),
                    pixel_format: Some(21),
                    decodable: true,
                    source_package: None,
                    reason: None,
                },
            })
            .collect();
        Dictionary {
            material: None,
            texture_size: None,
            atlas_size: None,
            entries,
            array_lengths: vec![],
            uniform_arrays: true,
        }
    }
    #[test]
    fn atlas_uses_original_column_cutoff_search_and_visible_batches() {
        assert_eq!([columns(559.), columns(560.)], [4, 5]);
        let mut g = Gallery::from_data(dictionary(190));
        assert_eq!(g.keys[0], search_keys(&g.data.entries[0]));
        assert_eq!(matches(&g.keys, " 0x1234ABCD "), [0]);
        assert_eq!(matches(&g.keys, "00000002:00000005:aabbcc0a"), [10]);
        g.visible = (5..20).collect();
        g.selected = Some(150);
        assert_eq!(g.next(), [150, 5, 6, 7, 8, 9, 10, 11]);
        g.filter("AABBCC0");
        assert_eq!(g.filtered.len(), 16);
        assert!(g.selected.is_none());
        g.filter("nothing");
        assert!(g.filtered.is_empty());
    }
    #[cfg(all(feature = "overview-tests", feature = "shell-smoke", debug_assertions))]
    #[test]
    fn gallery_renders_filters_opens_steps_and_retains_the_original_resource() {
        use super::{Locale, Page, Palette, Preview, Studio, Tgi, apply_controls, package, rows};
        use gpui::{AppContext, TestAppContext, px, size};
        let mut test = TestAppContext::single();
        test.update(|cx| {
            gpui_component::init(cx);
            apply_controls(Palette::new(Locale(false), true), cx)
        });
        let mut handle = None;
        let (_, cx) = test.add_window_view(|w, cx| {
            let view = cx.new(|cx| {
                let mut s = Studio::new(w, cx);
                s.smoke = true;
                s.shell.page = Page::Packages;
                let b = &mut s.shell.browser;
                b.current = Some(package::OpenPackageResponse {
                    package: package::PackageSummary {
                        package_id: 1,
                        path: "decal.package".into(),
                        size: 200,
                        kind: "DBPF".into(),
                        major_version: 2,
                        minor_version: 0,
                        entry_count: 1,
                    },
                    resources: package::ResourcePage {
                        items: vec![],
                        total: 0,
                        offset: 0,
                        limit: 50,
                        type_counts: vec![],
                    },
                });
                b.selected = Some(Tgi {
                    type_id: rows::PROP,
                    group: 0xb185,
                    instance: 123,
                });
                b.workspace.preview_mode = true;
                b.props = Some(package::PropertyPreviewData {
                    claimed_count: 0,
                    semantic: None,
                    entries: vec![],
                    card: None,
                });
                b.deck.prop.specialized = true;
                let mut g = Gallery::from_data(dictionary(190));
                for i in 0..3 {
                    let mut png = Vec::new();
                    image::RgbaImage::new(64, 32)
                        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                        .unwrap();
                    g.cache.insert(
                        i,
                        Ok(super::resource_preview::preview_image(&png, None).unwrap()),
                    );
                }
                b.deck.prop.atlas = Some(g);
                s
            });
            handle = Some(view.clone());
            gpui_component::Root::new(view, w, cx)
        });
        let view = handle.unwrap();
        cx.simulate_resize(size(px(1680.), px(950.)));
        cx.run_until_parked();
        let first = cx.debug_bounds("decal-cell-0").unwrap();
        assert!(
            first.size.height > px(100.) && first.size.width < px(140.),
            "{first:?}"
        );
        cx.simulate_click(first.center(), Default::default());
        cx.run_until_parked();
        let sheet = cx.debug_bounds("decal-sheet").unwrap();
        assert_eq!(sheet.size.width, px(860.));
        let next = cx.debug_bounds("decal-next").unwrap();
        cx.simulate_click(next.center(), Default::default());
        cx.run_until_parked();
        let input = cx.update(|_, cx| {
            let b = &view.read(cx).shell.browser;
            let g = b.deck.prop.atlas.as_ref().unwrap();
            assert!(matches!(g.cache.get(&1), Some(Ok(Preview::Image { .. }))));
            assert_eq!(g.selected, Some(1));
            g.input.as_ref().unwrap().1.clone()
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|w, cx| input.update(cx, |i, cx| i.set_value("0x1234ABCE", w, cx)));
        cx.run_until_parked();
        cx.update(|_, cx| {
            let b = &view.read(cx).shell.browser;
            let g = b.deck.prop.atlas.as_ref().unwrap();
            assert_eq!(g.filtered, [1]);
            assert_eq!(g.selected, None);
            assert_eq!(b.selected.as_ref().unwrap().instance, 123);
        });
    }
    #[cfg(all(feature = "overview-tests", feature = "shell-smoke", debug_assertions))]
    #[test]
    #[ignore = "requires OPENSCP_DESKTOP_GRAPHICS and matching Game/EP1 packages"]
    fn decal_real_pages_decode_visible_entries_from_the_metadata() {
        use crate::ui::shell::packages::{Tgi, model, package, rows};
        let app = model::asset_pixels::services();
        let path = std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
        let packages = [
            "SimCity_Graphics.package",
            "SimCity_Game.package",
            "SimCityDataEP1.package",
        ]
        .map(|name| {
            let file = path.with_file_name(name);
            app.block_on(package::open_package(
                &app.state,
                package::OpenPackageRequest {
                    path: file.display().to_string(),
                },
            ))
            .unwrap()
            .package
            .package_id
        });
        let mut candidate = None;
        for id in packages {
            let source = app.package(id).unwrap();
            for item in source.entries() {
                if item.id.type_id != rows::PROP || !super::decal(item.id.group) {
                    continue;
                }
                let data = source.read(item).unwrap();
                let Ok(dictionary) = sc_properties::DecalDictionary::parse(&data) else {
                    continue;
                };
                let n = dictionary.entries.len();
                if n < 24 {
                    continue;
                }
                if candidate
                    .as_ref()
                    .is_none_or(|(_, _, old)| n.abs_diff(190) < *old)
                {
                    candidate = Some((
                        id,
                        Tgi {
                            type_id: item.id.type_id,
                            group: item.id.group,
                            instance: item.id.instance,
                        },
                        n.abs_diff(190),
                    ));
                }
            }
        }
        let (id, tgi, _) = candidate.unwrap();
        let data = Gallery::read(&app, id, tgi.clone()).unwrap();
        eprintln!("Atlas {:08X} entries {}", tgi.instance, data.entries.len());
        let mut g = Gallery::from_data(data);
        let available: Vec<_> = g
            .data
            .entries
            .iter()
            .filter(|e| e.raster_status.decodable)
            .map(|e| e.index)
            .collect();
        assert!(available.len() >= 16);
        for range in [0..8, available.len() - 8..available.len()] {
            g.visible = available[range].to_vec();
            let images = super::read_images(&app, id, tgi.clone(), g.next());
            assert_eq!(images.len(), 8);
            assert!(images.iter().all(|(_, v)| v.is_ok()));
            g.cache.extend(images);
            assert!(g.next().is_empty());
        }
    }
}
