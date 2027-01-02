//! Read-only full-window Asset Viewer for packages. The editor retains its
//! own camera, document and history. No second GPUI or platform window.
use super::super::asset_scene;
use super::*;
use crate::ui::shell::slider::{Slider, SliderEvent, SliderState};
use gpui_component::{Sizable, switch::Switch, tooltip::Tooltip};
use std::time::Instant;

#[derive(Default, PartialEq, Eq)]
enum Playback {
    #[default]
    Idle,
    Loading,
    Ready,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub(super) enum Layer {
    Model,
    Lot,
    Dimensions,
    Lights,
    Props,
    Decals,
    Effects,
    Spawners,
    Paths,
}
pub(super) const LAYERS: [Layer; 9] = [
    Layer::Model,
    Layer::Lot,
    Layer::Dimensions,
    Layer::Lights,
    Layer::Props,
    Layer::Decals,
    Layer::Effects,
    Layer::Spawners,
    Layer::Paths,
];
impl Layer {
    pub(super) fn label(self, l: Locale) -> &'static str {
        match self {
            Self::Model => l.t("模型", "Model"),
            Self::Lot => l.t("地面", "Lot"),
            Self::Dimensions => l.t("尺度标注", "Dimensions"),
            Self::Lights => l.t("灯光", "Lights"),
            Self::Props => l.t("道具", "Props"),
            Self::Decals => l.t("贴花", "Decals"),
            Self::Effects => l.t("效果", "Effects"),
            Self::Spawners => l.t("演出", "Performances"),
            Self::Paths => l.t("路径", "Paths"),
        }
    }
    fn family(name: &str) -> Option<Self> {
        Some(match name.split(':').next()? {
            "lights" => Self::Lights,
            "props" => Self::Props,
            "decals" => Self::Decals,
            "effects" => Self::Effects,
            "spawners" => Self::Spawners,
            "paths" => Self::Paths,
            _ => return None,
        })
    }
}
pub(super) struct Unit {
    pub(super) index: usize,
    pub(super) layer: Layer,
    pub(super) location: Vec3,
    pub(super) basis: [f32; 9],
    resolved_prop: bool,
}
pub(super) struct Inline {
    visible: [bool; 9],
    camera: Camera,
    requested: Option<[u32; 2]>,
    frame: Option<Arc<RenderImage>>,
    white: bool,
    night: bool,
}
#[derive(Clone, Copy)]
struct Frame {
    vp: glam::Mat4,
    size: Vec2,
    white: bool,
}

#[derive(Default)]
pub(super) struct Viewer {
    pub(super) motion: motion::Playback,
    pub(super) session: Option<Arc<package::LotEditorSession>>,
    pub(super) lod: usize,
    pub(super) model_id: Option<Tgi>,
    pub(super) model_package: Option<u64>,
    inline: Option<Inline>,
    direct: bool,
    pub(super) original_lod: Option<Box<Panel>>,
    pub(super) measurement: Option<(Point<Pixels>, [f32; 2])>,
    pub(super) logical: Vec2,
    // Use the frame on screen even while the next orbit/zoom is rendering.
    painted: Option<Frame>,
    resolved_effects: Vec<bool>,
    pub(super) visible: [bool; 9],
    pub(super) counts: [usize; 9],
    pub(super) bounds: Option<[Vec3; 2]>,
    pub(super) floor_axes: Option<[Vec3; 3]>,
    pub(super) units: Vec<Unit>,
    pub(super) extent: f32,
    pub(super) meshes: usize,
    pub(super) triangles: usize,
    pub(super) mapped: usize,
    pub(super) facades: usize,
    pub(super) selected: Option<usize>,
    pub(super) tab: usize,
    pub(super) effect_notes: Option<flow::behavior::effect_panel::Notes>,
    pub(super) load_ms: f64,
    pub(super) frames: u64,
    pub(super) frame_error: Option<String>,
    pub(super) last_ms: f64,
    pub(super) total_ms: f64,
    pub(super) history: std::collections::VecDeque<f64>,
    pub(super) powered: bool,
    neon: bool,
    can_animate: bool,
    particles: bool,
    can_render_particles: bool,
    playback: Playback,
    limited: bool,
    pub(super) new_effects: Option<asset_scene::Effects>,
    time_slider: Option<Entity<SliderState>>,
    info: bool,
    clock: bool,
    lod_menu: bool,
    hours: Option<f32>,
}
impl Viewer {
    pub(super) fn from_document(doc: &document::Document) -> Self {
        let mut v = Self {
            visible: [true; 9],
            extent: doc.extent,
            logical: Vec2::ONE,
            powered: true,
            ..Default::default()
        };
        v.visible[Layer::Dimensions as usize] = false;
        let building = match &doc.content {
            Content::Mesh(model) => Some(model),
            Content::Scene {
                building,
                floor,
                props,
                units,
                decals,
                ..
            } => {
                v.counts[Layer::Lot as usize] = usize::from(floor.is_some());
                v.floor_axes = floor
                    .as_ref()
                    .map(|f| f.axes.map(|axis| Vec3::from_slice(&axis)));
                if v.floor_axes.is_some() {
                    v.counts[Layer::Dimensions as usize] = 1
                }
                // decalBody.ts sets neonAnimated for the entire SDF family.
                v.can_animate = decals
                    .iter()
                    .any(|d| matches!(d.material[4][3] as u8, 1 | 4));
                for (slot, unit) in units.iter().enumerate() {
                    if let Some(layer) = Layer::family(&unit.family) {
                        v.counts[layer as usize] += 1;
                        v.units.push(Unit {
                            index: unit.index,
                            location: unit.position,
                            basis: unit.basis,
                            resolved_prop: layer == Layer::Props
                                && props.as_ref().is_some_and(|p| {
                                    p.slots.get(slot).is_some_and(Option::is_some)
                                }),
                            layer,
                        });
                    }
                }
                // Projected and emissive passes can share one source Decal.
                // Never count a second plane as an extra authored unit.
                if v.counts[Layer::Decals as usize] == 0 && !decals.is_empty() {
                    v.counts[Layer::Decals as usize] = decals
                        .iter()
                        .map(|d| (d.category, d.index))
                        .collect::<std::collections::HashSet<_>>()
                        .len();
                }
                building.as_deref()
            }
            _ => None,
        };
        if let Some(model) = building {
            v.meshes = model.parts.len();
            v.triangles = model.vertices.len() / 3;
            v.mapped = model
                .parts
                .iter()
                .filter(|m| m.texture.is_some() || m.facade.is_some())
                .count();
            v.facades = model.parts.iter().filter(|m| m.facade.is_some()).count();
            let mut min = Vec3::splat(f32::INFINITY);
            let mut max = -min;
            for vert in &model.vertices {
                let a = Vec3::from_array(vert.pos);
                min = min.min(a);
                max = max.max(a)
            }
            if min.is_finite() && max.is_finite() {
                v.bounds = Some([min, max]);
                v.counts[Layer::Model as usize] = 1;
                v.counts[Layer::Dimensions as usize] = 1
            }
        }
        v
    }
    pub(super) fn release(self, cx: &mut Context<Studio>) {
        if let Some(previous) = self.original_lod {
            previous.release(cx)
        }
        if let Some(frame) = self.inline.and_then(|i| i.frame) {
            resource_preview::release_image(frame, cx)
        }
    }
    pub(super) fn expanded(&self) -> bool {
        self.inline.is_some()
    }
    // PropertyEditorStatusBar.vue counts authored units (including zero
    // groups), independent of visibility or extra decal projection passes.
    fn status_counts(&self) -> [(Layer, usize); 6] {
        [
            Layer::Lights,
            Layer::Decals,
            Layer::Props,
            Layer::Effects,
            Layer::Spawners,
            Layer::Paths,
        ]
        .map(|layer| (layer, self.counts[layer as usize]))
    }
    pub(super) fn on(&self, layer: Layer) -> bool {
        self.visible[layer as usize]
    }
    fn signs_active(&self, white: bool) -> bool {
        self.expanded() && !white && self.can_animate && self.neon && self.on(Layer::Decals)
    }
    fn effects_active(&self, white: bool) -> bool {
        self.expanded() && !white && self.particles && self.on(Layer::Effects)
    }
    pub(super) fn animate(&self, white: bool) -> bool {
        self.motion.playing()
            || self.signs_active(white)
            || (self.effects_active(white) && self.playback == Playback::Ready)
    }
    pub(super) fn apply(&self, e: &mut Editor, night: bool) {
        e.neon_anim = self.signs_active(e.white_model);
        e.effect_playback = self.effects_active(e.white_model) && self.playback == Playback::Ready;
        e.asset_preview = self.expanded();
        e.time_of_day = self.hours.unwrap_or(if night { 0. } else { 12. });
        e.powered = self.powered;
        e.show_building = self.on(Layer::Model);
        e.show_ground = self.on(Layer::Lot);
        e.show_props = self.on(Layer::Props);
        e.show_paths = self.on(Layer::Paths);
        e.show_lights = self.on(Layer::Lights);
        e.show_effects = self.on(Layer::Effects);
        e.show_decals = self.on(Layer::Decals);
        e.show_spawners = self.on(Layer::Spawners);
    }
    pub(super) fn rendered(&mut self, time: Duration) {
        self.frames += 1;
        self.last_ms = time.as_secs_f64() * 1000.;
        self.total_ms += self.last_ms;
        if self.history.len() >= 12 {
            self.history.pop_back();
        }
        self.history.push_front(self.last_ms);
    }
    pub(super) fn record_frame(&mut self, scene: &Scene, size: Vec2) {
        let ed = &scene.editor;
        self.painted = Some(Frame {
            vp: ed.camera.matrix(size),
            size,
            white: ed.white_model,
        });
        self.resolved_effects.clear();
        if ed.effect_playback
            && ed.show_effects
            && !ed.white_model
            && let Some(fx) = &scene.effects
        {
            self.resolved_effects.extend_from_slice(&fx.resolved);
        }
    }

