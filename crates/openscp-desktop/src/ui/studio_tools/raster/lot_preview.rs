//! RasterPreviewPanel.vue and RasterLotPreview.vue. Layers track the editor.
//! Automatic layouts share one RGBA draft. Manual refresh stays independent.
//! Both use the same Floor and offscreen GPU camera as the building workbench.
use super::*;
use crate::document::{Content, Document};
use crate::lot_preview::Atlas;
use crate::scene_floor::{Floor, placement};
use crate::ui::shell::packages::studio_scene::{Source as Model, Stage, View};
use serde_json::Value;

#[derive(Clone)]
pub(in crate::ui::shell) struct Snapshot {
    size: [u32; 2],
    pub(super) pixels: Arc<Vec<u8>>,
    lot: Value,
    atlas: Option<Arc<Atlas>>,
    pub(in crate::ui::shell) refined: bool,
}
impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}
impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RasterLot")
            .field("size", &self.size)
            .field("refined", &self.refined)
            .finish()
    }
}
impl Snapshot {
    fn new(art: &Art, sheet: Option<&ground::Sheet>, refined: bool) -> Self {
        let mut snapshot = Self::from_pixels(art.size, &art.style, art.export().into());
        snapshot.atlas = sheet.and_then(|s| s.atlas.clone());
        snapshot.refined = refined;
        snapshot
    }
    fn from_pixels(size: [u32; 2], style: &paint::Style, pixels: Arc<Vec<u8>>) -> Self {
        let mut lot = style.meta["lot"].clone();
        if !lot.is_object() {
            lot = json!({});
        }
        let mpp = style.meta["sampling"]["metersPerPixel"]
            .as_f64()
            .filter(|m| *m > 0.)
            .unwrap_or(0.75);
        if !lot["size"].is_array() {
            lot["size"] = json!(size.map(|v| v as f64 * mpp))
        }
        if !lot["tilePeriod"].is_array() {
            lot["tilePeriod"] = json!([8., 8.]);
        }
        if lot["baseTile"].is_null() {
            lot["baseTile"] = json!(8);
        }
        let colors = std::array::from_fn::<_, 4, _>(|i| {
            let [_, r, g, b] = style.colors[i].to_be_bytes();
            [
                r,
                g,
                b,
                lot["colors"][i][3].as_u64().unwrap_or(0).min(15) as u8,
            ]
        });
        lot["colors"] = json!(colors);
        lot["slots"] = json!([true, true, true, true]);
        Self {
            size,
            pixels,
            lot,
            atlas: None,
            refined: false,
        }
    }
    pub(in crate::ui::shell) fn document(&self) -> anyhow::Result<Document> {
        let lot = &self.lot;
        let mut doc = Document::scene(
            "Lot".into(),
            json!({"$schema":"openscp.lot-asset/1","lot":lot,"units":[]}),
        )?;
        let axes = placement(lot, None).ok_or_else(|| anyhow::anyhow!("lot.size"))?;
        let palette = std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                if j == 3 {
                    1.
                } else {
                    lot["colors"][i][j].as_f64().unwrap_or(128.) as f32 / 255.
                }
            })
        });
        let mask = if self.refined {
            openscp_project::lot::edges(&self.pixels, self.size[0] as usize, lot)
        } else {
            (*self.pixels).clone()
        };
        let mut surface = Floor {
            axes,
            palette,
            material: [0.; 36],
            preview_margin: [0.; 4],
            mask,
        };
        if self.refined {
            doc.lot_atlas = self.atlas.clone();
        }
        surface.configure(lot, self.size, doc.lot_atlas.as_deref());
        if let Content::Scene { floor, .. } = &mut doc.content {
            *floor = Some(Box::new(surface));
        }
        doc.size = self.size;
        Ok(doc)
    }
    fn diagnostic(&self, alpha: bool, north_up: bool) -> Bitmap {
        let [w, h] = self.size.map(|v| v as usize);
        let step = w.max(h).div_ceil(640).max(1);
        board::bitmap(
            w.div_ceil(step),
            h.div_ceil(step),
            |x, y| {
                let row = if north_up { h - 1 - y * step } else { y * step };
                let i = (row * w + x * step) * 4;
                if alpha {
                    let c = self.pixels[i + 3];
                    [c, c, c, 255]
                } else {
                    [self.pixels[i + 2], self.pixels[i + 1], self.pixels[i], 255]
                }
            },
            1,
        )
    }
}
pub(super) struct Cards {
    pub(super) layers: Arc<Snapshot>,
    game: Arc<Snapshot>,
    images: [Bitmap; 2],
}
impl Cards {
    pub(super) fn new(
        size: [u32; 2],
        style: &paint::Style,
        mut pixels: Arc<Vec<u8>>,
        north_up: bool,
    ) -> Self {
        // Apply replaces the entire mask, including every imported base pixel.
        // Only a hidden layer changes the bytes that Art::export would return.
        for (i, layer) in style.layers.iter().enumerate() {
            if !layer.visible {
                for p in Arc::make_mut(&mut pixels).iter_mut().skip(i).step_by(4) {
                    *p = 0;
                }
            }
        }
        let layers = Arc::new(Snapshot::from_pixels(size, style, pixels));
        let images = [false, true].map(|alpha| layers.diagnostic(alpha, north_up));
        let game = Arc::new(Snapshot {
            refined: true,
            ..(*layers).clone()
        });
        Self {
            layers,
            game,
            images,
        }
    }
    pub(super) fn diagnostics(&self) -> [Bitmap; 2] {
        self.images.clone()
    }
    pub(super) fn bind(&mut self, sheet: Option<&ground::Sheet>) {
        Arc::make_mut(&mut self.game).atlas = sheet.and_then(|s| s.atlas.clone());
    }
}

