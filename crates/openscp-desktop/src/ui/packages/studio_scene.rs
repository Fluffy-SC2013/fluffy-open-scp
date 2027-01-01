//! Mod Studio uses the package viewer's exact DBPF resolver, material and Lot
//! pipelines. A single in-flight render per stage coalesces resize/drag events.
use super::*;
use glam::Mat4;
use serde_json::Value;
use std::sync::Mutex;
#[path = "studio_building.rs"]
mod building;
pub use building::BuildingDisplay;
#[path = "studio_asset_export.rs"]
mod asset_export;
#[path = "studio_draft.rs"]
mod draft;
#[path = "studio_lens.rs"]
mod effects;
#[path = "studio_hit.rs"]
mod hit;
pub(super) use hit::cone_depth;
#[path = "studio_updates.rs"]
mod updates;
pub use asset_export::AssetExport;
#[cfg(all(
    test,
    feature = "shell-smoke",
    feature = "overview-tests",
    debug_assertions
))]
#[path = "studio_project_tests.rs"]
mod tests;

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Station(Option<u64>, String),
    Building(PathBuf, Arc<Vec<u8>>, Value, bool),
    Property(PathBuf, [u32; 3], bool),
    Road(String, Value),
    Lot(Arc<studio_tools::raster::lot_preview::Snapshot>),
}
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct View {
    pub yaw: f32,
    pub pan: Vec2,
    pub pitch: f32,
    pub zoom: f32,
    pub lens: Option<Lens>,
    pub light: Option<[f32; 3]>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    pub distance: f32,
    pub near: f32,
    pub far: f32,
    pub fov: f32,
    pub motion: f32,
    pub previous_yaw: Option<f32>,
    pub focus: [f32; 5],
    pub auto: Option<[f32; 11]>,
}
#[derive(Clone, Debug, PartialEq)]
struct Request(Source, View, [u32; 2], Option<BuildingDisplay>);
#[derive(Default)]
struct State {
    frame_origin: Vec2,
    frame_size: Vec2,
    last: Option<Request>,
    logical: Vec2,
    scene: Option<Box<Renderer>>,
    native: Option<draft::Native>,
    running: bool,
    // Match the annotations to the last presented frame while the worker
    // temporarily owns the renderer.
    dimensions: Option<(Camera, f32, Option<[Vec3; 2]>, Option<[Vec3; 3]>)>,
    moving_until: Option<std::time::Instant>,
    animated: bool,
    playback: building::Playback,
    frames: u64,
    elapsed_ms: f64,
    native_schema: Option<Arc<Value>>,
    camera: Option<(Mat4, f32)>,
    animated_mesh: Option<Arc<Vec<[Vec3; 3]>>>,
    picks: Option<Arc<hit::Picking>>,
    painted_white: bool,
    painted_effects: Vec<bool>,
    samples: std::collections::VecDeque<(f64, f64)>,
    painted: Option<std::time::Instant>,
    load_times: std::collections::VecDeque<f64>,
    gpu_name: String,
    frame_stats: crate::gpu::FrameStats,
    model_counts: Option<(usize, usize, usize)>,
    span: Option<[f64; 2]>,
    frame: Option<Arc<RenderImage>>,
    error: Option<String>,
}
#[derive(Default)]
pub struct Stage(Arc<Mutex<State>>);
impl Stage {
    pub fn frame_origin(&self) -> Vec2 {
        self.0.lock().unwrap().frame_origin
    }
    /// The last presented image uses ObjectFit::Contain, including while a
    /// differently sized target is pending. Pointer units are logical pixels.
    pub fn image_rect(&self) -> (Vec2, Vec2) {
        let state = self.0.lock().unwrap();
        let size = state.frame_size;
        let Some(image) = &state.frame else {
            return (state.frame_origin, size);
        };
        let dims = image.size(0);
        let source = Vec2::new(u32::from(dims.width) as f32, u32::from(dims.height) as f32);
        let fitted = source * (size / source).min_element();
        (state.frame_origin + (size - fitted) * 0.5, fitted)
    }
    #[cfg(all(windows, feature = "shell-smoke", debug_assertions))]
    pub fn path_test_target(&self, point: Vec3) -> Vec2 {
        let state = self.0.lock().unwrap();
        let (m, extent) = state.camera.unwrap();
        let ndc = m.project_point3(point / extent);
        let target = state.frame_origin + state.logical * Vec2::new(1. + ndc.x, 1. - ndc.y) * 0.5;
        eprintln!(
            "Stage {:?} {:?} project {point:?} -> {ndc:?} -> {target:?}",
            state.frame_origin, state.logical
        );
        target
    }

