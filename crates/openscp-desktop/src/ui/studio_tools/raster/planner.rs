//! LotAutoGround.vue and RasterEditor.commitQuick. Derived previews are
//! isolated from manual edits. Project Save can snapshot a draft directly.
use super::*;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
use gpui_component::Sizable;
use plan::{Input as PlanInput, Plan};

#[path = "lot_settings.rs"]
mod settings;
use settings::{Details, Settings};

struct Draft {
    settings: Settings,
    plan: Plan,
    image: Bitmap,
    cards: lot_preview::Cards,
}

pub(super) struct Planner {
    pub enabled: bool,
    pub(super) save_requested: bool,
    density: [Entity<SliderState>; 2],
    details: Details,
    generation: u64,
    draft: Option<Result<Draft, plan::Error>>,
    margin: Entity<InputState>,
    dimensions: [Entity<InputState>; 2],
    running: Option<Task<()>>,
}
impl Planner {
    pub fn new(w: &mut Window, cx: &mut Context<Studio>) -> Self {
        let density = [26., 18.].map(|v| {
            cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(100.)
                    .step(1.)
                    .default_value(v)
            })
        });
        for slider in &density {
            cx.subscribe(slider, |s, _, _: &SliderEvent, cx| {
                if s.shell.tools.raster.desk.planner.enabled {
                    s.raster_plan(cx)
                } else {
                    cx.notify()
                }
            })
            .detach()
        }
        Self {
            enabled: false,
            save_requested: false,
            density,
            details: Details::new(w, cx),
            generation: 0,
            draft: None,
            margin: field(w, cx, "8"),
            dimensions: [field(w, cx, "48"), field(w, cx, "48")],
            running: None,
        }
    }
    fn current(&self) -> Result<Option<&Draft>, (&'static str, &'static str)> {
        if self.details.value.is_none() {
            return Err((
                "请输入 0 到 4294967295 的整数。",
                "Enter an integer from 0 to 4294967295.",
            ));
        }
        // The old image stays visible during regeneration. Never save it.
        if self.running.is_some() {
            return Ok(None);
        }
        match &self.draft {
            None => Ok(None),
            Some(Err(plan::Error::Size)) => Err((
                "快速布局需要每边不超过 512 米且分辨率不低于每 1.5 米一个像素。",
                "Use sides up to 512 m and at least one pixel per 1.5 m.",
            )),
            Some(Err(plan::Error::Slots)) => Err((
                "此原版地块的材质已锁定，缺少当前布局所需的纹理。",
                "The imported lot lacks the locked materials needed for this layout.",
            )),
            Some(Ok(draft)) => Ok(Some(draft)),
        }
    }
    pub(super) fn project_schema(
        &self,
        art: &Art,
        mips: bool,
    ) -> Result<Option<serde_json::Value>, (&'static str, &'static str)> {
        Ok(self.current()?.map(|draft| draft.schema(art, mips)))
    }
    pub(super) fn preview_image(&self) -> Option<Bitmap> {
        self.draft
            .as_ref()?
            .as_ref()
            .ok()
            .map(|draft| draft.image.clone())
    }
    pub(super) fn cards(&self) -> Option<&lot_preview::Cards> {
        self.draft.as_ref()?.as_ref().ok().map(|draft| &draft.cards)
    }
    pub(super) fn bind(&mut self, sheet: Option<&ground::Sheet>) {
        if let Some(Ok(draft)) = &mut self.draft {
            draft.cards.bind(sheet);
        }
    }
    pub fn cancel(&mut self) {
        self.enabled = false;
        self.save_requested = false;
        self.generation += 1;
        self.draft = None;
        self.running = None;
    }
    pub fn installed(&mut self, art: Option<&Art>, w: &mut Window, cx: &mut Context<Studio>) {
        self.cancel();
        let settings =
            Settings::read(art.map_or(&serde_json::Value::Null, |a| &a.style.meta["lot"]));
        self.restore(settings, w, cx);
        let size = art.map(meters).unwrap_or([48., 48.]);
        for (i, field) in self.dimensions.iter().enumerate() {
            set(field, size[i].to_string(), w, cx)
        }
    }
    fn restore(&mut self, settings: Settings, w: &mut Window, cx: &mut Context<Studio>) {
        self.details.restore(settings, w, cx);
        for (slider, share) in self.density.iter().zip(settings.shares) {
            slider.update(cx, |s, cx| s.set_value(share as f32, w, cx));
        }
    }
    fn settings(&self, cx: &App) -> Settings {
        Settings {
            seed: self.details.value.unwrap_or_default(),
            shares: self
                .density
                .each_ref()
                .map(|s| s.read(cx).value().start() as u32),
            tuning: self.details.tuning(cx),
        }
    }
    fn request(&self, art: &Art, settings: Settings) -> PlanInput {
        let lot = &art.style.meta["lot"];
        let locked = lot["target"].is_object().then(|| {
            let mut used = [false; 4];
            if let Ok(flags) = serde_json::from_value::<[bool; 4]>(lot["slots"].clone()) {
                used = flags
            } else {
                let width: [f64; 4] =
                    std::array::from_fn(|i| lot["borderWidths"][i].as_f64().unwrap_or(0.));
                for i in 0..art.pixels.len() / 4 {
                    let px = art.sample(i);
                    if let Some(index) =
                        (0..4).rev().find(|&n| px[n] as f64 / 255. > 0.5 - width[n])
                    {
                        used[index] = true
                    }
                }
            }
            std::array::from_fn(|i| {
                used[i].then(|| {
                    let [_, r, g, b] = art.style.colors[i].to_be_bytes();
                    [r, g, b, lot["colors"][i][3].as_u64().unwrap_or(0) as u8]
                })
            })
        });
        PlanInput {
            size: art.size,
            meters: meters(art),
            green: settings.shares[0],
            parking: settings.shares[1],
            seed: settings.seed as usize,
            locked,
            base: lot["baseTile"].as_u64().unwrap_or(8) as u8,
        }
    }
}
pub(super) fn meters(art: &Art) -> [f64; 2] {
    serde_json::from_value::<[f64; 2]>(art.style.meta["lot"]["size"].clone())
        .unwrap_or_else(|_| art.size.map(|v| v as f64 * 0.75))
}
fn size_for_lot(meters: [f64; 2], previous: f64) -> ([u32; 2], f64) {
    let mpp = previous.min(1. / 16.).max(meters[0].max(meters[1]) / 2048.);
    (
        meters.map(|m| (m / mpp).round().clamp(1., 2048.) as u32),
        mpp,
    )
}
fn resize(art: &Art, world: [f64; 2], pad: bool) -> Art {
    let original = meters(art);
    let (size, mpp) = size_for_lot(
        world,
        art.style.meta["sampling"]["metersPerPixel"]
            .as_f64()
            .unwrap_or(0.75),
    );
    let [w, h] = size.map(|n| n as usize);
    let mut pixels = vec![0; w * h * 4];
    let source = |n: usize, c: usize| -> Option<usize> {
        let previous = art.size[n] as f64;
        let next = size[n] as f64;
        let v = if pad {
            let step = world[n] * previous / (next * original[n]);
            ((c as f64 + 0.5 - next / 2.) * step + previous / 2.).floor()
        } else {
            (c as f64 * previous / next).floor()
        };
        (v >= 0. && v < previous).then_some(v as usize)
    };
    let cols: Vec<_> = (0..w).map(|x| source(0, x)).collect();
    for y in 0..h {
        let Some(row) = source(1, y) else { continue };
        for (x, col) in cols.iter().enumerate() {
            let Some(col) = col else { continue };
            let src = (row * art.size[0] as usize + col) * 4;
            let dst = (y * w + x) * 4;
            pixels[dst..dst + 4].copy_from_slice(&art.pixels[src..src + 4]);
        }
    }
    let mut next = Art::new(0, size, pixels);
    next.style = art.style.clone();
    next.style.meta["sampling"]["metersPerPixel"] = json!(mpp);
    next.style.meta["lot"]["size"] = json!(world);
    next
}
fn preview(
    input: PlanInput,
    north_up: bool,
    facing: usize,
    projection: Option<Bitmap>,
    mut style: paint::Style,
    tuning: plan::Tuning,
) -> Result<Draft, plan::Error> {
    let data = plan::layout(
        input,
        facing,
        projection.as_ref().and_then(|image| image.as_bytes(0)),
        tuning,
    )?;
    let settings = Settings {
        seed: input.seed as u32,
        shares: [input.green, input.parking],
        tuning,
    };
    configure(&mut style, &data);
    let cards = lot_preview::Cards::new(input.size, &style, data.pixels.clone(), north_up);
    let [w, h] = input.size.map(|v| v as usize);
    let image = board::bitmap(
        w,
        h,
        |x, y| {
            let y = if north_up { h - 1 - y } else { y };
            let i = (y * w + x) * 4;
            let [r, g, b, _] = cards.layers.pixels[i..i + 4]
                .iter()
                .position(|n| *n > 0)
                .and_then(|i| data.slots[i])
                .unwrap_or([80, 118, 55, 0]);
            [b, g, r, 255]
        },
        1,
    );
    Ok(Draft {
        settings,
        plan: data,
        image,
        cards,
    })
}
// Compute the exact same slot bindings and curbs for a draft and its commit.
fn configure(style: &mut paint::Style, data: &Plan) {
    if !style.meta["lot"]["target"].is_object() {
        let mut colors: [[u8; 4]; 4] = serde_json::from_value(style.meta["lot"]["colors"].clone())
            .unwrap_or_else(|_| {
                style.colors.map(|v| {
                    let [_, r, g, b] = v.to_be_bytes();
                    [r, g, b, 0]
                })
            });
        for (i, entry) in data.slots.iter().enumerate() {
            let Some(material) = entry else { continue };
            let lot = &style.meta["lot"];
            if lot["slots"][i] != true
                && lot["outlineSlots"][i] != true
                && ["borderWidths", "colorHeights", "borderHeights"]
                    .into_iter()
                    .all(|k| lot[k][i].as_f64().unwrap_or(0.) == 0.)
            {
                ground::toggle_relief(style, i, true)
            }
            colors[i] = *material;
            style.colors[i] = files::color(*material);
        }
        style.meta["lot"]["baseTile"] = json!(data.base);
        style.meta["lot"]["colors"] = json!(colors);
        style.meta["lot"]["slots"] = json!(data.slots.map(|s| s.is_some()));
    }
}
fn configure_layout(style: &mut paint::Style, world: [f64; 2], data: &Plan, settings: Settings) {
    if style.meta["lot"]["target"].is_object() {
        return;
    }
    configure(style, data);
    let mut layout = settings.json();
    layout["parkingGrid"] = json!(world.map(|v| v.round() as usize));
    layout["parkingRows"] = json!(data.parking_rows);
    style.meta["lot"]["autoLayout"] = layout;
}
impl Draft {
    fn schema(&self, art: &Art, mips: bool) -> serde_json::Value {
        let mut style = art.style.clone();
        configure_layout(&mut style, meters(art), &self.plan, self.settings);
        files::schema_with_pixels(art, &style, &self.plan.pixels, mips)
    }
}
fn apply(art: &mut Art, data: &Plan, settings: Settings) {
    if !art.style.meta["lot"]["target"].is_object() {
        art.remember_style();
        let world = meters(art);
        configure_layout(&mut art.style, world, data, settings);
    }
    art.replace_pixels(&data.pixels);
    art.finish();
}
impl Studio {
    pub(super) fn raster_plan(&mut self, cx: &mut Context<Self>) {
        let d = &mut self.shell.tools.raster.desk;
        if !d.planner.enabled {
            d.end_path(false);
            d.cursor = None;
        }
        let Some(art) = d.art.as_ref().filter(|a| a.profile == 0) else {
            return;
        };
        let ui = &mut d.planner;
        ui.enabled = true;
        ui.generation += 1;
        let generation = ui.generation;
        if ui.details.value.is_none() {
            ui.save_requested = false;
            ui.running = None;
            cx.notify();
            return;
        }
        if !d.projection.ready_for(art) {
            ui.draft = None;
            ui.running = None;
            cx.notify();
            return;
        }
        // Coalesce rapid seed edits and slider moves. A large mask may
        // still be rasterizing when the user supplies several more values.
        if ui.running.is_some() {
            cx.notify();
            return;
        }
        let projection = d.projection.visible(true);
        let facing = if projection.is_some() {
            self.shell
                .flow
                .behavior
                .as_ref()
                .map_or(0, |b| b.lot_facing())
        } else {
            0
        };
        let settings = ui.settings(cx);
        let input = ui.request(art, settings);
        let north_up = d.tiles.borrow().north_up;
        let style = art.style.clone();
        let tuning = settings.tuning;
        let job = cx
            .background_executor()
            .spawn(async move { preview(input, north_up, facing, projection, style, tuning) });
        ui.running = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |s, cx| {
                let d = &mut s.shell.tools.raster.desk;
                let ui = &mut d.planner;
                ui.running = None;
                if ui.generation != generation {
                    if ui.enabled && ui.details.value.is_some() {
                        s.raster_plan(cx);
                    }
                    return;
                }
                if let Some(cards) = ui.cards() {
                    d.tiles.borrow_mut().old.extend(cards.diagnostics());
                }
                ui.draft = Some(result);
                ui.bind(d.sheet.as_ref());
                if std::mem::take(&mut ui.save_requested) {
                    s.commit_project_drawing(cx);
                }
                cx.notify()
            });
        }));
        cx.notify()
    }
    fn raster_use_plan(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let d = &self.shell.tools.raster.desk;
        let (Some(art), Some(Ok(_))) = (&d.art, &d.planner.draft) else {
            return;
        };
        if d.planner.running.is_some() || d.planner.details.value.is_none() {
            return;
        }
        let generation = d.planner.generation;
        let commit = move |s: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            let d = &mut s.shell.tools.raster.desk;
            if d.planner.generation != generation {
                return;
            }
            if let (Some(art), Some(Ok(draft))) = (&mut d.art, &d.planner.draft) {
                let plan = &draft.plan;
                apply(art, plan, draft.settings);
                for (i, color) in art.style.colors.into_iter().enumerate() {
                    set(&d.colors[i], format!("#{color:06x}"), w, cx);
                    d.pickers[i].update(cx, |picker, cx| picker.set_value(rgb(color), w, cx));
                }
                d.brush.slot = plan.slots.iter().position(Option::is_some).unwrap_or(0);
                d.brush.pen = Pen::Brush;
                d.lot.accept(&draft.cards);
                d.planner.cancel();
                d.refresh();
                cx.notify()
            }
        };
        if art.base.is_none()
            && !art.pixels.iter().any(|&c| c != 0)
            && !art.style.meta["lot"]["slots"]
                .as_array()
                .is_some_and(|v| v.iter().any(|s| s == true))
        {
            commit(self, w, cx);
            return;
        }
        let l = self.language;
        let ask = w.prompt(
            PromptLevel::Warning,
            l.t(
                "应用新布局将替换当前地面和绘制材质。可撤销恢复，继续吗？",
                "Replace the current ground and materials? You can undo this change.",
            ),
            None,
            &[l.t("取消", "Cancel"), l.t("应用", "Apply")],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(1) = ask.await {
                let _ = this.update_in(cx, commit);
            }
        })
        .detach()
    }
    fn raster_resize_lot(&mut self, pad: bool, w: &mut Window, cx: &mut Context<Self>) {
        let l = self.language;
        let d = &self.shell.tools.raster.desk;
        let size = if pad {
            let Some(margin) = val(&d.planner.margin, cx)
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=100).contains(n))
            else {
                self.failed = Some(
                    l.t(
                        "扩展边距须为 1 至 100 米。",
                        "Choose a margin from 1 to 100 m.",
                    )
                    .into(),
                );
                cx.notify();
                return;
            };
            let Some(art) = &d.art else { return };
            meters(art).map(|v| v + 2. * margin as f64)
        } else {
            std::array::from_fn(|i| {
                val(&d.planner.dimensions[i], cx)
                    .trim()
                    .parse::<f64>()
                    .unwrap_or(0.)
            })
        };
        if size.iter().any(|n| !n.is_finite() || *n <= 0.) {
            self.failed = Some(
                l.t(
                    "请输入有效的地块宽度和进深。",
                    "Enter a valid lot width and depth.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        if let Some(art) = &d.art {
            if art.style.meta["lot"]["target"].is_object() {
                return;
            }
            let key = d.counter;
            let ask = w.prompt(
                PromptLevel::Warning,
                l.t(
                    "调整地块尺寸将重建画布并清除撤销记录。继续吗？",
                    "Resizing rebuilds the lot canvas and clears its history. Continue?",
                ),
                None,
                &[l.t("取消", "Cancel"), l.t("继续", "Continue")],
                cx,
            );
            cx.spawn_in(w, async move |this, cx| {
                if let Ok(1) = ask.await {
                    let _ = this.update_in(cx, |s, w, cx| {
                        let d = &s.shell.tools.raster.desk;
                        if d.counter == key
                            && let Some(art) = &d.art
                        {
                            let current = d.planner.settings(cx);
                            let resized = resize(art, size, pad);
                            s.raster_install(0, Some(resized), w, cx);
                            if pad {
                                s.shell.tools.raster.desk.planner.restore(current, w, cx);
                                s.raster_plan(cx)
                            }
                        }
                    });
                }
            })
            .detach();
        } else {
            let (dims, mpp) = size_for_lot(size, 0.75);
            let mut art = Art::new(0, dims, vec![0; (dims[0] * dims[1] * 4) as usize]);
            art.style.meta = json!({"lot":{"size":size},"sampling":{"metersPerPixel":mpp}});
            self.raster_install(0, Some(art), w, cx);
        }
    }
    pub(super) fn raster_meters(&self, p: Palette, cx: &Context<Self>) -> Div {
        let d = &self.shell.tools.raster.desk;
        let l = self.language;
        let mut form = stack()
            .gap_2()
            .flex_none()
            .child(heading(l.t("地块尺寸（米）", "Lot size (m)")));
        if let Some(art) = &d.art
            && art.style.meta["lot"]["target"].is_object()
        {
            let [a, b] = meters(art);
            return form.child(muted(p, format!("{a} × {b} m")));
        }
        form = form.child(
            row()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(Input::new(&d.planner.dimensions[0]).small()),
                )
                .child("×")
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(Input::new(&d.planner.dimensions[1]).small()),
                ),
        );
        form.child(ctl(
            "raster-resize-lot",
            if d.art.is_some() {
                l.t("应用尺寸", "Resize lot")
            } else {
                l.t("创建地块", "Create lot")
            },
            false,
            cx,
            |s, w, cx| s.raster_resize_lot(false, w, cx),
        ))
    }
    pub(super) fn raster_plan_tabs(&self, cx: &Context<Self>) -> Div {
        let l = self.language;
        let enabled = self.shell.tools.raster.desk.planner.enabled;
        row()
            .child(
                ctl(
                    "raster-manual",
                    l.t("手动绘制", "Manual"),
                    !enabled,
                    cx,
                    |s, _, cx| {
                        s.shell.tools.raster.desk.planner.cancel();
                        cx.notify()
                    },
                )
                .debug_selector(|| "raster-manual".into()),
            )
            .child(
                ctl(
                    "raster-auto",
                    l.t("自动铺地", "Auto layout"),
                    enabled,
                    cx,
                    |s, _, cx| s.raster_plan(cx),
                )
                .debug_selector(|| "raster-auto".into()),
            )
    }
    pub(super) fn raster_planner(&self, p: Palette, cx: &Context<Self>) -> Div {
        let d = &self.shell.tools.raster.desk;
        let l = self.language;
        let ui = &d.planner;
        let facing = if d.projection.available() {
            self.shell
                .flow
                .behavior
                .as_ref()
                .map_or(0, |b| b.lot_facing())
        } else {
            0
        };
        let edge = ["+Y", "−X", "−Y", "+X"][facing];
        let mut panel = stack()
            .gap_3()
            .flex_none()
            .child(heading(l.t("快速布局", "Quick layout")))
            .child(muted(
                p,
                if self.project_drawing_open() {
                    l.t(
                        "临街边为 {edge}。占比按整块地计算。可直接保存当前布局，或应用后继续手绘。",
                        "Street edge {edge}. Shares use the full lot. Save this layout directly or apply it to keep painting.",
                    )
                } else {
                    l.t(
                        "临街边为 {edge}。面积占比按整块地计算。应用后可手绘或撤销。",
                        "Street edge {edge}. Shares use the full lot area. Apply to paint or undo.",
                    )
                }
                .replace("{edge}", edge),
            ));
        for (i, slider) in ui.density.iter().enumerate() {
            let v = slider.read(cx).value().start();
            let title = if i == 0 {
                l.t("绿地", "Green space")
            } else {
                l.t("停车场", "Parking")
            };
            panel = panel
                .child(format!("{title} · {v:.0}%"))
                .child(Slider::new(slider))
        }
        let editable = d
            .art
            .as_ref()
            .is_some_and(|a| !a.style.meta["lot"]["target"].is_object());
        if editable {
            panel = panel.child(ui.details.editor(p, cx));
            if ui.details.value.is_none() {
                return panel;
            }
        }
        if editable && ui.density[1].read(cx).value().start() > 0. {
            use plan::Driveway::*;
            let mut options = row().gap_1().flex_wrap();
            for (i, (choice, caption)) in [
                (Auto, l.t("自动", "Auto")),
                (Left, l.t("靠左", "Left")),
                (Center, l.t("居中", "Center")),
                (Right, l.t("靠右", "Right")),
            ]
            .into_iter()
            .enumerate()
            {
                options = options.child(
                    ctl(
                        ("lot-driveway", i),
                        caption,
                        ui.details.driveway == choice,
                        cx,
                        move |s, _, cx| {
                            s.shell.tools.raster.desk.planner.details.driveway = choice;
                            s.raster_plan(cx)
                        },
                    )
                    .debug_selector(move || format!("lot-driveway-{i}")),
                );
            }
            panel = panel
                .child(l.t(
                    "引道偏好（面向街道）",
                    "Driveway preference (facing the street)",
                ))
                .child(options);
        }
        let draft = match ui.current() {
            Ok(None) => return panel.child(muted(p, l.t("正在计算布局…", "Planning the lot…"))),
            Err((zh, en)) => return panel.child(muted(p, l.t(zh, en))),
            Ok(Some(draft)) => draft,
        };
        let plan = &draft.plan;
        let stats = if l.0 {
            format!(
                "Green {}% · Parking {}% · Access {}% · {} stalls",
                plan.green, plan.parking, plan.drive, plan.stalls
            )
        } else {
            format!(
                "实际绿地 {}% · 停车场 {}% · 接入道路 {}% · {} 个车位",
                plan.green, plan.parking, plan.drive, plan.stalls
            )
        };
        panel = panel.child(muted(p, stats));
        if plan.stalls == 0 && ui.density[1].read(cx).value().start() > 0. {
            panel = panel.child(muted(
                p,
                l.t(
                    "当前空间或占比不足以布置可接入的车位。",
                    "No accessible stalls fit within the requested parking area.",
                ),
            ))
        }
        panel = panel.child(
            row()
                .child(
                    ctl(
                        "raster-variant-next",
                        l.t("换个方案", "Next layout"),
                        false,
                        cx,
                        |s, w, cx| {
                            let seed = s
                                .shell
                                .tools
                                .raster
                                .desk
                                .planner
                                .details
                                .value
                                .unwrap_or_default();
                            s.lot_seed(seed.wrapping_add(1), w, cx)
                        },
                    )
                    .debug_selector(|| "raster-variant-next".into()),
                )
                .child(
                    ctl(
                        "raster-apply-plan",
                        l.t("应用并手绘", "Apply and paint"),
                        true,
                        cx,
                        Studio::raster_use_plan,
                    )
                    .debug_selector(|| "raster-apply-plan".into()),
                ),
        );
        if d.art
            .as_ref()
            .is_some_and(|a| !a.style.meta["lot"]["target"].is_object())
        {
            panel = panel
                .child(muted(p, l.t("向四周扩展（米）", "Margin on each side (m)")))
                .child(Input::new(&ui.margin).small())
                .child(ctl(
                    "raster-expand",
                    l.t("扩展地块", "Extend lot"),
                    false,
                    cx,
                    |s, w, cx| s.raster_resize_lot(true, w, cx),
                ));
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::{Art, Locale, PlanInput, Settings, apply, files, plan, preview, resize};

    #[test]
    fn draft_matches_applied_and_reopened_lot_without_changing_the_original() {
        let mut art = Art::new(0, [256, 320], vec![0; 256 * 320 * 4]);
        let input = PlanInput {
            size: art.size,
            meters: [64., 80.],
            green: 26,
            parking: 18,
            seed: 1,
            base: 8,
            locked: None,
        };
        art.style.meta = serde_json::json!({"lot":{"size":input.meters,"baseTile":8},"sampling":{"metersPerPixel":0.25}});
        let original = files::schema(&art, true);
        let draft = preview(
            input,
            true,
            0,
            None,
            art.style.clone(),
            plan::Tuning {
                driveway: plan::Driveway::Right,
                court: Some(1),
                paving: Some(2),
                court_percent: 75,
                spacing_percent: 145,
                clearance: 4,
            },
        )
        .unwrap();
        let direct = draft.schema(&art, true);
        assert_eq!(files::schema(&art, true), original);
        assert!(!art.history(false));
        apply(&mut art, &draft.plan, draft.settings);
        assert!(art.export() == *draft.cards.layers.pixels);
        let saved = files::schema(&art, true);
        assert!(direct == saved);
        let reopened = files::unpack(saved.clone(), Locale(false)).unwrap();
        assert!(reopened.export() == art.export());
        assert_eq!(Settings::read(&reopened.style.meta["lot"]), draft.settings);
        let layout = &reopened.style.meta["lot"]["autoLayout"];
        assert_eq!(layout["parkingGrid"], serde_json::json!([64, 80]));
        assert_eq!(
            layout["parkingRows"],
            serde_json::json!(draft.plan.parking_rows)
        );
        for field in [
            "colors",
            "slots",
            "borderWidths",
            "colorHeights",
            "outlineSlots",
        ] {
            assert_eq!(
                reopened.style.meta["lot"][field],
                art.style.meta["lot"][field]
            );
        }
        art.undo(false);
        assert_eq!(files::schema(&art, true), original);
        art.undo(true);
        assert_eq!(files::schema(&art, true), saved);
    }
    #[test]
    fn raster_quick_lot_application_is_one_revision() {
        let mut art = Art::new(0, [64, 64], vec![0; 64 * 64 * 4]);
        let prev = art.style.colors;
        let plan = plan::quick(
            PlanInput {
                size: art.size,
                meters: [48., 48.],
                green: 26,
                parking: 18,
                seed: 0,
                locked: None,
                base: 8,
            },
            0,
            None,
        )
        .unwrap();
        apply(&mut art, &plan, Settings::read(&serde_json::Value::Null));
        assert!(art.pixels == *plan.pixels);
        assert_ne!(art.style.colors, prev);
        art.undo(false);
        assert!(art.pixels.iter().all(|&n| n == 0));
        assert_eq!(art.style.colors, prev);
        art.undo(true);
        assert!(art.pixels == *plan.pixels);
    }
    #[test]
    fn raster_expand_preserves_center_and_world_scale() {
        let art = Art::new(0, [64, 64], [255, 0, 0, 0].repeat(4096));
        let next = resize(&art, [64., 64.], true);
        assert_eq!(next.size, [1024, 1024]);
        assert_eq!(next.pixels[0], 0);
        assert_eq!(next.pixels[(512 * 1024 + 512) * 4], 255);
    }
}
