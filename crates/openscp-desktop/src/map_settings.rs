//! Metadata transactions for the map inspector. Keep texture patches and
//! sidebar edits on one undo timeline, including paired sea/shipping edits.
use super::*;
use serde_json::{Value, json};
#[derive(Clone)]
pub(super) struct Snapshot {
    data: Value,
    heights: Option<Vec<u16>>,
    selection: routes::Selection,
}
impl Editor {
    pub fn edit_settings(&mut self, change: impl FnOnce(&mut Value)) -> Result<(), String> {
        self.finish();
        let Some(project) = self.map() else {
            return Ok(());
        };
        let mut old = project.sidebar_settings();
        let mut next = old.clone();
        change(&mut next);
        old.as_object_mut()
            .unwrap()
            .retain(|key, v| &next[key] != v);
        next.as_object_mut()
            .unwrap()
            .retain(|key, _| old.get(key).is_some());
        if old.as_object().unwrap().is_empty() {
            return Ok(());
        }
        let mut heights = None;
        if next.get("generation").is_some() {
            let shift = next["generation"]["offset"]
                .as_f64()
                .ok_or("mapEditor.invalidDraft")?
                - project.terrain_offset();
            let delta = (shift * project.raw_per_meter()).round();
            if let Content::Height { data, .. } = &self.doc.content {
                let maximum = project.maximum() as f64;
                heights = Some(
                    data.iter()
                        .map(|v| (*v as f64 + delta).clamp(0., maximum) as u16)
                        .collect(),
                );
            }
        }
        let mut snapshot = Snapshot {
            data: next,
            heights,
            selection: self.route,
        };
        self.install_map_settings(&mut snapshot, old)?;
        self.pending.bytes = snapshot.data.to_string().len()
            + snapshot.heights.as_ref().map_or(0, |data| data.len() * 2)
            + 64;
        self.pending
            .changes
            .push(Change::MapSettings(Box::new(snapshot)));
        self.finish();
        Ok(())
    }
    pub(super) fn swap_map_settings(&mut self, snapshot: &mut Snapshot) {
        let Some(map) = self.map() else { return };
        let mut previous = map.sidebar_settings();
        previous
            .as_object_mut()
            .unwrap()
            .retain(|key, _| snapshot.data.get(key).is_some());
        self.install_map_settings(snapshot, previous)
            .expect("validated map history");
    }
    fn install_map_settings(&mut self, snapshot: &mut Snapshot, old: Value) -> Result<(), String> {
        let Content::Height {
            project: Some(project),
            data,
            ..
        } = &mut self.doc.content
        else {
            return Ok(());
        };
        project.apply_sidebar(&snapshot.data)?;
        if let Some(prev) = &mut snapshot.heights {
            std::mem::swap(data, prev);
            self.dirty = Some(Rect::full(self.doc.size));
        }
        self.doc.sea = project.water() as f32;
        self.geometry_dirty = true;
        if ["seaLevel", "generation", "resourceLayers"]
            .iter()
            .any(|k| snapshot.data.get(*k).is_some())
        {
            self.map_sidebar.reload += 1;
        }
        snapshot.data = old;
        std::mem::swap(&mut self.route, &mut snapshot.selection);
        self.route.lane = self.route.lane.min(project.lanes().len().saturating_sub(1));
        self.route.point = self.route.point.filter(|i| {
            project
                .lanes()
                .get(self.route.lane)
                .is_some_and(|r| *i < r.vertices.len())
        });
        if let Some(crate::ui::map_palette::WorkTool::Move(index)) = self.map_sidebar.great_work
            && index >= project.great_works().len()
        {
            self.map_sidebar.great_work = None;
            self.tool = Tool::Pan;
        }
        self.map_sidebar.city = self
            .map_sidebar
            .city
            .filter(|i| *i < project.city_ids().count());
        self.map_sidebar.generator = self
            .map_sidebar
            .generator
            .min(project.generators().count().saturating_sub(1));
        Ok(())
    }

    pub(super) fn add_exit_at(&mut self, pos: Vec2) -> Result<(), String> {
        let Some(map) = self.map() else { return Ok(()) };
        let lane = map
            .lanes()
            .get(self.route.lane)
            .filter(|lane| lane.kind == "highway")
            .ok_or("mapEditor.invalidExit")?;
        // The click is on the resolved path (smoothed and extended to the
        // region boundary). Store the fraction against that exact centreline.
        let resolved = self
            .map_transport()
            .and_then(|network| network.highway_paths.iter().find(|(id, _)| id == &lane.id));
        let path: Vec<_> = resolved
            .map_or(&lane.vertices, |(_, path)| path)
            .iter()
            .map(|p| Vec2::new(p[0], p[1]))
            .collect();
        let fraction =
            crate::ui::map_palette::nearest(&path, pos).ok_or("mapEditor.invalidExit")?;
        let uid = map.city_ids().next().ok_or("mapEditor.cityRequired")?;
        let exit = json!({"routeId":lane.id,"cityUid":uid,"fraction":fraction,"side":"left"});
        self.edit_settings(|d| d["highwayExits"].as_array_mut().unwrap().push(exit))
    }
}