    pub(super) fn pick(&mut self, pos: Point<Pixels>, camera: Camera) {
        let Some((origin, _)) = self.measurement else {
            return;
        };
        let at = Vec2::new((pos.x - origin.x).into(), (pos.y - origin.y).into());
        let Frame {
            vp,
            size: frame,
            white,
        } = self.painted.unwrap_or_else(|| Frame {
            vp: camera.matrix(self.logical),
            size: self.logical,
            white: true,
        });
        // GPUI draws the readback with ObjectFit::Contain, including while resizing.
        let size = frame * (self.logical / frame).min_element();
        let pointer = (at - self.logical * 0.5) / size * Vec2::new(2., -2.);
        if !pointer.is_finite() || pointer.abs().max_element() > 1. {
            return;
        }
        let mut nearest = None;
        let mut anchor = None;
        let mut effect = 0;
        for (i, unit) in self.units.iter().enumerate() {
            if !self.on(unit.layer) {
                continue;
            }
            let cone = match unit.layer {
                Layer::Effects => {
                    let replaced = self.resolved_effects.get(effect) == Some(&true);
                    effect += 1;
                    !replaced
                }
                Layer::Spawners => true,
                Layer::Props => white || !unit.resolved_prop,
                _ => false,
            };
            let position = unit.location / self.extent;
            if cone {
                let axes = glam::Mat3::from_cols_array(&unit.basis) * self.extent.recip();
                let matrix = glam::Mat4::from_mat3_translation(axes, position);
                if let Some(depth) = super::studio_scene::cone_depth(matrix, vp, pointer, frame)
                    && nearest.is_none_or(|(_, d)| depth < d)
                {
                    nearest = Some((i, depth));
                }
            }
            // Only use the old anchor tolerance when no cone surface was hit.
            let clip = vp.project_point3(position);
            if nearest.is_none() && (0.0..=1.0).contains(&clip.z) {
                let d = ((clip.truncate() - pointer) * size * 0.5).length_squared();
                if d <= 16. * 16. && anchor.is_none_or(|(_, best)| d < best) {
                    anchor = Some((i, d));
                }
            }
        }
        let picked = nearest.or(anchor).map(|(i, _)| i);
        self.select(picked);
    }
    pub(super) fn select(&mut self, picked: Option<usize>) {
        self.selected = picked;
        if picked
            .and_then(|i| self.units.get(i))
            .is_some_and(|u| u.layer == Layer::Effects)
        {
            self.tab = 0;
        }
    }
}
pub(super) fn project(camera: Camera, view: Vec2, point: Vec3) -> Option<Vec2> {
    let ndc = camera.matrix(view).project_point3(point);
    if !ndc.is_finite() || !(0.0..=1.0).contains(&ndc.z) {
        return None;
    }
    Some(ndc.truncate() * Vec2::new(0.5, -0.5) + 0.5)
}
impl Panel {
    fn set_up_clock(&mut self, cx: &mut Context<Studio>) {
        let hour = self
            .viewer
            .hours
            .unwrap_or(if self.night { 0. } else { 12. });
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(24.)
                .step(0.5)
                .default_value(hour)
        });
        cx.subscribe(
            &slider,
            |s, slider, SliderEvent::Change(value): &SliderEvent, cx| {
                if s.shell
                    .browser
                    .deck
                    .model
                    .as_ref()
                    .and_then(|m| m.viewer.time_slider.as_ref())
                    == Some(&slider)
                {
                    s.package_camera(|m| m.viewer.hours = Some(value.start()), cx);
                }
            },
        )
        .detach();
        self.viewer.time_slider = Some(slider);
    }
    fn expand(&mut self) {
        if self.viewer.expanded() {
            return;
        }
        let visible = self.viewer.visible;
        // usePropertyEditorSession.ts:93-116. Only the initial white viewer
        // hides decals; LOD, time and material changes preserve user choices.
        if self.white {
            self.viewer.visible[Layer::Decals as usize] = false;
        }
        self.viewer.visible[Layer::Dimensions as usize] = true;
        self.viewer.inline = Some(Inline {
            visible,
            camera: self.camera,
            requested: self.requested.take(),
            frame: self.frame.take(),
            white: self.white,
            night: self.night,
        });
        self.viewer.measurement = None;
        self.viewer.painted = None;
        self.viewer.resolved_effects.clear();
        self.drag = None;
        self.origin = None;
    }
    fn restore(&mut self, cx: &mut Context<Studio>) {
        let Some(inline) = self.viewer.inline.take() else {
            return;
        };
        if let Some(old) = self.frame.take() {
            resource_preview::release_image(old, cx)
        }
        self.frame = inline.frame;
        self.requested = inline.requested;
        self.camera = inline.camera;
        self.white = inline.white;
        self.night = inline.night;
        self.drag = None;
        self.origin = None;
        self.viewer.measurement = None;
        self.viewer.painted = None;
        self.viewer.resolved_effects.clear();
        self.viewer.visible = inline.visible;
        self.viewer.selected = None;
        self.viewer.hours = None;
        self.viewer.neon = false;
        self.viewer.particles = false;
        self.viewer.motion.stop();
        self.viewer.time_slider = None;
        self.viewer.powered = true;
        self.viewer.info = false;
        self.viewer.clock = false;
        self.viewer.lod_menu = false;
    }
}
impl Studio {
    fn set_asset_hour(&mut self, hour: f32, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(slider) = self
            .shell
            .browser
            .deck
            .model
            .as_ref()
            .and_then(|m| m.viewer.time_slider.as_ref())
        {
            slider.update(cx, |slider, cx| slider.set_value(hour, w, cx));
        }
        self.package_camera(|m| m.viewer.hours = Some(hour), cx)
    }
    pub(super) fn ensure_package_effects(&mut self, cx: &mut Context<Self>) {
        let Some(app) = self.shell.services.clone() else {
            return;
        };
        let Some((id, _)) = self.shell.browser.selected() else {
            return;
        };
        let deck = &mut self.shell.browser.deck;
        let Some(panel) = &mut deck.model else { return };
        let v = &mut panel.viewer;
        if !v.effects_active(panel.white) || v.playback != Playback::Idle {
            return;
        }
        let Some(session) = v.session.clone() else {
            return;
        };
        let aliases = deck.prop.scene.clone();
        v.playback = Playback::Loading;
        let key = Arc::downgrade(&panel.serial);
        let job = preview_job::spawn(cx, preview_job::READ, self.shell.browser.selected.as_ref(), move || {
            let _aliases = aliases;
            Ok(asset_scene::Effects::load(&app, id, &session))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |s, cx| {
                let Some(m) = &mut s.shell.browser.deck.model else {
                    return;
                };
                let Some(ticket) = key.upgrade() else {
                    return;
                };
                if !Arc::ptr_eq(&m.serial, &ticket) {
                    return;
                }
                let result = result.unwrap_or_else(|error| {
                    s.failed = Some(error_text(error));
                    None
                });
                let v = &mut m.viewer;
                v.playback = if result.is_some() {
                    Playback::Ready
                } else {
                    Playback::Unavailable
                };
                v.limited = result.as_ref().is_some_and(|fx| fx.limited);
                v.new_effects = result;
                if v.effects_active(m.white) && s.shell.page == Page::Packages {
                    s.render_package_camera(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(in crate::ui::shell) fn asset_viewer_open(&self) -> bool {
        self.shell.page == Page::Packages
            && (self
                .shell
                .browser
                .deck
                .loading
                .as_ref()
                .is_some_and(|load| load.expanded())
                || self
                    .shell
                    .browser
                    .deck
                    .model
                    .as_ref()
                    .is_some_and(|v| v.viewer.expanded()))
    }
    pub(in crate::ui::shell::packages) fn expand_package_model(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(m) = self.shell.browser.deck.model.as_mut() {
            m.expand();
            m.set_up_clock(cx);
            self.focus.focus(w);
            cx.notify()
        }
    }
    pub(in crate::ui::shell) fn close_asset_viewer(&mut self, cx: &mut Context<Self>) {
        self.cancel_preview(cx);
        let Some(mut m) = self.shell.browser.deck.model.take() else {
            return;
        };
        if m.viewer.direct {
            m.release(cx);
        } else {
            if let Some(original) = m.viewer.original_lod.take() {
                m.release(cx);
                m = *original;
            }
            m.restore(cx);
            self.shell.browser.deck.model = Some(m);
            self.render_package_camera(cx);
        }
        cx.notify();
    }
    pub(in crate::ui::shell::packages) fn show_package_scene(
        &mut self,
        session: Arc<package::LotEditorSession>,
        lod: usize,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.request_package_scene(session, lod, name, true, cx);
    }
    pub(in crate::ui::shell::packages) fn embed_package_scene(
        &mut self,
        session: Arc<package::LotEditorSession>,
        lod: usize,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.request_package_scene(session, lod, name, false, cx);
    }
    fn request_package_scene(
        &mut self,
        session: Arc<package::LotEditorSession>,
        lod: usize,
        name: String,
        expand: bool,
        cx: &mut Context<Self>,
    ) {
        let Some((package_id, _)) = self.shell.browser.selected() else {
            return;
        };
        let gpu = self.gpu.clone();
        let token = self.shell.browser.deck.generation;
        let changing = self
            .shell
            .browser
            .deck
            .model
            .as_ref()
            .is_some_and(|m| m.viewer.expanded());
        let source = session.clone();
        let start = Instant::now();
        self.load_preview(
            expand,
            (!expand || changing).then_some(lod),
            cx,
            move |a| {
                let (doc, motion) = asset_scene::load_with_motion(a, package_id, &source, lod)
                    .map_err(support::invalid)?;
                let mut panel = Panel::from_doc(gpu, doc, name).map_err(support::invalid)?;
                motion::prepare(&mut panel, motion);
                Ok(panel)
            },
            move |s, mut panel, cx| {
                if token != s.shell.browser.deck.generation
                    || s.shell.page != Page::Packages
                    || changing && !s.asset_viewer_open()
                {
                    return;
                }
                if s.gpu.is_none() {
                    s.gpu = panel.engine.as_ref().map(|e| e.gpu.clone())
                }
                panel.viewer.model_id = session
                    .model_lods
                    .get(lod)
                    .and_then(|v| v.as_ref())
                    .map(|m| m.tgi.clone());
                panel.viewer.lod = lod;
                panel.viewer.can_render_particles = session.units.iter().any(|unit| {
                    matches!(
                        unit,
                        sc_properties::LotUnit::Effect {
                            effect_id: Some(_),
                            transform: Some(_),
                            ..
                        }
                    )
                });
                panel.viewer.session = Some(session);
                panel.viewer.load_ms = start.elapsed().as_secs_f64() * 1000.;
                // The PropertyEditor viewer starts in default (white) mode;
                // the existing inline LOD button opens the detailed view.
                panel.white = expand;
                panel.viewer.direct = expand;
                if expand {
                    panel.expand()
                }
                if let Some(mut old) = s.shell.browser.deck.model.take() {
                    if changing {
                        panel.viewer.visible = old.viewer.visible;
                        panel.viewer.powered = old.viewer.powered;
                        panel.viewer.neon = old.viewer.neon;
                        panel.viewer.particles = old.viewer.particles;
                        panel.viewer.hours = old.viewer.hours;
                        panel.viewer.tab = old.viewer.tab;
                        panel.camera = old.camera;
                        panel.white = old.white;
                        panel.night = old.night;
                        panel.viewer.direct = old.viewer.direct;
                        // Keep the original embedded renderer and pose when
                        // switching LOD in the full-window preview.
                        if !old.viewer.direct {
                            if let Some(cached) = old.viewer.original_lod.take() {
                                panel.viewer.original_lod = Some(cached);
                                old.release(cx);
                            } else {
                                panel.viewer.original_lod = Some(Box::new(old));
                            }
                        } else {
                            old.release(cx)
                        }
                    } else {
                        old.release(cx)
                    }
                }
                if expand {
                    panel.set_up_clock(cx);
                }
                s.shell.browser.deck.model = Some(panel);
                if expand {
                    s.shell.browser.guided_viewer_opened();
                }
                s.ensure_package_effects(cx);
            },
        )
    }
    fn save_asset_image(&mut self, cx: &mut Context<Self>) {
        let Some(model) = self.shell.browser.deck.model.as_ref() else {
            return;
        };
        let Some(frame) = model.frame.clone() else {
            return;
        };
        let dims = frame.size(0);
        let size = Vec2::new(u32::from(dims.width) as f32, u32::from(dims.height) as f32);
        let labels = measures::projected(model, size);
        let name = self
            .shell
            .browser
            .selected()
            .map_or("asset".to_owned(), |(_, v)| format!("0x{:08X}", v.instance));
        let prompt = crate::ui::path_dialog::save(cx, &std::env::current_dir().unwrap_or_default(),
            Some(&format!("{name}-render.png")),
        );
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = prompt.await else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                s.service(
                    cx,
                    move |_| {
                        let data = png(&frame, &labels).map_err(support::invalid)?;
                        sections::save_new(&path, &data).map_err(support::invalid)
                    },
                    |s, _, _| s.saved = true,
                )
            });
        })
        .detach()
    }
}
pub(super) fn png(frame: &RenderImage, labels: &[measures::Measure]) -> anyhow::Result<Vec<u8>> {
    let dims = frame.size(0);
    let mut data = frame.as_bytes(0).context("image.frame")?.to_vec();
    for pixel in data.chunks_exact_mut(4) {
        pixel.swap(0, 2)
    }
    let mut image = image::RgbaImage::from_raw(dims.width.into(), dims.height.into(), data)
        .context("image.size")?;
    measures::paint(&mut image, labels);
    let mut out = std::io::Cursor::new(vec![]);
    image.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}
fn icon(
    id: &'static str,
    name: &'static str,
    tip: &'static str,
    active: bool,
    p: Palette,
    cx: &Context<Studio>,
    action: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Stateful<Div> {
    row()
        .id(id)
        .debug_selector(move || id.into())
        .flex_none()
        .justify_center()
        .size(px(30.))
        .rounded(px(4.))
        .cursor_pointer().map(crate::ui::pressable)
        .text_color(rgb(if active { p.brand } else { p.ink }))
        .when(active, |d| d.bg(rgb(p.active)))
        .hover(move |d| d.bg(rgb(p.hover)))
        .child(
            Icon::default()
                .path(format!("lucide/{name}.svg"))
                .size(px(16.)),
        )
        .tooltip(move |w, cx| Tooltip::new(tip).rounded(crate::ui::control_radius()).build(w, cx))
        .on_click(cx.listener(move |s, _, w, cx| action(s, w, cx)))
}
fn layer_panel(model: &Panel, p: Palette, cx: &Context<Studio>) -> Stateful<Div> {
    let v = &model.viewer;
    let l = p.language;
    let mut layers = stack()
        .id("asset-layers")
        .overflow_y_scroll()
        .debug_selector(|| "asset-layer-panel".into())
        .h(px(
            10. + 30. * v.counts.iter().filter(|&&n| n > 0).count() as f32
        ))
        .absolute()
        .top(px(12.))
        .left(px(12.))
        .max_h(relative(0.86))
        .w(px(if l.0 { 173. } else { 145. }))
        .bg(rgb(p.surface))
        .border_1()
        .border_color(rgb(p.line))
        .rounded(crate::ui::control_radius())
        .p_1()
        .gap_0();
    for layer in LAYERS {
        let count = v.counts[layer as usize];
        if count == 0 {
            continue;
        }
        let on = v.on(layer);
        layers = layers.child(
            row()
                .flex_none()
                .px_2()
                .h(px(30.))
                .gap_2()
                .child(
                    Switch::new(("asset-layer", layer as usize))
                        .small()
                        .checked(on)
                        .on_click(cx.listener(move |s, value: &bool, _, cx| {
                            s.package_camera(
                                |m| {
                                    m.viewer.visible[layer as usize] = *value;
                                    if !value
                                        && m.viewer
                                            .selected
                                            .is_some_and(|i| m.viewer.units[i].layer == layer)
                                    {
                                        m.viewer.selected = None
                                    }
                                },
                                cx,
                            )
                        })),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .flex_1()
                        .text_color(rgb(if on { p.ink } else { p.muted }))
                        .child(layer.label(l)),
                )
                .when(count > 1, |d| d.child(muted(p, count.to_string()))),
        );
    }
    layers
}
pub(super) fn screen(
    s: &Studio,
    model: &Panel,
    p: Palette,
    cx: &Context<Studio>,
    stage: Stateful<Div>,
) -> Div {
    let l = p.language;
    let b = &s.shell.browser;
    let v = &model.viewer;
    let id = v
        .session
        .as_ref()
        .map(|d| &d.tgi)
        .or(v.model_id.as_ref())
        .or(b.selected.as_ref());
    let mut top = row()
        .flex_none()
        .bg(rgb(p.surface))
        .border_b_1()
        .border_color(rgb(p.line))
        .px(px(16.))
        .py(px(10.))
        .gap(px(12.))
        .flex_wrap()
        .child(
            stack()
                .min_w_0()
                .flex_1()
                .child(
                    heading(l.t("资产预览器", "Asset Viewer"))
                        .text_size(px(14.))
                        .whitespace_nowrap(),
                )
                .child(
                    muted(
                        p,
                        id.map_or_else(|| model.name.clone(), |t| format!("0x{:08X}", t.instance)),
                    )
                    .truncate(),
                ),
        );
    if v.meshes > 0 || v.counts[Layer::Props as usize] > 0 {
        let mut modes = row()
            .gap_0()
            .flex_none()
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(4.))
            .overflow_hidden();
        for (id, label, white) in [
            ("asset-default", l.t("默认", "Default"), true),
            ("asset-refined", l.t("精细", "Refined"), false),
        ] {
            let selected = model.white == white;
            modes = modes.child(
                row()
                    .id(id)
                    .debug_selector(move || id.into())
                    .h(px(24.))
                    .px(px(10.))
                    .text_size(px(11.))
                    .cursor_pointer().map(crate::ui::pressable)
                    .when(!white, |d| d.border_l_1().border_color(rgb(p.line)))
                    .text_color(rgb(if selected { p.ink } else { p.muted }))
                    .bg(rgb(if selected { p.active } else { p.surface }))
                    .hover(move |d| d.bg(rgb(p.hover)))
                    .child(label)
                    .on_click(
                        cx.listener(move |s, _, _, cx| s.package_camera(|m| m.white = white, cx)),
                    ),
            );
        }
        top = top.child(modes);
        if v.motion.available() {
            top = top.child(motion::toggle(model, p, cx));
        }
    }
    if !model.white {
        if let Some(clock) = &v.time_slider {
            let t = v.hours.unwrap_or(if model.night { 0. } else { 12. });
            top = top.child(
                row()
                    .flex_none()
                    .gap(px(6.))
                    .text_size(px(11.))
                    .text_color(rgb(p.muted))
                    .child(l.t("时段", "Time of day"))
                    .child(
                        div()
                            .w(px(110.))
                            .debug_selector(|| "asset-time-slider".into())
                            .child(Slider::new(clock)),
                    )
                    .child(div().min_w(px(34.)).child(format!(
                        "{:02}:{:02}",
                        t as i32,
                        (t.fract() * 60.) as i32
                    ))),
            );
        }
        // PropertyEditor.vue:846-895. Keep the controls independent of the
        // initial hidden decals layer, and only run clocks for visible data.
        for (id, label, on, hint, available) in [
            (
                "asset-power",
                l.t("供电", "Power"),
                v.powered,
                l.t("切换建筑供电", "Toggle building power"),
                v.facades > 0,
            ),
            (
                "asset-neon",
                l.t("动态招牌", "Animated signs"),
                v.neon,
                l.t("霓虹招牌扫掠动画", "Animate neon sign decals"),
                v.counts[Layer::Decals as usize] > 0,
            ),
            (
                "asset-particles",
                l.t("渲染 Effect", "Render effects"),
                v.particles,
                l.t(
                    "按需加载并渲染粒子效果",
                    "Load and render particles on demand",
                ),
                v.can_render_particles,
            ),
        ] {
            if !available {
                continue;
            }
            top = top.child(
                row()
                    .id(SharedString::from(format!("{id}-label")))
                    .gap(px(6.))
                    .flex_none()
                    .text_size(px(11.))
                    .text_color(rgb(p.muted))
                    .tooltip(move |w, cx| Tooltip::new(hint).rounded(crate::ui::control_radius()).build(w, cx))
                    .child(div().debug_selector(move || id.into()).child(
                        Switch::new(id).small().checked(on).on_click(cx.listener(
                            move |s, value: &bool, _, cx| {
                                s.package_camera(
                                    |m| {
                                        let v = &mut m.viewer;
                                        match id {
                                            "asset-power" => v.powered = *value,
                                            "asset-neon" => {
                                                v.neon = *value;
                                                if *value {
                                                    v.visible[Layer::Decals as usize] = true;
                                                }
                                            }
                                            _ => {
                                                v.particles = *value;
                                                if *value {
                                                    v.visible[Layer::Effects as usize] = true;
                                                    if v.playback == Playback::Unavailable {
                                                        v.playback = Playback::Idle;
                                                    }
                                                }
                                            }
                                        }
                                    },
                                    cx,
                                )
                            },
                        )),
                    ))
                    .child(label),
            );
        }
    }
    if !s.shell.working && model.frame.is_some() {
        top = top.child(icon(
            "asset-save",
            "Camera",
            l.t("导出渲染图", "Export render"),
            false,
            p,
            cx,
            |s, _, cx| s.save_asset_image(cx),
        ));
    }
    if let Some(menu) = s.model_export_menu(cx) {
        top = top.child(menu);
    }
    top = top.child(icon(
        "asset-close",
        "X",
        l.t("关闭 (Esc)", "Close (Esc)"),
        false,
        p,
        cx,
        |s, _, cx| s.close_asset_viewer(cx),
    ));
    let mut tools = row()
        .absolute()
        .top(px(12.))
        .right(px(12.))
        .gap_1()
        .bg(rgb(p.surface))
        .border_1()
        .border_color(rgb(p.line))
        .rounded(crate::ui::control_radius())
        .p_1();
    let mut lod_popup = None;
    if let Some(session) = &v.session
        && session.model_lods.iter().flatten().count() > 1
        && !s.shell.working
    {
        tools = tools.child(icon(
            "asset-lod-menu",
            "Layers",
            l.t("细节级别", "Level of detail"),
            v.lod_menu,
            p,
            cx,
            |s, _, cx| {
                if let Some(m) = &mut s.shell.browser.deck.model {
                    m.viewer.lod_menu = !m.viewer.lod_menu;
                    m.viewer.info = false;
                    m.viewer.clock = false;
                    cx.notify()
                }
            },
        ));
        if v.lod_menu {
            let list = session
                .model_lods
                .iter()
                .enumerate()
                .filter_map(|(i, view)| {
                    view.as_ref()?;
                    let session = session.clone();
                    let name = model.name.clone();
                    Some(ctl(
                        ("asset-lod", i),
                        format!("LOD{}", i + 1),
                        i == v.lod,
                        cx,
                        move |s, _, cx| {
                            let Some(m) = &mut s.shell.browser.deck.model else {
                                return;
                            };
                            m.viewer.lod_menu = false;
                            cx.notify();
                            if m.viewer.lod != i {
                                s.show_package_scene(session.clone(), i, name.clone(), cx)
                            }
                        },
                    ))
                });
            lod_popup = Some(
                row()
                    .absolute()
                    .top(px(60.))
                    .right(px(12.))
                    .gap_1()
                    .p_1()
                    .bg(rgb(p.surface))
                    .border_1()
                    .border_color(rgb(p.line))
                    .rounded(crate::ui::control_radius())
                    .children(list),
            );
        }
    }
    if !model.white {
        tools = tools.child(icon(
            "asset-time",
            "Clock",
            l.t("日夜时段", "Time of day"),
            v.clock,
            p,
            cx,
            |s, _, cx| {
                if let Some(m) = &mut s.shell.browser.deck.model {
                    m.viewer.clock = !m.viewer.clock;
                    m.viewer.lod_menu = false;
                    m.viewer.info = false;
                    cx.notify()
                }
            },
        ));
    }
    tools = tools
        .child(icon(
            "asset-info",
            "Info",
            l.t("模型信息", "Model info"),
            v.info,
            p,
            cx,
            |s, _, cx| {
                if let Some(m) = &mut s.shell.browser.deck.model {
                    m.viewer.info = !m.viewer.info;
                    m.viewer.lod_menu = false;
                    m.viewer.clock = false;
                    cx.notify()
                }
            },
        ))
        .child(icon(
            "asset-reset",
            "RotateCcw",
            l.t("复位视角", "Reset view"),
            false,
            p,
            cx,
            |s, _, cx| s.package_camera(|m| m.camera = m.home, cx),
        ));
    let mut viewport = stack()
        .relative()
        .flex_1()
        .h_full()
        .overflow_hidden()
        .child(stage);
    viewport = inspector::overlay(viewport, model, p);
    viewport = viewport.child(layer_panel(model, p, cx)).child(tools);
    if let Some(list) = lod_popup {
        viewport = viewport.child(list)
    } else if v.info {
        viewport = viewport.child(
            inspector::summary(model, p)
                .absolute()
                .right(px(12.))
                .top(px(60.))
                .w(px(262.))
                .p_3()
                .rounded(crate::ui::control_radius())
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.surface)),
        );
    } else if v.clock && !model.white {
        let time = v.hours.unwrap_or(if model.night { 0. } else { 12. });
        let mut clock = stack()
            .absolute()
            .right(px(12.))
            .top(px(60.))
            .p_2()
            .gap_2()
            .w(px(222.))
            .bg(rgb(p.surface))
            .rounded(crate::ui::control_radius())
            .border_1()
            .border_color(rgb(p.line));
        clock = clock.child(
            row()
                .justify_between()
                .child(muted(p, l.t("预览时间", "Time of day")))
                .child(ctl(
                    "asset-clock-minus",
                    "−",
                    false,
                    cx,
                    move |s, w, cx| s.set_asset_hour((time + 23.5) % 24., w, cx),
                ))
                .child(format!(
                    "{:02}:{:02}",
                    time as i32,
                    (time.fract() * 60.) as i32
                ))
                .child(ctl("asset-clock-plus", "+", false, cx, move |s, w, cx| {
                    s.set_asset_hour((time + 0.5) % 24., w, cx)
                })),
        );
        clock = clock.child(
            row().gap_1().flex_wrap().children(
                [
                    (6., l.t("清晨", "Dawn")),
                    (12., l.t("正午", "Noon")),
                    (19., l.t("黄昏", "Dusk")),
                    (22., l.t("夜间", "Night")),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (hour, name))| {
                    ctl(
                        ("asset-time-preset", i),
                        name,
                        time == hour,
                        cx,
                        move |s, w, cx| s.set_asset_hour(hour, w, cx),
                    )
                }),
            ),
        );
        viewport = viewport.child(clock)
    }
    let selected = v.selected.and_then(|i| v.units.get(i)).map_or_else(
        || l.t("未选中", "Nothing selected").to_owned(),
        |unit| format!("{} #{}", unit.layer.label(l), unit.index + 1),
    );
    let mut footer = row()
        .min_h(px(28.))
        .flex_none()
        .gap_2()
        .px_3()
        .flex_wrap()
        .bg(rgb(p.surface))
        .border_t_1()
        .border_color(rgb(p.line))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(selected),
        )
        .child(muted(p, "·"))
        .child(muted(
            p,
            if v.meshes > 0 {
                l.t("模型已加载", "Model loaded")
            } else {
                l.t("模型缺失", "Model missing")
            },
        ))
        .child(muted(p, "·"));
    for (layer, count) in v.status_counts() {
        footer = footer.child(muted(p, format!("{} {count}", layer.label(l))));
    }
    footer = footer.child(div().flex_1());
    if v.effects_active(model.white) {
        match v.playback {
            Playback::Loading => {
                footer = footer.child(muted(p, l.t("正在加载粒子效果数据", "Loading particles…")))
            }
            Playback::Ready if v.limited => {
                footer = footer.child(muted(
                    p,
                    l.t(
                        "部分 Effect 使用简化预览",
                        "Some effects use a simplified preview",
                    ),
                ));
            }
            Playback::Unavailable => {
                footer = footer.child(
                    muted(
                        p,
                        l.t(
                            "粒子效果未加载，可关闭后重试",
                            "Particles unavailable. Toggle to retry.",
                        ),
                    )
                    .text_color(rgb(p.danger)),
                )
            }
            _ => {}
        }
    }
    if s.shell.working || model.frame.is_none() {
        footer = footer.child(muted(p, l.t("正在处理…", "Working…")))
    } else if s.saved {
        footer = footer.child(muted(p, l.t("已保存", "Saved")))
    }
    if let Some([w, h]) = model.requested {
        footer = footer
            .child(muted(p, format!("{w} × {h}    {:.1} ms", v.last_ms)).font_family("Consolas"));
    }
    stack()
        .size_full()
        .child(top)
        .when_some(s.failed.as_deref(), |d, e| d.child(crate::ui::feedback::banner(p, e)))
        .when(v.motion.enabled(), |d| {
            d.child(motion::controls(model, p, cx))
        })
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(viewport)
                .child(inspector::panel(s, model, p, cx)),
        )
        .child(footer)
}

