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
        self.check(p)?;
        let mut bytes = city.resident.patch(queue, p)?;
        if bytes != 0 {
            city.invalidate();
        }
        if let Some(m) = p.camera.filter(|m| Some(*m) != self.camera) {
            city.set_camera(queue, &m);
            self.camera = Some(m);
            bytes += 64;
        }
        self.tick = p.tick;
        self.sequence = Some(p.sequence);
        Ok(bytes)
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
        let bytes = city.resident.patch(queue, &m.sample)?;
        if bytes != 0 {
            city.invalidate();
        }
        if done {
            self.motion = None;
        }
        Ok(bytes)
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
    const OFFLINE: [u8; 32] = [
        0x2b, 0x0a, 0xff, 0x52, 0x7b, 0xaa, 0x3a, 0xa5, 0x36, 0xac, 0xa6, 0xc6, 0x83, 0x32, 0xc2,
        0x08, 0xd1, 0xdb, 0xd9, 0x04, 0x69, 0x5f, 0x0f, 0x98, 0x5d, 0x17, 0xd5, 0x6b, 0x12, 0x8d,
        0x48, 0xab,
    ];
    if *exe_sha256 != OFFLINE {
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
