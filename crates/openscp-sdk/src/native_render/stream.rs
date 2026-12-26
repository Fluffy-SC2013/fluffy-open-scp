//! Ordered, sparse updates for one fixed city. See SDK README for SCP1 framing.
use crate::{ResourceId, rw4::Mat4};
use std::io::{self, Read, Write};

pub const MAX_EDITS: usize = 8192;
#[derive(Clone, Debug, PartialEq)]
pub struct Packet {
    pub environment: u32,
    pub base_tick: u64,
    pub sequence: u64,
    pub tick: u64,
    pub camera: Option<Mat4>,
    pub edits: Vec<(u64, ResourceId, Mat4)>,
}
fn bytes<const N: usize>(r: &mut impl Read) -> io::Result<[u8; N]> {
    let mut buf = [0; N];
    r.read_exact(&mut buf)?;
    Ok(buf)
}
fn matrix(r: &mut impl Read) -> io::Result<Mat4> {
    let mut m = [0.; 16];
    for x in &mut m {
        *x = f32::from_le_bytes(bytes(r)?);
    }
    Ok(m)
}
impl Packet {
    /// Clean EOF is allowed only between packets. Stop the stream on I/O errors.
    pub fn read(r: &mut impl Read) -> io::Result<Option<Self>> {
        let mut magic = [0; 4];
        match r.read_exact(&mut magic[..1]) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            result => result?,
        }
        r.read_exact(&mut magic[1..])?;
        if &magic != b"SCP1" {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let environment = u32::from_le_bytes(bytes(r)?);
        let base_tick = u64::from_le_bytes(bytes(r)?);
        let sequence = u64::from_le_bytes(bytes(r)?);
        let tick = u64::from_le_bytes(bytes(r)?);
        let count = u32::from_le_bytes(bytes(r)?) as usize;
        if count > MAX_EDITS {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let camera = match bytes(r)? {
            [0] => None,
            [1] => Some(matrix(r)?),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        let mut edits = Vec::with_capacity(count);
        for _ in 0..count {
            let key = u64::from_le_bytes(bytes(r)?);
            let model = ResourceId {
                type_id: u32::from_le_bytes(bytes(r)?),
                group: u32::from_le_bytes(bytes(r)?),
                instance: u32::from_le_bytes(bytes(r)?),
            };
            edits.push((key, model, matrix(r)?));
        }
        Ok(Some(Self {
            environment,
            base_tick,
            sequence,
            tick,
            camera,
            edits,
        }))
    }
    /// Send over a buffered pipe. Flush once per frame.
    pub fn write(&self, w: &mut impl Write) -> io::Result<()> {
        if self.edits.len() > MAX_EDITS {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        w.write_all(b"SCP1")?;
        w.write_all(&self.environment.to_le_bytes())?;
        for x in [self.base_tick, self.sequence, self.tick] {
            w.write_all(&x.to_le_bytes())?;
        }
        w.write_all(&(self.edits.len() as u32).to_le_bytes())?;
        w.write_all(&[self.camera.is_some() as u8])?;
        if let Some(m) = self.camera {
            for x in m {
                w.write_all(&x.to_le_bytes())?;
            }
        }
        for (key, model, m) in &self.edits {
            w.write_all(&key.to_le_bytes())?;
            for x in [model.type_id, model.group, model.instance] {
                w.write_all(&x.to_le_bytes())?;
            }
            for x in m {
                w.write_all(&x.to_le_bytes())?;
            }
        }
        Ok(())
    }
}

/// Create a new receiver whenever the host replaces the scene.
pub struct Receiver {
    environment: u32,
    base_tick: u64,
    sequence: Option<u64>,
    tick: u64,
    camera: Option<Mat4>,
}
impl Receiver {
    pub fn new(environment: u32, base_tick: u64) -> Self {
        Self {
            environment,
            base_tick,
            sequence: None,
            tick: base_tick,
            camera: None,
        }
    }
    pub fn has_camera(&self) -> bool {
        self.camera.is_some()
    }
    fn check(&self, p: &Packet) -> Result<(), &'static str> {
        if (p.environment, p.base_tick) != (self.environment, self.base_tick) {
            return Err("wrong scene");
        }
        if self.sequence.is_some_and(|s| s >= p.sequence) || p.tick < self.tick {
            return Err("stale packet");
        }
        if p.edits.len() > MAX_EDITS {
            return Err("too many edits");
        }
        if p.camera.is_some_and(|m| {
            !m.iter().all(|x| x.is_finite()) || [m[3], m[7], m[11], m[15]] == [0.; 4]
        }) {
            return Err("invalid camera");
        }
        Ok(())
    }
    /// Call between render submissions. Returns bytes written, including camera.
    pub fn apply(
        &mut self,
        city: &mut super::CityPass,
        queue: &wgpu::Queue,
        p: &Packet,
    ) -> Result<u64, &'static str> {
        let (mut bytes, camera) = self.apply_scene(city, queue, p)?;
        if let Some(m) = camera {
            city.set_camera(queue, &m);
            bytes += 64;
        }
        Ok(bytes)
    }
    // Keep packet history unjittered. A temporal renderer uploads its own
    // raster projection instead of writing the camera buffer twice.
    pub(super) fn apply_scene(
        &mut self,
        city: &mut super::CityPass,
        queue: &wgpu::Queue,
        p: &Packet,
    ) -> Result<(u64, Option<Mat4>), &'static str> {
        self.check(p)?;
        let bytes = city.patch(queue, p)?;
        let changed = p.camera.filter(|m| Some(*m) != self.camera);
        self.camera = changed.or(self.camera);
        self.tick = p.tick;
        self.sequence = Some(p.sequence);
        Ok((bytes, changed))
    }
}
use std::time::Duration;