    #[cfg(all(
        test,
        feature = "overview-tests",
        feature = "shell-smoke",
        debug_assertions
    ))]
    pub(in crate::ui::shell) fn lot_test_pixels(&self) -> Vec<u8> {
        let state = self.0.lock().unwrap();
        assert!(state.error.is_none(), "{:?}", state.error);
        state.frame.as_ref().unwrap().as_bytes(0).unwrap().to_vec()
    }
    /// Actual target dimensions and completion state for the building inspector.
    #[cfg(all(feature = "shell-smoke", debug_assertions))]
    pub fn loads(&self) -> usize {
        self.0.lock().unwrap().load_times.len()
    }
    pub fn model_span(&self) -> Option<[f64; 2]> {
        self.0.lock().ok()?.span
    }
    pub fn frame_metrics(&self) -> (Option<[u32; 2]>, bool) {
        let state = self.0.lock().unwrap();
        (
            state.last.as_ref().map(|r| r.2),
            state.frame.is_some() && state.error.is_none(),
        )
    }

    pub fn frame_stats(&self) -> crate::gpu::FrameStats {
        self.0.lock().unwrap().frame_stats
    }

    pub fn model_info(&self) -> Option<(usize, usize, usize)> {
        let state = self.0.lock().ok()?;
        if let Some(stats) = state.model_counts {
            return Some(stats);
        }
        let doc = &state.scene.as_ref()?.scene.editor.doc;
        let model = match &doc.content {
            Content::Mesh(m) => m,
            Content::Scene {
                building: Some(m), ..
            } => m.as_ref(),
            _ => return None,
        };
        Some((
            model.vertices.len() / 3,
            model.parts.len(),
            model.parts.iter().filter(|m| m.texture.is_some()).count(),
        ))
    }
    /// The viewport and the package inspector share the same projection
    /// and dimensions. Reuse the existing GPU target and model bounds.
    pub fn building_dimensions(&self, root: Div, p: Palette, facing: usize) -> Div {
        let state = self.0.lock().unwrap();
        let Some(Request(Source::Building(_, _, fields, _), _, [width, height], _)) =
            state.last.as_ref()
        else {
            return root;
        };
        let Some((camera, extent, bounds, axes)) = state.dimensions else {
            return root;
        };
        let mut viewer = Viewer::default();
        viewer.logical = state.logical;
        viewer.visible[asset::Layer::Dimensions as usize] = true;
        viewer.extent = extent;
        viewer.bounds = bounds;
        viewer.floor_axes = axes.or_else(|| draft_lot_axes(&fields["lotSize"]));
        let panel = Panel {
            viewer,
            camera,
            home: camera,
            engine: None,
            frame: None,
            requested: None,
            white: false,
            night: false,
            origin: None,
            serial: Arc::new(()),
            drag: None,
            pending: false,
            name: String::new(),
            road_status: None,
            mesh_light: None,
            vehicle_slots: None,
        };
        measures::overlay_style(
            root,
            &panel,
            Vec2::new(*width as f32, *height as f32),
            p,
            Some(facing),
        )
    }

    pub fn camera_busy(&self) -> bool {
        self.0.lock().unwrap().running
    }

    pub fn reset(&mut self, cx: &mut Context<Studio>) {
        if let Some(frame) = self.0.lock().unwrap().frame.take() {
            resource_preview::release_image(frame, cx)
        }
        *self = Self::default();
    }

    pub fn show(&self, source: Source, view: View, p: Palette, cx: &Context<Studio>) -> Div {
        self.show_with_display(source, view, None, p, cx)
    }
    pub fn show_with_display(
        &self,
        source: Source,
        view: View,
        display: Option<BuildingDisplay>,
        p: Palette,
        cx: &Context<Studio>,
    ) -> Div {
        let owner = cx.weak_entity();
        let handle = Arc::downgrade(&self.0);
        let measure = canvas(
            |_, _, _| (),
            move |b, _, w, cx| {
                let size = dimensions(
                    [b.size.width.into(), b.size.height.into()],
                    w.scale_factor(),
                );
                if size[0] < 2 || size[1] < 2 {
                    return;
                }
                let logical = Vec2::new(b.size.width.into(), b.size.height.into());
                let Some(slot) = handle.upgrade() else {
                    return;
                };
                let mut state = slot.lock().unwrap();
                // Use the actual image container, including its window offset.
                // Reflow may move it without scheduling a GPU frame.
                state.frame_origin = Vec2::new(b.origin.x.into(), b.origin.y.into());
                state.frame_size = logical;
                if state.running {
                    return;
                }
                let mut size = size;
                if view.lens.is_none()
                    && matches!(source, Source::Building(..) | Source::Property(..))
                {
                    if state
                        .last
                        .as_ref()
                        .is_some_and(|r| r.1 != view && r.0 == source)
                    {
                        let schedule = state.moving_until.is_none();
                        state.moving_until =
                            Some(std::time::Instant::now() + std::time::Duration::from_millis(130));
                        if schedule {
                            let stage = handle.clone();
                            let owner = owner.clone();
                            cx.spawn(async move |cx| {
                                loop {
                                    let Some(until) =
                                        stage.upgrade().and_then(|s| s.lock().ok()?.moving_until)
                                    else {
                                        break;
                                    };
                                    cx.background_executor()
                                        .timer(
                                            until.saturating_duration_since(
                                                std::time::Instant::now(),
                                            ),
                                        )
                                        .await;
                                    let Some(stage) = stage.upgrade() else {
                                        break;
                                    };
                                    if stage.lock().unwrap().moving_until == Some(until) {
                                        stage.lock().unwrap().moving_until = None;
                                        let _ = owner.update(cx, |_, cx| cx.notify());
                                        break;
                                    }
                                }
                            })
                            .detach();
                        }
                    }
                    if state.moving_until.is_some() {
                        size = orbit_size(size);
                    }
                }
                let request = Request(source, view, size, display);
                if !state.animated && state.last.as_ref() == Some(&request) {
                    return;
                }
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |s, cx| {
                        let (Some(app), Some(slot)) = (s.shell.services.clone(), handle.upgrade())
                        else {
                            return;
                        };
                        let gpu = s.gpu.clone();
                        let mut state = slot.lock().unwrap();
                        if state.running
                            || (!state.animated && state.last.as_ref() == Some(&request))
                        {
                            return;
                        }
                        state.running = true;
                        state.animated = false;
                        if request.3.is_some_and(|d| d.refined && d.particles)
                            && state.playback == building::Playback::Off
                        {
                            state.playback = building::Playback::Loading;
                        }
                        // The old renderer owns the model, GPU buffers and atlas.
                        // Transfer it to the worker even for a full reload. Dropping
                        // it inside this UI lock can stall input for several seconds.
                        let prior = state.scene.take();
                        let unchanged = state.error.is_none() && state.last.as_ref().is_some_and(|r| r.0 == request.0);
                        let patch = !unchanged && state.last.as_ref().is_some_and(|r| r.0.same_workbench(&request.0));
                        let workbench = matches!(&request.0, Source::Building(..));
                        if prior.is_none() || !(unchanged || patch) {
                            state.native_schema = None;
                            state.camera = None;
                            state.dimensions = None;
                            state.animated_mesh = None;
                            state.picks = None;
                            state.model_counts = None;
                            state.frame_stats = Default::default();
                            // Preserve the presented image while recomputing an
                            // edited building. It is retired only when the new
                            // frame is ready, so a slow layout cannot blink.
                            let same_building = matches!((&state.last, &request.0),
                                (Some(Request(Source::Building(old, ..), ..)), Source::Building(new, ..)) if old == new);
                            if !same_building && let Some(frame) = state.frame.take() {
                                resource_preview::release_image(frame, cx);
                            }
                        }
                        state.logical = logical;
                        state.last = Some(request.clone());
                        state.error = None;
                        let mut native = state.native.take();
                        let prior_picks = state.picks.clone();
                        let task = cx.background_executor().spawn(async move {
                            let started = std::time::Instant::now();
                            let mut scene = prior;
                            let patched = if patch && let Some(v) = scene.as_mut() {
                                match v.refresh_units(&app, &request.0) {
                                    Ok(changes) => changes,
                                    Err(error) => return Ok(Err((scene, error))),
                                }
                            } else {
                                updates::Changes::default()
                            };
                            if !unchanged && !patch {
                                drop(scene.take());
                            }
                            let start = scene.is_none().then_some(started);
                            let mut scene = match scene {
                                Some(v) => v,
                                None => {
                                    let gpu = match gpu {
                                        Some(gpu) => gpu,
                                        None => Gpu::new().await?,
                                    };
                                    Box::new(Renderer::load(
                                        app.clone(),
                                        gpu,
                                        request.0,
                                        &mut native,
                                    )?)
                                }
                            };
                            if let Some(display) = request.3 {
                                scene.apply_display(&app, display);
                            }
                            let picks = (start.is_some() || patched.guides || patched.model || patched.props)
                                .then(|| {
                                    if !scene.scene.editor.asset_preview { return None; }
                                    hit::Picking::updated(&scene.scene.editor.doc, prior_picks.as_deref(), &patched).map(Arc::new)
                                });
                            let mesh = (workbench && (start.is_some() || patched.model)).then(|| scene.pick_mesh());
                            let load_ms = start.map(|start| start.elapsed().as_secs_f64() * 1000.);
                            let started = std::time::Instant::now();
                            let rendered = match scene.paint(request.1, request.2) {
                                Ok(image) => image,
                                Err(error) if workbench => return Ok(Err((Some(scene),error))),
                                Err(error) => return Err(error),
                            };
                            let ms = started.elapsed().as_secs_f64() * 1000.;
                            Ok::<_, anyhow::Error>(Ok((scene, rendered, native, ms, load_ms, picks, mesh)))
                        });
                        cx.spawn(async move |this, cx| {
                            let result = task.await;
                            let _ = this.update(cx, |s, cx| {
                                let Some(slot) = handle.upgrade() else { return };
                                let mut state = slot.lock().unwrap();
                                state.running = false;
                                match result {
                                    Ok(Err((scene, error))) => {
                                        // A malformed draft must not evict the last good scene.
                                        state.scene = scene;
                                        state.error = Some(error.to_string());
                                    }
                                    Ok(Ok((scene, image, native, ms, load_ms, picks, mesh))) => {
                                        #[cfg(feature="shell-smoke")]
                                        if std::env::var_os("OPENSCP_LIGHT_SMOKE").is_some() {
                                            eprintln!("Studio frame: reload {load_ms:?} ms, draw {ms:.1} ms");
                                        }
                                        if let Some(picks) = picks {
                                            state.picks = picks;
                                        }
                                        if let Some(mesh) = &mesh {
                                            state.animated_mesh = mesh.clone();
                                        }
                                        state.painted_white = scene.scene.editor.white_model;
                                        state.painted_effects.clear();
                                        if scene.scene.editor.effect_playback
                                            && let Some(e) = &scene.scene.effects
                                        {
                                            state.painted_effects.extend_from_slice(&e.resolved);
                                        }
                                        state.animated = scene.scene.editor.neon_anim
                                            || scene.scene.editor.effect_playback;
                                        state.playback = scene.playback;
                                        state.frames += 1;
                                        state.elapsed_ms = ms;
                                        if state.samples.len() >= 120 {
                                            state.samples.pop_front();
                                        }
                                        let now = std::time::Instant::now();
                                        let gap = state
                                            .painted
                                            .replace(now)
                                            .map_or(0., |prev| (now - prev).as_secs_f64() * 1000.);
                                        state.samples.push_back((ms, gap));
                                        state.frame_stats = scene.scene.painter.frame_stats;
                                        if let Some(load) = load_ms {
                                            if state.load_times.len() >= 24 {
                                                state.load_times.pop_front();
                                            }
                                            state.load_times.push_back(load);
                                            state.gpu_name =
                                                scene.scene.gpu.adapter.get_info().name;
                                        }
                                        if load_ms.is_some() || mesh.is_some() {
                                            let doc = &scene.scene.editor.doc;
                                            if let Content::Scene {
                                                building: Some(model),
                                                ..
                                            } = &doc.content
                                            {
                                                state.model_counts = Some((
                                                    model.vertices.len() / 3,
                                                    model.parts.len(),
                                                    model
                                                        .parts
                                                        .iter()
                                                        .filter(|m| m.texture.is_some())
                                                        .count(),
                                                ));
                                            }
                                        }
                                        state.native_schema = scene.native_schema.clone();
                                        let edit = &scene.scene.editor;
                                        let dims = image.size(0);
                                        let viewport = Vec2::new(
                                            u32::from(dims.width) as f32,
                                            u32::from(dims.height) as f32,
                                        );
                                        state.camera =
                                            Some((edit.camera.matrix(viewport), edit.doc.extent));
                                        let axes = match &edit.doc.content {
                                            Content::Scene { floor: Some(f), .. } => {
                                                Some(f.axes.map(|v| Vec3::from_slice(&v)))
                                            }
                                            _ => None,
                                        };
                                        state.dimensions = Some((
                                            edit.camera,
                                            edit.doc.extent,
                                            scene.building_bounds,
                                            axes,
                                        ));
                                        state.span = scene.span;
                                        state.native = native;
                                        s.gpu.get_or_insert_with(|| scene.scene.gpu.clone());
                                        state.scene = Some(scene);
                                        if let Some(old) = state.frame.replace(image) {
                                            resource_preview::release_image(old, cx)
                                        }
                                    }
                                    Err(e) => {
                                        if let Some(old) = state.frame.take() {
                                            resource_preview::release_image(old, cx);
                                        }
                                        state.playback = building::Playback::Unavailable;
                                        state.camera = None;
                                        state.animated_mesh = None;
                                        state.picks = None;
                                        state.dimensions = None;
                                        state.error = Some(e.to_string());
                                    }
                                }
                                cx.notify();
                            });
                        })
                        .detach()
                    });
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full();
        let state = self.0.lock().unwrap();
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(rgb(p.bg))
            .flex()
            .items_center()
            .justify_center()
            .child(measure)
            .when_some(state.frame.clone(), |d, frame| {
                d.child(img(frame).size_full().object_fit(ObjectFit::Contain))
            })
            .when(state.frame.is_none() || state.error.is_some(), |d| {
                if let Some(reason) = &state.error {
                    d.child(
                        muted(
                            p,
                            format!(
                                "{} · {}",
                                p.language.t(
                                    "预览不可用，请检查原版资源包",
                                    "Preview unavailable. Check the game packages"
                                ),
                                crate::ui::feedback::message(reason, p.language)
                            ),
                        )
                        .p_2()
                        .text_color(rgb(p.danger)),
                    )
                } else {
                    d.child(model_loading::logo(p))
                }
            })
    }
}
// Keep the readback and GPUI upload bounded while orbiting high-DPI views.
// The settle timer asks for the original physical size even after wheel input.
fn orbit_size([w, h]: [u32; 2]) -> [u32; 2] {
    let scale = (614400. / (w as f32 * h as f32).max(1.)).sqrt().min(1.);
    [w, h].map(|v| (v as f32 * scale).round().max(2.) as u32)
}