#[derive(Default)]
pub(super) struct Panel {
    live: RefCell<Option<(u64, bool, Arc<Snapshot>, [Bitmap; 2])>>,
    frozen: Option<Arc<Snapshot>>,
    stages: [Stage; 2],
    views: [View; 2],
    pub(super) moving: Option<(Point<Pixels>, bool)>,
    pub(super) expanded: Option<usize>,
}
impl Panel {
    pub(super) fn bind(&mut self, sheet: Option<&ground::Sheet>) {
        if let Some(frozen) = self.frozen.as_mut() {
            Arc::make_mut(frozen).atlas = sheet.and_then(|v| v.atlas.clone());
        }
    }
    pub(super) fn accept(&mut self, cards: &Cards) {
        self.frozen = Some(cards.game.clone());
    }
    pub(super) fn history(&mut self, art: &Art, sheet: Option<&ground::Sheet>) {
        if self.frozen.is_some() {
            self.freeze(art, sheet);
        }
    }
    fn freeze(&mut self, art: &Art, sheet: Option<&ground::Sheet>) {
        self.frozen = Some(Arc::new(Snapshot::new(art, sheet, true)));
    }
}
fn title(l: Locale, id: usize) -> &'static str {
    match id {
        0 => l.t(
            "Lot 材质层编码（诊断）",
            "Lot material-layer encoding (diagnostic)",
        ),
        3 => l.t("A 通道数据（灰度）", "A channel data (grayscale)"),
        1 => l.t("Lot 分层示意", "Lot layer illustration"),
        _ => l.t("Lot 游戏材质预览", "Lot game material preview"),
    }
}
impl Studio {
    fn lot_open_card(&mut self, id: usize, refresh: bool, cx: &mut Context<Self>) {
        let d = &mut self.shell.tools.raster.desk;
        let Some(art) = d.art.as_ref() else { return };
        if id == 2 && !d.planner.enabled && (refresh || d.lot.frozen.is_none()) {
            d.lot.freeze(art, d.sheet.as_ref());
        }
        if !refresh {
            d.lot.expanded = if d.lot.expanded.is_some() {
                None
            } else {
                Some(id)
            }
        }
        d.lot.moving = None;
        cx.notify()
    }
    fn lot_image(&self, id: usize, p: Palette, cx: &Context<Self>) -> Div {
        let d = &self.shell.tools.raster.desk;
        let Some(art) = d.art.as_ref() else {
            return div();
        };
        let panel = &d.lot;
        let l = p.language;
        let mut container = stack()
            .relative()
            .overflow_hidden()
            .flex_1()
            .min_h_0()
            .bg(rgb(p.bg));
        let draft = d.planner.cards();
        let snapshot = if id == 2 {
            let Some(s) = draft.map(|cards| &cards.game).or(panel.frozen.as_ref()) else {
                return container.justify_center().p_2().child(muted(p,l.t("刷新或展开可生成游戏材质预览。绘制后请刷新查看改动。","Refresh or expand to generate the game material preview. Refresh after editing to see your changes.")));
            };
            if s.atlas.is_none() {
                container = container.child(muted(
                    p,
                    l.t(
                        "未找到游戏地表图集，使用纯色材质。",
                        "Game atlas unavailable. Showing plain material colors.",
                    ),
                ))
            }
            s.clone()
        } else if let Some(cards) = draft {
            if id == 0 || id == 3 {
                return container.child(
                    img(cards.images[usize::from(id == 3)].clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                );
            }
            cards.layers.clone()
        } else {
            let mut cache = panel.live.borrow_mut();
            if !cache
                .as_ref()
                .is_some_and(|(v, b, ..)| *v == art.revision && *b == art.base_visible)
            {
                let s = Arc::new(Snapshot::new(art, None, false));
                let image =
                    [false, true].map(|alpha| s.diagnostic(alpha, d.tiles.borrow().north_up));
                *cache = Some((art.revision, art.base_visible, s, image));
            }
            let (_, _, s, image) = cache.as_ref().unwrap();
            if id == 0 || id == 3 {
                return container.child(
                    img(image[usize::from(id == 3)].clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                );
            }
            s.clone()
        };
        let n = id - 1;
        let stage = panel.stages[n].show(Model::Lot(snapshot), panel.views[n], p, cx);
        let mut area = div()
            .id(("lot-camera", id))
            .debug_selector(move || format!("lot-camera-{id}"))
            .relative()
            .overflow_hidden()
            .flex()
            .flex_1()
            .min_h_0()
            .child(stage);
        for (btn, pan) in [(MouseButton::Left, false), (MouseButton::Right, true)] {
            area = area
                .on_mouse_down(
                    btn,
                    cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let lot = &mut s.shell.tools.raster.desk.lot;
                        lot.moving = Some((e.position, pan || e.modifiers.shift));
                    }),
                )
                .on_mouse_up(
                    btn,
                    cx.listener(|s, _, _, _| s.shell.tools.raster.desk.lot.moving = None),
                );
        }
        container.child(
            area.on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                let lot = &mut s.shell.tools.raster.desk.lot;
                if let Some((last, pan)) = lot.moving
                    && e.pressed_button.is_some()
                {
                    let view = &mut lot.views[n];
                    let delta = e.position - last;
                    let (x, y) = (f32::from(delta.x), f32::from(delta.y));
                    if pan {
                        view.pan += glam::Vec2::new(x, -y) * 0.003
                    } else {
                        view.yaw += x * 0.01;
                        view.pitch = (view.pitch - y * 0.01).clamp(-1.55, 1.55);
                    }
                    lot.moving = Some((e.position, pan));
                    cx.notify();
                }
            }))
            .on_scroll_wheel(cx.listener(move |s, e: &ScrollWheelEvent, _, cx| {
                cx.stop_propagation();
                let v = &mut s.shell.tools.raster.desk.lot.views[n];
                v.zoom =
                    (v.zoom + f32::from(e.delta.pixel_delta(px(28.)).y) * 0.004).clamp(-2.3, 2.3);
                cx.notify();
            })),
        )
    }
    fn lot_card(&self, id: usize, expanded: bool, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        let mut bar = row()
            .flex_none()
            .gap_1()
            .child(muted(p, title(l, id)).min_w_0().flex_1());
        let action = |key: &'static str, icon: &'static str, tip: &'static str| {
            row()
                .id((key, id))
                .size(px(if expanded { 30. } else { 24. }))
                .flex_none()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer().map(crate::ui::pressable)
                .hover(move |d| d.bg(rgb(p.hover)))
                .tooltip(move |w, cx| gpui_component::tooltip::Tooltip::new(tip).rounded(crate::ui::control_radius()).build(w, cx))
                .child(board::glyph(icon).size(px(if expanded { 18. } else { 14. })))
        };
        if id == 2 && !self.shell.tools.raster.desk.planner.enabled {
            bar = bar.child(
                action(
                    "lot-refresh",
                    "RefreshCw",
                    l.t("刷新游戏材质预览", "Refresh game material preview"),
                )
                .debug_selector(|| "lot-game-refresh".into())
                .on_click(cx.listener(|s, _, _, cx| s.lot_open_card(2, true, cx))),
            );
        }
        let (icon, tip) = if expanded {
            ("X", l.t("关闭", "Close"))
        } else {
            ("Maximize2", l.t("展开", "Expand"))
        };
        bar = bar.child(
            action("lot-card-open", icon, tip)
                .debug_selector(move || format!("lot-card-open-{id}"))
                .on_click(cx.listener(move |s, _, _, cx| s.lot_open_card(id, false, cx))),
        );
        stack()
            .gap_1()
            .p_1()
            .rounded(px(4.))
            .border_1()
            .border_color(rgb(p.line))
            .map(|d| {
                if expanded {
                    d.flex_1().min_h_0()
                } else {
                    d.flex_none().h(px(213.))
                }
            })
            .child(bar)
            .child(self.lot_image(id, p, cx))
    }
    pub(super) fn lot_cards(&self, p: Palette, cx: &Context<Self>) -> Div {
        stack().gap_2().flex_none().children(
            [0, 3, 1, 2]
                .into_iter()
                .map(|id| self.lot_card(id, false, p, cx)),
        )
    }
    pub(super) fn expanded_lot(&self, id: usize, p: Palette, cx: &Context<Self>) -> Div {
        stack().flex_1().child(self.lot_card(id, true, p, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Art, Content, Panel, Snapshot, json};
    #[test]
    fn studio_lot_preview_copies_rgba_and_retains_height_and_size() {
        let mut art = Art::new(0, [4, 2], [255, 0, 0, 0].repeat(8));
        art.style.colors = [0x8090a0, 0x102030, 0xffffff, 0];
        art.style.meta = json!({"sampling":{"metersPerPixel":0.5},"lot":{"borderWidths":[0.01,0.,0.,0.],"colorHeights":[0.3,0.,0.,0.],"colors":[[0,0,0,9]],"tilePeriod":[4.,7.]}});
        let mut p = Panel::default();
        p.freeze(&art, None);
        art.pixels.fill(0);
        let current = Snapshot::new(&art, None, false);
        let frozen = p.frozen.as_ref().unwrap();
        assert_eq!(*frozen.pixels, [255, 0, 0, 0].repeat(8));
        assert_ne!(frozen.pixels, current.pixels);
        assert_eq!(
            &frozen.diagnostic(false, true).as_bytes(0).unwrap()[..4],
            &[0, 0, 255, 255]
        );
        assert_eq!(
            &frozen.diagnostic(true, true).as_bytes(0).unwrap()[..4],
            &[0, 0, 0, 255]
        );
        let doc = frozen.document().unwrap();
        let Content::Scene {
            floor: Some(floor), ..
        } = doc.content
        else {
            panic!("missing floor")
        };
        assert_eq!(floor.axes[0][0], 2.);
        assert_eq!(floor.axes[1][1], 1.);
        assert_eq!(frozen.lot["colors"][0][3], 9);
        assert_eq!(floor.palette[0][1], 144. / 255.);
        assert_eq!(floor.material[0], 0.5);
        p.freeze(&art, None);
        assert_eq!(p.frozen.as_ref().unwrap().pixels, current.pixels);
    }
    #[cfg(all(feature = "overview-tests", feature = "shell-smoke", debug_assertions))]
    #[test]
    #[ignore = "requires OPENSCP_DESKTOP_GRAPHICS and a DX12 device"]
    fn studio_lot_preview_gpu_refresh_orbit_and_close() {
        use super::{
            Arc, Locale, Page, Palette, Services, Studio, apply_controls, ground, scope, service,
        };
        use gpui::{AppContext, TestAppContext, px};
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp/studio-recheck-20261231/common")
            .join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir_all(root.join("managed")).unwrap();
        let root = root.canonicalize().unwrap();
        let store = sc_store::Store::open(root.join("openscp.db")).unwrap();
        store
            .set_workspace_config(&root.join("managed").to_string_lossy())
            .unwrap();
        drop(store);
        let a = Arc::new(
            Services::open(service::Paths {
                local: root.clone(),
                roaming: root.clone(),
                resources: root,
            })
            .unwrap(),
        );
        let game = std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
        let sheet = scope::acquire(
            &a,
            game.parent().unwrap().display().to_string(),
            false,
            |_| Ok(ground::Sheet::load(&a)),
        )
        .unwrap()
        .unwrap();
        let atlas = sheet.atlas.as_ref().unwrap();
        eprintln!(
            "Lot surface {:?} normal {}",
            atlas.surface_size, atlas.normal_width
        );
        assert!(atlas.normal_width > 0);
        let mut app = TestAppContext::single();
        app.update(|cx| {
            gpui_component::init(cx);
            apply_controls(Palette::new(Locale(false), true), cx)
        });
        let mut view = None;
        let (_, cx) = app.add_window_view(|w, cx| {
            let owner = cx.new(|cx| {
                let mut s = Studio::new(w, cx);
                s.smoke = true;
                s.shell.compact = true;
                s.shell.services = Some(a.clone());
                s.shell.page = Page::Raster;
                s
            });
            view = Some(owner.clone());
            gpui_component::Root::new(owner, w, cx)
        });
        let view = view.unwrap();
        cx.simulate_resize(gpui::size(px(1360.), px(1100.)));
        cx.update(|w,cx|view.update(cx,|s,cx|{
            let mut art=Art::new(0,[64,64],[255,0,0,0].repeat(4096));
            art.style.colors=[0x808080,0x908060,0xffffff,0];
            for x in 0..32{for y in 0..64{let i=4*(x+64*y);art.pixels[i..i+4].copy_from_slice(&[0,255,0,0]);}}
            art.style.meta=json!({"lot":{"size":[48.,36.],"tilePeriod":[8.,8.],"colors":[[128,128,128,0],[144,128,96,5]],"colorHeights":[0.4,0.,0.,0.]}});
            s.raster_install(0,Some(art),w,cx);
            s.shell.tools.raster.desk.sheet=Some(sheet);
            s.lot_open_card(2,false,cx);
            s.focus.focus(w);
        }));
        cx.run_until_parked();
        let frame = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, cx| view.read(cx).shell.tools.raster.desk.lot.stages[1].lot_test_pixels())
        };
        let first = frame(cx);
        assert!(first.chunks_exact(4).filter(|p| *p != &first[..4]).count() > 2000);
        let area = cx.debug_bounds("lot-camera-2").expect("expanded preview");
        cx.simulate_mouse_down(area.center(), gpui::MouseButton::Left, Default::default());
        cx.simulate_mouse_move(
            area.center() + gpui::point(px(72.), px(25.)),
            Some(gpui::MouseButton::Left),
            Default::default(),
        );
        cx.simulate_mouse_up(area.center(), gpui::MouseButton::Left, Default::default());
        cx.run_until_parked();
        let second = frame(cx);
        let changed = first
            .chunks_exact(4)
            .zip(second.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        eprintln!("Lot orbit changed {changed} pixels");
        assert!(changed > 2000);
        let refresh = cx.debug_bounds("lot-game-refresh").unwrap();
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                let d = &mut s.shell.tools.raster.desk;
                d.change_style(|style| style.colors[0] = 0xff3010);
                cx.notify()
            })
        });
        cx.run_until_parked();
        assert_eq!(frame(cx) == second, true);
        cx.simulate_click(refresh.center(), Default::default());
        cx.run_until_parked();
        let third = frame(cx);
        let changed = third
            .chunks_exact(4)
            .zip(second.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        eprintln!("Lot refreshed {changed} pixels");
        assert!(changed > 2000);
        let close = cx.debug_bounds("lot-card-open-2").unwrap();
        cx.simulate_click(close.center(), Default::default());
        cx.run_until_parked();
        cx.update(|_, cx| assert!(view.read(cx).shell.tools.raster.desk.lot.expanded.is_none()));

        // An automatic draft must win over the old manually frozen GPU view.
        let click = |cx: &mut gpui::VisualTestContext, id: &'static str| {
            let bounds = cx.debug_bounds(id).expect(id);
            cx.simulate_click(bounds.center(), Default::default());
            cx.run_until_parked();
        };
        cx.simulate_resize(gpui::size(px(1360.), px(1550.)));
        cx.run_until_parked();
        let before = frame(cx);
        click(cx, "raster-auto");
        let pending = cx.update(|_, cx| {
            let d = &view.read(cx).shell.tools.raster.desk;
            let cards = d.planner.cards().unwrap();
            assert!(Arc::ptr_eq(&cards.game.pixels, &cards.layers.pixels));
            assert!(cards.game.atlas.is_some());
            assert_ne!(*cards.layers.pixels, d.art.as_ref().unwrap().pixels);
            assert!(cards.images.iter().all(|img| {
                img.as_bytes(0)
                    .unwrap()
                    .chunks_exact(4)
                    .any(|p| p[..3] != [0, 0, 0])
            }));
            cards.layers.pixels.clone()
        });
        let draft = frame(cx);
        assert!(draft != before);
        click(cx, "lot-card-open-2");
        cx.update(|_, cx| assert!(view.read(cx).shell.tools.raster.desk.lot.expanded == Some(2)));
        click(cx, "lot-card-open-2");
        assert!(frame(cx) == draft);
        click(cx, "raster-variant-next");
        cx.update(|_, cx| {
            let d = &view.read(cx).shell.tools.raster.desk;
            assert_ne!(d.planner.cards().unwrap().layers.pixels, pending);
            assert_eq!(
                d.art.as_ref().unwrap().export(),
                *d.lot.frozen.as_ref().unwrap().pixels
            );
        });
        assert!(frame(cx) != draft);
        let variant = frame(cx);
        click(cx, "lot-prev");
        assert!(frame(cx) == draft);
        click(cx, "lot-next");
        assert!(frame(cx) == variant);
        click(cx, "lot-seed");
        cx.simulate_keystrokes("ctrl-a");
        cx.simulate_input("4294967295");
        cx.run_until_parked();
        click(cx, "lot-next");
        assert!(frame(cx) == draft);
        click(cx, "lot-details");
        click(cx, "lot-detail-1-2");
        assert!(frame(cx) != draft);
        click(cx, "lot-detail-1-0");
        assert!(frame(cx) == draft);
        click(cx, "lot-details");
        click(cx, "lot-next");
        click(cx, "slider-hit");
        assert!(frame(cx) != variant);
        let cn = cx.debug_bounds("lot-driveway-3").unwrap();
        cx.update(|_, cx| view.update(cx, |s, cx| s.change_language(cx)));
        cx.run_until_parked();
        let en = cx.debug_bounds("lot-driveway-3").unwrap();
        assert_ne!(cn.size.width, en.size.width);
        click(cx, "lot-driveway-3");
        cx.update(|_, cx| view.update(cx, |s, cx| s.change_language(cx)));
        cx.run_until_parked();
        click(cx, "raster-manual");
        assert!(frame(cx) == before);
    }
}
