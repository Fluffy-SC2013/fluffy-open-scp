//! Native EcoMap project model. City grids stay in Rust as flat i32 arrays.
//! Keep the existing schema and the compiler's edit operations as the contract.
use super::*;
use crate::Application;

pub const WIND: u32 = WIND_DIRECTION_ID;
pub const POLLUTION: u32 = LAND_POLLUTION;
pub struct Grid {
    pub id: u32,
    pub size: usize,
    pub values: Vec<i32>,
}
pub struct Site {
    pub environment: u32,
    pub name: Option<String>,
    pub uid: String,
    pub bounds: [f64; 4],
    pub wind: Option<i32>,
    pub grids: Vec<Grid>,
}
/// Cells whose values changed, in grid coordinates. Both corners are inclusive.
#[derive(Clone, Copy, Debug)]
pub struct GridChange {
    pub site: usize,
    pub layer: u32,
    pub min: [usize; 2],
    pub max: [usize; 2],
}

pub struct Document {
    pub sites: Vec<Site>,
    pub revision: Option<String>,
    pub source: Value,
    schema: Value,
    history: Vec<Delta>,
    redo: Vec<Vec<Value>>,
    cells: usize,
    changes: Vec<GridChange>,
}
enum Delta {
    Direction(usize, Option<i32>),
    Map(usize, usize, Vec<(usize, i32)>, Option<GridChange>),
}
pub struct Brush {
    pub site: usize,
    pub layer: u32,
    pub center: [f64; 2],
    pub radius: f64,
    pub value: i32,
}

