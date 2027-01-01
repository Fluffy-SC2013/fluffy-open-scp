//! AssetLotLibrary.vue / AssetAuthoredLotSection.vue / LotDrawingShelf.vue.
//! Preview colors are never used as the saved mask. A shelf item is always
//! copied to the drawing sheet and cannot overwrite its source.
use super::*;
use crate::ui::shell::studio_tools::raster::project::{self as drawing, Target};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::ImageEncoder;
use openscp_project::lot::{Ground, drawings};
use std::path::Path;
use std::sync::Mutex;

struct Card {
    id: String,
    name: String,
    size: [f64; 2],
    image: Arc<gpui::Image>,
}
impl Card {
    fn read(id: String, meta: &Value, bytes: Vec<u8>) -> Option<Self> {
        Some(Self {
            id,
            name: meta["name"].as_str()?.to_owned(),
            size: serde_json::from_value(meta["size"].clone()).ok()?,
            image: variant::image(bytes)?,
        })
    }
}
#[derive(Default)]
pub(in super::super) struct Shelf {
    current: Option<Card>,
    cards: Vec<Card>,
    error: Option<String>,
    name: Option<Entity<InputState>>,
}
fn thumbnail(meta: &Value, mask: &[u8]) -> Result<Vec<u8>, String> {
    let dim = |k: &str| {
        meta[k]
            .as_u64()
            .filter(|v| (1..=4096).contains(v))
            .map(|v| v as usize)
            .ok_or("lot.invalid")
    };
    let (w, h) = (dim("width")?, dim("height")?);
    if mask.len() != w * h * 4 {
        return Err("lot.mask".into());
    }
    let colors: [[u8; 4]; 4] =
        serde_json::from_value(meta["colors"].clone()).map_err(|_| "lot.invalid")?;
    let [tw, th] = [w, h].map(|x| (192. * x as f64 / w.max(h) as f64).round().max(1.) as usize);
    let mut out = vec![0; tw * th * 4];
    for (i, px) in out.chunks_exact_mut(4).enumerate() {
        let x = ((i % tw) * 2 + 1) * w / (tw * 2);
        let y = h - 1 - ((i / tw) * 2 + 1) * h / (th * 2);
        px.copy_from_slice(&[91, 125, 66, 255]);
        for c in 0..4 {
            if mask[(y * w + x) * 4 + c] >= 128 {
                px[..3].copy_from_slice(&colors[c][..3]);
            }
        }
    }
    let mut png = vec![];
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&out, tw as u32, th as u32, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(png)
}
fn size(doc: &Value) -> [f64; 2] {
    serde_json::from_value(doc["lotSize"].clone()).unwrap_or([32.; 2])
}
impl Shelf {
    pub(in super::super) fn read(base: &BehaviorSource) -> Self {
        let mut shelf = Self::default();
        if let Some(root) = base.path.parent() {
            if root.join("assets/lot/authored/ground.json").is_file() {
                match Ground::open(root, size(&base.authored)) {
                    Ok((g, _, mask)) => {
                        shelf.current = thumbnail(&g.meta, &mask)
                            .ok()
                            .and_then(|png| Card::read(String::new(), &g.meta, png))
                    }
                    Err(e) => shelf.error = Some(e),
                }
            }
            match drawings::list(root) {
                Ok(rows) => {
                    shelf.cards = rows
                        .into_iter()
                        .filter_map(|(id, meta)| {
                            let data = meta["thumb"]
                                .as_str()?
                                .strip_prefix("data:image/png;base64,")?;
                            Card::read(id, &meta, STANDARD.decode(data).ok()?)
                        })
                        .collect()
                }
                Err(e) => shelf.error = Some(e),
            }
        }
        shelf
    }
}
fn stale(base: &BehaviorSource) -> bool {
    if base.revision.is_empty() {
        return base.path.exists();
    }
    std::fs::read(&base.path).ok().as_ref() != Some(base.revision.as_ref())
}
fn open_drawing(
    root: &Path,
    size: [f64; 2],
    item: Option<String>,
) -> Result<(Target, Value), String> {
    let (document, _, pixels) = Ground::open(root, size)?;
    let replace = !document.fresh && item.as_deref() != Some("");
    let copy = item.as_ref().is_some_and(|s| !s.is_empty());
    let input = match item.as_deref() {
        None => None,
        Some("") => Some((document.meta.clone(), pixels)),
        Some(id) => Some(drawings::open(root, id)?),
    };
    let (meta, mask) = drawings::fit(size, input)?;
    let schema = drawing::lot_schema(&meta, &mask);
    Ok((
        Target::Ground {
            document: Arc::new(Mutex::new(document)),
            replace,
            copy,
        },
        schema,
    ))
}
pub(in super::super) fn start(s: &mut Studio, item: Option<String>, cx: &mut Context<Studio>) {
    let Some(b) = s.shell.flow.behavior.as_ref() else {
        return;
    };
    let project = b.project.clone();
    let Some(root) = b.base.path.parent().map(PathBuf::from) else {
        return;
    };
    let dims = size(&b.draft.data);
    s.read_service(
        cx,
        move |_| open_drawing(&root, dims, item).map_err(support::invalid),
        move |s, prepared, cx| {
            if let Some(b) = s
                .shell
                .flow
                .behavior
                .as_mut()
                .filter(|b| b.project == project)
            {
                b.assets.parts.prepared = Some(prepared);
                cx.notify()
            }
        },
    )
}
fn store(s: &mut Studio, cx: &mut Context<Studio>) {
    let Some(b) = s.shell.flow.behavior.as_ref() else {
        return;
    };
    let Some(root) = b.base.path.parent().map(PathBuf::from) else {
        return;
    };
    let Some(field) = b.assets.parts.shelf.name.as_ref() else {
        return;
    };
    let name = val(field, cx).trim().to_owned();
    let dims = size(&b.draft.data);
    let project = b.project.clone();
    s.service(
        cx,
        move |_| {
            let (g, _, mask) = Ground::open(&root, dims).map_err(support::invalid)?;
            if g.fresh {
                return Err(support::invalid("lot.incomplete"));
            }
            let id = uuid::Uuid::new_v4().to_string();
            let mut meta = g.meta;
            let png = thumbnail(&meta, &mask).map_err(support::invalid)?;
            if !name.is_empty() {
                meta["name"] = json!(name)
            }
            meta["thumb"] = json!(format!("data:image/png;base64,{}", STANDARD.encode(&png)));
            drawings::store(&root, &id, &meta, &mask).map_err(support::invalid)?;
            Ok(Card::read(id, &meta, png))
        },
        move |s, card, cx| {
            if let Some(b) = s
                .shell
                .flow
                .behavior
                .as_mut()
                .filter(|b| b.project == project)
                && let Some(card) = card
            {
                let shelf = &mut b.assets.parts.shelf;
                shelf.cards.insert(0, card);
                shelf.name = None;
                cx.notify();
            }
        },
    );
}
fn apply(s: &mut Studio, cx: &mut Context<Studio>) {
    let Some(b) = s.shell.flow.behavior.as_ref() else {
        return;
    };
    let base = b.base.clone();
    let project = b.project.clone();
    let dims = size(&b.draft.data);
    s.service(
        cx,
        move |a| {
            let mut source = base;
            if source.revision.is_empty() {
                source =
                    workflow::check_behavior(a, &project, &source, source.authored.clone(), true)
                        .map_err(support::invalid)?
                        .0;
            }
            if stale(&source) {
                return Err(support::invalid("flow.stale"));
            }
            let root = source
                .path
                .parent()
                .ok_or_else(|| support::invalid("lot.scene"))?;
            let (mut g, _, mask) = Ground::open(root, dims).map_err(support::invalid)?;
            if g.fresh {
                return Err(support::invalid("lot.incomplete"));
            }
            let (meta, mask) =
                drawings::fit(dims, Some((g.meta.clone(), mask))).map_err(support::invalid)?;
            g.meta = meta;
            g.applied = true;
            g.save(&mask).map_err(support::invalid)?;
            let (base, _) = workflow::load_behavior(a, &project).map_err(support::invalid)?;
            Ok(base)
        },
        |s, base, cx| s.accept_ground(base, cx),
    )
}
impl Studio {
    pub(in crate::ui::shell) fn mount_project_shelf(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((target, schema)) = self
            .shell
            .flow
            .behavior
            .as_mut()
            .and_then(|b| b.assets.parts.prepared.take())
        {
            self.start_project_drawing(0, Some(schema), target, w, cx);
        }
        if self.project_drawing_open() {
            if self.lot_projection_needed()
                && let Some(b) = self.shell.flow.behavior.as_ref()
                && b.draft.data["modelRemoved"] != true
                && let Some(triangles) = b.assets.stage.building_triangles()
            {
                let scene: Value = serde_json::from_slice(&b.base.revision).unwrap_or_default();
                let offset = b.draft.data["pendingScene"]["lot"]
                    .get("offset")
                    .unwrap_or(&scene["lot"]["overlayBoxOffset"]);
                let center = serde_json::from_value(offset.clone()).unwrap_or_default();
                self.project_lot_model(triangles, center, cx);
            }
            return;
        }
        let Some(b) = self.shell.flow.behavior.as_mut() else {
            return;
        };
        let parts = &mut b.assets.parts;
        if b.assets.section == Section::Ground
            && parts.shelf.name.is_none()
            && parts.shelf.current.is_some()
        {
            let l = self.language;
            parts.shelf.name = Some(cx.new(|cx| {
                InputState::new(w, cx)
                    .placeholder(l.t("素材名称", "Drawing name"))
                    .validate(|text, _| text.encode_utf16().count() <= 64)
            }));
        }
    }
    fn accept_ground(&mut self, next: BehaviorSource, cx: &mut Context<Self>) {
        let Some(b) = self
            .shell
            .flow
            .behavior
            .as_mut()
            .filter(|b| b.base.path == next.path)
        else {
            return;
        };
        b.assets.ground = serde_json::from_slice::<Value>(&next.revision)
            .is_ok_and(|scene| scene["editor"]["workbench"]["lotStyle"]["authored"] == true);
        // Saving an applied drawing can also resize the Lot. Follow that
        // change without overwriting an independent, unsaved dimension edit.
        if next.authored["lotSize"].is_array()
            && b.draft.data["lotSize"] == b.base.authored["lotSize"]
        {
            b.draft.data["lotSize"] = next.authored["lotSize"].clone();
        }
        b.assets.ground_revision = b.assets.ground_revision.wrapping_add(1);
        b.assets.inspector.scene = serde_json::from_slice(&next.revision).unwrap_or_default();
        b.base = next;
        b.invalidate();
        cx.notify();
    }
    pub(in crate::ui::shell) fn persist_project_drawing(
        &mut self,
        target: Target,
        schema: Value,
        cx: &mut Context<Self>,
    ) {
        let Target::Ground { document, .. } = target else {
            return self.persist_project_decal(target, schema, cx);
        };
        let Some(b) = self.shell.flow.behavior.as_ref() else {
            return;
        };
        let project = b.project.clone();
        let base = b.base.clone();
        self.service(
            cx,
            move |a| {
                if stale(&base) {
                    return Err(support::invalid("flow.stale"));
                }
                let mut g = document
                    .lock()
                    .map_err(|_| support::invalid("lot.invalid"))?;
                let bytes = STANDARD
                    .decode(schema["image"]["data"].as_str().unwrap_or_default())
                    .map_err(support::invalid)?;
                let mut meta = schema["lot"].clone();
                for (key, value) in [
                    ("width", schema["image"]["width"].clone()),
                    ("height", schema["image"]["height"].clone()),
                    ("name", schema["name"].clone()),
                    (
                        "metersPerPixel",
                        schema["sampling"]["metersPerPixel"].clone(),
                    ),
                    ("format", json!("openscp.lot-ground")),
                    ("version", json!(1)),
                ] {
                    meta[key] = value;
                }
                for k in [
                    "slots",
                    "size",
                    "borderWidths",
                    "borderPatternIndices",
                    "borderColors",
                ] {
                    if meta[k].is_null() {
                        meta[k] = g.meta[k].clone()
                    }
                }
                g.meta = meta;
                g.save(&bytes).map_err(support::invalid)?;
                let next = if g.applied {
                    workflow::load_behavior(a, &project)
                        .map_err(support::invalid)?
                        .0
                } else {
                    base
                };
                let shelf = Shelf::read(&next);
                Ok((next, shelf))
            },
            |s, (base, shelf), cx| {
                if let Some(b) = s
                    .shell
                    .flow
                    .behavior
                    .as_mut()
                    .filter(|b| b.base.path == base.path)
                {
                    b.assets.parts.shelf = shelf;
                }
                s.accept_ground(base, cx);
                s.close_project_drawing(cx);
            },
        );
    }
}

