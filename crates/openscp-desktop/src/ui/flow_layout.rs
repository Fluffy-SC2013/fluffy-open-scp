//! All positions are in graph space until projected. The canvas and inspector
//! must agree on the six distinct inputs, even when they share one texture.
use super::*;
use std::{cell::Cell, collections::HashMap, rc::Rc};

pub(super) const WIDTH: f32 = 224.;
pub(super) const ROW: f32 = 24.;
pub(super) const FIRST: f32 = 65.;
pub(super) const BODY: f32 = 102.;
const MATERIAL: f32 = FIRST + 5. * ROW + 16.;
const MARGIN: f32 = 26.;
const MAX: f32 = 2.;
const MIN: f32 = 0.10;
pub(super) fn height(kind: &str) -> f32 {
    if kind == "building-asset" {
        MATERIAL
    } else {
        BODY
    }
}
pub(super) fn has_input(kind: &str) -> bool {
    !matches!(kind, "map-source" | "texture-input" | "static-resource")
}
pub(super) fn center(slot: Option<u8>) -> f32 {
    slot.map_or(BODY * 0.5, |i| FIRST + ROW * f32::from(i))
}
pub(super) fn corner(v: &workflow::Node) -> Vec2 {
    Vec2::new(v.position[0] as f32, v.position[1] as f32)
}
pub(super) fn output(kind: &str) -> Vec2 {
    Vec2::new(WIDTH, height(kind) * 0.5)
}