/// One fixed scene, one display clock. Discard with the scene.
/// Interpolates translations only. Never extrapolates or delays camera updates.
pub struct SmoothReceiver {
    inner: Receiver,
    last: Option<Duration>,
    motion: Option<Motion>,
}
struct Motion {
    start: Duration,
    span: Duration,
    sample: Packet,
    endpoints: Vec<([f32; 3], [f32; 3])>,
}
fn translation(m: Mat4) -> [f32; 3] {
    [m[12], m[13], m[14]]
}
fn blendable(a: Mat4, b: Mat4) -> bool {
    a[..12] == b[..12]
        && a != b
        && (12..15).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>() <= 32. * 32.
}
impl SmoothReceiver {
    pub fn new(environment: u32, base_tick: u64) -> Self {
        Self {
            inner: Receiver::new(environment, base_tick),
            last: None,
            motion: None,
        }
    }
    pub fn has_camera(&self) -> bool {
        self.inner.has_camera()
    }

    /// Accept an ordered packet. Use the same monotonic clock for advance.
    pub fn apply(
        &mut self,
        city: &mut super::CityPass,
        queue: &wgpu::Queue,
        mut p: Packet,
        now: Duration,
    ) -> Result<u64, &'static str> {
        self.inner.check(&p)?;
        if self.last.is_some() && p.edits.is_empty() && p.tick == self.inner.tick {
            return self.inner.apply(city, queue, &p);
        }
        // Reject bad packets before completing even a single old edit.
        city.resident.validate_packet(&p)?;
        let bytes = self.advance(city, queue, Duration::MAX)?;
        let span = self.last.and_then(|t| now.checked_sub(t)).filter(|dt| {
            !dt.is_zero()
                && *dt <= Duration::from_millis(250)
                && self.inner.sequence.and_then(|s| s.checked_add(1)) == Some(p.sequence)
                && self.inner.tick.checked_add(1) == Some(p.tick)
        });
        self.last = Some(now);
        let Some(span) = span else {
            return Ok(bytes + self.inner.apply(city, queue, &p)?);
        };
        let mut endpoints = Vec::new();
        let mut moving = Vec::new();
        p.edits.retain(|&(key, model, target)| {
            let from = city.resident.current_transform(key);
            if !blendable(from, target) {
                return true;
            }
            endpoints.push((translation(from), translation(target)));
            moving.push((key, model, from));
            false
        });
        let bytes = bytes + self.inner.apply(city, queue, &p)?;
        if !moving.is_empty() {
            p.edits = moving;
            p.camera = None;
            self.motion = Some(Motion {
                start: now,
                span,
                sample: p,
                endpoints,
            });
        }
        Ok(bytes)
    }
    /// Sample before drawing, including frames without a new packet.
    pub fn advance(
        &mut self,
        city: &mut super::CityPass,
        queue: &wgpu::Queue,
        now: Duration,
    ) -> Result<u64, &'static str> {
        let Some(m) = &mut self.motion else {
            return Ok(0);
        };
        let elapsed = now.saturating_sub(m.start);
        let done = elapsed >= m.span;
        let t = elapsed.as_secs_f32() / m.span.as_secs_f32();
        for ((_, _, matrix), &(a, b)) in m.sample.edits.iter_mut().zip(&m.endpoints) {
            for i in 0..3 {
                matrix[12 + i] = if done { b[i] } else { a[i] + (b[i] - a[i]) * t };
            }
        }
        let bytes = city.patch(queue, &m.sample)?;
        if done {
            self.motion = None;
        }
        Ok(bytes)
    }
}
/// Only offline x86 build verified for these two native layouts.
pub const OFFLINE_EXE_SHA256: [u8; 32] = [
    0x2b, 0x0a, 0xff, 0x52, 0x7b, 0xaa, 0x3a, 0xa5, 0x36, 0xac, 0xa6, 0xc6, 0x83, 0x32, 0xc2, 0x08,
    0xd1, 0xdb, 0xd9, 0x04, 0x69, 0x5f, 0x0f, 0x98, 0x5d, 0x17, 0xd5, 0x6b, 0x12, 0x8d, 0x48, 0xab,
];