#[cfg(test)]
mod tests {
    use super::{Arc, Camera, Layer, RenderImage, Unit, Vec2, Vec3, Viewer, png, point, px};
    #[test]
    fn package_viewer_layer_identity_and_hidden_hit_testing() {
        let mut v = Viewer::default();
        v.counts = [1, 1, 1, 0, 16, 7, 13, 0, 0];
        assert_eq!(v.status_counts().map(|(_, n)| n), [0, 7, 16, 13, 0, 0]);
        v.measurement = Some((point(px(50.), px(36.)), [640., 400.]));
        v.logical = Vec2::new(640., 400.);
        v.extent = 42.;
        for (i, name) in [
            "props:6", "paths", "decals", "effects", "lights", "spawners",
        ]
        .into_iter()
        .enumerate()
        {
            let layer = Layer::family(name).unwrap();
            v.units.push(Unit {
                index: i,
                layer,
                location: Vec3::ZERO,
                basis: [0.; 9],
                resolved_prop: false,
            });
            v.visible[layer as usize] = true;
        }
        for i in 0..=6 {
            v.pick(point(px(370.), px(236.)), Camera::default());
            assert_eq!(v.selected, (i < 6).then_some(i));
            if i < 6 {
                v.visible[v.units[i].layer as usize] = false
            }
        }
        assert!(Layer::family("unrecognized").is_none());
    }
    #[test]
    fn package_viewer_cone_hit_respects_depth_visibility_and_fitted_frame() {
        use glam::{Mat3, Mat4};
        let mut v = Viewer::default();
        let origin = point(px(50.), px(36.));
        v.logical = Vec2::new(800., 640.);
        v.measurement = Some((origin, v.logical.to_array()));
        v.extent = 10.;
        v.visible = [true; 9];
        let eye = Vec3::new(0., -12., 7.);
        let vp = Mat4::orthographic_rh(-5., 5., -3.125, 3.125, 0.1, 50.)
            * Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Z)
            * Mat4::from_scale(Vec3::splat(v.extent));
        let mut frame = super::Frame {
            vp,
            size: Vec2::new(1600., 1000.),
            white: false,
        };
        v.painted = Some(frame);
        // Same projection. The back marker is listed first, the front prop
        // is a mesh outside white mode, and the effect can become a particle.
        for (i, layer) in [Layer::Spawners, Layer::Effects, Layer::Props]
            .into_iter()
            .enumerate()
        {
            v.units.push(Unit {
                index: i,
                layer,
                location: eye * (i as f32 - 1.) * 0.2,
                basis: Mat3::IDENTITY.to_cols_array(),
                resolved_prop: layer == Layer::Props,
            });
        }
        for p in [Vec3::new(0.65, 0., 1.9), Vec3::new(0.9, 0., 2.5)] {
            let q = vp.project_point3(p / v.extent).truncate();
            let xy = v.logical * 0.5 + q * Vec2::new(400., -250.);
            let mouse = origin + point(px(xy.x), px(xy.y));
            v.pick(mouse, Camera::default());
            assert_eq!(v.selected, Some(1));
            frame.white = true;
            v.painted = Some(frame);
            v.pick(mouse, Camera::default());
            assert_eq!(v.selected, Some(2));
            frame.white = false;
            v.painted = Some(frame);
            v.resolved_effects.push(true);
            v.pick(mouse, Camera::default());
            assert_eq!(v.selected, Some(0));
            v.visible[Layer::Spawners as usize] = false;
            v.pick(mouse, Camera::default());
            assert_eq!(v.selected, None);
            v.visible[Layer::Spawners as usize] = true;
            v.resolved_effects.clear();
        }
    }
    #[test]
    fn package_viewer_capture_preserves_format_and_non_square_size() {
        let bgra =
            image::RgbaImage::from_raw(2, 1, vec![255, 38, 0, 185, 0, 41, 255, 255]).unwrap();
        let frame = Arc::new(RenderImage::new(vec![image::Frame::new(bgra)]));
        let bytes = png(&frame, &[]).unwrap();
        let pixels = image::load_from_memory(&bytes).unwrap().into_rgba8();
        assert_eq!(pixels.dimensions(), (2, 1));
        assert_eq!(pixels.as_raw(), &[0, 38, 255, 185, 255, 41, 0, 255]);
    }
}
#[cfg(all(
    test,
    feature = "overview-tests",
    feature = "shell-smoke",
    debug_assertions
))]
mod headless {
    use super::{
        Camera, Layer, Locale, Page, Palette, Panel, Studio, Unit, Vec3, Viewer, apply_controls,
    };
    use gpui::{AppContext, TestAppContext, px, size};
    fn test_panel() -> Panel {
        let mut camera = Camera::default();
        camera.pitch = 0.86;
        camera.zoom = 1.12;
        let mut viewer = Viewer {
            extent: 52.,
            visible: [true; 9],
            counts: [1; 9],
            meshes: 2,
            triangles: 100,
            bounds: Some([Vec3::splat(-0.25), Vec3::splat(0.25)]),
            ..Viewer::default()
        };
        viewer.units.push(Unit {
            index: 0,
            layer: Layer::Props,
            location: Vec3::ZERO,
            basis: glam::Mat3::IDENTITY.to_cols_array(),
            resolved_prop: false,
        });
        let mut m = Panel {
            road_status: None,
            mesh_light: None,
            vehicle_slots: None,
            camera,
            home: Camera::default(),
            origin: None,
            serial: std::sync::Arc::new(()),
            engine: None,
            frame: None,
            requested: Some([347, 419]),
            white: true,
            night: false,
            drag: None,
            pending: false,
            name: "Test · 资源".into(),
            viewer,
        };
        m.expand();
        m
    }
    #[test]
    fn building_motion_switch_autoplays_stops_and_resets_on_close() {
        let mut app = TestAppContext::single();
        app.update(|cx| {
            gpui_component::init(cx);
            apply_controls(Palette::new(Locale(false), true), cx)
        });
        let mut handle = None;
        let (_, cx) = app.add_window_view(|w, cx| {
            let view = cx.new(|cx| {
                let mut s = Studio::new(w, cx);
                s.smoke = true;
                s.shell.page = Page::Packages;
                let mut m = test_panel();
                m.viewer.motion.test_clip();
                s.shell.browser.deck.model = Some(m);
                s
            });
            handle = Some(view.clone());
            gpui_component::Root::new(view, w, cx)
        });
        let view = handle.unwrap();
        cx.simulate_resize(size(px(1270.), px(795.)));
        cx.run_until_parked();
        for active in [true, false, true] {
            let bounds = cx.debug_bounds("asset-building-animation").unwrap();
            cx.simulate_click(bounds.center(), Default::default());
            cx.run_until_parked();
            cx.update(|_, cx| {
                let model = view.read(cx).shell.browser.deck.model.as_ref().unwrap();
                assert_eq!(model.viewer.motion.enabled(), active);
                assert_eq!(model.viewer.animate(model.white), active);
            })
        }
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let model = view.read(cx).shell.browser.deck.model.as_ref().unwrap();
            assert!(!model.viewer.motion.enabled() && !model.viewer.animate(model.white));
        })
    }

    #[test]
    fn package_asset_viewer_esc_close_and_reset_restore_inline_pose() {
        for english in [false, true] {
            let mut app = TestAppContext::single();
            app.update(|cx| {
                gpui_component::init(cx);
                apply_controls(Palette::new(Locale(english), true), cx)
            });
            let mut handle = None;
            let (_, cx) = app.add_window_view(|w, cx| {
                let view = cx.new(|cx| {
                    let mut s = Studio::new(w, cx);
                    s.smoke = true;
                    s.shell.page = Page::Packages;
                    s.shell.browser.deck.model = Some(test_panel());
                    s
                });
                handle = Some(view.clone());
                gpui_component::Root::new(view, w, cx)
            });
            let view = handle.unwrap();
            cx.simulate_resize(size(px(1270.), px(795.)));
            cx.run_until_parked();
            assert!(cx.debug_bounds("asset-save").is_none());
            assert!(cx.debug_bounds("asset-blend").is_none());
            let layers = cx.debug_bounds("asset-layer-panel").unwrap();
            assert!(layers.size.height >= px(270.), "{layers:?}");
            let mouse = cx.update(|_, cx| {
                let m = view.read(cx).shell.browser.deck.model.as_ref().unwrap();
                let v = &m.viewer;
                let (origin, _) = v.measurement.unwrap();
                let at = |p| super::project(m.camera, v.logical, p / v.extent).unwrap() * v.logical;
                let body = at(Vec3::new(0.3, 0., 2.25));
                assert!((body - at(Vec3::ZERO)).length() > 16.);
                origin + gpui::point(px(body.x), px(body.y))
            });
            cx.simulate_click(mouse, Default::default());
            cx.run_until_parked();
            cx.update(|_, cx| {
                let m = view.read(cx).shell.browser.deck.model.as_ref().unwrap();
                assert_eq!(m.viewer.selected, Some(0));
            });
            let reset = cx.debug_bounds("asset-reset").unwrap();
            cx.simulate_click(reset.center(), Default::default());
            cx.run_until_parked();
            cx.update(|_, cx| {
                let s = view.read(cx);
                assert!(s.asset_viewer_open());
                let m = s.shell.browser.deck.model.as_ref().unwrap();
                assert_eq!(m.camera.zoom, Camera::default().zoom);
                assert!(!m.viewer.on(Layer::Decals));
                assert_ne!(m.requested, Some([347, 419]));
            });
            let refined = cx.debug_bounds("asset-refined").unwrap();
            cx.simulate_click(refined.center(), Default::default());
            assert!(cx.debug_bounds("asset-relief").is_none());
            assert!(cx.debug_bounds("asset-neon").is_some());
            let signs = cx.debug_bounds("asset-neon").unwrap();
            cx.simulate_click(signs.center(), Default::default());
            cx.update(|_, cx| {
                let m = view.read(cx).shell.browser.deck.model.as_ref().unwrap();
                assert!(!m.white && m.viewer.neon && m.viewer.on(Layer::Decals));
                assert!(
                    !m.viewer.animate(false),
                    "no active SDF, no background loop"
                );
            });
            if english {
                let close = cx.debug_bounds("asset-close").unwrap();
                cx.simulate_click(close.center(), Default::default());
            } else {
                cx.simulate_keystrokes("escape")
            }
            cx.run_until_parked();
            cx.update(|_, cx| {
                let s = view.read(cx);
                assert!(!s.asset_viewer_open());
                let m = s.shell.browser.deck.model.as_ref().unwrap();
                assert_eq!(m.camera.zoom, 1.12);
                assert!(m.viewer.on(Layer::Decals));
                assert_eq!(m.camera.pitch, 0.86);
                assert_eq!(m.requested, Some([347, 419]));
                assert_eq!(s.shell.page, Page::Packages);
            });
            cx.update(|_, cx| {
                view.update(cx, |s, cx| {
                    let mut from_card = test_panel();
                    from_card.viewer.direct = true;
                    s.shell.browser.deck.model = Some(from_card);
                    s.close_asset_viewer(cx);
                    assert!(s.shell.browser.deck.model.is_none());
                    let mut switched = test_panel();
                    switched.viewer.lod = 2;
                    switched.viewer.original_lod = Some(Box::new(test_panel()));
                    s.shell.browser.deck.model = Some(switched);
                    s.close_asset_viewer(cx);
                    let original = s.shell.browser.deck.model.as_ref().unwrap();
                    assert_eq!(original.viewer.lod, 0);
                    assert_eq!(original.requested, Some([347, 419]));
                })
            });
        }
    }
}
