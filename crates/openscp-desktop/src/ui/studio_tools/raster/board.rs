//! GPUI paint surface. Cache only the affected mask tiles and share them
//! between the canvas and inspector. Pointer coordinates use the same fitted
//! logical-pixel transform as the renderer, including wheel zoom and pan.
use super::*;
use gpui_component::tooltip::Tooltip;
use image::{Frame, RgbaImage};

pub(super) fn bitmap(
    w: usize,
    h: usize,
    pixels: impl Fn(usize, usize) -> [u8; 4],
    scale: u32,
) -> Bitmap {
    let mut img = RgbaImage::new(w as u32, h as u32);
    for (i, p) in img.pixels_mut().enumerate() {
        *p = image::Rgba(pixels(i % w, i / w))
    }
    let img = if scale > 1 {
        image::imageops::resize(
            &img,
            w as u32 * scale,
            h as u32 * scale,
            image::imageops::FilterType::Nearest,
        )
    } else {
        img
    };
    Arc::new(RenderImage::new(vec![Frame::new(img)]))
}
fn pixel(colors: [u32; 4], pixel: [u8; 4], profile: usize) -> [u8; 4] {
    let Some(n) = paint::winner(pixel) else {
        return if profile == 0 {
            [90, 90, 90, 255]
        } else {
            [0; 4]
        };
    };
    let [_, r, g, b] = colors[n].to_be_bytes();
    let a = if profile == 2 { pixel[n] } else { 255 };
    [b, g, r, a]
}
pub(super) fn thumbnail(recipe: &Recipe) -> Bitmap {
    let [w, h] = recipe.size().map(|n| n as usize);
    let colors = recipe.colors();
    let bytes = recipe.generate();
    bitmap(
        w,
        h,
        |x, y| {
            let offset = (w * y + x) * 4;
            pixel(colors, bytes[offset..offset + 4].try_into().unwrap(), 1)
        },
        1,
    )
}
#[derive(Default)]
pub(super) struct Tiles {
    size: [u32; 2],
    live: Vec<Option<([usize; 4], Bitmap)>>,
    pub(super) old: Vec<Bitmap>,
    pub(super) north_up: bool,
    pulse: Option<Pulse>,
    last_plan: Option<Bitmap>,
}
fn rect(pos: Vec2, span: Vec2) -> Bounds<Pixels> {
    Bounds::new(point(px(pos.x), px(pos.y)), size(px(span.x), px(span.y)))
}
impl Tiles {
    pub fn reset(&mut self) {
        self.old
            .extend(self.live.drain(..).flatten().map(|(_, im)| im));
        self.clear_pulse();
        if let Some(image) = self.last_plan.take() {
            self.old.push(image);
        }
        self.size = [0; 2]
    }
    fn clear_pulse(&mut self) {
        if let Some(pulse) = self.pulse.take()
            && let Some(image) = pulse.frame
        {
            self.old.push(image)
        }
    }
    pub fn update(&mut self, art: &mut Art, sheet: Option<&ground::Sheet>) {
        if self.size != art.size {
            self.reset();
            self.size = art.size;
            self.live.resize(art.tile_count(), None)
        }
        if !art.invalid.is_empty() {
            let old_time = self.pulse.as_ref().map(|s| s.time).unwrap_or(0.);
            self.clear_pulse();
            if art.style.marquee && art.profile == 1 {
                self.pulse = Some(Pulse::new(art, old_time))
            }
        }
        let width = art.size[0] as usize;
        let scale = if art.size[0].max(art.size[1]) <= 256 {
            4
        } else {
            1
        };
        let mut dirty = std::mem::take(&mut art.invalid);
        let materials = (art.profile == 0).then(|| ground::Materials::new(art, sheet));
        if let Some(m) = &materials {
            m.expand(art, &mut dirty)
        }
        for i in dirty {
            let tile = art.tile(i);
            let [x, y, w, h] = tile;
            let ground_pixels = materials.as_ref().map(|m| m.tile(art, tile));
            let image = bitmap(
                w,
                h,
                |u, v| {
                    let v = if self.north_up { h - 1 - v } else { v };
                    if let Some(pixels) = &ground_pixels {
                        return pixels[v * w + u];
                    }
                    pixel(
                        art.style.colors,
                        art.sample((y + v) * width + x + u),
                        art.profile,
                    )
                },
                scale,
            );
            let y = if self.north_up {
                self.size[1] as usize - y - h
            } else {
                y
            };
            if let Some((_, old)) = self.live[i].replace(([x, y, w, h], image)) {
                self.old.push(old)
            }
        }
    }
    fn draw(
        &mut self,
        w: &mut Window,
        top: Vec2,
        unit: f32,
        plan: Option<Bitmap>,
        projection: Option<Bitmap>,
    ) {
        if let Some(previous) = self.last_plan.take()
            && plan
                .as_ref()
                .is_none_or(|next| !Arc::ptr_eq(&previous, next))
        {
            self.old.push(previous);
        }
        self.last_plan = plan;
        for img in self.old.drain(..) {
            let _ = w.drop_image(img);
        }
        let scale = w.scale_factor();
        let snap = |v: Vec2| (v * scale).round() / scale;
        let mut paint = |[x, y, b, d]: [usize; 4], image: &Bitmap| {
            let origin = snap(top + Vec2::new(x as f32, y as f32) * unit);
            let end = snap(top + Vec2::new((x + b) as f32, (y + d) as f32) * unit);
            let _ = w.paint_image(
                rect(origin, end - origin),
                Corners::default(),
                image.clone(),
                0,
                false,
            );
        };
        let full = [0, 0, self.size[0] as usize, self.size[1] as usize];
        if let Some(image) = &self.last_plan {
            paint(full, image);
        } else {
            for (tile, image) in self.live.iter().flatten() {
                paint(*tile, image);
            }
        }
        if let Some(image) = &projection {
            paint(full, image);
        }
    }
}
fn shade(w: &mut Window, area: Bounds<Pixels>, p: Palette) {
    let origin = xy(area.origin);
    let extent = Vec2::new(area.size.width.into(), area.size.height.into());
    w.paint_quad(fill(area, rgb(p.bg)));
    for y in (9..extent.y as usize).step_by(18) {
        for x in (9..extent.x as usize).step_by(18) {
            w.paint_quad(fill(
                rect(origin + Vec2::new(x as f32, y as f32), Vec2::splat(1.5)),
                rgb(p.line),
            ))
        }
    }
}
impl Desk {
    fn to_pixel(&self, pos: Vec2, clamp: bool) -> Option<Pt> {
        let art = self.art.as_ref()?;
        let (top, unit) = self.layout.get();
        if unit <= 0. {
            return None;
        }
        let mut p = ((pos - top) / unit).floor().as_ivec2().to_array();
        if self.tiles.borrow().north_up {
            p[1] = (art.size[1] as i32 - 1).saturating_sub(p[1]);
        }
        let max = art.size.map(|n| n as i32 - 1);
        if clamp {
            Some([p[0].clamp(0, max[0]), p[1].clamp(0, max[1])])
        } else {
            (p[0] >= 0 && p[1] >= 0 && p[0] <= max[0] && p[1] <= max[1]).then_some(p)
        }
    }
    fn down(&mut self, e: &MouseDownEvent) {
        let pos = xy(e.position);
        if self.planner.enabled || self.brush.pen == Pen::Pan || e.button == MouseButton::Middle {
            self.panning = Some(pos);
            return;
        }
        let Some(pt) = self.to_pixel(pos, false) else {
            return;
        };
        let Some(art) = &mut self.art else { return };
        let b = self.brush;
        self.cursor = Some(pt);
        if b.pen == Pen::Picker {
            if let Some(n) = art.pick(pt) {
                self.brush.slot = n;
                self.brush.pen = Pen::Brush;
                if art.profile == 2 {
                    self.brush.strength =
                        art.sample(pt[1] as usize * art.size[0] as usize + pt[0] as usize)[n]
                }
            }
            return;
        }
        if !art.style.layers[b.slot].editable() {
            return;
        }
        if matches!(b.pen, Pen::Polyline | Pen::Polygon) {
            if self.drag.last() != Some(&pt) {
                self.drag.push(pt)
            }
            art.reset_preview();
            art.shape(&self.drag, b);
            if e.click_count > 1 {
                self.end_path(true)
            }
            return;
        }
        if b.pen == Pen::Curve && self.drag.len() == 2 {
            self.drag.push(pt);
            art.reset_preview();
            art.shape(&self.drag, b);
            self.end_path(true);
            return;
        }
        self.drawing = true;
        self.drag = vec![pt];
        match b.pen {
            Pen::Brush | Pen::Eraser => art.line(pt, pt, b),
            Pen::Fill => art.fill(pt, b),
            _ => {}
        }
    }
    fn movement(&mut self, pos: Vec2) {
        if let Some(last) = self.panning {
            self.pan += pos - last;
            self.panning = Some(pos);
            return;
        }
        let pt = self.to_pixel(pos, self.drawing);
        if self.cursor == pt {
            return;
        }
        self.cursor = pt;
        let (Some(pt), Some(&start), Some(art)) = (pt, self.drag.first(), &mut self.art) else {
            return;
        };
        let b = self.brush;
        if !self.drawing {
            if b.pen.path() {
                let mut points = self.drag.clone();
                points.push(pt);
                art.reset_preview();
                art.shape(&points, b)
            }
            return;
        }
        match b.pen {
            Pen::Brush | Pen::Eraser => {
                art.line(start, pt, b);
                self.drag[0] = pt
            }
            Pen::Fill => {
                art.fill_path(start, pt, b);
                self.drag[0] = pt
            }
            _ => {
                art.reset_preview();
                art.shape(&[start, pt], b)
            }
        }
    }
    fn release(&mut self, pos: Vec2) {
        if self.panning.take().is_some() || !self.drawing {
            return;
        }
        self.movement(pos);
        self.drawing = false;
        if let (Some(&start), Some(pt)) = (self.drag.first(), self.cursor) {
            if self.brush.pen == Pen::Curve {
                self.drag.push(pt);
                return;
            }
            if matches!(self.brush.pen, Pen::Circle | Pen::Disc)
                && start == pt
                && let Some(art) = &mut self.art
            {
                art.reset_preview();
                art.shape(&[start, [start[0] + self.radius, start[1]]], self.brush)
            }
        }
        self.end_path(true)
    }
}
pub(super) fn glyph(name: &str) -> Icon {
    Icon::default()
        .path(format!("lucide/{name}.svg"))
        .size(px(16.))
}
impl Studio {
    fn raster_bar(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let d = &self.shell.tools.raster.desk;
        let art = d.art.as_ref().unwrap();
        let planning = d.planner.enabled;
        let active = if planning { Pen::Pan } else { d.brush.pen };
        let mut toolbar = row()
            .flex_wrap()
            .gap_1()
            .px_2()
            .py_1()
            .flex_none()
            .bg(rgb(p.surface))
            .border_b_1()
            .border_color(rgb(p.line));
        for (i, (pen, icon, zh, en)) in [
            (Pen::Brush, "Brush", "画笔", "Brush"),
            (Pen::Eraser, "Eraser", "橡皮擦", "Eraser"),
            (Pen::Line, "Slash", "直线", "Line"),
            (Pen::Curve, "Spline", "曲线", "Curve"),
            (Pen::Rect, "Square", "矩形", "Rectangle"),
            (Pen::SolidRect, "SquarePen", "实心矩形", "Filled rectangle"),
            (Pen::Circle, "Circle", "圆形", "Circle"),
            (Pen::Disc, "Circle", "实心圆形", "Filled circle"),
            (Pen::Polyline, "Pencil", "多段线", "Polyline"),
            (Pen::Polygon, "GitBranch", "多边形填充", "Filled polygon"),
            (Pen::Fill, "PaintBucket", "填充", "Fill"),
            (Pen::Picker, "Pipette", "吸管", "Picker"),
            (Pen::Parking, "Square", "停车位", "Parking"),
            (Pen::Pan, "Hand", "平移", "Pan"),
        ]
        .into_iter()
        .enumerate()
        {
            if pen == Pen::Parking && art.profile != 0 {
                continue;
            }
            let label = l.t(zh, en);
            toolbar = toolbar.child(
                ctl(("raster-pen", i), "", active == pen, cx, move |s, _, cx| {
                    if !planning {
                        s.shell.tools.raster.desk.select(pen);
                        cx.notify()
                    }
                })
                .when(planning && pen != Pen::Pan, |v| {
                    v.opacity(0.38).cursor_default()
                })
                .w(px(28.))
                .gap_0()
                .px_0()
                .when(pen != Pen::Disc && pen != Pen::Parking, |v| {
                    v.child(glyph(icon))
                })
                .when(pen == Pen::Disc, |v| {
                    v.child(
                        div()
                            .size(px(12.))
                            .bg(rgb(if active == pen { 0xffffff } else { p.ink }))
                            .rounded_full(),
                    )
                })
                .when(pen == Pen::Parking, |v| v.child("P"))
                .tooltip(move |w, cx| Tooltip::new(label).rounded(crate::ui::control_radius()).build(w, cx)),
            );
        }
        for (i, (icon, label)) in [
            ("Undo2", l.t("撤销", "Undo")),
            ("Redo2", l.t("重做", "Redo")),
            ("ZoomOut", l.t("缩小", "Zoom out")),
            ("ZoomIn", l.t("放大", "Zoom in")),
            ("Maximize2", l.t("适应画布", "Fit canvas")),
        ]
        .into_iter()
        .enumerate()
        {
            let disabled = i < 2 && (planning || !art.history(i == 1));
            toolbar = toolbar.child(
                ctl(("raster-tool", i), "", false, cx, move |s, w, cx| {
                    if disabled {
                        return;
                    }
                    let d = &mut s.shell.tools.raster.desk;
                    match i {
                        0 | 1 => d.history(i == 1, w, cx),
                        2 => d.zoom = (d.zoom / 1.25).max(0.125),
                        3 => d.zoom = (d.zoom * 1.25).min(64.),
                        _ => {
                            d.pan = Vec2::ZERO;
                            d.zoom = 1.
                        }
                    }
                    cx.notify()
                })
                .debug_selector(move || format!("raster-action-{i}"))
                .w(px(28.))
                .gap_0()
                .px_0()
                .child(glyph(icon))
                .when(disabled, |v| v.opacity(0.38))
                .tooltip(move |w, cx| Tooltip::new(label).rounded(crate::ui::control_radius()).build(w, cx)),
            )
        }
        toolbar
    }
    pub(super) fn raster_stage(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = self.language;
        let r = &self.shell.tools.raster;
        let d = &r.desk;
        let profile = r.profile.unwrap_or(0);
        let stage = stack().flex_1().h_full().overflow_hidden().bg(rgb(p.bg));
        let Some(art) = &d.art else {
            let title = match profile {
                1 => l.t("绘制发光招牌", "Paint a lighted sign"),
                2 => l.t("绘制墙面涂鸦", "Paint wall graffiti"),
                _ => l.t("绘制 Lot 地面遮罩", "Paint a Lot ground mask"),
            };
            let hint = match profile {
                1 => l.t(
                    "在左侧输入文字并生成招牌，或创建空白画布手绘。",
                    "Generate a sign from the text on the left or start with a blank canvas.",
                ),
                2 => l.t(
                    "创建画布，选一种喷漆颜色，再画出图案或文字。",
                    "Create a canvas, pick a spray color and paint a pattern or text.",
                ),
                _ => l.t(
                    "从资源目录载入副本，或创建空白画布。",
                    "Load a copy from the catalogue or start a blank canvas.",
                ),
            };
            let size = match profile {
                1 => SIGN[0],
                2 => GRAFFITI[0],
                _ => [64, 64],
            };
            return stage
                .relative()
                .justify_center()
                .items_center()
                .child(div().absolute().inset_0().child(
                    canvas(|_, _, _| (), move |area, _, w, _| shade(w, area, p)).size_full(),
                ))
                .child(
                    stack()
                        .p_4()
                        .gap_3()
                        .items_center()
                        .child(glyph("Brush").size(px(22.)).text_color(rgb(p.muted)))
                        .child(heading(title))
                        .child(muted(p, hint))
                        .child(ctl(
                            "raster-wide",
                            if profile > 0 {
                                l.t("创建横幅画布", "Create wide canvas")
                            } else {
                                l.t("创建空白画布", "Create a blank canvas")
                            },
                            false,
                            cx,
                            move |s, w, cx| s.raster_blank(size, w, cx),
                        )),
                );
        };
        let surface = d.tiles.clone();
        let layout = d.layout.clone();
        let north_up = surface.borrow().north_up;
        // RasterEditor.vue mounts the ground plan and footprint inside RasterCanvas.
        // Keep the same viewport and document transform when switching modes.
        let planning = d.planner.enabled;
        let plan = d.planner.preview_image();
        let projection = d.projection.visible(planning);
        let size = Vec2::new(art.size[0] as f32, art.size[1] as f32);
        let zoom = d.zoom;
        let pan = d.pan;
        let cursor = if planning { None } else { d.cursor };
        let width = d.brush.width;
        let view = canvas(
            |_, _, _| (),
            move |area, _, w, _| {
                shade(w, area, p);
                let span = Vec2::new(area.size.width.into(), area.size.height.into());
                let origin = xy(area.origin);
                let fit = ((span - Vec2::splat(40.)).max(Vec2::ONE) / size).min_element();
                let unit = fit * zoom;
                let dimensions = size * unit;
                let top = (origin + (span - dimensions) * 0.5 + pan).round();
                layout.set((top, unit));
                w.paint_quad(fill(
                    rect(top, dimensions),
                    rgb(if p.dark { 0x111927 } else { 0xe5e8eb }),
                ));
                surface.borrow_mut().draw(w, top, unit, plan, projection);
                if unit >= 9. {
                    for x in 0..=size.x as i32 {
                        w.paint_quad(fill(
                            rect(
                                top + Vec2::new(x as f32 * unit, 0.),
                                Vec2::new(1., dimensions.y),
                            ),
                            rgba(0x8498bc40),
                        ))
                    }
                    for y in 0..=size.y as i32 {
                        w.paint_quad(fill(
                            rect(
                                top + Vec2::new(0., y as f32 * unit),
                                Vec2::new(dimensions.x, 1.),
                            ),
                            rgba(0x8498bc40),
                        ))
                    }
                }
                if let Some([x, y]) = cursor {
                    let low = y - width / 2;
                    let row = if north_up {
                        size.y as i32 - low - width
                    } else {
                        low
                    };
                    let start = top + Vec2::new((x - width / 2) as f32, row as f32) * unit;
                    w.paint_quad(outline(
                        rect(start, Vec2::splat(unit * width as f32)),
                        rgb(0xffffff),
                        BorderStyle::Solid,
                    ));
                }
            },
        )
        .size_full();
        let mut board = div()
            .debug_selector(|| "raster-board".into())
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .when(!planning, |v| v.cursor_crosshair())
            .when(planning, |v| v.cursor(CursorStyle::OpenHand))
            .child(view)
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                let d = &mut s.shell.tools.raster.desk;
                let prev = d.cursor;
                let pan = d.panning.is_some();
                d.movement(xy(e.position));
                if prev != d.cursor || pan {
                    d.refresh();
                    cx.notify()
                }
            }))
            .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                let d = &mut s.shell.tools.raster.desk;
                let delta: f32 = e.delta.pixel_delta(px(32.)).y.into();
                let next = (d.zoom * 1.0018f32.powf(delta)).clamp(0.125, 64.);
                if let Some(a) = &d.art {
                    let (top, unit) = d.layout.get();
                    let offset = xy(e.position)
                        - top
                        - Vec2::new(a.size[0] as f32, a.size[1] as f32) * unit * 0.5;
                    d.pan += offset * (1. - next / d.zoom)
                }
                d.zoom = next;
                cx.stop_propagation();
                cx.notify()
            }));
        for button in [MouseButton::Left, MouseButton::Middle] {
            board = board
                .on_mouse_down(
                    button,
                    cx.listener(|s, e: &MouseDownEvent, w, cx| {
                        s.focus.focus(w);
                        let d = &mut s.shell.tools.raster.desk;
                        d.down(e);
                        d.refresh();
                        cx.notify()
                    }),
                )
                .on_mouse_up(
                    button,
                    cx.listener(|s, e: &MouseUpEvent, _, cx| {
                        s.shell.tools.raster.desk.release(xy(e.position));
                        cx.notify()
                    }),
                )
                .on_mouse_up_out(
                    button,
                    cx.listener(|s, e: &MouseUpEvent, _, cx| {
                        s.shell.tools.raster.desk.release(xy(e.position));
                        cx.notify()
                    }),
                )
        }
        let hint = match d.brush.pen {
            _ if planning => l.t(
                "自动铺地预览，滚轮缩放，拖动平移。",
                "Auto layout preview. Scroll to zoom, drag to pan.",
            ),
            Pen::Curve => l.t(
                "拖出起止点，移动鼠标调整弧度，单击完成",
                "Drag the endpoints, move to bend, then click to finish.",
            ),
            Pen::Polygon | Pen::Polyline => l.t(
                "单击添加点，双击或 Enter 完成，Esc 取消",
                "Click to add points. Double-click or Enter to finish. Esc cancels.",
            ),
            Pen::Circle | Pen::Disc => l.t(
                "单击使用设定半径，拖动调整半径。",
                "Click for a fixed radius or drag from the center.",
            ),
            Pen::Fill => l.t(
                "单击填充连通区域，拖动可连续填充。",
                "Click to fill a connected area or drag across several areas.",
            ),
            _ if !art.style.layers[d.brush.slot].editable() => l.t(
                "当前图层已隐藏或锁定。请选择可绘制的图层。",
                "This layer is hidden or locked. Choose an editable layer.",
            ),
            _ if profile == 1 => l.t(
                "选一个灯层绘制。使用吸管拾取现有笔画的灯层。",
                "Choose a light layer to paint. Pick a layer from an existing stroke.",
            ),
            _ if profile == 2 => l.t(
                "使用吸管拾取已有笔画的颜色层和浓度。",
                "Sample the paint layer and strength with the eyedropper.",
            ),
            _ => l.t(
                "选择地面材质绘制，滚轮缩放，中键平移。",
                "Paint with a ground material. Scroll to zoom, middle-drag to pan.",
            ),
        };
        stage
            .child(self.raster_bar(p, cx))
            .child(board)
            .child(
                muted(p, hint)
                    .px_3()
                    .py_2()
                    .when(profile == 0, |v| v.truncate()),
            )
            .child(
                row()
                    .px_3()
                    .py_1()
                    .bg(rgb(p.surface))
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .child(format!("{} × {} · RGBA8", art.size[0], art.size[1]))
                    .child(div().flex_1())
                    .child(muted(p, art.style.name.clone()).truncate())
                    .child(muted(
                        p,
                        d.cursor
                            .map(|[x, y]| format!("{x}, {y}"))
                            .unwrap_or_default(),
                    ))
                    .child(muted(p, format!("{:.0}%", d.zoom * 100.))),
            )
    }
    pub(super) fn raster_preview(&self, p: Palette) -> Div {
        let d = &self.shell.tools.raster.desk;
        let surface = d.tiles.clone();
        let night = d.night;
        let play = d.playing;
        div()
            .w_full()
            .h(px(138.))
            .flex_none()
            .bg(rgb(if night { 0x101526 } else { p.bg }))
            .rounded(px(4.))
            .child(
                canvas(
                    |_, _, _| (),
                    move |area, _, w, _| {
                        let mut tiles = surface.borrow_mut();
                        let size = Vec2::new(tiles.size[0] as f32, tiles.size[1] as f32);
                        if size.min_element() < 1. {
                            return;
                        }
                        let span = Vec2::new(area.size.width.into(), area.size.height.into());
                        let unit = ((span - Vec2::splat(12.)) / size).min_element().max(0.01);
                        let top = xy(area.origin) + (span - size * unit) * 0.5;
                        if let Some(pulse) = &mut tiles.pulse {
                            pulse.draw(w, rect(top, size * unit), play)
                        } else {
                            tiles.draw(w, top, unit, None, None)
                        }
                        if night {
                            w.paint_quad(fill(area, rgba(0x08133283)))
                        }
                    },
                )
                .size_full(),
            )
    }
}

