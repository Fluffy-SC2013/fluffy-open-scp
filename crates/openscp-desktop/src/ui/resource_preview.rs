use super::*;
use image::{Frame, RgbaImage};
use rw4::raster::{DEFAULT_QUANTIZED_COLORS, RasterImage, RasterView};
pub(super) enum Preview {
    Image {
        image: Arc<RenderImage>,
        size: [u32; 2],
        view: Option<RasterView>,
        levels: u32,
    },
    Text {
        pages: Vec<String>,
        page: usize,
        encoding: &'static str,
    },
}
const MAX_SIDE: u32 = 1536;
fn display_image(
    size: [u32; 2],
    pixels: Vec<u8>,
    view: Option<RasterView>,
    levels: u32,
) -> Result<Preview, CommandError> {
    let [width, height] = size;
    let rgba = RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| support::invalid("texture.size"))?;
    let mut frame = if width.max(height) > MAX_SIDE {
        image::DynamicImage::ImageRgba8(rgba)
            .thumbnail(MAX_SIDE, MAX_SIDE)
            .into_rgba8()
    } else {
        rgba
    };
    // The GPUI platform atlas reads BGRA frames.
    for px in frame.pixels_mut() {
        px.0.swap(0, 2)
    }
    Ok(Preview::Image {
        image: Arc::new(RenderImage::new(vec![Frame::new(frame)])),
        size,
        view,
        levels,
    })
}
fn preview_image(data: &[u8], view: Option<RasterView>) -> Result<Preview, CommandError> {
    if let Some(v) = view {
        let texture = RasterImage::parse(data).map_err(support::invalid)?;
        let size = [texture.width, texture.height];
        if !size.iter().all(|n| (1..=8192).contains(n)) {
            return Err(support::invalid("input.size"));
        }
        let pixels = texture
            .render_view(v, &DEFAULT_QUANTIZED_COLORS)
            .map_err(support::invalid)?;
        return display_image(size, pixels, view, texture.mip_count);
    }
    if let Ok(file) = rw4::Rw4File::parse(data)
        && let Some(section) = file.sections_of_type(rw4::SectionType::TEXTURE).next()
    {
        let tex = file
            .decode_texture(data, section.number)
            .map_err(support::invalid)?;
        let size = [u32::from(tex.width), u32::from(tex.height)];
        if !size.iter().all(|n| (1..=8192).contains(n)) {
            return Err(support::invalid("input.size"));
        }
        return display_image(
            size,
            tex.decode_top_mip_rgba().map_err(support::invalid)?,
            None,
            1,
        );
    }
    if image::guess_format(data).is_err() {
        return Err(support::invalid("image.unsupported"));
    }
    let doc =
        document::Document::decode(String::new(), data, Open::Texture).map_err(support::invalid)?;
    let Content::Texture(pixels) = doc.content else {
        return Err(support::invalid("image.unsupported"));
    };
    display_image(doc.size, pixels, None, 1)
}
fn preview_text(data: &[u8]) -> Result<Preview, CommandError> {
    let (text, encoding) = if data.starts_with(&[255, 254]) || data.starts_with(&[254, 255]) {
        let le = data[0] == 255;
        if data.len() % 2 != 0 {
            return Err(support::invalid("text.utf16"));
        }
        let words = data[2..].chunks_exact(2).map(|b| {
            if le {
                u16::from_le_bytes([b[0], b[1]])
            } else {
                u16::from_be_bytes([b[0], b[1]])
            }
        });
        let text = char::decode_utf16(words)
            .collect::<Result<String, _>>()
            .map_err(support::invalid)?;
        (text, if le { "UTF-16LE" } else { "UTF-16BE" })
    } else {
        let bytes = data.strip_prefix(&[239, 187, 191]).unwrap_or(data);
        (
            std::str::from_utf8(bytes)
                .map_err(support::invalid)?
                .to_owned(),
            "UTF-8",
        )
    };
    if text.contains('\0') {
        return Err(support::invalid("text.binary"));
    }
    let mut pages = vec![];
    let mut tail = text.as_str();
    while tail.len() > 16384 {
        let mut n = 16384;
        while !tail.is_char_boundary(n) {
            n -= 1
        }
        if let Some(newline) = tail[..n].rfind('\n') {
            n = newline + 1
        }
        pages.push(tail[..n].to_owned());
        tail = &tail[n..]
    }
    pages.push(tail.to_owned());
    Ok(Preview::Text {
        pages,
        page: 0,
        encoding,
    })
}
impl Studio {
    pub(in crate::ui::shell) fn preview_resource(
        &mut self,
        text: bool,
        view: Option<RasterView>,
        cx: &mut Context<Self>,
    ) {
        let Some((id, tgi)) = self.shell.browser.selected() else {
            return;
        };
        self.service(
            cx,
            move |a| {
                let pkg = a.package(id)?;
                let row = pkg
                    .entry(tgi.into())
                    .ok_or_else(|| support::invalid("resource.notFound"))?;
                if row.decompressed_size as u64 > package::RESOURCE_DATA_MAX {
                    return Err(support::invalid("input.size"));
                }
                let data = pkg.read(row).map_err(support::invalid)?;
                if text {
                    preview_text(&data)
                } else {
                    preview_image(&data, view)
                }
            },
            |s, preview, cx| {
                let b = &mut s.shell.browser;
                b.clear(cx);
                b.preview = Some(preview)
            },
        )
    }
}
impl Preview {
    pub(super) fn display(&self, p: Palette, cx: &Context<Studio>) -> Div {
        let l = p.language;
        match self {
            Self::Text {
                pages,
                page,
                encoding,
            } => {
                let n = *page;
                let step = |delta: isize| {
                    move |s: &mut Studio, _: &mut Window, cx: &mut Context<Studio>| {
                        if let Some(Self::Text { page, pages, .. }) = &mut s.shell.browser.preview {
                            *page = page.saturating_add_signed(delta).min(pages.len() - 1);
                            cx.notify()
                        }
                    }
                };
                stack()
                    .flex_1()
                    .gap_2()
                    .child(
                        row()
                            .flex_none()
                            .when(n > 0, |d| {
                                d.child(ctl("text-prev", "‹", false, cx, step(-1)))
                            })
                            .child(muted(
                                p,
                                format!("{encoding}    {} / {}", n + 1, pages.len()),
                            ))
                            .when(n + 1 < pages.len(), |d| {
                                d.child(ctl("text-next", "›", false, cx, step(1)))
                            })
                            .child(ctl(
                                "copy-page",
                                l.t("复制本页", "Copy page"),
                                false,
                                cx,
                                |s, _, cx| {
                                    if let Some(Self::Text { page, pages, .. }) =
                                        &s.shell.browser.preview
                                    {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            pages[*page].clone(),
                                        ))
                                    }
                                },
                            )),
                    )
                    .child(
                        scroll("source-code").child(
                            div()
                                .font_family("Consolas")
                                .flex_none()
                                .child(pages[n].clone()),
                        ),
                    )
            }
            Self::Image {
                image,
                size,
                view,
                levels,
            } => {
                let mut bar = row()
                    .flex_none()
                    .flex_wrap()
                    .child(muted(p, format!("{} × {}", size[0], size[1])));
                if let Some(current) = view {
                    bar = bar.child(muted(p, format!("mip × {levels}")));
                    for (i, (v, name)) in [
                        (RasterView::Quantized, l.t("量化", "Quantized")),
                        (RasterView::Composite, l.t("合成", "Composite")),
                        (RasterView::Red, "R"),
                        (RasterView::Green, "G"),
                        (RasterView::Blue, "B"),
                        (RasterView::Alpha, "A"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        bar = bar.child(ctl(
                            ("image-channel", i),
                            name,
                            *current == v,
                            cx,
                            move |s, _, cx| s.preview_resource(false, Some(v), cx),
                        ))
                    }
                }
                stack().flex_1().gap_2().child(bar).child(
                    div().flex_1().min_h_0().bg(rgb(p.bg)).child(
                        img(image.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Preview, preview_text};
    #[test]
    fn preview_preserves_multibyte_characters_and_bom() {
        let text = "汉字🗺".repeat(5000);
        let Preview::Text { pages, .. } = preview_text(text.as_bytes()).unwrap() else {
            panic!()
        };
        assert_eq!(pages.concat(), text);
        let utf16: Vec<u8> = std::iter::once(0xfeff)
            .chain(text.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        let Preview::Text { pages, .. } = preview_text(&utf16).unwrap() else {
            panic!()
        };
        assert_eq!(pages.concat(), text);
        assert!(preview_text(&[255, 254, 0]).is_err());
    }
}
