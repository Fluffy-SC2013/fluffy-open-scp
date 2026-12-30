//! Counters for the asset viewer colour pass (PropertyEditorRenderTelemetry.vue).
//! Count commands at submission, including instances and cached render bundles.
//! This excludes the shadow map, readback and GPUI's own composition pass.
use std::ops::Range;
use wgpu as w;

#[derive(Clone, Copy)]
pub(crate) enum Program {
    Mesh,
    Diffuse,
    Facade,
    Vehicle,
    Floor,
    Guide,
    Plane,
    Symbol,
    Beam,
    Decal,
    Sign,
    Additive,
    Sprite,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FrameStats {
    pub calls: u64,
    pub triangles: u64,
    pub(super) programs: u32,
    pub textures: usize,
    pub geometries: usize,
}

pub(super) struct Recorded {
    pub commands: w::RenderBundle,
    pub stats: FrameStats,
}

impl FrameStats {
    pub fn programs(self) -> u32 {
        self.programs.count_ones()
    }
    pub fn count(&mut self, program: Program, vertices: usize, instances: usize) {
        let triangles = match program {
            Program::Guide => 0,
            Program::Floor => vertices.saturating_sub(2),
            _ => vertices / 3,
        };
        self.calls += 1;
        self.triangles += triangles as u64 * instances as u64;
        self.programs |= 1 << program as u32;
    }
    pub fn draw(
        &mut self,
        pass: &mut w::RenderPass<'_>,
        program: Program,
        vertices: Range<u32>,
        instances: Range<u32>,
    ) {
        self.count(program, vertices.len(), instances.len());
        pass.draw(vertices, instances);
    }
    pub(super) fn execute(&mut self, pass: &mut w::RenderPass<'_>, bundle: &Recorded) {
        pass.execute_bundles([&bundle.commands]);
        let src = bundle.stats;
        self.calls += src.calls;
        self.triangles += src.triangles;
        self.programs |= src.programs;
        self.textures += src.textures;
        self.geometries += src.geometries;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn studio_frame_counts_instances_strips_lines_and_distinct_programs() {
        let mut frame = FrameStats::default();
        frame.count(Program::Floor, 10, 4);
        frame.count(Program::Guide, 32, 1);
        frame.count(Program::Mesh, 9, 3);
        frame.count(Program::Mesh, 6, 2);
        assert_eq!((frame.calls, frame.triangles, frame.programs()), (4, 45, 3));
    }
}
