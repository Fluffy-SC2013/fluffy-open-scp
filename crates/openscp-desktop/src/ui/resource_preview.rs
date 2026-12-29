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
fn gif_image(data: &[u8]) -> Result<Preview, CommandError> {
    use image::{AnimationDecoder, ImageDecoder};
    let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(data))
        .map_err(support::invalid)?;
    let (w, h) = decoder.dimensions();
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) {
        return Err(support::invalid("input.size"));
    }
    let mut frames = Vec::new();
    let mut bytes = 0usize;
    for frame in decoder.into_frames() {
        let mut frame = frame.map_err(support::invalid)?;
        bytes = bytes.saturating_add(frame.buffer().len());
        if bytes > 128 * 1024 * 1024 || frames.len() >= 2048 {
            return Err(support::invalid("input.size"));
        }
        for p in frame.buffer_mut().pixels_mut() {
            p.0.swap(0, 2)
        }
        frames.push(frame)
    }
    if frames.is_empty() {
        return Err(support::invalid("image.unsupported"));
    }
    Ok(Preview::Image {
        image: Arc::new(RenderImage::new(frames)),
        size: [w, h],
        view: None,
        levels: 1,
    })
}
fn rotate_frame(image: &RenderImage) -> Result<Arc<RenderImage>, CommandError> {
    let mut frames = Vec::with_capacity(image.frame_count());
    for i in 0..image.frame_count() {
        let size = image.size(i);
        let data = image
            .as_bytes(i)
            .ok_or_else(|| support::invalid("image.frame"))?;
        let source = RgbaImage::from_raw(size.width.into(), size.height.into(), data.to_owned())
            .ok_or_else(|| support::invalid("image.frame"))?;
        frames.push(Frame::from_parts(
            image::imageops::rotate90(&source),
            0,
            0,
            image.delay(i),
        ))
    }
    Ok(Arc::new(RenderImage::new(frames)))
}
pub(super) fn preview_image(
    data: &[u8],
    view: Option<RasterView>,
) -> Result<Preview, CommandError> {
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
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        return gif_image(data);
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
pub(super) fn png(encoded: &str) -> Result<Preview, CommandError> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(support::invalid)?;
    preview_image(&bytes, None)
}
pub(super) fn release_image(image: Arc<RenderImage>, cx: &mut Context<Studio>) {
    cx.defer(move |cx| cx.drop_image(image, None));
}
fn binary(c: char) -> bool {
    (c.is_control() && !matches!(c, '\t' | '\r' | '\n')) || c == '\u{fffd}'
}
pub(super) fn looks_text(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(4096)];
    if sample.is_empty() {
        return false;
    }
    let text = match std::str::from_utf8(sample) {
        Ok(text) => text,
        Err(e) if e.error_len().is_none() && bytes.len() > sample.len() => {
            std::str::from_utf8(&sample[..e.valid_up_to()]).unwrap_or_default()
        }
        _ => return false,
    };
    !text.chars().any(binary)
}
pub(super) fn text_bytes(t: u32, data: &[u8]) -> Result<Preview, CommandError> {
    let data = if t == 0x0a98eaf0
        && data.len() > 3
        && data[0] != b'{'
        && matches!(data[3], b'{' | b' ' | b'\n' | b'\r')
    {
        &data[3..]
    } else {
        data
    };
    preview_text(data)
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
            String::from_utf8_lossy(bytes).into_owned(),
            if data.len() != bytes.len() {
                "UTF-8 BOM"
            } else {
                "UTF-8"
            },
        )
    };
    // Match lib/text-decode.ts: keep shader source together with visible
    // lengths of embedded binary frames, including NUL bytes.
    let (text, encoding) = if text.chars().any(binary) {
        use std::fmt::Write;
        let mut out = String::with_capacity(text.len());
        let mut n = 0;
        for c in text.chars() {
            if binary(c) {
                n += 1;
                continue;
            }
            if n > 0 {
                let _ = write!(out, "⟦{n}B⟫");
                n = 0;
            }
            out.push(c);
        }
        if n > 0 {
            let _ = write!(out, "⟦{n}B⟫");
        }
        (out, "UTF-8 + binary")
    } else {
        (text, encoding)
    };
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
    fn zoom_package_image(&mut self, step: f32, cx: &mut Context<Self>) {
        let z = &mut self.shell.browser.deck.zoom;
        *z = Some(((z.unwrap_or(1.) + step) * 100.).round().clamp(25., 400.) / 100.);
        cx.notify()
    }
    fn rotate_package_image(&mut self, cx: &mut Context<Self>) {
        let Some(Preview::Image { image, .. }) = self.shell.browser.visible_image() else {
            return;
        };
        let source = image.clone();
        let old = source.clone();
        self.service(
            cx,
            move |_| rotate_frame(&source),
            move |s, new, cx| {
                if let Some(Preview::Image { image, size, .. }) = s.shell.browser.visible_image()
                    && Arc::ptr_eq(image, &old)
                {
                    size.swap(0, 1);
                    release_image(std::mem::replace(image, new), cx)
                }
            },
        );
    }
    pub(in crate::ui::shell) fn preview_resource(
        &mut self,
        text: bool,
        view: Option<RasterView>,
        cx: &mut Context<Self>,
    ) {
        let Some((id, tgi)) = self.shell.browser.selected() else {
            return;
        };
        let b = &mut self.shell.browser;
        if let Some(channel) = view {
            if matches!(&b.preview,Some(Preview::Image{view:Some(active),..}) if *active==channel) {
                return;
            }
            if let Some(i) =
                b.deck.channels.iter().position(
                    |v| matches!(v,Preview::Image{view:Some(active),..} if *active==channel),
                )
            {
                let cached = b.deck.channels.swap_remove(i);
                b.switch_channel(cached);
                cx.notify();
                return;
            }
        }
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
                if matches!(&preview, Preview::Image { view: Some(_), .. })
                    && matches!(&b.preview, Some(Preview::Image { view: Some(_), .. }))
                {
                    b.switch_channel(preview);
                } else {
                    b.clear(cx);
                    b.preview = Some(preview);
                }
            },
        )
    }
}
impl Browser {
    fn visible_image(&mut self) -> Option<&mut Preview> {
        if let Some(deck::ContentView::Sections(sections)) = &mut self.deck.content {
            return sections.image_mut();
        }
        self.preview.as_mut()
    }
    fn switch_channel(&mut self, preview: Preview) {
        if let Some(current) = self.preview.replace(preview) {
            self.deck.channels.push(current)
        }
    }
}
impl Preview {
    pub(super) fn display(&self, p: Palette, cx: &Context<Studio>, zoom: Option<f32>) -> Div {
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
                    .gap_1()
                    .child(
                        deck::toolbar(p)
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
                                l.t("全部复制", "Copy all"),
                                false,
                                cx,
                                |s, _, cx| {
                                    if let Some(Self::Text { pages, .. }) = &s.shell.browser.preview
                                    {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            pages.concat(),
                                        ))
                                    }
                                },
                            )),
                    )
                    .child(
                        scroll("source-code")
                            .px_2()
                            .py_1()
                            .overflow_x_scroll()
                            .child(
                                div()
                                    .font_family("Consolas")
                                    .flex_none()
                                    .whitespace_nowrap()
                                    .line_height(px(18.))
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
                let mut bar =
                    deck::toolbar(p).child(muted(p, format!("{} × {}", size[0], size[1])));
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
                let [w, h] = *size;
                let actual = zoom.unwrap_or(1.);
                bar = bar
                    .when(actual > 0.25, |d| {
                        d.child(ctl("pkg-zoom-out", "−", false, cx, |s, _, cx| {
                            s.zoom_package_image(-0.1, cx)
                        }))
                    })
                    .child(muted(
                        p,
                        if zoom.is_none() {
                            l.t("适应", "Fit").into()
                        } else {
                            format!("{}%", (actual * 100.).round() as i32)
                        },
                    ))
                    .when(actual < 4., |d| {
                        d.child(ctl("pkg-zoom-in", "+", false, cx, |s, _, cx| {
                            s.zoom_package_image(0.1, cx)
                        }))
                    })
                    .when(zoom != Some(1.), |d| {
                        d.child(ctl("pkg-zoom-actual", "1:1", false, cx, |s, _, cx| {
                            s.shell.browser.deck.zoom = Some(1.);
                            cx.notify()
                        }))
                    })
                    .when(zoom.is_some(), |d| {
                        d.child(ctl(
                            "pkg-zoom-fit",
                            l.t("适应", "Fit"),
                            false,
                            cx,
                            |s, _, cx| {
                                s.shell.browser.deck.zoom = None;
                                cx.notify()
                            },
                        ))
                    })
                    .child(ctl(
                        "pkg-rotate",
                        l.t("旋转", "Rotate"),
                        false,
                        cx,
                        |s, _, cx| s.rotate_package_image(cx),
                    ));
                let stage = div()
                    .id("package-image-stage")
                    .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                        let y = f32::from(e.delta.pixel_delta(px(28.)).y);
                        if y.abs() > 0.5 {
                            cx.stop_propagation();
                            s.zoom_package_image(y.signum() * 0.1, cx);
                        }
                    }))
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .bg(rgb(p.bg))
                    .overflow_scroll()
                    .child(
                        img(image.clone())
                            .when_some(zoom, |d, z| d.w(px(w as f32 * z)).h(px(h as f32 * z)))
                            .when(zoom.is_none(), |d| d.size_full())
                            .object_fit(ObjectFit::Contain),
                    );
                stack().flex_1().child(bar).child(stage)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Preview, preview_text};
    #[test]
    fn sniff_and_decode_follow_locale_and_shader_containers() {
        assert!(!super::looks_text(&[0, 0, 2]));
        assert!(!super::looks_text(&[]));
        assert!(super::looks_text("路网 · v1".as_bytes()));
        let Preview::Text { pages, .. } = super::text_bytes(0x0a98eaf0, b"\x01\x02\x03{}").unwrap()
        else {
            panic!()
        };
        assert_eq!(pages.concat(), "{}");
        let Preview::Text { pages, .. } =
            super::text_bytes(0x0469a3f7, b"Light\0\x01\0void main()").unwrap()
        else {
            panic!()
        };
        assert_eq!(pages.concat(), "Light⟦3B⟫void main()");
    }
    #[test]
    fn rotation_preserves_frame_bytes_after_four_turns() {
        let Preview::Image { mut image, .. } =
            super::display_image([2, 1], vec![255, 0, 0, 255, 0, 255, 0, 255], None, 1).unwrap()
        else {
            panic!()
        };
        let orig = image.as_bytes(0).unwrap().to_vec();
        for _ in 0..4 {
            image = super::rotate_frame(&image).unwrap();
        }
        assert_eq!(image.as_bytes(0).unwrap(), orig);
    }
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