fn tile(card: &Card, p: Palette, cx: &Context<Studio>, index: usize) -> impl IntoElement {
    let l = p.language;
    let id = card.id.clone();
    let [x, y] = card.size;
    stack()
        .id(("lot-copy", index))
        .debug_selector(move || format!("lot-copy-{index}"))
        .p_2()
        .rounded(crate::ui::control_radius())
        .flex_none()
        .gap_1()
        .cursor_pointer().map(crate::ui::pressable)
        .border_1()
        .border_color(rgb(p.line))
        .hover(move |d| d.border_color(rgb(p.primary)))
        .child(
            img(card.image.clone())
                .object_fit(ObjectFit::Contain)
                .w_full()
                .h(px(94.)),
        )
        .child(heading(card.name.clone()).truncate())
        .child(muted(
            p,
            format!(
                "{x} × {y} m · {}",
                if id.is_empty() {
                    l.t("修改绘制", "Edit drawing")
                } else {
                    l.t("打开副本", "Open a copy")
                }
            ),
        ))
        .on_click(cx.listener(move |s, _, _, cx| start(s, Some(id.clone()), cx)))
}
pub(in super::super) fn view(b: &Behaviors, p: Palette, cx: &Context<Studio>) -> Div {
    let l = p.language;
    let shelf = &b.assets.parts.shelf;
    let mut section = stack()
        .gap_2()
        .flex_none()
        .child(heading(l.t("地块素材库", "Lot library")))
        .when_some(shelf.error.as_deref(), |d, e| {
            d.child(crate::ui::feedback::banner(p, e))
        })
        .child(
            stack()
                .id("asset-lot-open")
                .debug_selector(|| "asset-lot-open".into())
                .cursor_pointer().map(crate::ui::pressable)
                .border_1()
                .border_color(rgb(p.line))
                .rounded(crate::ui::control_radius())
                .items_center()
                .justify_center()
                .h(px(82.))
                .flex_none()
                .hover(move |d| d.border_color(rgb(p.primary)))
                .child(asset_icon("Pencil", 20.))
                .child(heading(l.t("绘制地面", "Draw ground")))
                .on_click(cx.listener(|s, _, _, cx| start(s, None, cx))),
        );
    if let Some(card) = &shelf.current {
        section = section.child(tile(card, p, cx, 0)).child(
            ctl(
                "apply-lot-drawing",
                if b.assets.ground {
                    l.t("重新应用", "Reapply")
                } else {
                    l.t("应用到地块", "Apply to lot")
                },
                true,
                cx,
                |s, _, cx| apply(s, cx),
            )
            .debug_selector(|| "apply-lot-drawing".into()),
        );
    }
    section = section.child(heading(l.t("绘制素材库", "Drawing library")));
    if let Some(input) = &shelf.name {
        section = section.child(
            row()
                .flex_wrap()
                .gap_1()
                .child(div().flex_1().min_w(px(72.)).child(Input::new(input)))
                .child(
                    ctl(
                        "store-lot-drawing",
                        l.t("存入素材库", "Save a copy"),
                        false,
                        cx,
                        |s, _, cx| store(s, cx),
                    )
                    .debug_selector(|| "store-lot-drawing".into()),
                ),
        );
    }
    if shelf.cards.is_empty() {
        section = section.child(muted(
            p,
            l.t(
                "将绘制好的地面存为素材，点击缩略图可编辑副本。",
                "Save a finished ground here. Select a thumbnail to edit a copy.",
            ),
        ))
    }
    for (i, card) in shelf.cards.iter().enumerate() {
        section = section.child(tile(card, p, cx, i + 1))
    }
    section.when(b.assets.locked || b.assets.native.is_some(), |d| {
        d.relative()
            .opacity(0.6)
            .child(div().absolute().inset_0().occlude())
    })
}

