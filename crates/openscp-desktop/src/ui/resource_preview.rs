use super::*;
use image::{Frame, RgbaImage};
use rw4::raster::{DEFAULT_QUANTIZED_COLORS, RasterImage, RasterView};
pub(super) enum Preview {
    Image {
        image: Arc<RenderImage>,
        size: [u32; 2],
        view: Option<RasterView>,
        levels: u32,
        pixel_format: Option<u32>,
    },
    Text(Box<source::Source>),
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
        pixel_format: None,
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
        pixel_format: None,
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
        let mut image = display_image(size, pixels, view, texture.mip_count)?;
        if let Preview::Image { pixel_format, .. } = &mut image {
            *pixel_format = Some(texture.pixel_format);
        }
        return Ok(image);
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
    Ok(Preview::Text(Box::new(source::Source::new(
        t, text, encoding,
    ))))
}

fn preview_text(data: &[u8]) -> Result<Preview, CommandError> {
    text_bytes(0, data)
}
#[derive(Default)]
pub(super) struct Rotation {
    source: Option<Arc<RenderImage>>,
    output: Option<Arc<RenderImage>>,
    turns: u8,
    serial: u64,
}

impl deck::Deck {
    pub(super) fn reset_image(&mut self, cx: &mut Context<Studio>) {
        self.zoom = None;
        self.rotation.serial = self.rotation.serial.wrapping_add(1);
        self.rotation.source = None;
        self.rotation.turns = 0;
        if let Some(image) = self.rotation.output.take() {
            release_image(image, cx)
        }
    }
}

fn checker(p: Palette) -> Arc<RenderImage> {
    // One repeating GPU tile per theme. Large previews don't allocate
    // thousands of controls for the individual ten-pixel squares.
    static TILES: [std::sync::OnceLock<Arc<RenderImage>>; 2] =
        [const { std::sync::OnceLock::new() }; 2];
    TILES[p.dark as usize]
        .get_or_init(|| {
            let tile = RgbaImage::from_fn(200, 200, |x, y| {
                let c = if (x / 10 + y / 10) % 2 == 0 {
                    p.hover
                } else {
                    p.surface
                };
                image::Rgba([c as u8, (c >> 8) as u8, (c >> 16) as u8, 255])
            });
            Arc::new(RenderImage::new(vec![Frame::new(tile)]))
        })
        .clone()
}

fn raster_hint(view: RasterView, l: Locale) -> &'static str {
    match view {
        RasterView::Quantized=>l.t("按 A > R > G > B 的优先级映射为黑、红、绿、蓝，未命中处透明。","Maps A, R, G and B to black, red, green and blue in that order. Other pixels are transparent."),
        RasterView::Composite=>l.t("RGB 合成，强制不透明，便于观察使用 Alpha 存储数据的贴图。","RGB composite with opaque alpha for textures that store data in that channel."),
        RasterView::Red=>l.t("R 通道灰度","R channel in grayscale"),
        RasterView::Green=>l.t("G 通道灰度","G channel in grayscale"),
        RasterView::Blue=>l.t("B 通道灰度","B channel in grayscale"),
        RasterView::Alpha=>l.t("A 通道灰度","A channel in grayscale"),
    }
}

