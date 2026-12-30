//! Editor sessions can preview an unsaved configuration. Only map-editor-save
//! publishes a combined config + brush edit via the manifest.
use super::*;

impl MapProject {
    /// Keep the disk revisions from open(), including the original source
    /// image. Never generate that terrain just to replace it with a live draft.
    pub fn open_draft(
        root: &Path,
        draft: &Value,
        recipe: &Value,
    ) -> Result<(Self, Vec<u16>), String> {
        let mut project = Self::read_document(root)?;
        let draft: map_editor::Draft =
            serde_json::from_value(draft.clone()).map_err(|e| e.to_string())?;
        let draft = map_shore::migrate(draft);
        map_editor::validate(&draft)?;
        if matches!(draft.generation.mode.as_str(), "grayscale" | "baked") {
            let asset = &draft.generation.asset;
            if !project.revisions.iter().any(|(path, _)| path == asset) {
                let digest = file_digest(&safe_path(root, asset)?)?;
                project.revisions.push((asset.clone(), digest));
            }
        }
        if recipe.is_object()
            && let Some(schema) = project.schemas.iter_mut().find(|s| s.kind == "map-recipe")
        {
            schema.config = recipe.clone();
        }
        project.draft = draft;
        let heights = project.open_heights()?;
        Ok((project, heights))
    }
    /// Adopt only the transaction that the host just committed. The caller
    /// still owns the live height buffer, and resource pixels reflect the
    /// strokes in that same draft. Do not regenerate either one here.
    pub fn rebind_saved(&mut self, expected_manifest: &Value) -> Result<(), String> {
        let mut saved = Self::read_document(&self.root)?;
        if &saved.manifest != expected_manifest || saved.side() != self.side() {
            return Err("mapEditor.projectChanged".into());
        }
        saved.unchanged()?;
        saved.fields = self.fields.take();
        *self = saved;
        Ok(())
    }

    /// Return the draft payload consumed by mod_flow_map_editor::save. Brush
    /// strokes on resource layers already live in the current document. Only
    /// edited height pixels need a new immutable, content-addressed PNG.
    pub fn editor_draft(&self, data: &[u16], terrain_changed: bool) -> Result<Value, String> {
        self.unchanged()?;
        map_editor::validate(&self.draft)?;
        let value = if terrain_changed {
            let (baked, hash) = self.baked_draft(data)?;
            if file_digest(&safe_path(&self.root, &baked.generation.asset)?)? != hash {
                return Err("mapEditor.projectChanged".into());
            }
            self.unchanged()?;
            json!(baked)
        } else {
            json!(self.draft)
        };
        if serde_json::to_vec(&value).map_err(|e| e.to_string())?.len() > 4 * 1024 * 1024 {
            return Err("mapEditor.invalidDraft".into());
        }
        Ok(value)
    }
    pub(super) fn baked_draft(
        &self,
        heights: &[u16],
    ) -> Result<(map_editor::Draft, String), String> {
        let mut draft = self.draft.clone();
        let maximum = self.maximum();
        if heights.len() != self.side() * self.side() || heights.iter().any(|&v| v > maximum) {
            return Err("map.terrain.invalidGrid".into());
        }
        safe_path(&self.root, "assets/maps/heightmaps")?;
        map_editor_terrain::bake_field(&self.root, &mut draft, heights)?;
        map_editor::validate(&draft)?;
        let asset = draft.generation.asset.clone();
        let asset_hash = file_digest(&safe_path(&self.root, &asset)?)?;
        if map_editor_terrain::height_field(&self.root, &draft)? != heights {
            return Err("mapEditor.heightMismatch".into());
        }
        Ok((draft, asset_hash))
    }
}
