//! ModAssetWorkbench.vue exportSchema/exportRender/exportMesh. Resolve aliases in
//! the same isolated package session as the viewport, never in the user's open tabs.
use super::*;

pub(super) fn schema(session: &package::LotEditorSession) -> Result<Value> {
    let request = serde_json::from_value(serde_json::json!({"session":session}))?;
    Ok(serde_json::from_str(
        &openscp_app::pe_schema::build_schema(&request),
    )?)
}
impl Stage {
    pub fn schema(&self) -> Option<Arc<Value>> {
        let s = self.0.lock().ok()?;
        if !matches!(s.last.as_ref()?.0, Source::Property(..)) || s.error.is_some() {
            return None;
        }
        s.native_schema.clone()
    }
    pub fn capture(&self) -> Option<AssetExport> {
        let s = self.0.lock().ok()?;
        if s.error.is_some() {
            return None;
        }
        Some(AssetExport::Png(s.frame.clone()?))
    }
    pub fn frame_times(&self) -> (Vec<(f64, f64)>, Vec<f64>, String, f32) {
        let state = self.0.lock().unwrap();
        let dpr = state
            .last
            .as_ref()
            .map_or(1., |r| r.2[0] as f32 / state.logical.x.max(1.));
        (
            state.samples.iter().copied().collect(),
            state.load_times.iter().rev().copied().collect(),
            state.gpu_name.clone(),
            dpr,
        )
    }
    pub fn camera_matrix(&self) -> Option<(Mat4, f32)> {
        self.0.lock().ok()?.camera
    }
}
pub enum AssetExport {
    Json(Value),
    Png(Arc<RenderImage>),
    Native(PathBuf, [u32; 3], bool),
}
impl AssetExport {
    pub fn save(self, app: Arc<Services>, path: &std::path::Path) -> Result<()> {
        let bytes = match self {
            Self::Json(v) => serde_json::to_vec(&v)?,
            Self::Png(frame) => super::super::asset::png(&frame, &[])?,
            Self::Native(path, [type_id, group, instance], textured) => {
                let opened = app
                    .block_on(package::open_package(
                        &app.state,
                        package::OpenPackageRequest {
                            path: path.display().to_string(),
                        },
                    ))
                    .map_err(service_error)?;
                let handle = opened.package.package_id;
                let result = (|| -> Result<_> {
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
                    let model = prepared
                        .session
                        .model_lods
                        .iter()
                        .flatten()
                        .next()
                        .context("model.empty")?;
                    let raw = app
                        .block_on(package::read_lot_model_meshes(
                            &app.state,
                            package::LotModelMeshesRequest {
                                package_id: model.package_id,
                                tgi: model.tgi.clone(),
                            },
                        ))
                        .map_err(service_error)?;
                    if textured {
                        mesh::textured_glb(&raw)
                    } else {
                        mesh::white_glb(&raw)
                    }
                })();
                app.block_on(package::close_package(&app.state, handle))
                    .map_err(service_error)?;
                result?
            }
        };
        Ok(sections::save_new(path, &bytes)?)
    }
}
