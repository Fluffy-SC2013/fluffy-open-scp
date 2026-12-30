use super::*;
use gpui::{Animation, AnimationExt};
use image::{Frame, RgbaImage};
use rw4::raster::{DEFAULT_QUANTIZED_COLORS, RasterImage, RasterView};
pub(super) enum Preview {
    Image {
        image: Arc<RenderImage>,
        size: [u32; 2],
        view: Option<RasterView>,
        levels: u32,
        pixel_format: Option<u32>,
        mime: &'static str,
        raster: Option<Arc<RasterImage>>,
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
    } else if view.is_some() && width.max(height) <= 256 {
        // RasterPreview.vue uses pixelated scaling. GPUI samples its image
        // atlas linearly, so enlarge small masks once, never on wheel input.
        image::imageops::resize(
            &rgba,
            width * 4,
            height * 4,
            image::imageops::FilterType::Nearest,
        )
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
        mime: "image/png",
        raster: None,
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
        mime: "image/gif",
        raster: None,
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
fn raster_channel(texture: Arc<RasterImage>, view: RasterView) -> Result<Preview, CommandError> {
    let pixels = texture
        .render_view(view, &DEFAULT_QUANTIZED_COLORS)
        .map_err(support::invalid)?;
    let mut image = display_image(
        [texture.width, texture.height],
        pixels,
        Some(view),
        texture.mip_count,
    )?;
    if let Preview::Image {
        pixel_format,
        raster,
        ..
    } = &mut image
    {
        *pixel_format = Some(texture.pixel_format);
        *raster = Some(texture);
    }
    Ok(image)
}
pub(super) fn preview_image(
    data: &[u8],
    view: Option<RasterView>,
) -> Result<Preview, CommandError> {
    if let Some(v) = view {
        let mut texture = RasterImage::parse(data).map_err(support::invalid)?;
        let size = [texture.width, texture.height];
        if !size.iter().all(|n| (1..=8192).contains(n)) {
            return Err(support::invalid("input.size"));
        }
        // The preview renders only level 0. Keep it shared across views so
        // toggling R/G/B/A never reopens the package or decompresses it again.
        texture.mips.truncate(1);
        return raster_channel(Arc::new(texture), v);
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
    let format = image::guess_format(data).map_err(|_| support::invalid("image.unsupported"))?;
    let doc =
        document::Document::decode(String::new(), data, Open::Texture).map_err(support::invalid)?;
    let Content::Texture(pixels) = doc.content else {
        return Err(support::invalid("image.unsupported"));
    };
    let mut result = display_image(doc.size, pixels, None, 1)?;
    if let Preview::Image { mime, .. } = &mut result {
        *mime = format.to_mime_type();
    }
    Ok(result)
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
    let (text, encoding) = decode_text(t, data)?;
    Ok(Preview::Text(Box::new(source::Source::new(
        t, text, encoding,
    ))))
}
pub(super) fn decode_text(t: u32, data: &[u8]) -> Result<(String, &'static str), CommandError> {
    if t == shader::TYPE {
        // Framed shader resources require the group id and a complete record.
        return Err(support::invalid("resource.unsupported"));
    }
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
    // For unstructured text keep the lengths of embedded binary spans.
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
    Ok((text, encoding))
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
    from_zoom: Option<f32>,
    actual_size: bool,
    requested: Option<RasterView>,
    request: u64,
    channel_error: Option<String>,
}

impl deck::Deck {
    #[cfg(test)]
    pub(super) fn is_rotated(&self) -> bool {
        self.rotation.output.is_some()
    }

    pub(super) fn reset_image(&mut self, cx: &mut Context<Studio>) {
        self.zoom = None;
        self.clear_rotation(cx);
        self.rotation.actual_size = false;
        self.rotation.from_zoom = None;
        self.rotation.request = self.rotation.request.wrapping_add(1);
        self.rotation.requested = None;
        self.rotation.channel_error = None;
    }

    fn clear_rotation(&mut self, cx: &mut Context<Studio>) {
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
                    elevated(p)
                };
                image::Rgba([c as u8, (c >> 8) as u8, (c >> 16) as u8, 255])
            });
            Arc::new(RenderImage::new(vec![Frame::new(tile)]))
        })
        .clone()
}