fn project_root(app: &Application, project: &str) -> Result<PathBuf, String> {
    let root = crate::workspace::code_root(&app.state.store, project).map_err(|e| e.to_string())?;
    let manifest: Value = serde_json::from_slice(
        &fs::read(safe_path(&root, "package.json")?).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if manifest["mod_type"] != "map_resources" {
        return Err("resource.type".into());
    }
    Ok(root)
}
pub fn open(app: &Application, project: &str) -> Result<Option<Document>, String> {
    let root = project_root(app, project)?;
    let bytes = match fs::read(safe_path(&root, SCHEMA_PATH)?) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let raw = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
    parse(raw)?;
    let schema: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    Document::from_source(schema["source"].clone(), Some(digest(&bytes)), Some(schema)).map(Some)
}
pub fn commit(
    app: &Application,
    project: &str,
    schema: Value,
    revision: Option<String>,
) -> Result<String, String> {
    let root = project_root(app, project)?;
    let result = save(&root, &json!({"schema":schema,"revision":revision}))?;
    result["revision"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "resource.revision".into())
}
impl Document {
    pub fn new(source: Value, revision: Option<String>) -> Result<Self, String> {
        Self::from_source(source, revision, None)
    }
    fn from_source(
        source: Value,
        revision: Option<String>,
        prior: Option<Value>,
    ) -> Result<Self, String> {
        let input: Source = serde_json::from_value(source.clone()).map_err(|e| e.to_string())?;
        let (cities, fingerprint, save) = load(&input)?;
        if prior
            .as_ref()
            .is_some_and(|doc| doc["fingerprint"] != fingerprint)
        {
            return Err("resource.changed".into());
        }
        let is_save = save.is_some() || input.egb_file.is_some();
        let mut sites = Vec::new();
        for city in cities {
            let wind = read_wind_direction(&city.bytes).ok().flatten();
            let name = if input.egb_file.is_some() {
                egb::region(&input, &city)["displayName"]
                    .as_str()
                    .map(str::to_owned)
            } else {
                None
            };
            let grids = city
                .maps
                .into_iter()
                .filter(|m| editable_layer(m.id, is_save))
                .map(|m| Grid {
                    id: m.id,
                    size: m.size,
                    values: m.values,
                })
                .collect::<Vec<_>>();
            if grids
                .iter()
                .any(|m| m.size == 0 || m.size.checked_mul(m.size) != Some(m.values.len()))
            {
                return Err("resource.size".into());
            }
            sites.push(Site {
                environment: city.environment,
                name,
                uid: city.site,
                bounds: city.bounds,
                wind,
                grids,
            })
        }
        if sites.is_empty() {
            return Err("resource.empty".into());
        }
        let mut schema=prior.unwrap_or_else(||json!({"$schema":FORMAT,"version":1,"source":source,"fingerprint":fingerprint,"strokes":[]}));
        let prior = std::mem::take(schema["strokes"].as_array_mut().ok_or("resource.strokes")?);
        let mut doc = Self {
            sites,
            revision,
            source,
            schema,
            history: vec![],
            redo: vec![],
            cells: 0,
            changes: Vec::new(),
        };
        for record in prior {
            doc.replay(record)?
        }
        // The first paint already covers the whole restored layer.
        doc.changes.clear();
        Ok(doc)
    }
    /// Deltas have already been applied to the corresponding in-memory grids.
    /// The preview may batch any number of these before its next draw.
    pub fn drain_changes(&mut self) -> impl Iterator<Item = GridChange> + '_ {
        self.changes.drain(..)
    }
    /// MapResourceOverview compares the current cells to the original source,
    /// including changes made before the last save. Count true cell differences,
    /// not strokes: erasing a painted empty cell can restore its original value.
    pub fn layer_coverage(&self, site: usize, id: u32) -> Option<(f32, bool)> {
        let city = self.sites.get(site)?;
        let index = city.grids.iter().position(|grid| grid.id == id)?;
        let values = &city.grids[index].values;
        let occupied = values.iter().filter(|v| **v > 0).count();
        let mut original = None;
        for op in self.history.iter().rev() {
            if let Delta::Map(i, j, previous, Some(_)) = op
                && (*i, *j) == (site, index)
            {
                let base = original.get_or_insert_with(|| values.clone());
                for &(cell, value) in previous.iter().rev() {
                    base[cell] = value;
                }
            }
        }
        Some((
            occupied as f32 * 100. / values.len() as f32,
            original.is_some_and(|base| base != *values),
        ))
    }
    pub fn count(&self) -> usize {
        self.history.len()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn snapshot(&self) -> Value {
        self.schema.clone()
    }
    pub fn stamp(&mut self, b: Brush, gesture: usize) -> Result<(), String> {
        let site = self.sites.get(b.site).ok_or("resource.site")?;
        let (profile, name) = if b.layer == WIND {
            (BrushProfile::Direction, "direction")
        } else if b.value == 0 {
            (BrushProfile::Flat, "flat")
        } else {
            (BrushProfile::Feathered, "feathered")
        };
        if gesture > self.count() {
            return Err("resource.strokes".into());
        }
        let record = json!({"site":site.uid,"layer":b.layer,"center":b.center,"radius":b.radius,"value":b.value,"gesture":gesture,"profile":name});
        self.apply(
            Stroke {
                site: site.uid.clone(),
                layer: b.layer,
                center: b.center,
                radius: b.radius,
                value: b.value,
                profile,
            },
            record,
        )?;
        self.redo.clear();
        Ok(())
    }
    fn replay(&mut self, record: Value) -> Result<(), String> {
        let stroke = Stroke::deserialize(&record).map_err(|e| e.to_string())?;
        self.apply(stroke, record)
    }
    fn apply(&mut self, stroke: Stroke, record: Value) -> Result<(), String> {
        if self.count() >= 4096 {
            return Err("resource.limit".into());
        }
        let (i, city) = self
            .sites
            .iter_mut()
            .enumerate()
            .find(|(_, s)| s.uid == stroke.site)
            .ok_or("resource.site")?;
        let [x0, y0, x1, y1] = city.bounds;
        let [x, y] = stroke.center;
        let delta = if stroke.profile == BrushProfile::Direction {
            if stroke.layer != WIND
                || stroke.radius != 0.
                || !(0..360).contains(&stroke.value)
                || !(x0..x1).contains(&x)
                || !(y0..y1).contains(&y)
            {
                return Err("resource.direction".into());
            }
            Delta::Direction(i, city.wind.replace(stroke.value))
        } else {
            let (j, m) = city
                .grids
                .iter_mut()
                .enumerate()
                .find(|(_, m)| m.id == stroke.layer)
                .ok_or("resource.layer")?;
            let feathered = stroke.profile == BrushProfile::Feathered;
            if (m.id == POLLUTION && stroke.value != 0)
                || !(0..=65534).contains(&stroke.value)
                || !(8.0..=512.0).contains(&stroke.radius)
                || (feathered && stroke.value == 0)
            {
                return Err("resource.brush".into());
            }
            let rasterize = if feathered {
                feathered_stamp
            } else {
                round_stamp
            };
            let edits = rasterize(
                m.size,
                city.bounds,
                stroke.center,
                stroke.radius,
                stroke.value,
            )?;
            if self.cells + edits.len() > 4_194_304 {
                return Err("resource.limit".into());
            }
            self.cells += edits.len();
            let mut previous = Vec::with_capacity(edits.len());
            let mut area = GridChange {
                site: i,
                layer: m.id,
                min: [m.size; 2],
                max: [0; 2],
            };
            for cell in edits {
                let at = cell.y * m.size + cell.x;
                let v = &mut m.values[at];
                previous.push((at, *v));
                let next = if feathered {
                    (*v).max(cell.value)
                } else {
                    cell.value
                };
                if *v != next {
                    *v = next;
                    area.min[0] = area.min[0].min(cell.x);
                    area.min[1] = area.min[1].min(cell.y);
                    area.max[0] = area.max[0].max(cell.x);
                    area.max[1] = area.max[1].max(cell.y);
                }
            }
            let damage = (area.min[0] < m.size).then_some(area);
            if let Some(update) = damage {
                self.changes.push(update)
            }
            Delta::Map(i, j, previous, damage)
        };
        self.history.push(delta);
        self.schema["strokes"].as_array_mut().unwrap().push(record);
        Ok(())
    }
    pub fn undo(&mut self) {
        let strokes = self.schema["strokes"].as_array_mut().unwrap();
        if strokes.is_empty() {
            return;
        }
        let last = strokes.len() - 1;
        let first = strokes[last]["gesture"]
            .as_u64()
            .map(|v| v as usize)
            .unwrap_or(last)
            .min(last);
        let group = strokes.split_off(first);
        for _ in &group {
            match self.history.pop().unwrap() {
                Delta::Direction(i, previous) => self.sites[i].wind = previous,
                Delta::Map(i, j, previous, damage) => {
                    if let Some(update) = damage {
                        self.changes.push(update)
                    }
                    self.cells -= previous.len();
                    let grid = &mut self.sites[i].grids[j];
                    for (at, v) in previous.into_iter().rev() {
                        grid.values[at] = v
                    }
                }
            }
        }
        self.redo.push(group)
    }
    pub fn redo(&mut self) -> Result<(), String> {
        if let Some(group) = self.redo.pop() {
            for record in group {
                self.replay(record)?
            }
        }
        Ok(())
    }
}
