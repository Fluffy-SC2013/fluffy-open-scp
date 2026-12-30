//! Resource brush on the native 16 m grid. Keep compact display pixels separate
//! from the authored stroke list, which the build and save paths replay.
#[path = "map_sidebar.rs"]
mod sidebar;
use super::{MapProject, map_editor::Stroke, map_editor_terrain};

pub const FIELD_NAMES: [&str; 9] = [
    "forest",
    "waterTable",
    "coal",
    "ore",
    "oil",
    "soil",
    "radiation",
    "groundPollution",
    "windSpeed",
];
const FOREST: usize = 0;
const WATER: usize = 1;
const SOIL: usize = 5;

#[derive(Clone)]
pub(super) struct Grid {
    pub(super) side: usize,
    layer: usize,
    values: Vec<[u16; 9]>,
    rgba: Vec<u8>,
}
#[derive(Clone)]
pub struct FieldChange {
    removed: Option<Stroke>,
    values: Vec<(u32, [u16; 9])>,
    pub rect: [u32; 4],
}
impl FieldChange {
    pub fn bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.values.capacity() * std::mem::size_of::<(u32, [u16; 9])>()
    }
}
impl Grid {
    fn pixel(&mut self, i: usize) {
        let cell = self.values[i];
        let pixel = [SOIL, FOREST, WATER, self.layer].map(|k| (cell[k] >> 8) as u8);
        self.rgba[i * 4..i * 4 + 4].copy_from_slice(&pixel);
    }
}

