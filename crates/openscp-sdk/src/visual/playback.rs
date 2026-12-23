//! CPU-side presentation of immutable city snapshots. No timer, graphics
//! device, or game-process access. Use a fresh channel for every city session.
use super::timeline::{self, Snapshot};
use crate::{ResourceId, rw4::Mat4};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("visual.invalid_pose")]
    Pose,
    #[error("visual.duplicate_entity")]
    Duplicate,
    #[error("visual.entity_limit")]
    Limit,
    #[error(transparent)]
    Clock(#[from] timeline::Error),
}

/// A rigid transform in native Z-up coordinates. Rotation is XYZW.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    position: [f32; 3],
    rotation: [f32; 4],
}

fn normalized(q: [f64; 4]) -> Result<[f32; 4], Error> {
    let length = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    if !length.is_finite() || length == 0.0 {
        return Err(Error::Pose);
    }
    Ok(q.map(|v| (v / length) as f32))
}

impl Pose {
    pub fn new(position: [f32; 3], rotation: [f32; 4]) -> Result<Self, Error> {
        if !position.into_iter().all(f32::is_finite) {
            return Err(Error::Pose);
        }
        Ok(Self {
            position,
            rotation: normalized(rotation.map(f64::from))?,
        })
    }
    pub fn position(self) -> [f32; 3] {
        self.position
    }
    pub fn rotation(self) -> [f32; 4] {
        self.rotation
    }

    /// Column-major local-to-world, compatible with visual::Scene::transform.
    pub fn matrix(self) -> Mat4 {
        let [x, y, z, w] = self.rotation;
        let [a, b, c] = self.position;
        [
            1. - 2. * (y * y + z * z),
            2. * (x * y + w * z),
            2. * (x * z - w * y),
            0.,
            2. * (x * y - w * z),
            1. - 2. * (x * x + z * z),
            2. * (y * z + w * x),
            0.,
            2. * (x * z + w * y),
            2. * (y * z - w * x),
            1. - 2. * (x * x + y * y),
            0.,
            a,
            b,
            c,
            1.,
        ]
    }

    fn interpolate(self, next: Self, t: f64) -> Self {
        if self == next {
            return self;
        }
        let position = std::array::from_fn(|i| {
            ((1. - t) * f64::from(self.position[i]) + t * f64::from(next.position[i])) as f32
        });
        if self.rotation == next.rotation {
            return Self { position, ..self };
        }
        let a = self.rotation.map(f64::from);
        let mut b = next.rotation.map(f64::from);
        let mut dot = a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        if dot < 0. {
            b = b.map(|v| -v);
            dot = -dot;
        }
        let (left, right) = if dot > 0.9995 {
            (1. - t, t)
        } else {
            let angle = dot.acos();
            let s = angle.sin();
            (((1. - t) * angle).sin() / s, (t * angle).sin() / s)
        };
        let rotation = normalized(std::array::from_fn(|i| a[i] * left + b[i] * right))
            .expect("shortest arc of finite unit quaternions");
        Self { position, rotation }
    }
}

/// Increment generation on teleport or ID reuse. Static meshes stay in the
/// renderer's resource cache, keyed by model TGI.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Instance {
    pub id: u64,
    pub generation: u64,
    pub model: ResourceId,
    pub pose: Pose,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub cut: u64,
    pub pose: Pose,
}

#[derive(Debug)]
pub struct World {
    camera: Camera,
    entities: Vec<Instance>,
}

impl World {
    /// Canonicalize once on the producer, before taking the publication lock.
    pub fn new(camera: Camera, mut entities: Vec<Instance>, limit: usize) -> Result<Self, Error> {
        if entities.len() > limit {
            return Err(Error::Limit);
        }
        entities.sort_unstable_by_key(|e| e.id);
        if entities.windows(2).any(|w| w[0].id == w[1].id) {
            return Err(Error::Duplicate);
        }
        Ok(Self { camera, entities })
    }
}

type Sample = Arc<Snapshot<World>>;
type History = Arc<Mutex<VecDeque<Sample>>>;