impl Studio {
    pub(super) fn preview_image_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if e.keystroke.modifiers.control
            || e.keystroke.modifiers.platform
            || e.keystroke.modifiers.alt
        {
            return false;
        }
        match e.keystroke.key.as_str() {
            "+" | "=" => self.zoom_package_image(0.1, cx),
            "-" => self.zoom_package_image(-0.1, cx),
            "r" | "R" => self.rotate_package_image(cx),
            _ => return false,
        }
        cx.stop_propagation();
        true
    }
    fn zoom_package_image(&mut self, step: f32, cx: &mut Context<Self>) {
        let z = &mut self.shell.browser.deck.zoom;
        *z = Some(((z.unwrap_or(1.) + step) * 100.).round().clamp(25., 400.) / 100.);
        cx.notify()
    }
    fn rotate_package_image(&mut self, cx: &mut Context<Self>) {
        let b = &mut self.shell.browser;
        let Some(Preview::Image { image, .. }) = b.visible_image() else {
            return;
        };
        let source = image.clone();
        let rotation = &mut b.deck.rotation;
        let turns = if rotation
            .source
            .as_ref()
            .is_some_and(|v| Arc::ptr_eq(v, &source))
        {
            (rotation.turns + 1) % 4
        } else {
            1
        };
        let zoom = b.deck.zoom;
        b.deck.reset_image(cx);
        b.deck.zoom = zoom;
        if turns == 0 {
            cx.notify();
            return;
        }
        let rotation = &mut b.deck.rotation;
        rotation.source = Some(source.clone());
        rotation.turns = turns;
        let serial = rotation.serial;
        let generation = b.deck.generation;
        let work = cx.background_executor().spawn(async move {
            let mut image = source;
            for _ in 0..turns {
                image = rotate_frame(&image)?
            }
            Ok::<_, CommandError>(image)
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |s, cx| {
                if s.shell.browser.deck.generation != generation {
                    return;
                }
                let r = &mut s.shell.browser.deck.rotation;
                if r.serial != serial || r.source.is_none() {
                    return;
                }
                match result {
                    Ok(frame) => r.output = Some(frame),
                    Err(e) => s.failed = Some(error_text(e)),
                }
                cx.notify()
            });
        })
        .detach();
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
            b.deck.reset_image(cx);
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
        if let Some(gallery) = &mut self.deck.prop.atlas {
            return gallery.image_mut();
        }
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
    pub(super) fn display(&self, p: Palette, cx: &Context<Studio>, browser: &Browser) -> Div {
        let zoom = browser.deck.zoom;
        let l = p.language;
        match self {
            Self::Text(source) => source.display(p, cx, browser),
            Self::Image {
                image,
                size,
                view,
                levels,
                pixel_format,
            } => {
                let mut pane = stack().flex_1().p(px(10.)).gap(px(8.));
                if let Some(current) = view {
                    let mut channels = row().flex_none().gap(px(4.)).flex_wrap();
                    for (i, (v, name)) in [
                        (RasterView::Quantized, l.t("四层量化", "Quantized")),
                        (RasterView::Composite, l.t("合成", "Composite")),
                        (RasterView::Red, "R"),
                        (RasterView::Green, "G"),
                        (RasterView::Blue, "B"),
                        (RasterView::Alpha, "A"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        channels = channels.child(
                            ctl(
                                ("image-channel", i),
                                name,
                                *current == v,
                                cx,
                                move |s, _, cx| s.preview_resource(false, Some(v), cx),
                            )
                            .debug_selector(move || format!("raster-channel-{i}")),
                        );
                    }
                    pane = pane
                        .child(channels)
                        .child(muted(p, raster_hint(*current, l)).text_size(px(11.)))
                        .child(
                            muted(
                                p,
                                format!(
                                    "{} × {}    pixFmt {}    {} mip",
                                    size[0],
                                    size[1],
                                    pixel_format.unwrap_or_default(),
                                    levels
                                ),
                            )
                            .text_size(px(11.)),
                        );
                }
                let rotation = &browser.deck.rotation;
                let turned = rotation
                    .source
                    .as_ref()
                    .filter(|v| Arc::ptr_eq(v, image))
                    .and(rotation.output.as_ref());
                let [w, h] = if turned.is_some() && rotation.turns % 2 == 1 {
                    [size[1], size[0]]
                } else {
                    *size
                };
                let frame = turned.unwrap_or(image);
                let actual = zoom.unwrap_or(1.);
                let zoom_button = |inc: bool| {
                    explorer::small_button(
                        if inc { "pkg-zoom-in" } else { "pkg-zoom-out" },
                        if inc { IconName::Plus } else { IconName::Minus },
                        if inc {
                            l.t("放大", "Zoom in")
                        } else {
                            l.t("缩小", "Zoom out")
                        },
                        p,
                        cx,
                        move |s, _, cx| s.zoom_package_image(if inc { 0.1 } else { -0.1 }, cx),
                    )
                };
                let bar = row()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(4.))
                    .when(actual > 0.25, |d| d.child(zoom_button(false)))
                    .child(
                        muted(p, format!("{}%", (actual * 100.).round() as i32))
                            .w(px(42.))
                            .text_center(),
                    )
                    .when(actual < 4., |d| d.child(zoom_button(true)))
                    .child(
                        explorer::small_button(
                            "pkg-rotate",
                            IconName::Redo,
                            l.t("顺时针旋转 90° (R)", "Rotate 90° clockwise (R)"),
                            p,
                            cx,
                            |s, _, cx| s.rotate_package_image(cx),
                        )
                        .debug_selector(|| "pkg-rotate".into()),
                    )
                    .when(zoom != Some(1.) && (h > 330 || w > 330), |d| {
                        d.child(ctl("pkg-zoom-actual", "1:1", false, cx, |s, _, cx| {
                            s.shell.browser.deck.zoom = Some(1.);
                            cx.notify()
                        }))
                    })
                    .when(zoom.is_some() || rotation.source.is_some(), |d| {
                        d.child(
                            ctl(
                                "pkg-zoom-fit",
                                l.t("复位", "Reset"),
                                false,
                                cx,
                                |s, _, cx| {
                                    s.shell.browser.deck.reset_image(cx);
                                    cx.notify()
                                },
                            )
                            .debug_selector(|| "pkg-zoom-reset".into()),
                        )
                    });
                let checker = checker(p);
                let grid = canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let nx = (f32::from(bounds.size.width) / 200.).ceil() as u32;
                        let ny = (f32::from(bounds.size.height) / 200.).ceil() as u32;
                        for x in 0..nx {
                            for y in 0..ny {
                                let tile = Bounds::new(
                                    bounds.origin + point(px(x as f32 * 200.), px(y as f32 * 200.)),
                                    gpui::size(px(200.), px(200.)),
                                );
                                let _ = w.paint_image(
                                    tile,
                                    Default::default(),
                                    checker.clone(),
                                    0,
                                    false,
                                );
                            }
                        }
                    },
                )
                .absolute()
                .inset_0();
                let stage = div()
                    .id("package-image-stage")
                    .debug_selector(|| "pkg-image-stage".into())
                    .relative()
                    .focusable()
                    .tab_index(0)
                    .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                        s.preview_image_key(e, cx);
                    }))
                    .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                        let delta = f32::from(e.delta.pixel_delta(px(28.)).y);
                        if delta.abs() > 0.5 {
                            cx.stop_propagation();
                            s.zoom_package_image(delta.signum() * 0.1, cx);
                        }
                    }))
                    .border_1()
                    .rounded(px(4.))
                    .border_color(rgb(p.line))
                    .focus(move |d| d.border_color(rgb(p.brand)))
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .child(grid)
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .child(
                                img(frame.clone())
                                    .flex_none()
                                    .when_some(zoom, |d, z| {
                                        d.w(px(w as f32 * z)).h(px(h as f32 * z))
                                    })
                                    .when(zoom.is_none(), |d| {
                                        d.w(px(w as f32))
                                            .h(px((h as f32).min(330.)))
                                            .max_w_full()
                                            .max_h_full()
                                    })
                                    .object_fit(ObjectFit::Contain),
                            ),
                    );
                let mime = if view.is_some()
                    || browser.deck.prop.atlas.is_some()
                    || browser.deck.content.is_some()
                {
                    "image/png"
                } else if frame.frame_count() > 1 {
                    "image/gif"
                } else {
                    match browser.selected.as_ref().map(|t| t.type_id) {
                        Some(0x2f7d0004) => "image/png",
                        Some(0x3f8662ea) => "image/jpeg",
                        Some(0x2f7d0007) => "image/gif",
                        _ => "",
                    }
                };
                let meta = if mime.is_empty() {
                    format!("{} × {}", size[0], size[1])
                } else {
                    format!("{} × {} · {mime}", size[0], size[1])
                };
                pane.child(bar)
                    .child(stage)
                    .child(muted(p, meta).text_size(px(11.)))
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
        let Preview::Text(v) = super::text_bytes(0x0a98eaf0, b"\x01\x02\x03{}").unwrap() else {
            panic!()
        };
        assert_eq!(v.body.as_str(), "{}");
        let Preview::Text(v) = super::text_bytes(0x0469a3f7, b"Light\0\x01\0void main()").unwrap()
        else {
            panic!()
        };
        assert_eq!(v.body.as_str(), "Light⟦3B⟫void main()");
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
        let Preview::Text(v) = preview_text(text.as_bytes()).unwrap() else {
            panic!()
        };
        assert_eq!(v.body.as_str(), text);
        let utf16: Vec<u8> = std::iter::once(0xfeff)
            .chain(text.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        let Preview::Text(v) = preview_text(&utf16).unwrap() else {
            panic!()
        };
        assert_eq!(v.body.as_str(), text);
        assert!(preview_text(&[255, 254, 0]).is_err());
    }
}