#[derive(Default, Clone, Copy)]
pub(super) struct Bounds {
    pub origin: Vec2,
    pub size: Vec2,
}
#[derive(Default)]
pub(in crate::ui::shell::flow) struct Board {
    pub(super) bounds: Rc<Cell<Bounds>>,
    pub pointer: Option<Vec2>,
    pub pressed: Option<Vec2>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Input {
    pub index: usize,
    pub slot: Option<u8>,
    pub position: Vec2,
}

fn zoom_at(origin: Vec2, anchor: Vec2, zoom: f32, multiplier: f32) -> (f32, Vec2) {
    let next = (zoom * multiplier).clamp(MIN, MAX);
    (next, anchor + (origin - anchor) * (next / zoom))
}
fn fit_rect(min: Vec2, max: Vec2, size: Vec2) -> (f32, Vec2) {
    let inner = (size - Vec2::splat(2. * MARGIN)).max(Vec2::ONE);
    let zoom = (inner / (max - min).max(Vec2::ONE))
        .min_element()
        .clamp(MIN, 1.);
    (zoom, (size - (max + min) * zoom) * 0.5)
}
fn columns(incoming: &[Vec<usize>]) -> Vec<usize> {
    // Stable topological layering. Invalid graphs can still be laid out
    // while the user is repairing a cycle or a missing schema.
    let mut levels = vec![None; incoming.len()];
    for _ in 0..incoming.len() {
        let mut changed = false;
        for (i, parents) in incoming.iter().enumerate() {
            if levels[i].is_some() {
                continue;
            }
            if parents.iter().all(|&p| levels[p].is_some()) {
                levels[i] = Some(
                    parents
                        .iter()
                        .map(|&p| levels[p].unwrap() + 1)
                        .max()
                        .unwrap_or(0),
                );
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let fallback = levels.iter().flatten().max().copied().unwrap_or(0) + 1;
    levels
        .into_iter()
        .map(|depth| depth.unwrap_or(fallback))
        .collect()
}
fn snapped_input(
    n: &workflow::Node,
    i: usize,
    origin: Vec2,
    z: f32,
    pointer: Vec2,
) -> Option<Input> {
    if !has_input(&n.kind) {
        return None;
    }
    let left = origin + corner(n) * z;
    let slot = (n.kind == "building-asset").then(|| {
        (((pointer.y - left.y) / z - FIRST) / ROW)
            .round()
            .clamp(0., 5.) as u8
    });
    let position = left + Vec2::Y * (center(slot) * z);
    let delta = pointer - position;
    let horizontal = delta.x >= -12. && delta.x <= (WIDTH * z).max(12.);
    let vertical = if slot.is_some() {
        delta.y.abs() <= (ROW * 0.5 * z).max(5.)
    } else {
        delta.y.abs() <= (BODY * 0.5 * z).max(8.)
    };
    (horizontal && vertical).then_some(Input {
        index: i,
        slot,
        position,
    })
}
impl Flow {
    pub(super) fn local(&self, point: Point<Pixels>) -> Vec2 {
        xy(point) - self.board.bounds.get().origin
    }
    pub(super) fn scale(&mut self, delta: f32, anchor: Option<Vec2>) {
        let point = anchor.unwrap_or_else(|| self.board.bounds.get().size * 0.5);
        (self.zoom, self.origin) = zoom_at(self.origin, point, self.zoom, delta)
    }
    pub(in crate::ui::shell) fn fit(&mut self) {
        let size = self.board.bounds.get().size;
        let Some(doc) = &self.doc else { return };
        if size.min_element() < 1. || doc.graph.nodes.is_empty() {
            return;
        }
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = Vec2::splat(f32::NEG_INFINITY);
        for n in &doc.graph.nodes {
            min = min.min(corner(n));
            max = max.max(corner(n) + Vec2::new(WIDTH, height(&n.kind)));
        }
        (self.zoom, self.origin) = fit_rect(min, max, size)
    }
    pub(in crate::ui::shell) fn frame_selected(&mut self) {
        let Some(n) = self
            .doc
            .as_ref()
            .and_then(|doc| doc.graph.nodes.get(self.selected))
        else {
            return;
        };
        self.zoom = self.zoom.max(0.9);
        self.origin = self.board.bounds.get().size * 0.5
            - (corner(n) + Vec2::new(WIDTH, height(&n.kind)) * 0.5) * self.zoom;
    }
    pub(super) fn arrange(&mut self) {
        let Some(doc) = &self.doc else { return };
        let g = &doc.graph;
        let indices: HashMap<_, _> = g
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (&n.id, i))
            .collect();
        let incoming: Vec<Vec<_>> = g
            .nodes
            .iter()
            .map(|node| {
                g.dependencies
                    .get(&node.id)
                    .into_iter()
                    .flatten()
                    .filter_map(|id| indices.get(id).copied())
                    .collect()
            })
            .collect();
        let levels = columns(&incoming);
        let mut heights = vec![0.; levels.iter().max().copied().unwrap_or(0) + 1];
        for (node, &level) in g.nodes.iter().zip(&levels) {
            heights[level] += height(&node.kind) + 28.;
        }
        let tallest = heights.iter().copied().fold(0., f32::max);
        let mut cursor = heights
            .iter()
            .map(|h| 32. + (tallest - h) * 0.5)
            .collect::<Vec<_>>();
        let destinations = g
            .nodes
            .iter()
            .zip(levels)
            .map(|(node, level)| {
                let pos = [
                    32. + level as f64 * f64::from(WIDTH + 94.),
                    f64::from(cursor[level]),
                ];
                cursor[level] += height(&node.kind) + 28.;
                pos
            })
            .collect::<Vec<_>>();
        if g.nodes
            .iter()
            .zip(&destinations)
            .any(|(n, pos)| n.position != *pos)
        {
            self.remember();
            for (node, pos) in self
                .doc
                .as_mut()
                .unwrap()
                .graph
                .nodes
                .iter_mut()
                .zip(destinations)
            {
                node.position = pos;
            }
            self.modified = true;
        }
        self.fit()
    }
    pub(super) fn hit_input(&self, point: Vec2) -> Option<Input> {
        let source = self.source.as_ref()?;
        self.doc
            .as_ref()?
            .graph
            .nodes
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, n)| &n.id != source)
            .find_map(|(i, n)| snapped_input(n, i, self.origin, self.zoom, point))
    }
    pub(in crate::ui::shell) fn cancel_link(&mut self) {
        self.source = None;
        self.board.pointer = None;
        self.board.pressed = None;
    }
}
#[cfg(test)]
mod tests {
    use super::{MARGIN, Vec2, center, columns, fit_rect, snapped_input, workflow, zoom_at};
    #[test]
    fn material_inputs_remain_distinct_at_low_zoom_and_after_panning() {
        let mut node = workflow::Node {
            id: "building".into(),
            kind: "building-asset".into(),
            schema: "s.json".into(),
            position: [430., 160.],
        };
        let pan = Vec2::new(-139., 224.);
        for zoom in [0.3, 0.65, 1., 2.] {
            let left = pan + Vec2::new(430., 160.) * zoom;
            for slot in 0..6 {
                let point = left + Vec2::new(-2., center(Some(slot)) * zoom);
                let pin = snapped_input(&node, 4, pan, zoom, point).unwrap();
                assert_eq!(pin.slot, Some(slot));
                assert_eq!(pin.index, 4);
            }
            assert!(snapped_input(&node, 4, pan, zoom, left).is_none())
        }
        node.kind = "texture-input".into();
        assert!(snapped_input(&node, 4, pan, 1., pan + Vec2::new(430., 211.)).is_none())
    }
    #[test]
    fn anchored_zoom_stays_under_the_cursor_at_both_limits() {
        let cursor = Vec2::new(330., 412.);
        let start = Vec2::new(-85., 11.);
        let before = (cursor - start) / 0.9;
        for step in [0.001, 0.86, 1.1, 30.] {
            let (z, o) = zoom_at(start, cursor, 0.9, step);
            assert!((o + before * z).distance(cursor) < 0.001);
        }
    }
    #[test]
    fn fitting_keeps_negative_coordinates_within_the_board() {
        let min = Vec2::new(-730., -100.);
        let max = Vec2::new(1320., 1170.);
        let size = Vec2::new(850., 550.);
        let (z, o) = fit_rect(min, max, size);
        let start = o + min * z;
        let end = o + max * z;
        assert!(
            start.min_element() >= MARGIN - 0.01 && (size - end).min_element() >= MARGIN - 0.01
        );
        assert!((start + end).distance(size) < 0.001)
    }
    #[test]
    fn layout_supports_fan_in_arbitrary_order_and_cycles() {
        assert_eq!(
            columns(&[vec![1], vec![2, 3], vec![], vec![]]),
            [2, 1, 0, 0]
        );
        assert_eq!(columns(&[vec![1], vec![0], vec![]]), [1, 1, 0]);
    }
}