/// One writer, multiple readers. Only the three newest snapshots are retained
/// by the channel. Outstanding frames keep their own snapshots alive.
pub struct Publisher(History);
#[derive(Clone)]
pub struct Player(History);

pub fn channel(first: Snapshot<World>) -> (Publisher, Player) {
    let mut queue = VecDeque::with_capacity(3);
    queue.push_back(Arc::new(first));
    let history = Arc::new(Mutex::new(queue));
    (Publisher(history.clone()), Player(history))
}

impl Publisher {
    pub fn publish(&mut self, next: Snapshot<World>) -> Result<(), Error> {
        let next = Arc::new(next);
        let mut history = self.0.lock().expect("snapshot queue");
        let latest = history.back().expect("nonempty history");
        if next.at <= latest.at {
            return Err(timeline::Error::TimeOrder.into());
        }
        if next.tick < latest.tick {
            return Err(timeline::Error::TickReset.into());
        }
        let retired = if history.len() == 3 {
            history.pop_front()
        } else {
            None
        };
        history.push_back(next);
        drop(history);
        drop(retired);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Exact,
    Interpolated,
    BeforeHistory,
    Held,
    Gap,
}

pub struct Frame {
    from: Sample,
    to: Sample,
    alpha: f64,
    phase: Phase,
}

impl Player {
    /// Request a time on the producer clock, normally now minus one sample
    /// interval. Hold the prior state across gaps larger than max_gap.
    pub fn frame(&self, at: Duration, max_gap: Duration) -> Frame {
        let q = self.0.lock().expect("snapshot queue");
        let hold = |s: &Sample, phase| Frame {
            from: s.clone(),
            to: s.clone(),
            alpha: 0.,
            phase,
        };
        let i = q.partition_point(|s| s.at < at);
        if i == q.len() {
            return hold(&q[i - 1], Phase::Held);
        }
        if q[i].at == at {
            return hold(&q[i], Phase::Exact);
        }
        if i == 0 {
            return hold(&q[0], Phase::BeforeHistory);
        }
        let from = &q[i - 1];
        let to = &q[i];
        let span = to.at - from.at;
        if span > max_gap {
            return hold(from, Phase::Gap);
        }
        Frame {
            from: from.clone(),
            to: to.clone(),
            alpha: (at - from.at).as_secs_f64() / span.as_secs_f64(),
            phase: Phase::Interpolated,
        }
    }
}

impl Frame {
    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn ticks(&self) -> (u64, u64) {
        (self.from.tick, self.to.tick)
    }
    pub fn alpha(&self) -> f64 {
        self.alpha
    }

    /// A live host camera can still move when the simulation is paused.
    pub fn camera(&self, live: Option<Pose>) -> Pose {
        if let Some(pose) = live {
            return pose;
        }
        let a = self.from.value.camera;
        let b = self.to.value.camera;
        if a.cut != b.cut {
            return a.pose;
        }
        a.pose.interpolate(b.pose, self.alpha)
    }

    /// Linear merge, no per-frame allocation. Spawn, despawn, teleport and
    /// model changes become visible at their source timestamp. The callback
    /// runs without a publication lock.
    pub fn visit(&self, draw: impl FnMut(Instance)) {
        self.visit_if(|_| true, draw);
    }

    pub(super) fn visit_if(
        &self,
        mut due: impl FnMut(&Instance) -> bool,
        mut draw: impl FnMut(Instance),
    ) {
        let mut next = self.to.value.entities.iter().peekable();
        for mut entity in self.from.value.entities.iter().copied() {
            if !due(&entity) {
                continue;
            }
            if self.phase == Phase::Interpolated {
                while next.peek().is_some_and(|e| e.id < entity.id) {
                    next.next();
                }
                if let Some(other) = next.peek()
                    && other.id == entity.id
                    && other.generation == entity.generation
                    && other.model == entity.model
                {
                    entity.pose = entity.pose.interpolate(other.pose, self.alpha);
                }
            }
            draw(entity);
        }
    }
}