/// Host identity before distance culling and LOD compaction. A model ID is
/// local to the graphics game. The host must increment generation on reuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstanceSlot {
    pub model_id: u32,
    pub slot: u32,
    pub generation: u64,
}

/// Fields copied from cModelInstanceLODSet, not a binary ABI or a process pointer.
#[derive(Clone, Copy, Debug)]
pub struct InstanceUpdate {
    pub id: InstanceSlot,
    pub slot_info: u32,
    pub axes: [[f32; 3]; 3],
    pub translation: [f32; 3],
    pub scale: f32,
}
impl InstanceUpdate {
    /// Read one retained slot from a host-owned, coherent copy of a model's
    /// transform vector. Slot indices include holes. No pointers are followed.
    /// Supply a lifecycle generation separately: the u16 at byte 6 counts
    /// ordinary modifications and can wrap while the instance is still alive.
    pub fn from_offline_slots(
        exe_sha256: &[u8; 32],
        id: InstanceSlot,
        slots: &[u8],
    ) -> Result<Self, &'static str> {
        let (slots, tail) = slots.as_chunks::<60>();
        if !tail.is_empty() {
            return Err("invalid instance vector");
        }
        let raw = slots.get(id.slot as usize).ok_or("slot out of range")?;
        Self::from_offline_slot(exe_sha256, id, raw)
    }

    /// Decode a single dirty entry. The host supplies its original slot identity
    /// and copies only this entry while the model's slot vector is stable.
    pub fn from_offline_slot(
        exe_sha256: &[u8; 32],
        id: InstanceSlot,
        raw: &[u8; 60],
    ) -> Result<Self, &'static str> {
        if exe_sha256 != &OFFLINE_EXE_SHA256 {
            return Err("unverified instance layout");
        }
        if id.model_id > i32::MAX as u32 || id.slot >= 0x3fff_ffff {
            return Err("invalid instance binding");
        }
        let slot_info = u32::from_le_bytes(raw[..4].try_into().unwrap());
        if slot_info & 0x8000_0000 != 0 {
            return Err("released instance slot");
        }
        if raw[4] & 4 == 0 {
            return Err("inactive instance transform");
        }
        let float = |offset: usize| f32::from_le_bytes(raw[offset..offset + 4].try_into().unwrap());
        let vector = |offset: usize| std::array::from_fn(|i| float(offset + 4 * i));
        let update = Self {
            id,
            slot_info,
            translation: vector(8),
            scale: float(20),
            axes: std::array::from_fn(|i| vector(24 + 12 * i)),
        };
        update.matrix()?;
        Ok(update)
    }

    // cSPTransform::ConvertToMatrix4 scales the axes but not the translation.
    fn matrix(&self) -> Result<Mat4, &'static str> {
        if self.slot_info & 0x8000_0000 != 0 {
            return Err("released instance slot");
        }
        let mut m = [0.; 16];
        for (column, axis) in self.axes.iter().enumerate() {
            for (row, value) in axis.iter().enumerate() {
                m[4 * column + row] = value * self.scale;
            }
        }
        m[12..15].copy_from_slice(&self.translation);
        m[15] = 1.;
        if !m.iter().all(|v| v.is_finite()) {
            return Err("invalid instance transform");
        }
        Ok(m)
    }
}
struct BoundSlot {
    active: bool,
    generation: u64,
    key: u64,
    model: ResourceId,
    matrix: Mat4,
}

