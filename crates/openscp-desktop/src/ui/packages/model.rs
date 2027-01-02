//! The inline viewer uses the same material resolver and WGPU painter as
//! the editor. Upload once and coalesce drag events during readback.
use super::*;
use crate::gpu::Painter;
use anyhow::{Context as _, Result, ensure};
use wgpu as w;
#[path = "actor_motion.rs"]
pub(super) mod actor_motion;
#[path = "asset.rs"]
mod asset;
#[path = "asset_inspector.rs"]
mod inspector;
#[path = "asset_dimensions.rs"]
mod measures;
#[path = "building_motion.rs"]
mod motion;
use asset::Viewer;
#[path = "studio_scene.rs"]
pub(in crate::ui::shell) mod studio_scene;

// Match the measured GPUI stage, not the whole right column. Alignment is
// applied to the COPY pitch only, never to the camera aspect or display size.
// Keep very large monitors within the region viewer's render-pixel budget.
pub(super) fn dimensions(logical: [f32; 2], scale: f32) -> [u32; 2] {
    let [width, height] = logical.map(|n| if n.is_finite() { n.max(0.) } else { 0. });
    let scale = if scale.is_finite() && scale > 0. {
        scale
    } else {
        1.
    };
    let scale = scale
        .min(4096. / width.max(height).max(1.))
        .min((2560. * 1800. / (width * height).max(1.)).sqrt());
    [width, height].map(|v| (v * scale).round().max(1.) as u32)
}
fn pitch(width: u32) -> u32 {
    (width * 4).next_multiple_of(w::COPY_BYTES_PER_ROW_ALIGNMENT)
}
fn compact_rows(bytes: &[u8], [width, height]: [u32; 2]) -> Vec<u8> {
    let stride = pitch(width) as usize;
    let row = width as usize * 4;
    if row == stride {
        return bytes.to_vec();
    }
    let mut out = Vec::with_capacity(row * height as usize);
    for src in bytes.chunks_exact(stride).take(height as usize) {
        out.extend_from_slice(&src[..row]);
    }
    out
}
fn update_size(current: &mut Option<[u32; 2]>, size: [u32; 2]) -> bool {
    if *current == Some(size) {
        return false;
    }
    *current = Some(size);
    true
}
struct Target {
    dimensions: [u32; 2],
    texture: w::Texture,
    view: w::TextureView,
    staging: w::Buffer,
}
impl Target {
    fn new(gpu: &Gpu, dimensions: [u32; 2]) -> Self {
        let [width, height] = dimensions;
        // Painter owns the editor's MSAA color/depth attachments and resolves
        // to this single-sampled texture. Camera changes reuse all attachments.
        let texture = gpu.device.create_texture(&w::TextureDescriptor {
            label: Some("package-preview"),
            size: w::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format: w::TextureFormat::Bgra8UnormSrgb,
            usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let staging = gpu.device.create_buffer(&w::BufferDescriptor {
            label: Some("package-preview-readback"),
            size: u64::from(pitch(width)) * u64::from(height),
            usage: w::BufferUsages::MAP_READ | w::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            dimensions,
            texture,
            view,
            staging,
        }
    }
}
struct Scene {
    gpu: Gpu,
    painter: Painter,
    editor: Editor,
    target: Option<Target>,
    effects: Option<asset_scene::Effects>,
    animator: Option<motion::Animator>,
    actor: Option<actor_motion::ActorMotion>,
    pose: motion::Pose,
}
pub(super) struct Panel {
    engine: Option<Box<Scene>>,
    frame: Option<Arc<RenderImage>>,
    requested: Option<[u32; 2]>,
    pub(super) camera: Camera,
    pub(super) home: Camera,
    pub(super) white: bool,
    night: bool,
    drag: Option<Point<Pixels>>,
    origin: Option<Point<Pixels>>,
    serial: Arc<()>,
    viewer: Viewer,
    pending: bool,
    pub(super) name: String,
    pub(super) road_status: Option<(f32, usize)>,
    pub(super) mesh_light: Option<[Entity<crate::ui::shell::slider::SliderState>; 2]>,
    pub(super) vehicle_slots: Option<properties::slots::vehicle_export::Slots>,
}
impl Scene {
    fn new(gpu: Gpu, doc: document::Document, bounds: Option<[Vec3; 2]>) -> Result<Self> {
        let painter = gpu.prepare_preview(&doc, bounds)?;
        let mut editor = Editor::new(doc);
        editor.geometry_dirty = false;
        editor.dirty = None;
        Ok(Self {
            gpu,
            painter,
            editor,
            target: None,
            effects: None,
            animator: None,
            actor: None,
            pose: None,
        })
    }
    fn paint(&mut self, dimensions: [u32; 2]) -> Result<Arc<RenderImage>> {
        if self
            .target
            .as_ref()
            .is_none_or(|t| t.dimensions != dimensions)
        {
            self.target = Some(Target::new(&self.gpu, dimensions));
        }
        let target = self.target.as_ref().context("texture.size")?;
        if let Some(actor) = &mut self.actor {
            actor.render(self.pose, &self.editor.doc, &self.gpu, &mut self.painter);
        }
        if let Some(animation) = &mut self.animator {
            animation.render(self.pose, &self.editor.doc, &self.gpu, &mut self.painter);
        }
        if let Some(effects) = &mut self.effects {
            effects.update(&self.editor, &self.gpu, &mut self.painter);
        }
        self.painter
            .draw(&self.gpu, &mut self.editor, dimensions, &target.view)?;
        self.read_pixels()
    }
    fn read_pixels(&self) -> Result<Arc<RenderImage>> {
        let target = self.target.as_ref().context("texture.size")?;
        let [width,height] = target.dimensions;
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            target.texture.as_image_copy(),
            w::TexelCopyBufferInfo {
                buffer: &target.staging,
                layout: w::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(pitch(width)),
                    rows_per_image: Some(height),
                },
            },
            target.texture.size(),
        );
        let submitted = self.gpu.queue.submit([encoder.finish()]);
        let data = self.gpu.read_preview_buffer(submitted, &target.staging, |bytes| {
            compact_rows(bytes, target.dimensions)
        })?;
        let frame = image::RgbaImage::from_raw(width, height, data).context("texture.size")?;
        Ok(Arc::new(RenderImage::new(vec![image::Frame::new(frame)])))
    }
}
fn retain_section(doc: &mut document::Document, source: &[u8], number: u32) -> Result<()> {
    let Content::Mesh(mesh) = &mut doc.content else {
        anyhow::bail!("mesh.missing")
    };
    let file = rw4::Rw4File::parse(source)?;
    let mut ordinal = 0;
    let mut found = false;
    for s in file.sections_of_type(rw4::SectionType::MESH) {
        let value = file.decode_mesh(source, s.number)?;
        if !value.is_exportable() || value.triangles.is_empty() {
            continue;
        }
        if s.number == number {
            found = true;
            break;
        }
        ordinal += 1;
    }
    ensure!(found && ordinal < mesh.parts.len(), "mesh.section");
    let mut part = mesh.parts.swap_remove(ordinal);
    let vertices = mesh.vertices.get(part.range.start as usize..part.range.end as usize)
        .context("mesh.index")?;
    let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    for v in vertices {
        let p = Vec3::from_array(v.pos);
        lo = lo.min(p);
        hi = hi.max(p);
    }
    let center = (lo + hi) * 0.5;
    let span = (hi - lo).max_element() * 1.45;
    ensure!(span.is_finite() && span > 0., "mesh.position");
    let mut radius = 0f32;
    let vertices: Vec<_> = vertices
        .iter()
        .copied()
        .map(|mut v| {
            let p = (Vec3::from_array(v.pos) - center) / span;
            radius = radius.max(p.length_squared());
            v.pos = p.to_array();
            v
        })
        .collect();
    part.range = 0..vertices.len() as u32;
    mesh.vertices = vertices;
    mesh.parts = vec![part];
    mesh.radius = radius.sqrt();
    doc.extent *= span;
    Ok(())
}
impl Panel {
    #[cfg(all(test, feature = "overview-tests", feature = "shell-smoke", debug_assertions))]
    pub(super) fn test_frame_png(&self) -> Vec<u8> {
        asset::png(self.frame.as_ref().expect("rendered preview"), &[]).unwrap()
    }
    pub(super) fn gpu(&self) -> Option<Gpu> {
        self.engine.as_ref().map(|e| e.gpu.clone())
    }
    pub(super) fn export_target(
        &self,
        linked: &[(String, package::LodModelRef)],
        package_id: u64,
    ) -> Option<package::LodModelRef> {
        if let Some(session) = &self.viewer.session {
            return session.model_lods.get(self.viewer.lod)?.clone();
        }
        let id = self.viewer.model_id.as_ref()?;
        if let Some(package_id) = self.viewer.model_package {
            return Some(package::LodModelRef {
                package_id,
                tgi: id.clone(),
            });
        }
        Some(
            linked
                .iter()
                .find(|(_, target)| target.tgi == *id)
                .map(|(_, target)| target.clone())
                .unwrap_or_else(|| package::LodModelRef {
                    package_id,
                    tgi: id.clone(),
                }),
        )
    }