// sc-shader fragments decalLightBackground / decalAnimateSDFDisabled.
// The preview uses a bounded mask even when the source is a 4096² image.
// It does not touch editable bytes, history, or the main canvas tile cache.
struct Pulse {
    w: usize,
    h: usize,
    mask: Vec<u8>,
    colors: [u32; 4],
    speed: f32,
    vertical: bool,
    time: f32,
    last: Option<std::time::Instant>,
    frame: Option<Bitmap>,
}
impl Pulse {
    fn new(art: &Art, time: f32) -> Self {
        let [width, height] = art.size.map(|n| n as usize);
        let step = width.max(height).div_ceil(256);
        let (w, h) = (width.div_ceil(step), height.div_ceil(step));
        let mut mask = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                mask.push(paint::winner(art.sample((y * width + x) * step)).unwrap_or(4) as u8)
            }
        }
        Self {
            w,
            h,
            mask,
            colors: art.style.colors,
            speed: art.style.speed as f32 * 0.1,
            vertical: art.style.vertical,
            time,
            last: None,
            frame: None,
        }
    }
    fn draw(&mut self, w: &mut Window, area: Bounds<Pixels>, play: bool) {
        let now = std::time::Instant::now();
        if play {
            if let Some(last) = self.last {
                self.time += (now - last).as_secs_f32().min(0.1)
            }
            self.last = Some(now);
            w.request_animation_frame();
        } else {
            self.last = None
        }
        if play || self.frame.is_none() {
            if let Some(frame) = self.frame.take() {
                let _ = w.drop_image(frame);
            }
            let t = (self.time * self.speed + 0.9999).fract();
            let thresholds: [f32; 4] = std::array::from_fn(|layer| {
                ((t * 3. - layer as f32 * 0.3 - 0.0001) * 60.).floor() / 60.
            });
            let img = bitmap(
                self.w,
                self.h,
                |x, y| {
                    let slot = self.mask[y * self.w + x] as usize;
                    if slot == 4 {
                        return [0; 4];
                    }
                    let uv = if self.vertical {
                        1. - (y as f32 + 0.5) / self.h as f32
                    } else {
                        (x as f32 + 0.5) / self.w as f32
                    };
                    let v = ((uv - thresholds[slot] + 0.02) / 0.17).clamp(0., 1.);
                    let power = (1.8 - 1.45 * v * v * (3. - 2. * v)).sqrt();
                    let [_, r, g, b] = self.colors[slot].to_be_bytes();
                    let light = |v: u8| (v as f32 * power).round() as u8;
                    [light(b), light(g), light(r), 255]
                },
                1,
            );
            self.frame = Some(img);
        }
        if let Some(frame) = self.frame.as_ref() {
            let _ = w.paint_image(area, Corners::default(), frame.clone(), 0, false);
        }
    }
}
