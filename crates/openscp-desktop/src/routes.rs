use super::*;
use crate::document::Vertex;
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
        let pos =
            (self.pick(ndc, view) / self.doc.size[0] as f32 - Vec2::splat(0.5)) * self.doc.extent;
        if !pos.is_finite() {
            return Ok(());
        }
        let sel = self.route;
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
        let pos = pos.clamp(
            Vec2::splat(-self.doc.extent * 0.5),
            Vec2::splat(self.doc.extent * 0.5),
        );
        let mut lanes = project.lanes().to_vec();
        let Some(lane) = lanes.get_mut(sel.lane) else {
            return Ok(());
        };
        let mut next = sel;
        if down {
            let z = if lane.manual_elevation == Some(true) {
                0.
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
        let editing = self.tool == Tool::Route && self.map_layers[3];
        if editing {
            out.extend(self.route_vertices());
        }
        // Re-sample heights in the vertex pass so drags deform the overlay too.
        let mut edge = |a: Vec2, b: Vec2, color: [f32; 3]| {
            let dir = b - a;
            let width = dir.normalize_or_zero().perp() * 0.0016 / self.camera.zoom;
            let steps = (dir.length() * 128.).ceil().clamp(1., 128.) as usize;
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
                        pos: p.extend(-10.).into(),
                        normal: [0., 0., 1.],
                        color,
                    })
                }
            }
        };
        if self.map_layers[0] {
            for [x, y, w, h] in map.city_boxes() {
                let c = Vec2::new(x, y) / self.doc.extent;
                let size = Vec2::new(w, h) / self.doc.extent * 0.5;
                let r = Vec2::new(size.x, -size.y);
                for pair in [c - size, c + r, c + size, c - r, c - size].windows(2) {
                    edge(pair[0], pair[1], [1., 0.82, 0.075]);
                }
            }
        }
        if self.map_layers[3] && !editing {
            for (kind, path) in map.routes() {
                let color = if matches!(kind, "shipping" | "shore") {
                    [0.2, 0.83, 1.]
                } else {
                    [0.91, 0.88, 0.78]
                };
                let pos = |p: [f32; 3]| Vec2::new(p[0], p[1]) / self.doc.extent;
                for pair in path.windows(2) {
                    edge(pos(pair[0]), pos(pair[1]), color);
                }
            }
        }
        out
    }
    pub fn route_vertices(&self) -> Vec<Vertex> {
        let mut out = Vec::new();
        let mut triangle = |a: Vec2, b: Vec2, c: Vec2, color: [f32; 3], z: f32| {
            out.extend([a, b, c].map(|p| Vertex {
                pos: p.extend(z).into(),
                normal: [0., 0., 1.],
                color,
            }))
        };
        let xy = |p: &[f32; 3]| Vec2::new(p[0], p[1]) / self.doc.extent;
        let scale = 1. / self.camera.zoom;
        for (i, lane) in self.routes().iter().enumerate() {
            let selected = i == self.route.lane;
            let color = if selected {
                [0.08, 0.52, 1.]
            } else {
                [0.97, 0.72, 0.18]
            };
            for pair in lane.vertices.windows(2) {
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