    pub(super) fn from_doc(
        gpu: Option<Gpu>,
        doc: document::Document,
        name: String,
    ) -> Result<Self> {
        ensure!(
            doc.has_models() || matches!(doc.content, Content::Scene { .. }),
            "mesh.missing"
        );
        let viewer = Viewer::from_document(&doc);
        let vehicle_slots = properties::slots::vehicle_export::Slots::from_doc(&doc);
        let gpu = match gpu {
            Some(g) => g,
            None => pollster::block_on(Gpu::new())?,
        };
        let combined = crate::gpu::preview_bounds(&doc, viewer.bounds);
        let engine = Box::new(Scene::new(gpu, doc, viewer.bounds)?);
        let mut camera = engine.editor.camera;
        if let Some(bounds) = combined {
            camera.frame_asset(bounds)
        } else if !engine.editor.doc.has_models() {
            camera.yaw = 0.6;
            camera.pitch = 0.92;
            camera.perspective = true
        }
        Ok(Self {
            engine: Some(engine),
            vehicle_slots,
            road_status: None,
            mesh_light: None,
            frame: None,
            requested: None,
            home: camera,
            camera,
            white: false,
            night: false,
            origin: None,
            serial: Arc::new(()),
            viewer,
            drag: None,
            pending: false,
            name,
        })
    }
    pub(super) fn open(
        a: &Services,
        gpu: Option<Gpu>,
        model: package::LodModelRef,
        section: Option<u32>,
        name: String,
    ) -> Result<Self> {
        let file = a
            .package(model.package_id)
            .map_err(|e| anyhow::anyhow!(error_text(e)))?;
        let id: dbpf::ResourceId = model.tgi.into();
        let i = file
            .entries()
            .iter()
            .position(|r| r.id == id)
            .context("entry.index")?;
        let mut doc = document::entry_with_state(&file, i, Some(&a.state))?;
        // The export target is the entire RW4, even when previewing one section.
        // A single visible material may only cover part of the exported model.
        let full_slots = section.map(|_| properties::slots::vehicle_export::Slots::from_doc(&doc));
        if let Some(n) = section {
            retain_section(&mut doc, &file.read(&file.entries()[i])?, n)?;
        }
        let mut panel = Self::from_doc(gpu, doc, name)?;
        if let Some(slots) = full_slots {
            panel.vehicle_slots = slots;
        }
        panel.viewer.model_package = Some(model.package_id);
        panel.viewer.model_id = Some(Tgi {
            type_id: id.type_id,
            group: id.group,
            instance: id.instance,
        });
        Ok(panel)
    }
    pub(super) fn release(self, cx: &mut Context<Studio>) {
        self.viewer.release(cx);
        if let Some(frame) = self.frame {
            resource_preview::release_image(frame, cx)
        }
    }
}
impl Studio {
    pub(super) fn show_package_model(
        &mut self,
        target: package::LodModelRef,
        section: Option<u32>,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let gpu = self.gpu.clone();
        let token = self.shell.browser.deck.generation;
        self.load_preview(
            false,
            None,
            cx,
            move |a| Panel::open(a, gpu, target, section, name).map_err(support::invalid),
            move |s, mut m, cx| {
                if s.shell.browser.deck.generation == token {
                    if section.is_some() {
                        m.init_mesh_light(cx);
                    }
                    if s.gpu.is_none() {
                        s.gpu = m.engine.as_ref().map(|e| e.gpu.clone())
                    }
                    if let Some(old) = s.shell.browser.deck.model.replace(m) {
                        old.release(cx)
                    }
                }
            },
        )
    }
    pub(super) fn package_camera(&mut self, op: impl FnOnce(&mut Panel), cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.shell.browser.deck.model else {
            return;
        };
        op(viewer);
        self.ensure_package_effects(cx);
        self.render_package_camera(cx);
        cx.notify()
    }
    fn render_package_camera(&mut self, cx: &mut Context<Self>) {
        let light = self.shell.browser.deck.prop.vehicle_light(cx);
        let token = self.shell.browser.deck.generation;
        let Some(viewer) = &mut self.shell.browser.deck.model else {
            return;
        };
        let Some(dimensions) = viewer.requested else {
            return;
        };
        let Some(mut scene) = viewer.engine.take() else {
            viewer.pending = viewer.viewer.frame_error.is_none();
            return;
        };
        viewer.pending = false;
        if let Some(effects) = viewer.viewer.new_effects.take() {
            scene.effects = Some(effects);
        }
        scene.pose = viewer.viewer.motion.sample();
        scene.editor.camera = viewer.camera;
        scene.editor.white_model = viewer.white;
        scene.editor.preview_light = viewer
            .mesh_light_angles(cx)
            .or(light)
            .filter(|_| !viewer.viewer.expanded());
        viewer.viewer.apply(&mut scene.editor, viewer.night);
        let serial = viewer.serial.clone();
        let started = std::time::Instant::now();
        let job = preview_job::spawn(
            cx,
            preview_job::FRAME,
            self.shell.browser.selected.as_ref(),
            move || {
                let result = scene.paint(dimensions);
                if result.is_err() {
                    // A failed readback may leave a pending mapping on this target.
                    scene.target = None;
                }
                Ok((scene, result))
            },
        );
        cx.spawn(async move |this, cx| {
            let outcome = job.await;
            let _ = this.update(cx, |s, cx| {
                let deck = &mut s.shell.browser.deck;
                if deck.generation != token {
                    return;
                }
                let Some(view) = &mut deck.model else { return };
                let (scene, result) = match outcome {
                    Ok((scene, result)) => (scene, result.map_err(|e| {
                        preview_job::frame_error(s.shell.browser.selected.as_ref(), e)
                    })),
                    Err(error) => {
                        // A panicked or expired worker no longer owns a reusable scene.
                        // Never put it back into a newly selected model or LOD.
                        let failed = if Arc::ptr_eq(&view.serial, &serial) {
                            Some(view)
                        } else {
                            view.viewer.original_lod.as_deref_mut()
                                .filter(|cached| Arc::ptr_eq(&cached.serial, &serial))
                        };
                        if let Some(panel) = failed {
                            panel.pending = false;
                            panel.viewer.frame_error = Some(error_text(error));
                            cx.notify();
                        }
                        return;
                    }
                };
                if !Arc::ptr_eq(&view.serial, &serial) {
                    if let Some(cached) = &mut view.viewer.original_lod
                        && Arc::ptr_eq(&cached.serial, &serial)
                        && cached.engine.is_none()
                    {
                        cached.engine = Some(scene);
                    }
                    return;
                }
                if view.engine.is_some() {
                    return;
                }
                if result.is_ok() && view.requested == Some(dimensions) {
                    let size = Vec2::new(dimensions[0] as f32, dimensions[1] as f32);
                    view.viewer.record_frame(&scene, size);
                }
                view.engine = Some(scene);
                view.viewer.rendered(started.elapsed());
                let animated =
                    result.is_ok() && view.viewer.animate(view.white) && deck.loading.is_none();
                match result {
                    Ok(frame) => {
                        view.viewer.frame_error = None;
                        if view.requested == Some(dimensions)
                            && let Some(old) = view.frame.replace(frame)
                        {
                            resource_preview::release_image(old, cx);
                        }
                    }
                    Err(e) => {
                        view.pending = false;
                        view.viewer.frame_error = Some(error_text(e));
                    }
                }
                if view.pending {
                    s.render_package_camera(cx)
                } else if animated {
                    let delay = Duration::from_millis(33).saturating_sub(started.elapsed());
                    let frames = view.viewer.frames;
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(delay).await;
                        let _ = this.update(cx, |s, cx| {
                            if s.shell.page == Page::Packages
                                && s.shell.browser.deck.loading.is_none()
                                && let Some(m) = &s.shell.browser.deck.model
                                && Arc::ptr_eq(&serial, &m.serial)
                                && m.engine.is_some()
                                && m.viewer.frames == frames
                                && m.viewer.animate(m.white)
                            {
                                s.render_package_camera(cx)
                            }
                        });
                    })
                    .detach()
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn package_stage(&self, m: &Panel, p: Palette, cx: &Context<Self>) -> Stateful<Div> {
        let serial = m.serial.clone();
        let expanded = m.viewer.expanded();
        let token = self.shell.browser.deck.generation;
        let owner = cx.weak_entity();
        let requested = m.requested;
        let measured = m.viewer.measurement;
        let measure = canvas(
            |_, _, _| (),
            move |bounds, _, w, cx| {
                let logical = [f32::from(bounds.size.width), f32::from(bounds.size.height)];
                if logical.iter().any(|&v| v <= 0.) {
                    return;
                }
                let size = dimensions(logical, w.scale_factor());
                let origin = bounds.origin;
                if requested == Some(size) && measured == Some((origin, logical)) {
                    return;
                }
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |s, cx| {
                        if s.shell.page != Page::Packages
                            || s.shell.browser.deck.generation != token
                        {
                            return;
                        }
                        let Some(panel) = &mut s.shell.browser.deck.model else {
                            return;
                        };
                        if !Arc::ptr_eq(&serial, &panel.serial)
                            || expanded != panel.viewer.expanded()
                        {
                            return;
                        }
                        panel.viewer.measurement = Some((origin, logical));
                        panel.viewer.logical = Vec2::from_array(logical);
                        if update_size(&mut panel.requested, size) {
                            s.render_package_camera(cx)
                        }
                    });
                });
            },
        )
        .absolute()
        .size_full();
        let mut stage = div()
            .id("pkg-model-canvas")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .relative()
            .overflow_hidden()
            .bg(rgb(p.bg))
            .cursor(CursorStyle::Crosshair)
            .child(measure)
            .when(m.frame.is_none() && m.viewer.frame_error.is_none(), |d| {
                d.child(model_loading::logo(p))
            })
            .when_some(m.frame.clone(), |d, image| {
                d.child(img(image).size_full().object_fit(ObjectFit::Contain))
            })
            .when_some(m.viewer.frame_error.as_ref(), |d, error| {
                d.child(crate::ui::feedback::banner(p, error).absolute().top_0().left_0())
            })
            .when_some(
                m.road_status.filter(|_| m.frame.is_some() && !expanded),
                |d, (depth, count)| {
                    d.when(count > 0, |d| {
                        d.child(
                            muted(
                                p,
                                if p.language.0 {
                                    format!("Some road components could not be resolved ({count}).")
                                } else {
                                    format!("部分道路组件无法解析（{count} 项）。")
                                },
                            )
                            .absolute()
                            .top(px(8.))
                            .left(px(10.))
                            .right(px(10.)),
                        )
                    })
                    .when(depth > 0., |d| {
                        d.child(
                            muted(
                                p,
                                if p.language.0 {
                                    format!("Example terrain: {depth:.1} m below the path")
                                } else {
                                    format!("示例地面：低于路径 {depth:.1} 米")
                                },
                            )
                            .absolute()
                            .bottom(px(8.))
                            .left(px(10.))
                            .right(px(10.))
                            .bg(rgb(p.surface))
                            .rounded(px(4.))
                            .px_2()
                            .py(px(3.)),
                        )
                    })
                },
            )
            .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                cx.stop_propagation();
                let delta: f32 = e.delta.pixel_delta(px(28.)).y.into();
                s.package_camera(|v| v.camera.zoom_at(Vec2::ZERO, delta), cx);
            }))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                let Some(view) = s.shell.browser.deck.model.as_ref() else {
                    return;
                };
                let Some(start) = view.drag else {
                    return;
                };
                if !matches!(
                    e.pressed_button,
                    Some(MouseButton::Left | MouseButton::Middle | MouseButton::Right)
                ) {
                    return;
                }
                let x = f32::from(e.position.x - start.x);
                let y = f32::from(e.position.y - start.y);
                // A small hand movement during a click must not orbit the scene.
                if view.viewer.expanded()
                    && view.origin.is_some()
                    && e.pressed_button == Some(MouseButton::Left)
                    && x * x + y * y < 16.
                {
                    return;
                }
                s.package_camera(
                    |v| {
                        v.drag = Some(e.position);
                        v.origin = None;
                        let pan = e.pressed_button != Some(MouseButton::Left) || e.modifiers.shift;
                        drag_camera(&mut v.camera, Vec2::new(x, y), pan, v.viewer.logical);
                    },
                    cx,
                )
            }));
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            stage = stage
                .on_mouse_down(
                    button,
                    cx.listener(|s, e: &MouseDownEvent, _, _| {
                        if let Some(v) = &mut s.shell.browser.deck.model {
                            v.origin = Some(e.position);
                            v.drag = Some(e.position)
                        }
                    }),
                )
                .on_mouse_up(
                    button,
                    cx.listener(|s, e: &MouseUpEvent, _, cx| {
                        if let Some(v) = &mut s.shell.browser.deck.model {
                            if let Some(origin) = v.origin.take()
                                && e.button == MouseButton::Left
                                && v.viewer.expanded()
                            {
                                v.viewer.pick(origin, v.camera);
                                cx.notify();
                            }
                            v.drag = None
                        }
                    }),
                )
                .on_mouse_up_out(
                    button,
                    cx.listener(|s, _, _, _| {
                        if let Some(v) = &mut s.shell.browser.deck.model {
                            v.drag = None
                        }
                    }),
                );
        }
        stage
    }
    pub(in crate::ui::shell) fn package_model(&self, p: Palette, cx: &Context<Self>) -> Div {
        let l = p.language;
        if let Some(loading) = &self.shell.browser.deck.loading {
            return loading.display(p, cx);
        }
        let Some(m) = &self.shell.browser.deck.model else {
            return stack();
        };
        let stage = self.package_stage(m, p, cx);
        if m.viewer.expanded() {
            return asset::screen(self, m, p, cx, stage);
        }
        stack()
            .flex_1()
            .child(
                deck::toolbar(p)
                    .child(ctl(
                        "pkg-model-back",
                        l.t("返回", "Back"),
                        false,
                        cx,
                        |s, _, cx| {
                            let d = &mut s.shell.browser.deck;
                            if let Some(view) = d.model.take() {
                                view.release(cx)
                            }
                            d.generation = d.generation.wrapping_add(1);
                            cx.notify();
                        },
                    ).debug_selector(|| "pkg-model-back".into()))
                    .child(deck::title(p, m.name.clone()).min_w_0().flex_1().truncate())
                    .child(
                        ctl(
                            "pkg-model-expand",
                            l.t("全屏", "Fullscreen"),
                            false,
                            cx,
                            |s, w, cx| s.expand_package_model(w, cx),
                        )
                        .debug_selector(|| "asset-open".into()),
                    ),
            )
            .child(
                deck::toolbar(p)
                    .child(ctl(
                        "pkg-model-material",
                        l.t("精细", "Detailed"),
                        !m.white,
                        cx,
                        |s, _, cx| s.package_camera(|v| v.white = false, cx),
                    ))
                    .child(ctl(
                        "pkg-model-white",
                        l.t("白模", "White"),
                        m.white,
                        cx,
                        |s, _, cx| s.package_camera(|v| v.white = true, cx),
                    ))
                    .when(!m.white, |d| {
                        d.child(ctl(
                            "pkg-model-night",
                            if m.night {
                                l.t("日间", "Day")
                            } else {
                                l.t("夜间", "Night")
                            },
                            false,
                            cx,
                            |s, _, cx| s.package_camera(|v| v.night = !v.night, cx),
                        ))
                    })
                    .when(m.viewer.motion.available(), |d| {
                        d.child(motion::toggle(m, p, cx))
                    })
                    .child(ctl(
                        "pkg-model-home",
                        l.t("复位", "Reset"),
                        false,
                        cx,
                        |s, _, cx| s.package_camera(|v| v.camera = v.home, cx),
                    )),
            )
            .when(m.viewer.motion.enabled(), |d| {
                d.child(motion::controls(m, p, cx))
            })
            .children(m.mesh_light_controls(p))
            .child(stage)
            .child(
                muted(
                    p,
                    l.t(
                        "左键旋转 · 右键平移 · 滚轮缩放",
                        "Drag to orbit · Right drag to pan · Scroll to zoom",
                    ),
                )
                .flex_none()
                .p_2(),
            )
    }
}