fn elevated(p: Palette) -> u32 {
    if p.dark { 0x182542 } else { 0xfbfcfe }
}

fn image_button(button: Stateful<Div>, p: Palette) -> Stateful<Div> {
    button
        .min_w(px(28.))
        .h(px(28.))
        .rounded(px(3.))
        .border_1()
        .border_color(gpui::transparent_black())
        .bg(gpui::transparent_black())
        .text_color(rgb(p.ink))
        .focus(|d| p.focused_control(d.bg(rgb(p.active))))
}

fn zoom_step(current: f32, step: f32) -> f32 {
    ((current + step) * 100.).round().clamp(25., 400.) / 100.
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
        let deck = &mut self.active_image_browser().deck;
        let from = deck.zoom.unwrap_or(1.);
        let to = zoom_step(from, step);
        if to == from {
            return;
        }
        deck.rotation.from_zoom = Some(from);
        deck.zoom = Some(to);
        cx.notify()
    }
    fn rotate_package_image(&mut self, cx: &mut Context<Self>) {
        let b = self.active_image_browser();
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
        self.rotate_preview_to(source, turns, cx)
    }
    fn rotate_preview_to(&mut self, source: Arc<RenderImage>, turns: u8, cx: &mut Context<Self>) {
        let studio = self.project_decal_viewer().is_some();
        let b = self.active_image_browser();
        b.deck.clear_rotation(cx);
        if turns == 0 {
            cx.notify();
            return;
        }
        let rotation = &mut b.deck.rotation;
        rotation.source = Some(source.clone());
        rotation.turns = turns;
        let serial = rotation.serial;
        let generation = b.deck.generation;
        let request = source.clone();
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
                if s.project_decal_viewer().is_some() != studio
                    || s.active_image_browser().deck.generation != generation
                {
                    return;
                }
                let r = &mut s.active_image_browser().deck.rotation;
                if r.serial != serial
                    || !r.source.as_ref().is_some_and(|v| Arc::ptr_eq(v, &request))
                {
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
    fn show_raster_channel(&mut self, preview: Preview, cx: &mut Context<Self>) {
        let b = &mut self.shell.browser;
        let Preview::Image { image, .. } = &preview else {
            return;
        };
        let source = image.clone();
        let turns = b.deck.rotation.turns;
        b.deck.rotation.requested = None;
        b.switch_channel(preview);
        self.rotate_preview_to(source, turns, cx);
        cx.notify();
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
        if let Some(channel) = view
            && let Some(Preview::Image {
                view: Some(active),
                raster: Some(texture),
                ..
            }) = &b.preview
        {
            let r = &mut b.deck.rotation;
            if r.requested == Some(channel) {
                return;
            }
            r.request = r.request.wrapping_add(1);
            r.requested = None;
            r.channel_error = None;
            if *active == channel {
                cx.notify();
                return;
            }
            if let Some(i) =
                b.deck.channels.iter().position(
                    |v| matches!(v,Preview::Image{view:Some(active),..} if *active==channel),
                )
            {
                let cached = b.deck.channels.swap_remove(i);
                self.show_raster_channel(cached, cx);
                return;
            }
            r.requested = Some(channel);
            let token = (b.deck.generation, r.request);
            let texture = texture.clone();
            let work = cx
                .background_executor()
                .spawn(async move { raster_channel(texture, channel) });
            cx.spawn(async move |this, cx| {
                let result = work.await;
                let _ = this.update(cx, |s, cx| {
                    let d = &mut s.shell.browser.deck;
                    if token != (d.generation, d.rotation.request)
                        || d.rotation.requested != Some(channel)
                    {
                        return;
                    }
                    match result {
                        Ok(preview) => s.show_raster_channel(preview, cx),
                        Err(error) => {
                            d.rotation.requested = None;
                            d.rotation.channel_error = Some(error_text(error));
                            cx.notify();
                        }
                    }
                });
            })
            .detach();
            cx.notify();
            return;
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
                mime,
                ..
            } => {
                let rotation = &browser.deck.rotation;
                let mut pane = stack().flex_1().min_h_0().min_w_0().p(px(10.)).gap(px(8.));
                if let Some(current) = view {
                    let active = rotation.requested.unwrap_or(*current);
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
                            ctl(("image-channel", i), name, false, cx, move |s, _, cx| {
                                s.preview_resource(false, Some(v), cx)
                            })
                            .h(px(26.))
                            .rounded(px(3.))
                            .text_color(rgb(p.muted))
                            .bg(rgb(elevated(p)))
                            .when(active == v, |d| {
                                d.font_weight(FontWeight::SEMIBOLD)
                                    .bg(rgb(p.hover))
                                    .text_color(rgb(p.ink))
                                    .border_color(rgb(p.ring))
                            })
                            .debug_selector(move || format!("raster-channel-{i}")),
                        );
                    }
                    pane = pane
                        .child(channels)
                        .child(
                            row()
                                .gap(px(5.))
                                .flex_none()
                                .when(rotation.requested.is_some(), |d| {
                                    d.child(muted(p, l.t("加载中…", "Loading…")))
                                })
                                .child(muted(p, raster_hint(active, l)).flex_1().min_w_0()),
                        )
                        .when_some(rotation.channel_error.as_ref(), |d, e| {
                            d.child(muted(p, e.clone()).text_color(rgb(p.danger)))
                        })
                        .child(
                            muted(
                                p,
                                format!(
                                    "{} × {}    pixFmt {}    {} {}",
                                    size[0],
                                    size[1],
                                    pixel_format.unwrap_or_default(),
                                    levels,
                                    l.t("级 mip", "mip levels")
                                ),
                            )
                            .text_size(px(11.)),
                        );
                }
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
                let project_decal = browser.current.is_none() && browser.deck.prop.atlas.is_some();
                let zoom_button = |inc: bool| {
                    image_button(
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
                        ),
                        p,
                    )
                    .debug_selector(move || {
                        if inc {
                            "pkg-zoom-in".into()
                        } else {
                            "pkg-zoom-out".into()
                        }
                    })
                };
                let bar = row()
                    .flex_none()
                    .flex_wrap()
                    .gap(px(5.))
                    .bg(rgb(elevated(p)))
                    .border_1()
                    .border_color(rgb(p.line))
                    .rounded(px(3.))
                    .p(px(5.))
                    .when(actual > 0.25, |d| d.child(zoom_button(false)))
                    .child(
                        muted(p, format!("{}%", (actual * 100.).round() as i32))
                            .w(px(42.))
                            .text_center(),
                    )
                    .when(actual < 4., |d| d.child(zoom_button(true)))
                    .child(
                        image_button(
                            explorer::small_button(
                                "pkg-rotate",
                                IconName::Redo,
                                l.t("顺时针旋转 90° (R)", "Rotate 90° clockwise (R)"),
                                p,
                                cx,
                                |s, _, cx| s.rotate_package_image(cx),
                            ),
                            p,
                        )
                        .debug_selector(|| "pkg-rotate".into()),
                    )
                    .when(
                        !project_decal
                            && (!rotation.actual_size || zoom != Some(1.))
                            && (h > 330 || w > 330),
                        |d| {
                            d.child(image_button(
                                ctl("pkg-zoom-actual", "1:1", false, cx, |s, _, cx| {
                                    s.active_image_browser().deck.zoom = Some(1.);
                                    s.active_image_browser().deck.rotation.actual_size = true;
                                    s.active_image_browser().deck.rotation.from_zoom = None;
                                    cx.notify()
                                }),
                                p,
                            ))
                        },
                    )
                    .when(
                        project_decal || zoom.is_some() || rotation.source.is_some(),
                        |d| {
                            d.child(
                                image_button(
                                    ctl(
                                        "pkg-zoom-fit",
                                        l.t("复位", "Reset"),
                                        false,
                                        cx,
                                        |s, _, cx| {
                                            s.active_image_browser().deck.reset_image(cx);
                                            cx.notify()
                                        },
                                    ),
                                    p,
                                )
                                .debug_selector(|| "pkg-zoom-reset".into()),
                            )
                        },
                    );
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
                // Apply scale after fitting to the stage, as the CSS transform
                // does. First wheel input on a 4k texture must not jump to 4k.
                let actual_size = rotation.actual_size;
                let scaled = move |img: gpui::Img, z: f32| {
                    img.flex_none()
                        .w(px(w as f32 * z))
                        .h(px(h as f32 * z))
                        .when(!actual_size, |d| {
                            d.h(px(h.min(330) as f32 * z))
                                .max_w(relative(z))
                                .max_h(relative(z))
                        })
                        .object_fit(ObjectFit::Contain)
                };
                let photo = img(frame.clone());
                let photo = if let Some(from) = rotation.from_zoom
                    && motion::motion_enabled()
                    && frame.frame_count() == 1
                {
                    photo
                        .with_animation(
                            ("pkg-zoom", (actual * 100.).round() as usize),
                            Animation::new(Duration::from_millis(120)).with_easing(motion::ease),
                            move |el, t| scaled(el, from + (actual - from) * t),
                        )
                        .into_any_element()
                } else {
                    scaled(photo, actual).into_any_element()
                };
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
                    .rounded(px(3.))
                    .border_color(rgb(p.line))
                    .focus(|d| p.focused_control(d))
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
                            .p(px(30.))
                            .overflow_hidden()
                            .child(photo),
                    );
                let meta = format!("{} × {} · {mime}", size[0], size[1]);
                pane.child(bar)
                    .child(stage)
                    .child(muted(p, meta).text_size(px(12.)))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Preview, preview_text};
    #[test]
    fn package_zoom_steps_match_image_preview_limits() {
        assert_eq!(super::zoom_step(1., 0.1), 1.1);
        assert_eq!(super::zoom_step(1.1, -0.1), 1.);
        assert_eq!(super::zoom_step(0.3, -0.1), 0.25);
        assert_eq!(super::zoom_step(3.95, 0.1), 4.);
    }
    #[test]
    fn raster_channels_share_one_top_mip_and_nearest_pixels() {
        use super::{RasterImage, RasterView};
        let bytes = RasterImage::build_raw_bgra(2, 1, &[70, 100, 120, 0, 10, 20, 30, 90], true)
            .unwrap()
            .to_bytes();
        let Preview::Image {
            raster: Some(texture),
            size,
            levels,
            pixel_format,
            ..
        } = super::preview_image(&bytes, Some(RasterView::Quantized)).unwrap()
        else {
            panic!()
        };
        assert_eq!(size, [2, 1]);
        assert_eq!(levels, 2);
        assert_eq!(pixel_format, Some(21));
        assert_eq!(texture.mips.len(), 1);
        for (channel, expected) in [
            (RasterView::Red, [70, 70, 70, 255]),
            (RasterView::Green, [100, 100, 100, 255]),
            (RasterView::Blue, [120, 120, 120, 255]),
            (RasterView::Alpha, [0, 0, 0, 255]),
            (RasterView::Composite, [120, 100, 70, 255]),
        ] {
            let Preview::Image {
                image,
                raster: Some(shared),
                ..
            } = super::raster_channel(texture.clone(), channel).unwrap()
            else {
                panic!()
            };
            assert!(std::sync::Arc::ptr_eq(&texture, &shared));
            let pixels = image.as_bytes(0).unwrap();
            assert_eq!(&pixels[..16], &expected.repeat(4));
        }
    }
    #[test]
    fn sniff_and_decode_follow_locale_and_shader_containers() {
        assert!(!super::looks_text(&[0, 0, 2]));
        assert!(!super::looks_text(&[]));
        assert!(super::looks_text("路网 · v1".as_bytes()));
        let Preview::Text(v) = super::text_bytes(0x0a98eaf0, b"\x01\x02\x03{}").unwrap() else {
            panic!()
        };
        assert_eq!(v.body.as_str(), "{}");
        assert!(super::text_bytes(0x0469a3f7, b"Light\0\x01\0void main()").is_err());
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