impl MapProject {
    pub fn city_names(&self) -> impl Iterator<Item = &str> {
        self.draft.cities.iter().map(|c| c.name_zh.as_str())
    }
    pub fn city_names_en(&self) -> impl Iterator<Item = &str> {
        self.draft.cities.iter().map(|c| c.name_en.as_str())
    }
    /// Wind is a CityBox-level direction. Erasing local resources never clears it.
    pub fn city_wind(&self, index: usize) -> Option<u16> {
        let city = self.draft.cities.get(index)?;
        let (w, h) = city.extent();
        self.draft
            .strokes
            .iter()
            .rev()
            .find(|s| {
                s.kind == "wind"
                    && (s.x - city.x).abs() <= w * 0.5
                    && (s.y - city.y).abs() <= h * 0.5
            })
            .map(|s| (s.strength.round() as u16) % 360)
    }
    pub fn city_ids(&self) -> impl Iterator<Item = &str> {
        self.draft.cities.iter().map(|c| c.uid.as_str())
    }
    pub fn biome(&self) -> &str {
        &self.draft.biome
    }
    pub fn generation_mode(&self) -> &str {
        &self.draft.generation.mode
    }
    pub fn terrain_offset(&self) -> f64 {
        self.draft.generation.offset
    }
    pub fn generators(&self) -> impl Iterator<Item = (&str, &str, bool)> {
        self.draft
            .resource_layers
            .iter()
            .map(|l| (l.id.as_str(), l.kind.as_str(), l.enabled))
    }
    pub fn load_fields(&mut self, heights: &[u16]) -> Result<(), String> {
        let side = (self.meters() / 16.).round() as usize;
        if !(1..=2048).contains(&side) || heights.len() != self.side() * self.side() {
            return Err("map.terrain.invalidGrid".into());
        }
        let source = map_editor_terrain::region_resources(&self.draft, heights)?;
        let mut grid = Grid {
            side,
            layer: 0,
            values: vec![[0; 9]; side * side],
            rgba: vec![0; side * side * 4],
        };
        for (k, name) in FIELD_NAMES.iter().enumerate() {
            let values = source
                .get(name)
                .filter(|v| v.len() == side * side)
                .ok_or("map.terrain.invalidGrid")?;
            for (dst, &value) in grid.values.iter_mut().zip(values) {
                dst[k] = value.clamp(0, 65534) as u16;
            }
        }
        for i in 0..grid.values.len() {
            grid.pixel(i);
        }
        self.fields = Some(grid);
        Ok(())
    }
    pub fn field_image(&self) -> Option<(u32, &[u8])> {
        let g = self.fields.as_ref()?;
        Some((g.side as u32, &g.rgba))
    }
    pub fn field_layer(&self) -> usize {
        self.fields.as_ref().map_or(0, |g| g.layer)
    }
    pub fn select_field(&mut self, layer: usize) {
        if let Some(g) = &mut self.fields
            && layer < FIELD_NAMES.len()
            && layer != g.layer
        {
            g.layer = layer;
            for (pixel, value) in g.rgba.chunks_exact_mut(4).zip(&g.values) {
                pixel[3] = (value[layer] >> 8) as u8;
            }
        }
    }
    pub fn field_count(&self) -> usize {
        self.draft.strokes.len()
    }
    pub fn map_features(&self) -> (bool, Option<bool>) {
        (self.draft.air, self.draft.auto_shore)
    }
    pub fn replace_map_features(&mut self, settings: &mut (bool, Option<bool>)) {
        std::mem::swap(&mut self.draft.air, &mut settings.0);
        std::mem::swap(&mut self.draft.auto_shore, &mut settings.1);
    }
    pub fn city_boxes(&self) -> impl Iterator<Item = [f32; 4]> + '_ {
        self.draft.cities.iter().map(|c| {
            let (w, h) = c.extent();
            [c.x as f32, c.y as f32, w as f32, h as f32]
        })
    }
    pub fn paint_field(
        &mut self,
        [x, y]: [f64; 2],
        radius: f64,
        strength: u16,
        erase: bool,
    ) -> Result<Option<FieldChange>, String> {
        let half = self.meters() * 0.5;
        let grid = self.fields.as_mut().ok_or("map.terrain.invalidGrid")?;
        if self.draft.strokes.len() >= 16384 {
            return Err("mapEditor.invalidStroke".into());
        }
        let radius = radius.clamp(8., 4096.);
        let strength = if erase { 0 } else { strength.min(65534) };
        let edits = sc_properties::region_state::edit::round_stamp(
            grid.side,
            [-half, -half, half, half],
            [x, y],
            radius,
            i32::from(strength),
        )?;
        let mut min = [grid.side; 2];
        let mut max = [0; 2];
        let mut values = Vec::new();
        for cell in edits {
            let i = cell.y * grid.side + cell.x;
            let old = grid.values[i];
            if erase {
                grid.values[i] = [0; 9]
            } else {
                grid.values[i][grid.layer] = cell.value as u16
            }
            if old == grid.values[i] {
                continue;
            }
            values.push((i as u32, old));
            min = [min[0].min(cell.x), min[1].min(cell.y)];
            max = [max[0].max(cell.x + 1), max[1].max(cell.y + 1)];
            grid.pixel(i);
        }
        if values.is_empty() {
            return Ok(None);
        }
        self.draft.strokes.push(Stroke {
            kind: if erase {
                "erase"
            } else {
                FIELD_NAMES[grid.layer]
            }
            .into(),
            x,
            y,
            radius,
            strength: f64::from(strength),
            points: None,
        });
        Ok(Some(FieldChange {
            removed: None,
            values,
            rect: [min[0], min[1], max[0] - min[0], max[1] - min[1]].map(|x| x as u32),
        }))
    }
    pub fn swap_field(&mut self, change: &mut FieldChange) {
        let Some(grid) = self.fields.as_mut() else {
            return;
        };
        if let Some(stroke) = change.removed.take() {
            self.draft.strokes.push(stroke)
        } else {
            change.removed = self.draft.strokes.pop();
        }
        for (id, saved) in &mut change.values {
            let i = *id as usize;
            std::mem::swap(&mut grid.values[i], saved);
            grid.pixel(i);
        }
    }
}