// ThreeViewer.orbit uses 0.6 degrees per CSS pixel and decreases polar
// angle on a downward drag. The native view is Z-up; yaw rotates the scene.
fn drag_camera(camera: &mut Camera, delta: Vec2, pan: bool, logical: Vec2) {
    if pan {
        camera.pan += 2. * delta * Vec2::new(1., -1.) / logical.max(Vec2::ONE);
    } else {
        let radians = 0.6f32.to_radians();
        camera.yaw += delta.x * radians;
        camera.pitch = (camera.pitch - delta.y * radians).clamp(0.02, std::f32::consts::PI - 0.02);
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn package_drag_front_face_follows_pointer_in_both_projections() {
        use super::{Camera, Vec2, Vec3, drag_camera};
        for perspective in [true, false] {
            let mut camera = Camera::default();
            camera.perspective = perspective;
            camera.pitch = 0.92;
            camera.yaw = 0.6;
            let view = Vec2::new(850., 650.);
            let front = camera.eye().truncate().normalize() * 0.2;
            let project = |c: &Camera, p: Vec3| {
                c.matrix(view).project_point3(p).truncate() * view * Vec2::new(0.5, -0.5)
            };
            let before = project(&camera, front);
            drag_camera(&mut camera, Vec2::new(7., 18.), false, view);
            let after = project(&camera, front);
            assert!(
                after.x > before.x && after.y > before.y,
                "{before:?} -> {after:?}"
            );
            let delta = Vec2::new(-6., 15.);
            drag_camera(&mut camera, delta, true, view);
            assert!((project(&camera, front) - after).abs_diff_eq(delta, 0.001));
        }
    }

    use super::{compact_rows, dimensions, pitch, update_size};
    #[test]
    fn preview_uses_logical_bounds_and_fractional_dpi() {
        assert_eq!(dimensions([800., 520.], 1.25), [1000, 650]);
        assert_eq!(dimensions([800., 520.], 1.5), [1200, 780]);
        assert_eq!(dimensions([275., 451.], 1.5), [413, 677]);
        assert_eq!(dimensions([32., 24.], 1.), [32, 24]);
        assert_eq!(dimensions([0., 0.], 1.5), [1, 1]);
        assert_eq!(dimensions([0., 24.], 1.25), [1, 30]);
        assert_eq!(dimensions([5120., 3600.], 2.), [2560, 1800]);
    }
    #[test]
    fn resize_reuses_targets_when_physical_dimensions_are_unchanged() {
        let mut current = None;
        for (width, changed) in [
            (400., true),
            (400., false),
            (400.1, false),
            (401., true),
            (450., true),
            (450., false),
            (400., true),
        ] {
            assert_eq!(
                update_size(&mut current, dimensions([width, 365.], 1.25)),
                changed
            );
        }
        assert!(update_size(&mut current, dimensions([400., 365.], 1.5)));
        assert_eq!(current, Some([600, 548]));
    }
    #[test]
    fn unaligned_texture_rows_do_not_affect_aspect_or_pixels() {
        for width in [1, 63, 64, 65, 413, 641, 1200] {
            let stride = pitch(width) as usize;
            assert_eq!(stride % 256, 0);
            let mut padded = vec![0xff; stride * 3];
            for y in 0..3 {
                padded[y * stride..y * stride + 4 * width as usize].fill(y as u8);
            }
            let packed = compact_rows(&padded, [width, 3]);
            assert_eq!(packed.len(), 12 * width as usize);
            assert!(
                packed
                    .chunks_exact(4 * width as usize)
                    .enumerate()
                    .all(|(y, row)| row.iter().all(|&v| v == y as u8))
            );
        }
    }

    #[test]
    #[ignore = "requires OPENSCP_DESKTOP_GRAPHICS and a DX12 adapter"]
    fn package_model_dx12_layout_rotation_and_materials() {
        use super::{Gpu, Panel, document, w};
        use std::path::PathBuf;

        // Same first exportable multi-mesh as workspace's package smoke.
        // Use independent read-only DBPF handles, without a window or a store.
        let path = PathBuf::from(
            std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").expect("OPENSCP_DESKTOP_GRAPHICS"),
        );
        let package = dbpf::Package::open(path).unwrap();
        let (index, section) = package
            .entries()
            .iter()
            .enumerate()
            .filter(|(_, e)| e.id.type_id == super::rows::RW4)
            .find_map(|(index, row)| {
                let bytes = package.read(row).ok()?;
                let rw = rw4::Rw4File::parse(&bytes).ok()?;
                let sections = rw
                    .sections_of_type(rw4::SectionType::MESH)
                    .filter_map(|s| {
                        let m = rw.decode_mesh(&bytes, s.number).ok()?;
                        m.is_exportable().then_some((m.triangles.len(), s.number))
                    })
                    .collect::<Vec<_>>();
                if sections.len() < 2 {
                    return None;
                }
                Some((index, sections.into_iter().max()?.1))
            })
            .expect("multi-mesh model");
        let row = &package.entries()[index];
        let mut doc = document::entry_with_state(&package, index, None).unwrap();
        super::retain_section(&mut doc, &package.read(row).unwrap(), section).unwrap();

        let gpu = pollster::block_on(Gpu::new()).unwrap();
        #[cfg(windows)]
        assert_eq!(gpu.adapter.get_info().backend, w::Backend::Dx12);
        let supports_msaa = gpu
            .adapter
            .get_texture_format_features(w::TextureFormat::Bgra8UnormSrgb)
            .flags
            .contains(
                w::TextureFormatFeatureFlags::MULTISAMPLE_X4
                    | w::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
            )
            && gpu
                .adapter
                .get_texture_format_features(w::TextureFormat::Depth32Float)
                .flags
                .contains(w::TextureFormatFeatureFlags::MULTISAMPLE_X4);
        let mut panel = Panel::from_doc(Some(gpu), doc, "RW4".to_string()).unwrap();
        let scene = panel.engine.as_mut().unwrap();
        assert_eq!(
            scene.painter.sample_count(),
            if supports_msaa { 4 } else { 1 }
        );
        assert!(scene.target.is_none());
        let render = |engine: &mut super::Scene, size: [u32; 2]| {
            let image = engine.paint(size).unwrap();
            let dims = image.size(0);
            assert_eq!([u32::from(dims.width), u32::from(dims.height)], size);
            let pixels = image.as_bytes(0).unwrap();
            assert_eq!(pixels.len(), (size[0] * size[1] * 4) as usize);
            let visible = pixels
                .chunks_exact(4)
                .filter(|p| p[3] != 0 && p[..3] != pixels[..3])
                .count();
            assert!(visible > 64, "empty preview {size:?}: {visible}");
            pixels.to_vec()
        };
        let changes = |a: &[u8], b: &[u8]| {
            a.chunks_exact(4)
                .zip(b.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count()
        };
        let small = dimensions([329., 405.], 1.25);
        let large = dimensions([523., 487.], 1.5);
        assert_eq!(small, [411, 506]);
        assert_eq!(large, [785, 731]);
        let before = render(scene, small);
        let upload = scene.painter.uploaded;
        let target = scene.target.as_ref().unwrap().texture.clone();
        let staging = scene.target.as_ref().unwrap().staging.clone();
        scene.editor.white_model = true;
        let white = render(scene, small);
        let material_delta = changes(&before, &white);
        assert!(material_delta > 64, "material delta: {material_delta}");
        scene.editor.white_model = false;
        let restored = render(scene, small);
        assert!(
            restored == before,
            "detailed pass did not restore the same pixels"
        );
        assert_eq!(scene.target.as_ref().unwrap().texture, target);
        assert_eq!(scene.target.as_ref().unwrap().staging, staging);
        let resized = render(scene, large);
        assert_ne!(scene.target.as_ref().unwrap().texture, target);
        assert_ne!(scene.target.as_ref().unwrap().staging, staging);
        let next = scene.target.as_ref().unwrap().texture.clone();
        scene.editor.camera.yaw += 0.56;
        let orbit = render(scene, large);
        let orbit_delta = changes(&resized, &orbit);
        assert!(orbit_delta > 64, "orbit delta: {orbit_delta}");
        assert_eq!(scene.target.as_ref().unwrap().texture, next);
        assert_eq!(scene.painter.uploaded, upload);
        eprintln!(
            "RW4 {:08X} section {section}, MSAA {}x, {small:?} to {large:?}, material delta {material_delta}, orbit delta {orbit_delta}, zero geometry reupload",
            row.id.instance,
            scene.painter.sample_count()
        );
    }
}

#[cfg(test)]
#[path = "asset_particles_test.rs"]
mod asset_particles_test;
#[cfg(test)]
#[path = "asset_pixels.rs"]
pub(super) mod asset_pixels;
