// Native previews use the same validated RW4 clip bindings as the existing
// viewer, but retain indexed data instead of serialising and reparsing GLBs.
use super::*;

pub struct MotionMesh {
    pub indices: Vec<u32>,
    pub packed: Option<Vec<([u8; 4], [i16; 4])>>,
}

pub struct Clip {
    pub id: u32,
    pub resource: Option<u32>,
    pub skins: Vec<Option<sc_exporter::SkinData>>,
    slot: usize,
    binding: Binding,
}

impl Clip {
    pub fn duration(&self) -> f32 {
        if self.resource.is_some() {
            2.
        } else {
            self.binding.end.max(0.001)
        }
    }

    pub fn sample(&self, progress: f32) -> (f32, [f32; 4]) {
        let b = &self.binding;
        let time = b.start + (b.end - b.start) * progress.clamp(0., 1.);
        let values = if let Some(timeline) = &b.timeline {
            timeline.sample(time)
        } else {
            let mut values = [0.; 4];
            if self.slot < 4 {
                values[self.slot] = time;
            }
            values
        };
        (time, values)
    }
}

#[derive(Default)]
pub struct Program {
    pub meshes: Vec<MotionMesh>,
    pub clips: Vec<Clip>,
}

pub fn read(
    state: &AppState,
    package_id: u64,
    session: &crate::package_service::LotEditorSession,
    lod: usize,
    bytes: &[u8],
) -> Option<Program> {
    let manager = &state.packages;
    let props = &session.document.properties;
    session.model_lods.get(lod)?.as_ref()?;
    let hash = 0x00F9_EFBB + lod as u32;
    let animation_state = if props.get(0x0CA5_CF4A).is_some() {
        let packages = manager.all_packages_with_ids().ok()?;
        let current = manager.get(package_id).ok()?;
        matching_animation_state(props, session.tgi.clone().into(), hash, |state| {
            std::iter::once(current.as_ref())
                .chain(
                    packages
                        .iter()
                        .filter(|(id, _)| *id != package_id)
                        .map(|(_, p)| p.as_ref()),
                )
                .find_map(|package| {
                    let raw = PropertyFile::parse(&read_bounded(package, state)?).ok()?;
                    Some(flatten_lot_parents_with_sources(raw, package, manager, &[]))
                })
        })
    } else {
        None
    };
    let candidates: Vec<_> = bindings(props)
        .chain(choreography_clips(props))
        .chain(animation_state.iter().flat_map(choreography_clips))
        .collect();
    if candidates.is_empty() {
        return None;
    }
    // Only the LOD actually on screen can supply the skeleton and mesh.
    let mut program = Program::default();
    inspect_model(
        bytes,
        props,
        animation_state.as_ref(),
        &candidates,
        None,
        |binding, slot, anim, skeleton, meshes, packed| {
            if program.meshes.is_empty() {
                if meshes.iter().any(|mesh| {
                    mesh.triangles
                        .iter()
                        .flatten()
                        .any(|&i| i as usize >= mesh.vertices.len())
                }) {
                    return;
                }
                program.meshes = meshes
                    .iter()
                    .zip(packed)
                    .map(|(mesh, motion)| {
                        let mut indices: Vec<_> =
                            mesh.triangles.iter().flatten().copied().collect();
                        // Rigid panels reuse the same packed pivot and axis.
                        // Evaluate each distinct matrix once per frame.
                        let packed = motion.as_ref().map(|vertices| {
                            let mut cache = std::collections::HashMap::new();
                            let mut keys = Vec::new();
                            for index in &mut indices {
                                let key = vertices[*index as usize].components();
                                *index = *cache.entry(key).or_insert_with(|| {
                                    keys.push(key);
                                    (keys.len() - 1) as u32
                                });
                            }
                            keys
                        });
                        MotionMesh { indices, packed }
                    })
                    .collect();
            }
            let skins = meshes
                .iter()
                .zip(packed)
                .map(|(mesh, motion)| {
                    if motion.is_some() {
                        return None;
                    }
                    sc_exporter::extract_skin(mesh, skeleton, std::slice::from_ref(anim))
                        .filter(|skin| skin.clips.iter().any(|clip| !clip.tracks.is_empty()))
                })
                .collect();
            program.clips.push(Clip {
                id: binding.id,
                resource: binding.resource_id,
                skins,
                slot,
                binding: binding.clone(),
            });
        },
    );
    (!program.clips.is_empty()).then_some(program)
}