fn draft_lot_axes(size: &Value) -> Option<[Vec3; 3]> {
    let [width, depth] = serde_json::from_value::<[f32; 2]>(size.clone()).ok()?;
    (width.is_finite() && depth.is_finite() && width > 0. && depth > 0.).then_some([
        Vec3::X * width,
        Vec3::Y * depth,
        Vec3::ZERO,
    ])
}
#[cfg(test)]
mod dimension_tests {
    #[test]
    fn studio_dimensions_follow_lot_before_ground_binding() {
        let axes = super::draft_lot_axes(&serde_json::json!([73, 72])).unwrap();
        assert_eq!([axes[0].length(), axes[1].length()], [73., 72.]);
        assert!(super::draft_lot_axes(&serde_json::json!([0, 72])).is_none());
        assert!(super::draft_lot_axes(&serde_json::Value::Null).is_none());
    }
}
fn fit_workbench(c: &mut Camera, bounds: [Vec3; 2], view: Vec2) {
    let m = c.matrix(view.max(Vec2::ONE));
    let mut peak = 0f32;
    for i in 0..8 {
        let p = Vec3::new(
            bounds[i & 1].x,
            bounds[(i >> 1) & 1].y,
            bounds[(i >> 2) & 1].z,
        );
        peak = peak.max(m.project_point3(p).truncate().abs().max_element());
    }
    if peak.is_finite() && peak > 0.0001 {
        c.zoom *= (0.83 / peak).clamp(0.5, 3.);
    }
}
struct Renderer {
    workbench: bool,
    ground_revision: u64,
    scene: Scene,
    building_bounds: Option<[Vec3; 2]>,
    center: Vec3,
    ground: f32,
    previous: Option<Mat4>,
    effects: Option<effects::Effects>,
    playback: building::Playback,
    package_dir: Option<String>,
    native_schema: Option<Arc<Value>>,
    span: Option<[f64; 2]>,
}
fn service_error(e: CommandError) -> anyhow::Error {
    anyhow::anyhow!(error_text(e))
}
impl Renderer {
    fn load(
        app: Arc<Services>,
        gpu: Gpu,
        source: Source,
        native: &mut Option<draft::Native>,
    ) -> Result<Self> {
        let ground_only = matches!(&source, Source::Lot(_));
        let ground_white = matches!(&source,Source::Lot(snapshot) if !snapshot.refined);
        let building =
            ground_only || matches!(&source, Source::Building(..) | Source::Property(..));
        let night = matches!(
            &source,
            Source::Building(_, _, _, true) | Source::Property(_, _, true)
        );
        let workbench = matches!(&source, Source::Building(..));
        let ground_revision = match &source {
            Source::Building(_, _, fields, _) => {
                fields["groundRevision"].as_u64().unwrap_or_default()
            }
            _ => 0,
        };
        let hidden = match &source {
            Source::Building(_, _, fields, _) => (
                fields["previewHideModel"] == true,
                fields["previewHideLot"] == true,
            ),
            _ => (false, false),
        };
        let mut package_dir = None;
        let mut native_schema = None;
        let doc = match source {
            Source::Lot(snapshot) => snapshot.document()?,
            Source::Building(root, revision, data, _) => {
                let path = data["gameDirectory"]
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| {
                        app.block_on(service::settings::settings_get(&app.state))
                            .ok()
                            .and_then(|s| s.game_data_path)
                    });
                package_dir = path.clone();
                let mut doc = crate::document::Document::workbench_preview(
                    &root,
                    &revision,
                    &data,
                    path.as_deref().map(std::path::Path::new),
                )?;
                crate::scene_floor::attach(
                    &mut doc,
                    &root,
                    Some(&app),
                    path.as_deref().unwrap_or_default(),
                    &Default::default(),
                );
                building::attach_decals(&app, &mut doc);
                doc
            }
            Source::Property(path, [type_id, group, instance], _) => {
                package_dir = path.parent().map(|p| p.display().to_string());
                // A fresh editor handle keeps the user's open package tabs independent.
                let opened = app
                    .block_on(package::open_package(
                        &app.state,
                        package::OpenPackageRequest {
                            path: path.display().to_string(),
                        },
                    ))
                    .map_err(service_error)?;
                let handle = opened.package.package_id;
                let loaded = (|| -> Result<_> {
                    let prepared = asset_scene::read(
                        app.clone(),
                        handle,
                        Tgi {
                            type_id,
                            group,
                            instance,
                        },
                        &[],
                    )
                    .map_err(service_error)?;
                    let session = &prepared.session;
                    native_schema = asset_export::schema(session).ok().map(Arc::new);
                    asset_scene::load(&app, handle, session, asset_scene::first_lod(session))
                })();
                app.block_on(package::close_package(&app.state, handle))
                    .map_err(service_error)?;
                loaded?
            }
            Source::Station(anchor, path) => {
                let path = PathBuf::from(path);
                let game =
                    if anchor.is_none() && path.with_file_name("SimCity_Game.package").is_file() {
                        studio_tools::scope::acquire(
                            &app,
                            path.parent().unwrap().display().to_string(),
                            false,
                            |scope| {
                                app.block_on(service::city_camera::city_camera_preview_packages(
                                    &app.state,
                                    scope.packages.first().map(|p| p.package_id),
                                ))
                            },
                        )
                    } else {
                        app.block_on(service::city_camera::city_camera_preview_packages(
                            &app.state, anchor,
                        ))
                    }
                    .map_err(service_error)?;
                let prepared = asset_scene::read(
                    app.clone(),
                    game,
                    Tgi {
                        type_id: 0x00b1b104,
                        group: 0x40e1c000,
                        instance: 0xe917279c,
                    },
                    &[],
                )
                .map_err(service_error)?;
                let session = &prepared.session;
                let doc = asset_scene::load(&app, game, session, asset_scene::first_lod(session))?;
                ensure!(
                    matches!(
                        &doc.content,
                        Content::Scene {
                            building: Some(_),
                            ..
                        }
                    ),
                    "mesh.missing"
                );
                doc
            }
            Source::Road(project, s) => {
                let recipe = s["recipe"].as_str().context("road_schema_invalid")?;
                let draft = s["draft"].as_array();
                let (id, mut assets) = draft::appearance(native, &project, &s, || {
                    Ok(app
                        .block_on(
                            service::road_appearance_preview::read_road_recipe_appearance(
                                &app.state,
                                project.clone(),
                                s["gamePackage"].as_str().unwrap_or_default().to_owned(),
                                serde_json::from_value(s["recipe"].clone())?,
                                s["future"] == true,
                                serde_json::from_value(s["streetlights"].clone())?,
                                serde_json::from_value(s["composition"].clone())?,
                                Some(draft.is_some()),
                                s["structure"].as_str().map(str::to_owned),
                                s["scriptsPackage"].as_str().map(str::to_owned),
                            ),
                        )
                        .map_err(service_error)?)
                })?;
                if let Some(parts) = draft
                    && recipe != "dirt"
                {
                    draft::compose(&mut assets, id, recipe, parts)?;
                }
                properties::road::document(assets, id)?
            }
        };
        let bounds = Viewer::from_document(&doc).bounds;
        let span = if building {
            bounds.map(|[lo, hi]| {
                let dims = (hi - lo) * doc.extent;
                [dims.x as f64, dims.y as f64]
            })
        } else {
            None
        };
        let center = bounds.map_or(Vec3::ZERO, |[a, b]| (a + b) * 0.5);
        let ground = match &doc.content {
            Content::Scene {
                floor: Some(floor), ..
            } => floor.axes[2][2] / doc.extent,
            _ => bounds.map_or(0., |b| b[0].z),
        };
        let building_bounds = if building {
            crate::gpu::preview_bounds(&doc, bounds)
        } else {
            None
        };
        let mut scene = Scene::new(gpu, doc, bounds)?;
        // Reuse the package viewer's ground grid for building workbenches.
        scene.editor.asset_preview = building;
        if ground_only {
            scene.editor.white_model = ground_white;
            scene.editor.show_ground = true;
        }
        if hidden.0 {
            scene.editor.show_building = false;
        }
        if hidden.1 {
            scene.editor.show_ground = false;
        }
        scene.editor.show_units = building;
        scene.editor.time_of_day = if night { 22. } else { 12. };
        scene.editor.relief = !ground_white;
        Ok(Self {
            workbench,
            ground_revision,
            scene,
            building_bounds,
            center,
            ground,
            previous: None,
            effects: None,
            playback: building::Playback::Off,
            package_dir,
            native_schema,
            span,
        })
    }

    fn paint(&mut self, v: View, size: [u32; 2]) -> Result<Arc<RenderImage>> {
        let scene = &mut self.scene;
        let Some(lens) = v.lens else {
            scene.editor.preview_light = v.light.map(|[a, e, _]| [a, e]);
            scene.editor.preview_brightness = v.light.map_or(1., |v| v[2]);
            let c = &mut scene.editor.camera;
            *c = Camera::framed(&scene.editor.doc, true);
            if let Some(bounds) = self.building_bounds {
                // ThreeViewer.frameContent uses the model and the Lot, not the
                // world origin. Reuse the package viewer's asset framing.
                c.frame_asset(bounds);
                if self.workbench {
                    // Fit once in the reset orientation. Orbit must not change
                    // the user's zoom when a different wall comes into view.
                    fit_workbench(c, bounds, Vec2::new(size[0] as f32, size[1] as f32));
                }
            }
            c.yaw += v.yaw;
            c.pitch = (c.pitch + v.pitch).clamp(0., 1.55);
            c.zoom *= v.zoom.exp();
            c.pan = v.pan;
            return scene.paint(size);
        };
        let extent = scene.editor.doc.extent;
        let aspect = size[0] as f32 / size[1] as f32;
        let (sn, cs) = v.pitch.to_radians().sin_cos();
        let run = cs * lens.distance / extent;
        let rise = sn * lens.distance / extent;
        let z = (self.center.z + rise).max(self.ground + 1.7 / extent);
        let pivot = Vec3::new(self.center.x, self.center.y, z - rise) + v.pan.extend(0.) / extent;
        let projection = Mat4::perspective_rh(
            lens.fov.to_radians(),
            aspect,
            lens.near / extent,
            lens.far / extent,
        );
        let pose = |angle: f32| {
            let (y, x) = angle.sin_cos();
            let eye = pivot + Vec3::new(run * x, run * y, rise);
            let view = Mat4::look_to_rh(eye, Vec3::new(-cs * x, -cs * y, -sn), Vec3::Z);
            (projection * view, eye)
        };
        let (matrix, eye) = pose(v.yaw);
        ensure!(
            matrix.is_finite() && matrix.inverse().is_finite(),
            "camera_edit_invalid"
        );
        let previous = lens
            .previous_yaw
            .map(|yaw| pose(yaw).0)
            .or(self.previous)
            .unwrap_or(matrix);
        self.previous = Some(matrix);
        scene.painter.camera_projection = Some((matrix, eye));
        if scene.target.as_ref().is_none_or(|t| t.dimensions != size) {
            scene.target = Some(Target::new(&scene.gpu, size));
            self.effects = None;
        }
        let fx = self.effects.get_or_insert_with(|| {
            effects::Effects::new(&scene.gpu, size, scene.painter.sample_count())
        });
        scene
            .painter
            .draw(&scene.gpu, &mut scene.editor, size, &fx.input)?;
        let depth = scene.painter.workbench_depth().context("camera.depth")?;
        let target = &scene.target.as_ref().unwrap().view;
        let focus = effects::focus(lens, (z - self.ground) * extent, v.pitch, aspect);
        fx.apply(
            &scene.gpu,
            target,
            depth,
            lens,
            focus,
            previous * matrix.inverse(),
        );
        scene.read_pixels()
    }
}