#[cfg(test)]
mod tests {
    use super::{Locale, drawing, drawings, json, thumbnail};
    #[test]
    fn studio_lot_shelf_preserves_mask_orientation_name_and_dimensions() {
        let (folder, _, _) = super::super::super::super::tests::isolated();
        let (mut meta, mut pixels) = drawings::fit([12., 6.], None).unwrap();
        meta["name"] = json!("花园");
        meta["colors"][1] = json!([222, 120, 88, 2]);
        pixels[1] = 128;
        let image = thumbnail(&meta, &pixels).unwrap();
        let preview = image::load_from_memory(&image).unwrap().into_rgba8();
        assert_eq!(preview.get_pixel(0, 95).0, [222, 120, 88, 255]);
        assert_eq!(preview.get_pixel(0, 0).0, [91, 125, 66, 255]);
        use base64::{Engine, engine::general_purpose::STANDARD};
        meta["thumb"] = json!(format!("data:image/png;base64,{}", STANDARD.encode(image)));
        let id = uuid::Uuid::new_v4().to_string();
        drawings::store(&folder, &id, &meta, &pixels).unwrap();
        assert!(drawings::store(&folder, &id, &meta, &pixels).is_err());
        assert!(drawings::open(&folder, "../scene").is_err());
        assert_eq!(drawings::list(&folder).unwrap()[0].1["name"], "花园");
        let (doc, mask) = drawings::open(&folder, &id).unwrap();
        assert_eq!(mask, pixels);
        let (resized, mask) = drawings::fit([24., 12.], Some((doc, mask))).unwrap();
        assert_eq!(resized["width"], 384);
        assert_eq!(mask.len(), 384 * 192 * 4);
        let schema = drawing::lot_schema(&resized, &mask);
        assert_eq!(schema["name"], "花园");
        assert!(drawing::design_thumbnail(&schema, Locale(false)).is_none());
    }

