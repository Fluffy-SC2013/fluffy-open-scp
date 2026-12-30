//! Open the map shell before compiling a height field. The first scene only
//! needs the grid. The finished scene reuses its writable textures and camera.
use super::*;
use crate::{edit::Rect, gpu::Painter};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

impl Studio {
    pub(super) fn cancel_map_load(&mut self) {
        if let Some(cancel) = self.map_load.take() {
            cancel.store(true, Ordering::Release);
            self.loading = false;
            self.busy = false;
            self.viewport = None;
            self.prepared = None;
            self.editor = None;
            self.loading_since = None;
            self.navigation_drag = None;
        }
    }

    pub(super) fn request_project_map(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if self.busy || self.changed() {
            return;
        }
        let started = Instant::now();
        let input_draft = self.capture_map_scene(cx);
        let camera = self
            .editor
            .as_ref()
            .filter(|ed| ed.map().is_some_and(|map| map.root() == root))
            .map(|ed| (ed.camera, ed.doc.extent));
        self.project_terrain = true;
        self.navigate(Page::Editor, cx);
        self.busy = true;
        self.loading = true;
        self.saved = false;
        self.failed = None;
        self.viewport = None;
        self.prepared = None;
        self.editor = None;
        self.package = None;
        self.coordinate = None;
        self.drag = None;
        self.navigation_drag = None;
        self.prepare_graphics(false, cx);
        let graphics = self.graphics_task.take();
        let existing = self.gpu.clone();
        let app = self.shell.services.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.map_load = Some(cancel.clone());
        let stop = cancel.clone();
        let executor = cx.background_executor().clone();
        let early = cx.background_executor().spawn(async move {
            anyhow::ensure!(!stop.load(Ordering::Acquire));
            let doc = if let Some(input) = input_draft {
                let (project, data) =
                    openscp_project::MapProject::open_draft(&root, &input.0, &input.1)
                        .map_err(anyhow::Error::msg)?;
                document::map_document(&root, project, data)
            } else {
                document::open_project(&root, false)?
            };
            let heights_ready = started.elapsed();
            anyhow::ensure!(!stop.load(Ordering::Acquire));
            // Compute independent inputs concurrently. Neither ecology nor
            // the game package reads are on the first-present critical path.
            let Content::Height {
                project: Some(project),
                data,
                ..
            } = &doc.content
            else {
                anyhow::bail!("mapEditor.notMap")
            };
            let appearance = project.clone();
            let mut project = project.clone();
            let values = data.clone();
            let abort = stop.clone();
            let fields = executor.spawn(async move {
                anyhow::ensure!(!abort.load(Ordering::Acquire));
                project.load_fields(&values).map_err(anyhow::Error::msg)?;
                Ok::<_, anyhow::Error>((project, values))
            });
            let abort = stop.clone();
            let assets = executor.spawn(async move {
                anyhow::ensure!(!abort.load(Ordering::Acquire));
                let game_data = app
                    .and_then(|a| {
                        a.block_on(openscp_app::settings::settings_get(&a.state))
                            .ok()?
                            .game_data_path
                    })
                    .map(PathBuf::from);
                Ok::<_, anyhow::Error>(MapScene::project_assets(&appearance, game_data.as_deref()))
            });
            let gpu = if let Some(t) = graphics {
                t.await?
            } else {
                existing.ok_or_else(|| anyhow::anyhow!("viewport.adapter"))?
            };
            let device_ready = started.elapsed();
            let mut ed = Editor::new(doc);
            if let Some((saved, _)) = camera.filter(|(_, extent)| *extent == ed.doc.extent) {
                ed.camera = saved;
            } else {
                ed.camera.frame_map(&ed.doc);
            }
            ed.tool = Tool::Orbit;
            ed.dirty = None;
            ed.geometry_dirty = true;
            let painter = Painter::new(&gpu, wgpu::TextureFormat::Bgra8UnormSrgb, &ed)?;
            let input = (fields, assets, painter.map_inputs());
            Ok::<_, anyhow::Error>((ed, painter, gpu, input, heights_ready, device_ready))
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = early.await;
            if cancel.load(Ordering::Acquire) {
                return;
            }
            let (ed, painter, gpu, input, heights_ready, device_ready) = match result {
                Ok(v) => v,
                Err(err) => {
                    let _ = this.update(cx, |s, cx| s.map_load_failed(err, cx));
                    return;
                }
            };
            let (fields, assets, (input, eco)) = input;
            let installed = this.update(cx, |s, cx| {
                if !s.map_load.as_ref().is_some_and(|v| Arc::ptr_eq(v, &cancel)) {
                    return false;
                }
                let mut ed = ed;
                ed.map_layers = s.map_visibility;
                s.gpu = Some(gpu.clone());
                s.prepared = Some(painter);
                s.editor = Some(ed);
                s.loading = false;
                if s.smoke {
                    eprintln!(
                        "OpenSCP map grid prepared {:?} (height {heights_ready:?}, device {device_ready:?})",
                        started.elapsed()
                    );
                    s.loading_since = Some(started);
                }
                cx.notify();
                true
            });
            if !matches!(installed, Ok(true)) {
                return;
            }
            let stop = cancel.clone();
            let complete = cx
                .background_executor()
                .spawn(async move {
                    let (project, values) = fields.await?;
                    let dto = assets.await?;
                    anyhow::ensure!(!stop.load(Ordering::Acquire));
                    let mut scene = MapScene::project(
                        &gpu,
                        &project,
                        &input,
                        &eco,
                        wgpu::TextureFormat::Bgra8UnormSrgb,
                        Some(dto),
                        &stop,
                    )?;
                    upload_fields(&gpu, &project, &eco, &stop)?;
                    scene.replant(&project, &values, Rect::full([project.side() as u32; 2]));
                    gpu.queue.submit([]);
                    Ok::<_, anyhow::Error>((scene, project))
                })
                .await;
            if cancel.load(Ordering::Acquire) {
                return;
            }
            let _ = this.update(cx, |s, cx| {
                if !s.map_load.as_ref().is_some_and(|v| Arc::ptr_eq(v, &cancel)) {
                    return;
                }
                match complete {
                    Ok((scene, project)) => {
                        let painter = s
                            .viewport
                            .as_mut()
                            .map(|v| &mut v.painter)
                            .or(s.prepared.as_mut());
                        if let Some(ed) = s.editor.as_mut()
                            && let Content::Height {
                                project: active, ..
                            } = &mut ed.doc.content
                        {
                            *active = Some(project);
                            if let Some(painter) =
                                painter.filter(|p| p.format() == wgpu::TextureFormat::Bgra8UnormSrgb)
                            {
                                painter.finish_map(scene);
                            } else {
                                // The surface selected a different format and replaced our
                                // early textures. Rebind both fields on the next paint.
                                s.viewport = None;
                                s.prepared = None;
                                ed.dirty = Some(Rect::full(ed.doc.size));
                            }
                            ed.geometry_dirty = true;
                            if s.smoke {
                                eprintln!("OpenSCP map materials ready {:?}", started.elapsed());
                            }
                        }
                        s.map_load = None;
                        s.busy = false;
                        cx.notify();
                    }
                    Err(err) => s.map_load_failed(err, cx),
                }
            });
        })
        .detach()
    }
    fn map_load_failed(&mut self, err: anyhow::Error, cx: &mut Context<Self>) {
        self.cancel_map_load();
        self.failed = Some(err.to_string());
        cx.notify();
    }
}

fn upload_fields(
    gpu: &crate::gpu::Gpu,
    project: &openscp_project::MapProject,
    eco: &wgpu::Texture,
    stop: &AtomicBool,
) -> anyhow::Result<()> {
    let (side, bytes) = project
        .field_image()
        .ok_or_else(|| anyhow::anyhow!("map.terrain.invalidGrid"))?;
    // Each 16 m ecology tile covers the same 2048 m as one terrain tile.
    for y in (0..side).step_by(128) {
        for x in (0..side).step_by(128) {
            anyhow::ensure!(!stop.load(Ordering::Acquire));
            let (w, h) = ((side - x).min(128), (side - y).min(128));
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    ..eco.as_image_copy()
                },
                &bytes[((y * side + x) * 4) as usize..],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(side * 4),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
    Ok(())
}
