use super::*;
use crate::document::Vertex;
use crate::ui::map_palette::WorkTool;
use openscp_project::Route;

#[derive(Clone, Copy)]
pub enum RouteAction {
    New(&'static str),
    Cycle(i32),
    DeleteRoute,
    DeletePoint,
    Height(f32),
    Snap(bool),
    Smooth(bool),
}
#[derive(Default, Clone, Copy)]
pub struct Selection {
    pub lane: usize,
    pub point: Option<usize>,
}

impl Editor {
    pub fn routes(&self) -> &[Route] {
        match &self.doc.content {
            Content::Height {
                project: Some(p), ..
            } => p.lanes(),
            _ => &[],
        }
    }
    fn apply_routes(&mut self, lanes: Vec<Route>, selection: Selection) -> Result<(), String> {
        let Content::Height {
            project: Some(p), ..
        } = &mut self.doc.content
        else {
            return Ok(());
        };
        if lanes != p.lanes() {
            let old = p.replace_lanes(lanes)?;
            if let Some(lane) = p.lanes().get(selection.lane)
                && lane.kind == "highway"
                && old
                    .get(selection.lane)
                    .is_some_and(|prior| prior.id == lane.id && prior.vertices != lane.vertices)
            {
                self.transport_cache.drawing_highway = Some(lane.id.clone());
            }
            if self.pending.changes.is_empty() {
                self.pending.bytes = old
                    .iter()
                    .map(|v| {
                        std::mem::size_of::<Route>()
                            + v.vertices.len() * 12
                            + v.id.len()
                            + v.kind.len()
                    })
                    .sum::<usize>()
                    + 32;
                self.pending.changes.push(Change::Routes(old, self.route));
            }
        }
        self.route = selection;
        self.geometry_dirty = true;
        Ok(())
    }
    pub fn route_action(&mut self, command: RouteAction) -> Result<(), String> {
        use RouteAction::*;
        self.finish();
        let mut lanes = self.routes().to_vec();
        let mut sel = self.route;
        match command {
            New(kind) => {
                let mut i = lanes.len() + 1;
                while lanes.iter().any(|lane| lane.id == format!("route-{i}")) {
                    i += 1
                }
                sel = Selection {
                    lane: lanes.len(),
                    point: None,
                };
                lanes.push(Route {
                    id: format!("route-{i}"),
                    kind: kind.to_owned(),
                    smooth: None,
                    manual_elevation: None,
                    snap_to_ground: Some(matches!(kind, "highway" | "rail" | "road")),
                    vertices: vec![],
                });
            }
            _ if lanes.is_empty() => return Ok(()),
            Cycle(step) => {
                sel.lane = (sel.lane as i32 + step).rem_euclid(lanes.len() as i32) as usize;
                sel.point = None
            }
            DeleteRoute => {
                lanes.remove(sel.lane);
                sel.lane = sel.lane.min(lanes.len().saturating_sub(1));
                sel.point = None
            }
            DeletePoint => {
                if let Some(i) = sel.point.take() {
                    lanes[sel.lane].vertices.remove(i);
                }
            }
            Height(delta) => {
                if let Some(i) = sel.point {
                    let route = &mut lanes[sel.lane];
                    let z = &mut route.vertices[i][2];
                    *z += delta;
                    if route.manual_elevation == Some(true) {
                        *z = z.clamp(0., 120.)
                    }
                }
            }
            Smooth(v) => lanes[sel.lane].smooth = Some(v),
            Snap(v) => {
                let lane = &mut lanes[sel.lane];
                if lane.manual_elevation != Some(true) {
                    lane.snap_to_ground = Some(v)
                }
            }
        }
        self.apply_routes(lanes, sel)?;
        self.finish();
        Ok(())
    }
    pub fn route_pointer(&mut self, ndc: Vec2, view: Vec2, down: bool) -> Result<(), String> {
        let Content::Height {
            project: Some(project),
            data,
            ..
        } = &self.doc.content
        else {
            return Ok(());
        };
        let Some(pos) = self.route_hit(ndc, view) else {
            return Ok(());
        };
        if let Some(tool) = self.map_sidebar.great_work {
            if down {
                if project.height_at(data, pos.x, pos.y)? <= project.water() as f32 {
                    return Err("mapEditor.invalidGreatWork".into());
                }
                self.edit_settings(|d| {
                    let sites = d["greatWorks"].as_array_mut().unwrap();
                    let point = serde_json::json!(pos.to_array());
                    match tool {
                        WorkTool::Place => sites.push(point),
                        WorkTool::Move(index) => {
                            if let Some(site) = sites.get_mut(index) {
                                *site = point;
                            }
                        }
                    }
                })?;
            }
            return Ok(());
        }
        if self.map_sidebar.placing_exit {
            if down {
                self.add_exit_at(pos)?;
            }
            return Ok(());
        }
        let sel = self.route;
        if let Some(r) = project
            .lanes()
            .get(sel.lane)
            .filter(|r| r.manual_elevation == Some(true))
        {
            // MapProjectWorkbench.vue::layRoad. Keep a single live endpoint
            // while dragging, so a whole segment undoes in one step.
            if down {
                self.map_sidebar.drawing_from = Some((r.vertices.len(), ndc));
            }
            let Some((start, press)) = self.map_sidebar.drawing_from else {
                return Ok(());
            };
            // A single screen pixel can span tens of metres at region zoom.
            // A click starts one point, even with slight pointer jitter. Keep
            // the world-space spacing rule for intentional drags and clicks.
            let click = start == 0 && ((ndc - press) * view * 0.5).length() < 4.;
            if !down && click && r.vertices.len() == 1 {
                return Ok(());
            }
            let mut lanes = project.lanes().to_vec();
            let points = &mut lanes[sel.lane].vertices;
            points.truncate(start.max(1));
            let mut z = self
                .map_sidebar
                .road_lift
                .unwrap_or_else(|| points.last().map_or(0., |p| p[2]));
            if !z.is_finite() {
                z = 0.;
            }
            let pt = pos;
            if points
                .last()
                .is_none_or(|v| !click && pt.distance(Vec2::new(v[0], v[1])) >= 1.)
            {
                if points.len() >= 1024 {
                    return Err("mapEditor.invalidRoute".into());
                }
                points.push([pt.x, pt.y, z]);
            }
            let mut selected = sel;
            selected.point = points.len().checked_sub(1);
            return self.apply_routes(lanes, selected);
        }
        if down {
            let hit = project
                .lanes()
                .iter()
                .enumerate()
                .flat_map(|(lane, r)| {
                    r.vertices.iter().enumerate().map(move |(i, p)| {
                        (
                            Selection {
                                lane,
                                point: Some(i),
                            },
                            Vec2::new(p[0], p[1]).distance(pos),
                        )
                    })
                })
                .filter(|(_, dist)| {
                    *dist * view.min_element() * self.camera.zoom / self.doc.extent <= 10.
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((selected, _)) = hit {
                self.route = selected;
                self.geometry_dirty = true;
                return Ok(());
            }
        }
        let mut lanes = project.lanes().to_vec();
        let Some(lane) = lanes.get_mut(sel.lane) else {
            return Ok(());
        };
        let mut next = sel;
        if down {
            let z = if lane.manual_elevation == Some(true) {
                0.
            } else if matches!(lane.kind.as_str(), "shipping" | "shore") {
                project.water() as f32 + 7.
            } else {
                project.height_at(data, pos.x, pos.y)?
            };
            next.point = Some(lane.vertices.len());
            lane.vertices.push([pos.x, pos.y, z]);
        } else if let Some(i) = sel.point {
            lane.vertices[i][0] = pos.x;
            lane.vertices[i][1] = pos.y;
        } else {
            return Ok(());
        }
        self.apply_routes(lanes, next)
    }
    /// Draw the editable control polygon in orthographic view. Its screen
    /// coordinates use the same metre origin and positive Y as the height field.
    pub fn map_vertices(&self) -> Vec<Vertex> {
        let mut out = if self.tool == Tool::Flatten {
            self.flatten_vertices()
        } else {
            Vec::new()
        };
        let Some(map) = self.map() else { return out };
        let editing =
            self.tool == Tool::Route && self.map_sidebar.great_work.is_none() && self.map_layers[3];
        if editing {
            out.extend(self.route_vertices());
        }
        // MapViewer3D draws the plots on one plane, 10 m above the
        // preview site's 24 m lift, independent of cliff height.
        let span = self.doc.extent;
        let mut edge = |a: Vec2, b: Vec2, color: [f32; 3], half: f32, lift: Option<f32>| {
            let dir = b - a;
            let width = dir.normalize_or_zero().perp() * half / span;
            let steps = if lift.is_some() {
                1
            } else {
                (dir.length() * 256.).ceil().clamp(1., 256.) as usize
            };
            for i in 0..steps {
                let start = a.lerp(b, i as f32 / steps as f32);
                let end = a.lerp(b, (i + 1) as f32 / steps as f32);
                for p in [
                    start - width,
                    start + width,
                    end + width,
                    start - width,
                    end + width,
                    end - width,
                ] {
                    out.push(Vertex {
                        pos: p.extend(if lift.is_some() { -11. } else { -10. }).into(),
                        normal: [0., 0., lift.unwrap_or(0.) / span],
                        color,
                    })
                }
            }
        };
        if self.map_layers[0] {
            for (index, [x, y, w, h]) in map.city_boxes().enumerate() {
                let c = Vec2::new(x, y) / span;
                let size = Vec2::new(w, h) / span * 0.5;
                let r = Vec2::new(size.x, -size.y);
                let color = if self.map_sidebar.city == Some(index) {
                    [0.051, 1., 1.]
                } else {
                    [0.913, 0.558, 0.009]
                };
                for pair in [c - size, c + r, c + size, c - r, c - size].windows(2) {
                    edge(
                        pair[0],
                        pair[1],
                        color,
                        span * 0.00095 / self.camera.zoom,
                        Some(34.),
                    );
                }
            }
        }
        for &[x, y] in map.great_works().iter().filter(|_| self.map_layers[0]) {
            let center = Vec2::new(x, y);
            let point = |i| {
                (center + Vec2::from_angle(std::f32::consts::TAU * i as f32 / 64.) * 768.) / span
            };
            for i in 0..64 {
                edge(
                    point(i),
                    point(i + 1),
                    [0.78, 0.035, 0.8],
                    span * 0.00095 / self.camera.zoom,
                    Some(34.),
                );
            }
        }
        // map-editor-routes.ts: water routes are planning lines, never
        // opaque road ribbons. All land geometry belongs to the region scene.
        if self.map_layers[3] {
            let mut water = |v: &[[f32; 3]], shore: bool| {
                let color = if shore {
                    [0.07, 0.72, 0.63]
                } else {
                    [0.2, 0.83, 1.]
                };
                let width = (span * 0.0009 / self.camera.zoom).max(if shore { 3. } else { 6. });
                for pair in v.windows(2) {
                    let pos = |p: [f32; 3]| Vec2::new(p[0], p[1]) / span;
                    edge(pos(pair[0]), pos(pair[1]), color, width, Some(7.));
                }
            };
            if let Some(network) = self.map_transport() {
                use sc_map::transport::{SHIPPING_MAIN, SHIPPING_SHORE};
                for r in &network.routes {
                    if matches!(r.entry_id, SHIPPING_MAIN | SHIPPING_SHORE) {
                        water(&r.vertices, r.entry_id == SHIPPING_SHORE);
                    }
                }
            } else {
                for r in map
                    .lanes()
                    .iter()
                    .filter(|r| matches!(r.kind.as_str(), "shipping" | "shore"))
                {
                    water(&r.vertices, r.kind == "shore");
                }
            }
        }
        // South and west scale rulers, with the same 1500 m offset, tick
        // spacing and elevation used by MapViewer3D's two horizontal axes.
        if self.camera.perspective {
            let blue = [0.069, 0.342, 1.];
            let width = span * 0.00051 / self.camera.zoom;
            for (origin, axis, tick) in map_axes(span) {
                edge(
                    (origin + tick * 90.) / span,
                    (origin + axis * span + tick * 90.) / span,
                    blue,
                    width,
                    Some(20.),
                );
                for i in 0..=(span / 2048.).floor() as u32 {
                    let base = origin + axis * (i as f32 * 2048.);
                    edge(
                        base / span,
                        (base + tick * 150.) / span,
                        blue,
                        width,
                        Some(20.),
                    );
                }
            }
        }
        for &[x, y] in map.great_works().iter().filter(|_| self.map_layers[0]) {
            let eye = self.camera.eye().truncate() * span;
            for (face, rgb) in crate::ui::MapScene::gem_faces(Vec3::new(x, y, 254.), eye) {
                let color =
                    [16, 8, 0].map(|shift| (((rgb >> shift) & 255u32) as f32 / 255.).powf(2.2));
                out.extend(face.map(|p| Vertex {
                    pos: (p.truncate() / span).extend(-11.).into(),
                    normal: [0., 0., p.z / span],
                    color,
                }));
            }
        }
        // src/components/map/wind-arrows.ts and region-map.ts::windArrowRotation.
        if (self.map_preview == Some(9) || self.map_sidebar.wind)
            && let Content::Height { data, .. } = &self.doc.content
        {
            for (i, [x, y, _, _]) in map.city_boxes().enumerate() {
                let Some(direction) = map.city_wind(i) else {
                    continue;
                };
                let angle = (direction as f32 - 90.).to_radians();
                let axis = Vec2::from_angle(angle);
                let water = map.water() as f32;
                let lift =
                    (map.height_at(data, x, y).unwrap_or(water).max(water) - water + 40.) / span;
                for [along, across] in [
                    [-210., -25.],
                    [64., -25.],
                    [64., 25.],
                    [-210., -25.],
                    [64., 25.],
                    [-210., 25.],
                    [64., -75.],
                    [210., 0.],
                    [64., 75.],
                ] {
                    let p = (Vec2::new(x, y) + axis * along + axis.perp() * across) / span;
                    out.push(Vertex {
                        pos: p.extend(-11.).into(),
                        normal: [0., 0., lift],
                        color: [0.138, 0.761, 1.],
                    })
                }
            }
        }
        out
    }
    pub fn route_vertices(&self) -> Vec<Vertex> {
        let mut out = Vec::new();
        let mut triangle = |a: Vec2, b: Vec2, c: Vec2, color: [f32; 3], z: f32| {
            out.extend([a, b, c].map(|p| {
                Vertex {
                    pos: p
                        .extend(if self.camera.perspective { -10. } else { z })
                        .into(),
                    normal: [0., 0., 1.],
                    color,
                }
            }))
        };
        let xy = |p: &[f32; 3]| Vec2::new(p[0], p[1]) / self.doc.extent;
        let scale = 1. / self.camera.zoom;
        for (i, lane) in self.routes().iter().enumerate() {
            let selected = i == self.route.lane;
            // Do not paint the raw control polygon over the textured network.
            // The current stroke remains immediate while the next mesh compiles.
            let resolved = self.map_transport().is_some_and(|v| v.warning.is_none());
            if !selected && resolved {
                continue;
            }
            let color = if selected {
                [0.08, 0.52, 1.]
            } else {
                [0.97, 0.72, 0.18]
            };
            for pair in lane
                .vertices
                .windows(2)
                .filter(|_| !resolved || self.map_sidebar.drawing_from.is_some())
            {
                let (a, b) = (xy(&pair[0]), xy(&pair[1]));
                let t = (b - a).normalize_or_zero().perp() * 0.002 * scale;
                triangle(a - t, a + t, b + t, color, 1.9);
                triangle(a - t, b + t, b - t, color, 1.9);
            }
            for (j, p) in lane.vertices.iter().enumerate() {
                let focus = selected && self.route.point == Some(j);
                let c = if focus {
                    [1., 0.18, 0.05]
                } else if selected {
                    [1.; 3]
                } else {
                    color
                };
                let r = if focus { 0.011 } else { 0.007 } * scale;
                let q = xy(p);
                let x = Vec2::X * r;
                let y = Vec2::Y * r;
                let z = if focus { 2.1 } else { 2. };
                triangle(q - x, q + y, q + x, c, z);
                triangle(q + x, q - y, q - x, c, z);
            }
        }
        out
    }
}

pub(crate) fn map_axes(span: f32) -> [(Vec2, Vec2, Vec2); 2] {
    let half = span * 0.5;
    [
        (Vec2::new(-half, half + 1500.), Vec2::X, Vec2::Y),
        (Vec2::new(-half - 1500., -half), Vec2::Y, Vec2::NEG_X),
    ]
}

#[test]
fn studio_preview_path_preserves_control_points_and_explicit_straight_segments() {
    let mut lane = Route {
        id: "route-1".into(),
        kind: "highway".into(),
        vertices: vec![[0., 0., 0.], [80., 20., 0.], [140., 95., 0.]],
        smooth: None,
        snap_to_ground: Some(true),
        manual_elevation: None,
    };
    let authored = lane.vertices.clone();
    let display = lane.preview_path().unwrap();
    assert!(display.len() > authored.len());
    assert_eq!(display.first(), authored.first());
    assert_eq!(display.last(), authored.last());
    assert!(display.contains(&authored[1]));
    assert!(
        display
            .windows(2)
            .all(|p| (p[0][0] - p[1][0]).hypot(p[0][1] - p[1][1]) < 10.)
    );
    let sampled = display.into_owned();
    assert_eq!(lane.vertices, authored);
    lane.smooth = Some(false);
    assert_eq!(&*lane.preview_path().unwrap(), authored);
    lane.snap_to_ground = Some(false);
    lane.smooth = Some(true);
    assert_eq!(&*lane.preview_path().unwrap(), sampled);
}
