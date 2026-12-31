//! MapEditorSidebar.vue: edits made in the native viewport share the open
//! project's typed draft, immutable save and validation path.
use super::*;
use serde_json::{Value, json};

impl MapProject {
    pub fn great_work(&self) -> Option<[f32; 2]> {
        self.draft.great_works.first().copied()
    }
    pub fn sidebar_settings(&self) -> Value {
        let d = &self.draft;
        json!({"cities":d.cities,"greatWorks":d.great_works,"routes":d.routes,"highwayExits":d.highway_exits,
          "generation":{"seed":d.generation.seed, "offset": d.generation.offset},
          "seaLevel":d.sea_level,"resourceLayers":d.resource_layers})
    }
    pub fn generator_settings(&self, index: usize) -> Option<Value> {
        self.draft
            .resource_layers
            .get(index)
            .map(|layer| json!(layer))
    }
    pub fn exits(&self) -> impl Iterator<Item = (&str, &str, f32, bool)> {
        self.draft.highway_exits.iter().map(|e| {
            (
                e.route_id.as_str(),
                e.city_uid.as_str(),
                e.fraction,
                matches!(e.side, super::super::map_exits::Side::Left),
            )
        })
    }
    /// Accept only authored scene properties. A session save may have baked
    /// the terrain since an undo item was recorded, so never replace the
    /// source generation mode, asset, strokes, schema, or disk revisions here.
    pub fn apply_sidebar(&mut self, patch: &Value) -> Result<(), String> {
        let mut d = self.draft.clone();
        if let Some(v) = patch.get("cities") {
            d.cities = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        }
        if let Some(v) = patch.get("greatWorks") {
            d.great_works = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        }
        if let Some(v) = patch.get("routes") {
            d.routes = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        }
        if let Some(v) = patch.get("highwayExits") {
            d.highway_exits = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        }
        if let Some(v) = patch.get("resourceLayers") {
            d.resource_layers = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
        }
        if let Some(v) = patch.get("generation") {
            d.generation.offset = v["offset"].as_f64().ok_or("mapEditor.invalidDraft")?;
        }
        if let Some(v) = patch.get("seaLevel") {
            d.sea_level = v.as_f64().ok_or("mapEditor.invalidDraft")?;
        }
        super::super::map_editor::validate(&d)?;
        self.draft = d;
        Ok(())
    }
    pub fn paint_wind(
        &mut self,
        [x, y]: [f64; 2],
        direction: u16,
    ) -> Result<Option<FieldChange>, String> {
        if self.draft.strokes.len() >= 16384 {
            return Err("mapEditor.invalidStroke".into());
        }
        if !self.city_boxes().any(|[cx, cy, w, h]| {
            (x - cx as f64).abs() <= (w as f64) * 0.5 && (y - cy as f64).abs() <= (h as f64) * 0.5
        }) {
            return Ok(None);
        }
        self.draft.strokes.push(Stroke {
            kind: "wind".into(),
            x,
            y,
            radius: 8.,
            strength: (direction % 360) as f64,
            points: None,
        });
        Ok(Some(FieldChange {
            removed: None,
            values: Vec::new(),
            rect: [0, 0, 0, 0],
        }))
    }

    /// The worker prepares a new field image while the view keeps the last
    /// uploaded one. Only the field buffer is taken back, never the metadata.
    pub fn field_worker(&self) -> Self {
        Self {
            fields: None,
            root: self.root.clone(),
            manifest: self.manifest.clone(),
            draft: self.draft.clone(),
            schemas: self.schemas.clone(),
            revisions: self.revisions.clone(),
        }
    }
    pub fn accept_fields(&mut self, mut worker: Self) -> bool {
        if self.root != worker.root
            || self.draft.strokes != worker.draft.strokes
            || self.draft.resource_layers != worker.draft.resource_layers
            || self.water() != worker.water()
            || worker.fields.is_none()
        {
            return false;
        }
        worker.select_field(self.field_layer());
        self.fields = worker.fields;
        true
    }
    /// MapResourceLayers.vue uses the same noise and terrain-mask operation
    /// as the compiler. Limit this preview to the selected layer.
    pub fn layer_preview(&self, i: usize, heights: &[u16]) -> Result<Option<Value>, String> {
        let Some(layer) = self.draft.resource_layers.get(i).filter(|l| l.enabled) else {
            return Ok(None);
        };
        if heights.len() != self.side() * self.side() {
            return Err("map.terrain.invalidGrid".into());
        }
        let side = 128;
        let terrain = sc_map::terrain::Terrain {
            side,
            side_meters: self.meters(),
            sea_level: self.water(),
            heights: sc_map::plains::resample_heights(heights, self.side(), side, side),
        };
        let mut maps =
            std::collections::BTreeMap::from([(layer.kind.as_str(), vec![0; side * side])]);
        let mut out = super::super::map_editor_generation::apply(
            std::slice::from_ref(layer),
            &terrain,
            self.raw_per_meter(),
            self.biome(),
            &mut maps,
        )?;
        Ok(out.pop())
    }
}