    #[test]
    fn studio_lot_and_decal_drawers_save_and_reopen() {
        use super::{Arc, Page, Palette, Studio, apply_controls, mod_project_list};
        use gpui::{AppContext, TestAppContext, VisualTestContext, px};
        fn click(cx: &mut VisualTestContext, id: &'static str) {
            let bounds = cx.debug_bounds(id).expect(id);
            assert!(
                bounds.size.width > px(0.)
                    && bounds.size.height > px(0.)
                    && bounds.bottom() <= px(1150.),
                "{id} {bounds:?}"
            );
            cx.simulate_click(bounds.center(), Default::default());
            cx.run_until_parked();
        }
        let (folder, services, project) = super::super::super::super::tests::isolated();
        let selected = services
            .block_on(mod_project_list(&services.state))
            .unwrap()
            .into_iter()
            .find(|p| p.rel_path == project)
            .unwrap();
        let mut app = TestAppContext::single();
        app.update(|cx| {
            gpui_component::init(cx);
            apply_controls(Palette::new(Locale(false), true), cx);
        });
        let mut handle = None;
        let (_, cx) = app.add_window_view(|w, cx| {
            let view = cx.new(|cx| {
                let mut s = Studio::new(w, cx);
                s.smoke = true;
                s.shell.services = Some(Arc::new(services));
                s.shell.compact = true;
                s
            });
            handle = Some(view.clone());
            gpui_component::Root::new(view, w, cx)
        });
        let view = handle.unwrap();
        cx.simulate_resize(gpui::size(px(1350.), px(1150.)));
        cx.update(|w, cx| view.update(cx, |s, cx| s.go(Page::Projects, w, cx)));
        cx.run_until_parked();
        cx.update(|w, cx| {
            view.update(cx, |s, cx| {
                s.choose_project(selected, cx);
                s.focus.focus(w);
            })
        });
        cx.run_until_parked();
        click(cx, "repo-develop");
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert_eq!(s.shell.page, Page::Develop, "{:?}", s.failed);
            assert_eq!(s.shell.project.kind_name, "assets");
            assert!(s.failed.is_none(), "{:?}", s.failed);
            assert!(s.shell.flow.doc.is_some());
        });
        click(cx, "asset-behavior");

        click(cx, "asset-lotlib");
        let prior_scene = std::fs::read(folder.join("asset.lot.json")).ok();
        let ground = folder.join("assets/lot/authored/ground.json");
        click(cx, "asset-lot-open");
        // The isolated project has no real mesh. Feed the same world-space
        // triangle API used by the loaded scene, then close without saving.
        cx.update(|_, cx| {
            view.update(cx, |s, cx| {
                use glam::Vec3;
                s.project_lot_model(vec![[Vec3::ZERO, Vec3::X, Vec3::Y]].into(), [0.; 2], cx);
            })
        });
        cx.run_until_parked();
        click(cx, "lot-building-projection");
        click(cx, "project-raster-close");
        assert!(!cx.has_pending_prompt());
        assert!(!ground.exists());
        assert_eq!(
            std::fs::read(folder.join("asset.lot.json")).ok(),
            prior_scene
        );
        click(cx, "asset-lot-open");
        click(cx, "raster-board");
        click(cx, "project-raster-close");
        cx.simulate_prompt_answer("取消");
        cx.run_until_parked();
        cx.update(|_, cx| assert!(view.read(cx).project_drawing_open()));
        click(cx, "project-raster-close");
        cx.simulate_prompt_answer("丢弃");
        cx.run_until_parked();
        assert!(!ground.exists());
        assert_eq!(
            std::fs::read(folder.join("asset.lot.json")).ok(),
            prior_scene
        );

        click(cx, "asset-lot-open");
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert!(s.project_drawing_open(), "{:?}", s.failed)
        });
        // A fresh drawing can be saved without going through manual mode.
        click(cx, "raster-auto");
        click(cx, "project-raster-finish");
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert!(!s.project_drawing_open(), "{:?}", s.failed)
        });
        let meta: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&ground).unwrap()).unwrap();
        assert!(meta["autoLayout"]["parkingRows"].is_array());

        // On reopen, the manual canvas is clean. Save the new preview anyway.
        click(cx, "lot-copy-0");
        click(cx, "raster-auto");
        click(cx, "lot-next");
        // Request save while a fresh projection still blocks generation.
        cx.update(|w, cx| {
            view.update(cx, |s, cx| {
                use glam::Vec3;
                s.project_lot_model(vec![[Vec3::ZERO, Vec3::X, Vec3::Y]].into(), [0.; 2], cx);
                let save = gpui::KeyDownEvent {
                    keystroke: gpui::Keystroke::parse("ctrl-s").unwrap(),
                    is_held: false,
                };
                s.project_drawing_key(&save, w, cx);
                assert!(s.project_drawing_open());
            });
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert!(!view.read(cx).project_drawing_open()));
        let saved = std::fs::read(&ground).unwrap();
        let updated: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(
            updated["autoLayout"]["seed"],
            meta["autoLayout"]["seed"].as_u64().unwrap() + 1
        );
        click(cx, "lot-copy-0");
        click(cx, "raster-auto");
        click(cx, "lot-next");
        click(cx, "lot-seed");
        cx.simulate_keystrokes("ctrl-a x");
        cx.run_until_parked();
        click(cx, "project-raster-finish");
        cx.update(|_, cx| assert!(view.read(cx).project_drawing_open()));
        click(cx, "project-raster-discard");
        assert_eq!(std::fs::read(&ground).unwrap(), saved);
        click(cx, "store-lot-drawing");
        assert_eq!(drawings::list(&folder).unwrap().len(), 1);
        click(cx, "lot-copy-0");
        click(cx, "project-raster-discard");
        click(cx, "apply-lot-drawing");
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert!(
                s.shell.flow.behavior.as_ref().unwrap().assets.ground,
                "{:?}",
                s.failed
            );
        });
        click(cx, "asset-parts");
        click(cx, "parts-tab-2");
        click(cx, "draw-project-decal-2");
        // DecalBuildingPreview.vue uses a viewer-only row; test the same scene as
        // the workbench projection without mutating its actual file or draft.
        let scene = folder.join("asset.lot.json");
        let authored = std::fs::read(&scene).unwrap();
        cx.update(|_, cx| {
            let s = view.read(cx);
            let hit = [glam::Vec3::ZERO, glam::Vec3::Y];
            let art =
                json!({"profile":"decal-sign","decal":{"sign":{"effect":"marquee","speed":1.0}}});
            let super::StageSource::Building(_, bytes, _, _) =
                s.decal_trial_source(Some(art), Some(hit), 4.).unwrap()
            else {
                panic!("building")
            };
            let projection: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            let sample = projection["units"].as_array().unwrap().last().unwrap();
            assert_eq!(sample["scale"], 2.);
            assert_eq!(sample["decalId"]["instance"], 1);
            assert_eq!(sample["decalSource"]["surfaceAligned"], true);
            assert_eq!(sample["transform"]["matrix"].as_array().unwrap().len(), 12);
            assert_eq!(std::fs::read(&scene).unwrap(), authored);
        });
        click(cx, "project-raster-close");
        assert!(!cx.has_pending_prompt());
        assert_eq!(std::fs::read(&scene).unwrap(), authored);
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert!(
                !s.project_drawing_open() && s.shell.page == Page::Develop,
                "{:?}",
                s.failed
            );
        });

        // Use the same live editor for each action. A reload here would hide
        // stale revision errors between the drawer and the shelf.
        let library = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let s = view.read(cx);
                assert!(
                    s.failed.is_none() && !s.project_drawing_open(),
                    "{:?}",
                    s.failed
                );
                let b = s.shell.flow.behavior.as_ref().unwrap();
                assert_eq!(*b.base.revision, std::fs::read(&scene).unwrap());
                assert_eq!(
                    b.draft.data["decalLibrary"],
                    b.base.authored["decalLibrary"]
                );
                b.draft.data["decalLibrary"].as_array().unwrap().clone()
            })
        };
        for draw in ["draw-project-decal-2", "draw-project-decal-1"] {
            click(cx, draw);
            click(cx, "raster-board");
            click(cx, "project-raster-finish");
            let original = library(cx);
            assert_eq!(original.len(), 1);
            let saved = std::fs::read(&scene).unwrap();
            let modified = std::fs::metadata(&scene).unwrap().modified().unwrap();
            // Both pristine and modified drawings must be cancellable without
            // persisting a new library row or changing the saved artwork.
            for entry in [draw, "edit-design-0"] {
                click(cx, entry);
                click(cx, "project-raster-close");
                assert!(!cx.has_pending_prompt());
                assert_eq!(library(cx), original);
                click(cx, entry);
                click(cx, "raster-slot-3");
                click(cx, "raster-board");
                click(cx, "project-raster-close");
                assert!(cx.has_pending_prompt());
                cx.simulate_prompt_answer("丢弃");
                cx.run_until_parked();
                assert_eq!(library(cx), original);
                assert_eq!(std::fs::read(&scene).unwrap(), saved);
                assert_eq!(
                    std::fs::metadata(&scene).unwrap().modified().unwrap(),
                    modified
                );
            }
            click(cx, "edit-design-0");
            click(cx, "raster-slot-3");
            click(cx, "raster-board");
            click(cx, "project-raster-finish");
            let edited = library(cx);
            assert_eq!(edited[0]["id"], original[0]["id"]);
            assert_ne!(
                edited[0]["source"]["artwork"]["image"],
                original[0]["source"]["artwork"]["image"]
            );
            click(cx, "remove-design-0");
            cx.simulate_prompt_answer("删除");
            cx.run_until_parked();
            assert!(library(cx).is_empty());
        }
        click(cx, "draw-project-decal-2");
        click(cx, "raster-board");
        click(cx, "project-raster-finish");
        assert_eq!(library(cx).len(), 1);
        let mut external = std::fs::read(&scene).unwrap();
        external.push(b' ');
        std::fs::write(&scene, &external).unwrap();
        click(cx, "remove-design-0");
        cx.simulate_prompt_answer("删除");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let s = view.read(cx);
            assert!(
                s.failed
                    .as_ref()
                    .is_some_and(|m| m.contains("项目在外部已修改")),
                "{:?}",
                s.failed
            );
            let b = s.shell.flow.behavior.as_ref().unwrap();
            assert_eq!(b.draft.data["decalLibrary"].as_array().unwrap().len(), 1);
        });
        assert_eq!(std::fs::read(&scene).unwrap(), external);
    }
}
