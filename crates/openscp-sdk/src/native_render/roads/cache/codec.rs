// Streaming body + SHA-256 trailer. No second full-size payload allocation.
use super::*;
use bytemuck::Pod;
const INVALID: io::ErrorKind = io::ErrorKind::InvalidData;

struct Encoder {
    out: BufWriter<File>,
    hash: Sha256,
    remaining: usize,
}
impl Encoder {
    fn bytes(&mut self, b: &[u8]) -> io::Result<()> {
        self.remaining = self.remaining.checked_sub(b.len()).ok_or(INVALID)?;
        self.out.write_all(b)?;
        self.hash.update(b);
        Ok(())
    }
    fn number(&mut self, n: usize) -> io::Result<()> {
        self.bytes(&u32::try_from(n).map_err(|_| INVALID)?.to_le_bytes())
    }
    fn records(&mut self, n: usize) -> io::Result<()> {
        if n > MAX_RECORDS {
            return Err(INVALID.into());
        }
        self.number(n)
    }
    fn array<T: Pod>(&mut self, values: &[T]) -> io::Result<()> {
        self.number(values.len())?;
        self.bytes(bytemuck::cast_slice(values))
    }
}

pub(super) fn write(file: File, key: &[u8; 32], layer: &RoadLayer) -> io::Result<()> {
    let mut w = Encoder {
        out: BufWriter::new(file),
        hash: Sha256::new(),
        remaining: MAX_BYTES,
    };
    w.bytes(FORMAT)?;
    w.bytes(key)?;
    for value in [
        layer.junctions,
        layer.unmatched_nodes,
        layer.model_copies,
        layer.covered,
        layer.with_sweeps,
    ] {
        w.number(value)?;
    }
    for map in [&layer.missing, &layer.missing_models, &layer.model_only] {
        w.records(map.len())?;
        for (&id, &count) in map {
            w.number(id as usize)?;
            w.number(count)?;
        }
    }
    w.array(&layer.portals)?;
    w.records(layer.batches.len())?;
    for (atlas, b) in &layer.batches {
        if b.material.is_some() {
            return Err(INVALID.into());
        }
        let (kind, id) = match *atlas {
            Atlas::Ribbon(id) => (0, id),
            Atlas::Skirt(id) => (1, id),
            Atlas::Model(id) => (2, id),
            Atlas::Part(id) => (3, id),
            Atlas::Tree(id) => (4, id),
        };
        w.number(kind)?;
        w.number(id as usize)?;
        w.array(&b.vertices)?;
        w.array(&b.indices)?;
        if matches!(atlas, Atlas::Tree(_)) {
            w.array(&b.trees)?;
        }
        w.number(b.size[0] as usize)?;
        w.number(b.size[1] as usize)?;
        w.array(&b.pixels)?;
    }
    w.out.write_all(&w.hash.finalize())?;
    w.out.flush()
}

struct Decoder {
    input: BufReader<File>,
    hash: Sha256,
    remaining: usize,
}
impl Decoder {
    fn bytes(&mut self, b: &mut [u8]) -> Option<()> {
        self.remaining = self.remaining.checked_sub(b.len())?;
        self.input.read_exact(b).ok()?;
        self.hash.update(b);
        Some(())
    }
    fn number(&mut self) -> Option<usize> {
        let mut b = [0; 4];
        self.bytes(&mut b)?;
        Some(u32::from_le_bytes(b) as usize)
    }
    fn records(&mut self) -> Option<usize> {
        let n = self.number()?;
        (n <= MAX_RECORDS).then_some(n)
    }
    fn array<T: Pod>(&mut self, max: usize) -> Option<Vec<T>> {
        let n = self.number()?;
        if n > max || n.checked_mul(size_of::<T>())? > self.remaining {
            return None;
        }
        let mut data = Vec::new();
        data.try_reserve_exact(n).ok()?;
        data.resize(n, T::zeroed());
        self.bytes(bytemuck::cast_slice_mut(&mut data))?;
        Some(data)
    }
}

pub(super) fn read(path: &Path, key: &[u8; 32], mut budget: usize) -> Option<RoadLayer> {
    let file = File::open(path).ok()?;
    let remaining = usize::try_from(file.metadata().ok()?.len())
        .ok()?
        .checked_sub(32)?;
    if remaining > MAX_BYTES {
        return None;
    }
    let mut r = Decoder {
        input: BufReader::new(file),
        hash: Sha256::new(),
        remaining,
    };
    let mut magic = [0; 8];
    let mut stored = [0; 32];
    r.bytes(&mut magic)?;
    r.bytes(&mut stored)?;
    if &magic != FORMAT || &stored != key {
        return None;
    }
    let mut layer = RoadLayer {
        junctions: r.number()?,
        unmatched_nodes: r.number()?,
        model_copies: r.number()?,
        covered: r.number()?,
        with_sweeps: r.number()?,
        ..Default::default()
    };
    for map in [
        &mut layer.missing,
        &mut layer.missing_models,
        &mut layer.model_only,
    ] {
        for _ in 0..r.records()? {
            if map.insert(r.number()? as u32, r.number()?).is_some() {
                return None;
            }
        }
    }
    for (id, count) in &layer.model_only {
        if *count == 0 || count > layer.missing.get(id)? {
            return None;
        }
    }
    layer.portals = r.array(MAX_BYTES / 60)?;
    if !layer
        .portals
        .iter()
        .flatten()
        .flatten()
        .all(|v| v.is_finite())
    {
        return None;
    }
    let mut textures = 128usize << 20;
    for _ in 0..r.records()? {
        let kind = r.number()?;
        let id = r.number()? as u32;
        let atlas = match kind {
            0 => Atlas::Ribbon(id),
            1 => Atlas::Skirt(id),
            2 => Atlas::Model(id),
            3 => Atlas::Part(id),
            4 => Atlas::Tree(id),
            _ => return None,
        };
        let vertices: Vec<[f32; 5]> = r.array(MAX_BYTES / 20)?;
        let indices: Vec<u32> = r.array(budget.saturating_mul(3))?;
        if !indices.len().is_multiple_of(3)
            || indices.iter().any(|&i| i as usize >= vertices.len())
            || !vertices.iter().flatten().all(|v| v.is_finite())
        {
            return None;
        }
        let triangles = indices.len() / 3;
        let trees = if matches!(atlas, Atlas::Tree(_)) {
            let transforms: Vec<[f32; 16]> = r.array(budget.checked_div(triangles)?)?;
            if transforms.is_empty() || !transforms.iter().flatten().all(|v| v.is_finite()) {
                return None;
            }
            transforms
        } else {
            Vec::new()
        };
        budget = budget.checked_sub(triangles.checked_mul(trees.len().max(1))?)?;
        let (w, h) = (r.number()?, r.number()?);
        let size = w.checked_mul(h)?.checked_mul(4)?;
        textures = textures.checked_sub(size)?;
        let pixels = r.array(size)?;
        if size == 0 || pixels.len() != size {
            return None;
        }
        let batch = Batch {
            trees,
            vertices,
            indices,
            pixels,
            size: [w as u32, h as u32],
            material: None,
        };
        if layer.batches.insert(atlas, batch).is_some() {
            return None;
        }
    }
    let mut checksum = [0; 32];
    if r.remaining != 0 {
        return None;
    }
    r.input.read_exact(&mut checksum).ok()?;
    if checksum != <[u8; 32]>::from(r.hash.finalize()) || r.input.read(&mut [0]).ok()? != 0 {
        return None;
    }
    Some(layer)
}