/// Fixed scene producer. Map graphics slots to known Overview instances once.
/// Deliver every emitted packet in order. Rebuild both ends on a scene or
/// binding change, or on transport loss. Sparse input omits unchanged slots.
pub struct InstanceSource {
    environment: u32,
    base_tick: u64,
    tick: u64,
    sequence: u64,
    slots: std::collections::HashMap<(u32, u32), BoundSlot>,
}
impl InstanceSource {
    /// Match a synchronized initial snapshot without treating a slot as a save key.
    /// The graphics table contains (group << 32 | instance, model index).
    /// Refuse coincident duplicates rather than guessing from LOD or batch order.
    pub fn from_snapshot(
        environment: u32,
        base_tick: u64,
        scene: &crate::restoration::Overview,
        table: &[(u64, i32)],
        initial: &[InstanceUpdate],
    ) -> Result<Self, &'static str> {
        use std::collections::HashMap;
        let mut by_key = HashMap::new();
        let mut ids = std::collections::HashSet::new();
        for &(key, index) in table {
            if index == -1 {
                continue;
            }
            if index < 0 || by_key.insert(key, index as u32).is_some() || !ids.insert(index) {
                return Err("invalid graphics model table");
            }
        }
        let bits = |m: Mat4| m.map(|v| if v == 0. { 0 } else { v.to_bits() });
        let mut lookup = HashMap::new();
        for item in scene.batches.iter().flat_map(|b| &b.instances) {
            let gfx = item.binding.graphics;
            let key = (u64::from(gfx.group) << 32) | u64::from(gfx.instance);
            if let Some(&index) = by_key.get(&key) {
                lookup
                    .entry((index, bits(item.matrix)))
                    .and_modify(|v| *v = None)
                    .or_insert(Some(item));
            }
        }
        let mut bindings = Vec::with_capacity(initial.len());
        for value in initial {
            let key = (value.id.model_id, bits(value.matrix()?));
            let item = lookup
                .get(&key)
                .ok_or("unmatched graphics instance")?
                .ok_or("ambiguous graphics instance")?;
            bindings.push((value.id, item));
        }
        Self::new(environment, base_tick, &bindings)
    }
    pub fn new(
        environment: u32,
        base_tick: u64,
        bindings: &[(InstanceSlot, &crate::restoration::Instance)],
    ) -> Result<Self, &'static str> {
        let mut slots = std::collections::HashMap::new();
        let mut keys = std::collections::HashSet::new();
        for &(id, instance) in bindings {
            if id.model_id > i32::MAX as u32 || id.slot >= 0x3fff_ffff || !keys.insert(instance.key)
            {
                return Err("invalid instance binding");
            }
            let bound = BoundSlot {
                active: true,
                generation: id.generation,
                key: instance.key,
                model: instance.binding.model,
                matrix: instance.matrix,
            };
            if slots.insert((id.model_id, id.slot), bound).is_some() {
                return Err("duplicate graphics slot");
            }
        }
        Ok(Self {
            environment,
            base_tick,
            tick: base_tick,
            sequence: 0,
            slots,
        })
    }
    /// Retire an existing draw slot without rebuilding the scene. A collapsed
    /// affine transform yields no triangles and breaks translation blending.
    /// Deliver the returned packet before reusing the slot.
    pub fn retire(
        &mut self,
        environment: u32,
        tick: u64,
        id: InstanceSlot,
    ) -> Result<Packet, &'static str> {
        let hidden = InstanceUpdate {
            id,
            slot_info: 0,
            axes: [[0.; 3]; 3],
            translation: [0.; 3],
            scale: 0.,
        };
        let packet = self.packet(environment, tick, &[hidden])?;
        self.slots.get_mut(&(id.model_id, id.slot)).unwrap().active = false;
        Ok(packet)
    }
    /// Reactivate a retired slot of the same model and resident key. The key
    /// identifies the draw slot, not the lifetime of its current occupant.
    /// A different mesh or key requires a new scene binding.
    pub fn recreate(
        &mut self,
        environment: u32,
        tick: u64,
        update: InstanceUpdate,
    ) -> Result<Packet, &'static str> {
        let id = update.id;
        let index = (id.model_id, id.slot);
        let bound = self.slots.get(&index).ok_or("unknown graphics slot")?;
        if bound.active || id.generation <= bound.generation {
            return Err("expected a retired slot and newer generation");
        }
        let matrix = update.matrix()?;
        let (key, model) = (bound.key, bound.model);
        let mut packet = self.packet(environment, tick, &[])?;
        packet.edits.push((key, model, matrix));
        let bound = self.slots.get_mut(&index).unwrap();
        bound.active = true;
        bound.generation = id.generation;
        bound.matrix = matrix;
        Ok(packet)
    }

    /// Validate the entire update before committing any transform or advancing time.
    pub fn packet(
        &mut self,
        environment: u32,
        tick: u64,
        updates: &[InstanceUpdate],
    ) -> Result<Packet, &'static str> {
        if environment != self.environment {
            return Err("wrong scene");
        }
        if tick < self.tick {
            return Err("stale tick");
        }
        if updates.len() > MAX_EDITS {
            return Err("too many edits");
        }
        let sequence = self.sequence.checked_add(1).ok_or("sequence exhausted")?;
        let mut staged = std::collections::HashMap::with_capacity(updates.len());
        let mut edits = Vec::new();
        for update in updates {
            let id = update.id;
            let index = (id.model_id, id.slot);
            let bound = self.slots.get(&index).ok_or("unknown graphics slot")?;
            if !bound.active {
                return Err("retired graphics slot");
            }
            if bound.generation != id.generation {
                return Err("instance generation changed");
            }
            let matrix = update.matrix()?;
            if staged.insert(index, matrix).is_some() {
                return Err("duplicate graphics slot");
            }
            if bound.matrix != matrix {
                edits.push((bound.key, bound.model, matrix));
            }
        }
        for (index, matrix) in staged {
            self.slots.get_mut(&index).unwrap().matrix = matrix;
        }
        self.tick = tick;
        self.sequence = sequence;
        Ok(Packet {
            environment,
            base_tick: self.base_tick,
            sequence,
            tick,
            camera: None,
            edits,
        })
    }
}