#[cfg(test)]
mod building_test {
    use super::{Arc, Gpu, PathBuf, Renderer, Services, Source, View, service};
    use std::fs;
    #[test]
    #[ignore = "requires a native LOTM and DirectX 12"]
    fn studio_building_day_night_preview() {
        render_model(false);
    }

    #[test]
    #[ignore = "requires a native LOTM and DirectX 12"]
    fn studio_white_orbit_preview() {
        render_model(true);
    }

    #[test]
    fn studio_orbit_preserves_aspect_and_small_views() {
        assert_eq!(super::orbit_size([1536, 1024]), [960, 640]);
        assert_eq!(super::orbit_size([360, 640]), [360, 640]);
    }

    fn render_model(orbit: bool) {
        let model = PathBuf::from(std::env::var_os("OPENSCP_STUDIO_MODEL").unwrap());
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(
                std::env::var_os("OPENSCP_PREVIEW_TEST_DIR")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("../../tmp/gpui-studio-assets-20261230")),
            )
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        drop(sc_store::Store::open(root.join("openscp.db")).unwrap());
        let app = Arc::new(
            Services::open(service::Paths {
                local: root.clone(),
                roaming: root.clone(),
                resources: root.clone(),
            })
            .unwrap(),
        );
        fs::copy(&model, root.join("preview.lotm")).unwrap();
        let gpu = pollster::block_on(Gpu::new()).unwrap();
        let mut previous = None;
        for night in [false, true] {
            let data =
                serde_json::json!({"source":"lotm","assetPath":"preview.lotm","lotSize":[32,32]});
            let source = Source::Building(root.clone(), Arc::new(vec![]), data, night);
            let mut stage = Renderer::load(app.clone(), gpu.clone(), source, &mut None).unwrap();
            assert!(
                stage.scene.editor.asset_preview,
                "studio building must use the package grid"
            );
            if orbit {
                stage.scene.editor.white_model = true;
                for size in [[1536, 1024], [960, 640]] {
                    let mut times = vec![];
                    for i in 0..13 {
                        let before = std::time::Instant::now();
                        let image = stage
                            .paint(
                                View {
                                    yaw: i as f32 * 0.01,
                                    zoom: 0.48,
                                    pitch: -0.18,
                                    ..View::default()
                                },
                                size,
                            )
                            .unwrap();
                        if i > 0 {
                            times.push(before.elapsed().as_micros());
                        }
                        if i == 0 {
                            let mut rgba = image.as_bytes(0).unwrap().to_vec();
                            for pixel in rgba.chunks_exact_mut(4) {
                                pixel.swap(0, 2);
                            }
                            image::save_buffer(
                                root.join(format!("orbit-{}.png", size[0])),
                                &rgba,
                                size[0],
                                size[1],
                                image::ColorType::Rgba8,
                            )
                            .unwrap();
                        }
                    }
                    times.sort();
                    eprintln!("orbit {size:?} median {} us", times[6]);
                }
                assert!(
                    stage
                        .building_hit(glam::Vec2::ZERO, glam::Vec2::new(960., 640.))
                        .is_some()
                );
                eprintln!("{}", root.display());
                return;
            }
            let image = stage.paint(View::default(), [720, 660]).unwrap();
            if !night {
                let turned = stage
                    .paint(
                        View {
                            light: Some([205., 60., 0.4]),
                            ..Default::default()
                        },
                        [720, 660],
                    )
                    .unwrap();
                assert!(image.as_bytes(0).unwrap() != turned.as_bytes(0).unwrap());
            }
            let hit = (-4..=4).find_map(|i| {
                stage.building_hit(
                    glam::Vec2::new(0., i as f32 * 0.1),
                    glam::Vec2::new(720., 660.),
                )
            });
            let [pos, normal] = hit.expect("the framed model must be pickable");
            assert!(pos.is_finite() && normal.is_normalized());
            let bytes = image.as_bytes(0).unwrap();
            // The grid fills the bottom half of the viewport. Count only
            // pixels covered by the model, with identical camera and light.
            stage.scene.editor.show_building = false;
            let empty = stage.paint(View::default(), [720, 660]).unwrap();
            let mut coverage = 0;
            let mut limits = [usize::MAX, 0];
            for (index, (a, b)) in bytes
                .chunks_exact(4)
                .zip(empty.as_bytes(0).unwrap().chunks_exact(4))
                .enumerate()
            {
                if a != b {
                    coverage += 1;
                    limits[0] = limits[0].min(index / 720);
                    limits[1] = limits[1].max(index / 720);
                }
            }
            assert!(coverage > 2500, "{coverage}");
            assert!(
                ((limits[0] + limits[1]) / 2).abs_diff(330) < 56,
                "building frame {limits:?}"
            );
            let path = root.join(if night { "night.png" } else { "day.png" });
            let mut rgba = bytes.to_vec();
            for pixel in rgba.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
            image::save_buffer(&path, &rgba, 720, 660, image::ColorType::Rgba8).unwrap();
            eprintln!("{} {coverage} pixels", path.display());
            if let Some(old) = previous {
                assert!(old != rgba);
            }
            previous = Some(rgba);
        }
    }
}