/// Fixed-size commands from the offline x86 recorder, not device calls.
/// The arguments are borrowed DWORDs. Treat any resource handles as opaque IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedDrawCommand<'a> {
    pub method: &'static str,
    pub args: &'a [u32],
}

/// Decode a complete host-supplied span with known command boundaries. Fail
/// atomically on an unverified build, unknown opcode, truncation or limit.
/// This cannot resolve resources or render a complete game frame on its own.
pub fn decode_draw_span<'a>(
    exe_sha256: &[u8; 32],
    mut words: &'a [u32],
    limit: usize,
) -> Result<Vec<RecordedDrawCommand<'a>>, &'static str> {
    if *exe_sha256 != OFFLINE_EXE_SHA256 {
        return Err("unverified draw command layout");
    }
    let mut commands = Vec::new();
    while let Some((&op, rest)) = words.split_first() {
        if commands.len() >= limit {
            return Err("draw command limit");
        }
        // cD3D9_Recorder device slots, verified against this build. Development
        // symbols alone give the wrong IDs for shaders and render states.
        let (method, count) = match op {
            2 => ("DrawPrimitive", 3),
            3 => ("DrawIndexedPrimitive", 6),
            4 => ("SetStreamSource", 4),
            5 => ("SetStreamSourceFreq", 2),
            6 => ("SetVertexDeclaration", 1),
            7 => ("SetIndices", 1),
            9 => ("BeginScene", 0),
            10 => ("EndScene", 0),
            30 => ("SetRenderState", 2),
            33 => ("SetTexture", 2),
            34 => ("SetTextureStageState", 3),
            35 => ("SetSamplerState", 3),
            46 => ("SetVertexShader", 1),
            47 => ("SetPixelShader", 1),
            _ => return Err("unsupported draw command"),
        };
        let (args, tail) = rest
            .split_at_checked(count)
            .ok_or("truncated draw command")?;
        commands.push(RecordedDrawCommand { method, args });
        words = tail;
    }
    Ok(commands)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_draw_span_is_atomic_and_versioned() {
        let hash = "2b0aff527baa3aa536aca6c68332c208d1dbd904695f0f985d17d56b128d48ab";
        let sha = std::array::from_fn(|i| u8::from_str_radix(&hash[i * 2..i * 2 + 2], 16).unwrap());
        let span = [9, 46, 9, 47, 8, 33, 0, 20, 3, 4, u32::MAX, 0, 3, 0, 1, 10];
        let commands = decode_draw_span(&sha, &span, 6).unwrap();
        assert_eq!(commands[2].method, "SetPixelShader");
        assert_eq!(commands[4].args, &[4, u32::MAX, 0, 3, 0, 1]);
        assert_eq!(commands[5].method, "EndScene");
        assert!(decode_draw_span(&sha, &span, 5).is_err());
        assert!(decode_draw_span(&sha, &span[..14], 6).is_err());
        assert!(decode_draw_span(&sha, &[9, 48, 8], 6).is_err());
        assert!(decode_draw_span(&[0; 32], &span, 6).is_err());
    }
    #[test]
    fn native_slots_preserve_holes_and_ignore_modification_counter() {
        let id = InstanceSlot {
            model_id: 0,
            slot: 1,
            generation: 11,
        };
        let mut bytes = [0u8; 120];
        bytes[3] = 0x80;
        bytes[63] = 0x40;
        bytes[64] = 7;
        bytes[66..68].copy_from_slice(&u16::MAX.to_le_bytes());
        for (chunk, x) in bytes[68..]
            .chunks_exact_mut(4)
            .zip([1f32, 2., 3., 2., 0., 1., 0., -1., 0., 0., 0., 0., 1.])
        {
            chunk.copy_from_slice(&x.to_le_bytes());
        }
        let read = |data: &[u8]| InstanceUpdate::from_offline_slots(&OFFLINE_EXE_SHA256, id, data);
        let first = read(&bytes).unwrap();
        assert_eq!(first.id, id);
        assert_eq!(
            first.matrix().unwrap(),
            [
                0., 2., 0., 0., -2., 0., 0., 0., 0., 0., 2., 0., 1., 2., 3., 1.
            ]
        );
        bytes[66..68].fill(0);
        assert_eq!(read(&bytes).unwrap().id, id);
        assert!(InstanceUpdate::from_offline_slots(&[0; 32], id, &bytes).is_err());
        for end in 0..120 {
            assert!(read(&bytes[..end]).is_err());
        }
        bytes[63] = 0xc0;
        assert_eq!(read(&bytes).unwrap_err(), "released instance slot");
        bytes[63] = 0x40;
        bytes[64] = 2;
        assert_eq!(read(&bytes).unwrap_err(), "inactive instance transform");
        bytes[64] = 7;
        bytes[116..].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(read(&bytes).is_err());
    }
    #[test]
    fn model_axes_and_translation_follow_convert_to_matrix4() {
        let mut sample = InstanceUpdate {
            id: InstanceSlot {
                model_id: 7,
                slot: 0,
                generation: 2,
            },
            slot_info: 0x40000000,
            axes: [[0., 1., 0.], [-1., 0., 0.], [0., 0., 1.]],
            translation: [12., 13., 14.],
            scale: 2.,
        };
        assert_eq!(
            sample.matrix().unwrap(),
            [
                0., 2., 0., 0., -2., 0., 0., 0., 0., 0., 2., 0., 12., 13., 14., 1.
            ]
        );
        sample.scale = f32::NAN;
        assert!(sample.matrix().is_err());
        sample.scale = 1.;
        sample.slot_info = 0xc0000000;
        assert!(sample.matrix().is_err());
    }
    fn sample() -> Packet {
        let m = [
            1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 1., 2., 3., 1.,
        ];
        Packet {
            environment: 2,
            base_tick: 10,
            sequence: 4,
            tick: 10,
            camera: Some(m),
            edits: vec![(
                7,
                ResourceId {
                    type_id: 1,
                    group: 2,
                    instance: 3,
                },
                m,
            )],
        }
    }
    #[test]
    fn framing() {
        let mut buf = vec![];
        let mut p = sample();
        p.write(&mut buf).unwrap();
        assert_eq!(buf.len(), 37 + 64 + 84);
        for n in 1..buf.len() {
            assert!(Packet::read(&mut &buf[..n]).is_err());
        }
        p.camera = None;
        p.write(&mut buf).unwrap();
        let mut r = buf.as_slice();
        assert_eq!(Packet::read(&mut r).unwrap(), Some(sample()));
        assert_eq!(Packet::read(&mut r).unwrap(), Some(p));
        assert_eq!(Packet::read(&mut r).unwrap(), None);
        buf[32..36].fill(255);
        assert_eq!(
            Packet::read(&mut buf.as_slice()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }
    #[test]
    fn paused_tick_allows_new_camera_but_no_replay() {
        let mut r = Receiver::new(2, 10);
        let mut p = sample();
        r.sequence = Some(3);
        assert!(r.check(&p).is_ok());
        p.sequence = 3;
        assert!(r.check(&p).is_err());
        p = sample();
        p.tick = 9;
        assert!(r.check(&p).is_err());
        p = sample();
        p.environment = 1;
        assert!(r.check(&p).is_err());
        p = sample();
        p.base_tick = 9;
        assert!(r.check(&p).is_err());
        p = sample();
        p.camera.as_mut().unwrap()[3] = f32::NAN;
        assert!(r.check(&p).is_err());
    }
}
