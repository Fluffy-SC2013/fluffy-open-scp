//! SCGraphicsPath.cpp: cPathIntersection::InitFromSegments.
//! SCMeshExtrusion.cpp: cMeshIntersectionTableInfo::Init,
//! FindIntersectionTagsFromComponents and SearchMeshIndexFromIntersectionTags.
//! First supported case: ordinary planar streets with symmetric opposing bands.
use super::*;
use crate::{
    ResourceId,
    package::Package,
    properties::{
        Kind, PropertyFile, Value,
        map_assets::{self, MapModel},
    },
};

type XY = [f32; 2];
fn dot(a: XY, b: XY) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
fn mul(a: XY, k: f32) -> XY {
    a.map(|x| x * k)
}
fn unit(a: XY) -> XY {
    mul(a, 1. / a[0].hypot(a[1]))
}
fn prop(game: &Package, group: u32, instance: u32) -> Option<PropertyFile> {
    let e = game.entry(ResourceId {
        group,
        instance,
        type_id: 0x00b1b104,
    })?;
    PropertyFile::parse(&game.read(e).ok()?).ok()
}
fn column(p: &PropertyFile, h: u32) -> &[Value] {
    match p.get(h).map(|v| &v.kind) {
        Some(Kind::Array(a)) => a,
        Some(Kind::Scalar(v)) => std::slice::from_ref(v),
        _ => &[],
    }
}
fn key(p: &PropertyFile, h: u32, i: usize) -> Option<u32> {
    if let Value::Key(k) = column(p, h).get(i)? {
        Some(k.instance)
    } else {
        None
    }
}
fn vector(p: &PropertyFile, h: u32, i: usize) -> Option<Point> {
    if let Value::Vector3(v) = column(p, h).get(i)? {
        Some(*v)
    } else {
        None
    }
}
struct Table {
    pairs: BTreeMap<(u32, u32), u32>,
    parts: Vec<(Vec<u32>, u32, f32, f32)>,
}
impl Table {
    fn read(game: &Package) -> Option<Self> {
        let t = prop(game, 0x09558b7e, 0x7d919df2)?;
        let mut pairs = BTreeMap::new();
        for i in 0..column(&t, 0xa49c14c).len() {
            pairs.insert(
                (key(&t, 0xa49c14c, i)?, key(&t, 0xa49c150, i)?),
                key(&t, 0xa49c154, i)?,
            );
        }
        let mut parts = vec![];
        for i in 0..column(&t, 0x60619740).len() {
            let tags = [0xa49baf9, 0xa49baff, 0xa49bb03, 0xa49bb07, 0xa49bb0c]
                .into_iter()
                .filter_map(|h| key(&t, h, i))
                .filter(|&k| k != 0)
                .collect::<Vec<_>>();
            let [x, y, z] = vector(&t, 0x0955882c, i)?;
            let [rx, ry, yaw] = vector(&t, 0x96906170, i)?;
            if !tags.is_empty()
                && [x, y, rx, ry] == [0.; 4]
                && vector(&t, 0x79f50f26, i)? == [1.; 3]
            {
                parts.push((tags, key(&t, 0x60619740, i)?, yaw.to_radians(), z));
            }
        }
        Some(Self { pairs, parts })
    }
    fn select(&self, a: Band, b: Band, arms: usize) -> Option<(u32, f32, f32)> {
        // SimCity-dev-ida.c:741147-741213. Each cross product pair gets
        // its own exact, right-only, then left-only lookup, in that order.
        let mut tags = vec![if arms == 3 { 0xd622ba81 } else { 0x7d9a9b50 }];
        for x in a.tags.into_iter().filter(|&v| v != 0) {
            for y in b.tags.into_iter().filter(|&v| v != 0) {
                if let Some(&id) = [(x, y), (0, y), (x, 0)]
                    .iter()
                    .find_map(|k| self.pairs.get(k))
                {
                    tags.push(id);
                }
            }
        }
        self.parts
            .iter()
            .find(|(set, ..)| set.iter().all(|v| tags.contains(v)))
            .map(|(_, id, angle, z)| (*id, *angle, *z))
    }
}
#[derive(Clone, Copy)]
pub(super) struct Band {
    lo: f32,
    hi: f32,
    tags: [u32; 7],
    index: usize,
    shoulder: Option<u32>,
}
// InitExtrusionComponents, lines 740691-740708, 740769-740812.
// An ungrouped component is itself a tag alongside the six optional columns.
fn component_tags(p: &PropertyFile, i: usize) -> [u32; 7] {
    let mut tags = [0; 7];
    if let Some(Value::Key(k)) = column(p, 0xbcc53802).get(i)
        && k.group == 0
    {
        tags[0] = k.instance;
    }
    for (slot, h) in tags[1..].iter_mut().zip([
        0xa49aea4, 0xa49b270, 0xa49b275, 0xa49b278, 0xa49b27c, 0xa49b299,
    ]) {
        *slot = key(p, h, i).unwrap_or_default();
    }
    tags
}
fn bands(game: &Package, id: u32, assets: &RoadAssets) -> Option<Vec<Band>> {
    let path = prop(game, 0x40e1c400, id)?;
    let Value::Key(k) = column(&path, 0x09532375).first()? else {
        return None;
    };
    let p = prop(game, k.group, k.instance)?;
    flat_bands(&p, assets.ribbons.get(&id)?)
}
// The inset rail ribbons of a through avenue sit above the tagged
// pavement. Keep these continuous instead of cutting the rails with it.
pub(super) fn raised_overlay(r: &RoadRibbon) -> bool {
    r.offset[2] > 0. && r.rotation[1].abs() > 0. && r.rotation[1].abs() < 90.
}
fn flat_bands(p: &PropertyFile, ribbons: &[RoadRibbon]) -> Option<Vec<Band>> {
    let mut bands = vec![];
    for (index, r) in ribbons.iter().enumerate() {
        if r.rotation[1].abs() == 90. || raised_overlay(r) {
            continue;
        }
        if r.rotation != [0.; 3] || r.offset[2] != 0. {
            return None;
        }
        let i = (0..column(&p, 0xbcc53802).len()).find(|&i| {
            key(&p, 0xbcc53802, i) == Some(r.component)
                && vector(&p, 0x0955882c, i) == Some(r.offset)
        })?;
        let w = (r.world_size[0] * r.scale[0]).abs() * 0.5;
        bands.push(Band {
            lo: r.offset[0] - w,
            hi: r.offset[0] + w,
            tags: component_tags(&p, i),
            shoulder: None,
            index,
        });
    }
    let bands = checked_bands(bands)?;
    if ribbons.iter().filter(|r| raised_overlay(r)).any(|r| {
        r.offset[0].abs() + 0.5 * (r.world_size[0] * r.scale[0]).abs() > bands.last().unwrap().hi
    }) {
        return None;
    }
    Some(bands)
}
fn checked_bands(mut bands: Vec<Band>) -> Option<Vec<Band>> {
    bands.sort_by(|a, b| a.lo.total_cmp(&b.lo));
    if bands
        .iter()
        .any(|b| !b.lo.is_finite() || !b.hi.is_finite() || b.lo >= b.hi)
        || !(3..=8).contains(&bands.len())
        || bands.windows(2).any(|v| (v[0].hi - v[1].lo).abs() > 0.001)
        || bands
            .iter()
            .zip(bands.iter().rev())
            .any(|(a, b)| (a.lo + b.hi).abs() > 0.001)
    {
        return None;
    }
    Some(bands)
}

// A composite lane owns the intersection tags of its parent component.
// Keep the exact authored sub-ribbons for the approach, but intersect
// their continuous extent as one lane. Require a matched, flat swept
// shoulder on both sides. A partial match must not cut any approach.
pub(super) type Sections = BTreeMap<u32, Vec<Band>>;
pub(super) fn supplementary(packs: &[Package], assets: &RoadAssets) -> Sections {
    assets
        .ribbons
        .iter()
        .filter_map(|(&id, rs)| {
            if rs.is_empty() {
                return None;
            }
            // The EP1 path dictionary uses a different C400 group. Retain
            // base priority and resolve the extrusion in its own package.
            let path = [0x40e1c400, 0x61f0c400]
                .into_iter()
                .find_map(|group| packs.iter().find_map(|p| prop(p, group, id)))?;
            let Value::Key(k) = column(&path, 0x09532375).first()? else {
                return None;
            };
            let source = packs.iter().find(|p| {
                p.entry(ResourceId {
                    type_id: 0xb1b104,
                    group: k.group,
                    instance: k.instance,
                })
                .is_some()
            })?;
            let p = prop(source, k.group, k.instance)?;
            if let Some(flat) = flat_bands(&p, rs) {
                return Some((id, flat));
            }
            let mut bands = vec![];
            let mut used = std::collections::BTreeSet::new();
            for (i, v) in column(&p, 0xbcc53802).iter().enumerate() {
                let Value::Key(c) = v else {
                    return None;
                };
                let tags = component_tags(&p, i);
                if tags[3] == 0 {
                    continue;
                }
                if vector(&p, 0x0955882c, i)? != [0.; 3]
                    || vector(&p, 0x96906170, i)? != [0.; 3]
                    || vector(&p, 0x79f50f26, i)? != [1.; 3]
                {
                    return None;
                }
                let (lo, hi, shoulder) = if c.group == 0 && key(&p, 0x09558827, i)? == c.instance {
                    let sweep = assets
                        .sweeps
                        .get(&id)?
                        .iter()
                        .find(|s| s.model == c.instance)?;
                    if sweep.instance
                        || !sweep.distort
                        || !sweep.repeat_uv
                        || sweep.scale != [1.; 3]
                        || sweep.rotation != [0.; 3]
                        || sweep.offset != [0.; 3]
                        || sweep.interval != 0.
                        || sweep.length != 0.
                        || sweep.start != 0.
                        || sweep.end != 0.
                    {
                        return None;
                    }
                    let m = assets.models.get(&c.instance)?;
                    let mut lo = f32::INFINITY;
                    let mut hi = f32::NEG_INFINITY;
                    for v in m.positions.chunks_exact(3) {
                        if v[2].abs() > 0.001 {
                            return None;
                        }
                        lo = lo.min(v[0]);
                        hi = hi.max(v[0]);
                    }
                    (lo, hi, Some(c.instance))
                } else {
                    let sub = prop(source, c.group, c.instance)?;
                    let mut ranges = vec![];
                    for (j, k) in column(&sub, 0xbcc53802).iter().enumerate() {
                        let Value::Key(k) = k else {
                            return None;
                        };
                        let off = vector(&sub, 0x0955882c, j)?;
                        let (slot, r) = rs
                            .iter()
                            .enumerate()
                            .find(|(_, r)| r.component == k.instance && r.offset == off)?;
                        if !used.insert(slot) || r.rotation != [0.; 3] || off[1..] != [0.; 2] {
                            return None;
                        }
                        let half = (r.world_size[0] * r.scale[0]).abs() * 0.5;
                        ranges.push((off[0] - half, off[0] + half));
                    }
                    ranges.sort_by(|a, b| a.0.total_cmp(&b.0));
                    if ranges.windows(2).any(|w| (w[0].1 - w[1].0).abs() > 0.001) {
                        return None;
                    }
                    (ranges.first()?.0, ranges.last()?.1, None)
                };
                bands.push(Band {
                    lo,
                    hi,
                    tags,
                    index: i,
                    shoulder,
                });
            }
            let bands = checked_bands(bands)?;
            if used.is_empty()
                || rs
                    .iter()
                    .enumerate()
                    .any(|(i, r)| !used.contains(&i) && r.rotation[1].abs() != 90.)
                || bands
                    .iter()
                    .enumerate()
                    .any(|(i, b)| b.shoulder.is_some() != (i == 0 || i + 1 == bands.len()))
            {
                return None;
            }
            Some((id, bands))
        })
        .collect()
}
pub(super) fn section_key(key: [u8; 32], sections: &Sections) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    if sections.is_empty() {
        return key;
    }
    let mut hash = Sha256::new();
    hash.update(key);
    for (id, bands) in sections {
        hash.update(id.to_le_bytes());
        hash.update((bands.len() as u64).to_le_bytes());
        for b in bands {
            hash.update(bytemuck::bytes_of(&[b.lo, b.hi]));
            hash.update(bytemuck::bytes_of(&b.tags));
            hash.update(b.shoulder.unwrap_or_default().to_le_bytes());
        }
    }
    hash.finalize().into()
}

#[derive(Clone, Copy)]
pub(super) struct Cut {
    pub distance: f32,
    pub skew: f32,
    pub center: Point,
    pub side: XY,
}
pub(super) type Cuts = BTreeMap<[u32; 3], Vec<(usize, Cut)>>;
#[derive(Default)]
pub(super) struct Layout {
    pub ends: Cuts,
    pub models: BTreeMap<u32, MapModel>,
    pub shoulders: std::collections::BTreeSet<(u32, u32)>,
}
impl Layout {
    pub fn cut(&self, p: Point, i: usize) -> Option<Cut> {
        self.ends
            .get(&p.map(f32::to_bits))?
            .iter()
            .find(|(j, _)| *j == i)
            .map(|a| a.1)
    }
}
struct Arm {
    index: usize,
    dir: XY,
    end: bool,
    length: f32,
}
struct Frame {
    center: Point,
    x: XY,
    y: XY,
    half: f32,
}
impl Frame {
    fn at(&self, x: f32, y: f32, z: f32) -> Point {
        [
            self.center[0] + self.x[0] * x + self.y[0] * y,
            self.center[1] + self.x[1] * x + self.y[1] * y,
            self.center[2] + z + 0.12,
        ]
    }
}
fn axes(arms: &[Arm]) -> Option<(XY, XY)> {
    // Put the absent T arm at -Y. Choose the closest opposing pair as X.
    let mut pairs = arms
        .iter()
        .enumerate()
        .flat_map(|(i, a)| arms[i + 1..].iter().map(move |b| (a, b)));
    let (a, b) = pairs
        .by_ref()
        .min_by(|(a, b), (c, d)| dot(a.dir, b.dir).total_cmp(&dot(c.dir, d.dir)))?;
    let mut other = arms
        .iter()
        .filter(|v| v.index != a.index && v.index != b.index);
    let c = other.next()?;
    let opposite = |a: XY, b: XY| unit([a[0] - b[0], a[1] - b[1]]);
    let y = other.next().map_or(c.dir, |d| opposite(c.dir, d.dir));
    let mut x = opposite(a.dir, b.dir);
    let sin = x[0] * y[1] - x[1] * y[0];
    if sin < 0. {
        x = mul(x, -1.)
    }
    if sin.abs() < 0.5 {
        return None;
    }
    let dirs = [x, mul(x, -1.), y, mul(y, -1.)];
    if dirs[..arms.len()]
        .iter()
        .any(|&d| arms.iter().filter(|v| dot(v.dir, d) > 0.999).count() != 1)
    {
        return None;
    }
    Some((mul(x, 1. / sin.abs()), mul(y, 1. / sin.abs())))
}

// SCMeshExtrusion.cpp, 746849-746970: pair adjacent extrusions by
// quadrant. A transition may have different extents on opposite arms.
// Keep each end exactly on its own band boundaries, including the cuts.
struct Transition<'a> {
    south: &'a [Band],
    north: &'a [Band],
    height: f32,
}
impl Transition<'_> {
    fn compatible(&self) -> bool {
        self.south.len() == self.north.len()
            && self.south.iter().zip(self.north).all(|(a, b)| {
                a.lo.signum() == b.lo.signum()
                    && a.hi.signum() == b.hi.signum()
                    && a.tags[2..] == b.tags[2..]
                    && a.tags[2..].iter().any(|t| *t != 0)
            })
    }
    fn edge(&self, s: f32, n: f32, y: f32) -> f32 {
        if s == n {
            s
        } else {
            (s + n) * 0.5 + (n - s) * 0.5 * (y / self.height)
        }
    }
    fn half(&self) -> f32 {
        self.edge(
            self.south.last().unwrap().hi,
            self.north.last().unwrap().hi,
            0.,
        )
    }
    fn slope(&self) -> f32 {
        (self.north.last().unwrap().hi - self.south.last().unwrap().hi) / (2. * self.height)
    }
}

fn patch(
    batch: &mut Batch,
    m: &MapModel,
    frame: &Frame,
    span: &Transition,
    slot: usize,
    b: Band,
    angle: f32,
    z: f32,
) -> Option<()> {
    let (sin, cos) = angle.sin_cos();
    let mut lo = [f32::INFINITY; 2];
    let mut hi = [f32::NEG_INFINITY; 2];
    let points = m
        .positions
        .chunks_exact(3)
        .map(|v| {
            let p = [cos * v[0] - sin * v[1], sin * v[0] + cos * v[1]];
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i])
            }
            p
        })
        .collect::<Vec<_>>();
    if (0..2).any(|i| hi[i] <= lo[i])
        || m.uvs.len() != 2 * points.len()
        || m.indices.iter().any(|&n| n as usize >= points.len())
    {
        return None;
    }
    let base = batch.vertices.len() as u32;
    for (i, p) in points.iter().enumerate() {
        let axis =
            |k: usize, band: Band| band.lo + (band.hi - band.lo) * (p[k] - lo[k]) / (hi[k] - lo[k]);
        let y = axis(1, b);
        let x = span.edge(axis(0, span.south[slot]), axis(0, span.north[slot]), y);
        let [x, y, h] = frame.at(x, y, z + m.positions[i * 3 + 2]);
        batch
            .vertices
            .push([x, y, h, m.uvs[2 * i], m.uvs[2 * i + 1]]);
    }
    batch.indices.extend(m.indices.iter().map(|i| i + base));
    Some(())
}

// tIntersectionSide preserves the uninterrupted outside component.
// Same lateral position and repeatUV period as sweeps::append.
fn continuous_side(batch: &mut Batch, m: &MapModel, frame: &Frame, b: Band) -> Option<()> {
    let count = m.positions.len() / 3;
    if count * 3 != m.positions.len()
        || m.uvs.len() != count * 2
        || m.indices.is_empty()
        || m.indices.len() % 3 != 0
        || m.indices.iter().any(|&v| v as usize >= count)
    {
        return None;
    }
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for v in m.positions.chunks_exact(3) {
        if v[0] < b.lo - 0.001
            || v[0] > b.hi + 0.001
            || v[2].abs() > 0.001
            || v.iter().any(|x| !x.is_finite())
        {
            return None;
        }
        lo = lo.min(v[1]);
        hi = hi.max(v[1]);
    }
    let tile = hi - lo;
    if tile < 0.001 || !tile.is_finite() {
        return None;
    }
    let base = batch.vertices.len() as u32;
    for (i, v) in m.positions.chunks_exact(3).enumerate() {
        let along = (v[1] - lo) / tile * 2. * frame.half;
        let [x, y, z] = frame.at(frame.half - along, v[0], v[2]);
        batch.vertices.push([x, y, z, m.uvs[2 * i], along / tile]);
    }
    batch.indices.extend(m.indices.iter().map(|i| i + base));
    Some(())
}

fn junction(
    game: &Package,
    table: &Table,
    span: &Transition,
    bands: &[Band],
    ribbons: &[RoadRibbon],
    assets: &RoadAssets,
    frame: &Frame,
    arms: &[Arm],
    models: &mut BTreeMap<u32, MapModel>,
) -> Option<BTreeMap<Atlas, Batch>> {
    let mut batches = BTreeMap::<Atlas, Batch>::new();
    for &b in bands {
        if arms.len() == 3 && b.index == bands[0].index {
            // tIntersectionSide reuses the unbroken shoulder opposite the branch.
            if let Some(id) = b.shoulder {
                continuous_side(
                    batches.entry(Atlas::Model(id)).or_default(),
                    assets.models.get(&id)?,
                    frame,
                    b,
                )?;
                continue;
            }
            let r = ribbons.get(b.index)?;
            let batch = batches.entry(Atlas::Ribbon(r.texture)).or_default();
            for (x, d) in [(-frame.half, 0.), (frame.half, 2. * frame.half)] {
                for (y, u) in [(b.lo, r.uv_start[0]), (b.hi, r.uv_end[0])] {
                    let [x, y, z] = frame.at(x, y, 0.);
                    batch.vertices.push([
                        x,
                        y,
                        z,
                        u,
                        r.uv_start[1] - d / r.world_size[1].abs().max(0.01),
                    ]);
                }
            }
            batch.indices.extend([0, 2, 1, 1, 2, 3]);
            continue;
        }
        let columns = if b.hi <= 0. { span.south } else { span.north };
        for (slot, &a) in columns.iter().enumerate() {
            let (id, angle, z) = table.select(a, b, arms.len())?;
            // A median straddling both quadrants may span a transition
            // only when both sides select the same mesh, rotation and Z.
            if b.lo < 0.
                && b.hi > 0.
                && table.select(span.south[slot], b, arms.len())? != (id, angle, z)
            {
                return None;
            }
            if let std::collections::btree_map::Entry::Vacant(e) = models.entry(id) {
                let property = prop(game, 0, id)?;
                let mesh = key(&property, 0xf9efbb, 0)?;
                let model = map_assets::model(game, mesh)?;
                if model.diffuse_png_base64.is_empty() || model.indices.len() > 3072 {
                    return None;
                }
                e.insert(model);
            }
            patch(
                batches.entry(Atlas::Part(id)).or_default(),
                &models[&id],
                frame,
                span,
                slot,
                b,
                angle,
                z,
            )?;
        }
    }
    Some(batches)
}

pub(super) fn build(
    game: &Package,
    extra: &Sections,
    curves: &[StateCurve],
    assets: &RoadAssets,
    out: &mut RoadLayer,
    budget: &mut usize,
) -> Result<Layout, &'static str> {
    let mut layout = Layout::default();
    let Some(table) = Table::read(game) else {
        return Ok(layout);
    };
    let mut nodes = BTreeMap::new();
    for (i, c) in curves.iter().enumerate() {
        if !assets
            .ribbons
            .get(&c.entry_id)
            .is_some_and(|v| !v.is_empty())
        {
            continue;
        }
        let arc = ArcTable::new(c.controls);
        let length = arc.lengths[200];
        for end in [false, true] {
            let (p, [nx, ny]) = arc.sample(if end { length } else { 0. });
            let dir = if end { [ny, -nx] } else { [-ny, nx] };
            nodes
                .entry(p.map(f32::to_bits))
                .or_insert_with(Vec::new)
                .push(Arm {
                    index: i,
                    dir,
                    end,
                    length,
                });
        }
    }
    let mut sections = BTreeMap::new();
    let audit = std::env::var_os("OPENSCP_ROAD_REJECTIONS").as_deref() == Some("1".as_ref());
    for (key, arms) in nodes {
        if arms.len() < 3 {
            continue;
        }
        out.unmatched_nodes += 1;
        let reject = |reason: &str| {
            if audit {
                let paths = arms
                    .iter()
                    .map(|a| curves[a.index].entry_id)
                    .collect::<Vec<_>>();
                eprintln!(
                    "junction_rejected={reason} paths={paths:X?} center={:?}",
                    key.map(f32::from_bits)
                );
            }
        };
        if arms.len() > 4 {
            reject("degree");
            continue;
        }
        let Some((mut x, mut y)) = axes(&arms) else {
            reject("directions");
            continue;
        };
        let entry = |a: &Arm| curves[a.index].entry_id;
        let pair = |x: XY, y: XY| {
            let mut ids = arms
                .iter()
                .filter(|a| dot(a.dir, x).abs() > dot(a.dir, y).abs())
                .map(entry);
            ids.next().zip(ids.next())
        };
        if pair(x, y).is_some_and(|(a, b)| a != b) {
            if arms.len() != 4 {
                reject("asymmetric_tee");
                continue;
            }
            (x, y) = (y, mul(x, -1.));
        }
        let Some((row_id, opposite)) = pair(x, y) else {
            reject("missing_pair");
            continue;
        };
        if row_id != opposite {
            reject("asymmetric_cross");
            continue;
        }
        let horizontal = |a: &Arm| dot(a.dir, x).abs() > dot(a.dir, y).abs();
        let vertical = |sign: f32| {
            arms.iter()
                .find(|a| !horizontal(a) && dot(a.dir, y) * sign > 0.)
                .map(entry)
        };
        let Some(north) = vertical(1.) else {
            reject("missing_branch");
            continue;
        };
        let south = vertical(-1.).unwrap_or(north);
        if (arms.len() != 4 || north != south)
            && [north, south]
                .iter()
                .any(|id| assets.ribbons[id].iter().any(raised_overlay))
        {
            reject("rail_end");
            continue;
        }
        for id in [row_id, north, south] {
            sections
                .entry(id)
                .or_insert_with(|| bands(game, id, assets).or_else(|| extra.get(&id).cloned()));
        }
        let (Some(rows), Some(top), Some(bottom)) =
            (&sections[&row_id], &sections[&north], &sections[&south])
        else {
            reject("section");
            continue;
        };
        let height = rows.last().unwrap().hi;
        let span = Transition {
            south: bottom,
            north: top,
            height,
        };
        if north != south && !span.compatible() {
            reject("transition");
            continue;
        }
        let width = span.half();
        let frame = Frame {
            center: key.map(f32::from_bits),
            x,
            y,
            half: width,
        };
        let cuts = arms
            .iter()
            .map(|a| {
                let (axis, side, half, radius) = if horizontal(a) {
                    let slope = span.slope() * dot(a.dir, x).signum();
                    (x, [y[0] + slope * x[0], y[1] + slope * x[1]], width, height)
                } else {
                    (
                        y,
                        x,
                        height,
                        if dot(a.dir, y) > 0. { top } else { bottom }.last()?.hi,
                    )
                };
                let sign = dot(a.dir, axis).signum();
                let center = frame.at(
                    if horizontal(a) { half * sign } else { 0. },
                    if horizontal(a) { 0. } else { half * sign },
                    -0.12,
                );
                let distance = half * axis[0].hypot(axis[1]);
                let normal = [a.dir[1], -a.dir[0]];
                let side = mul(
                    side,
                    dot(side, normal).signum() * if a.end { -1. } else { 1. },
                );
                let skew = dot(side, a.dir);
                let other =
                    layout.cut(curves[a.index].controls[if a.end { 0 } else { 3 }], a.index);
                let available = a.length - other.map_or(0., |c| c.distance + radius * c.skew.abs());
                if distance <= radius * skew.abs() || distance + radius * skew.abs() >= available {
                    return None;
                }
                Some((
                    a.index,
                    Cut {
                        distance,
                        skew,
                        center,
                        side,
                    },
                ))
            })
            .collect::<Option<Vec<_>>>();
        let Some(cuts) = cuts else {
            reject("overlap");
            continue;
        };
        let Some(batches) = junction(
            game,
            &table,
            &span,
            rows,
            &assets.ribbons[&row_id],
            assets,
            &frame,
            &arms,
            &mut layout.models,
        ) else {
            reject("tile");
            continue;
        };
        for (atlas, batch) in batches {
            *budget = budget
                .checked_sub(batch.indices.len() / 3)
                .ok_or("road budget")?;
            let target = out.batches.entry(atlas).or_default();
            let base = target.vertices.len() as u32;
            target.vertices.extend(batch.vertices);
            target
                .indices
                .extend(batch.indices.into_iter().map(|i| base + i));
        }
        for (id, bands) in [(row_id, rows), (north, top), (south, bottom)] {
            for b in bands {
                if let Some(m) = b.shoulder {
                    layout.shoulders.insert((id, m));
                }
            }
        }
        layout.ends.insert(key, cuts);
        out.unmatched_nodes -= 1;
        out.junctions += 1;
    }
    Ok(layout)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lane(tag: u32) -> Band {
        Band {
            lo: -1.,
            hi: 1.,
            tags: [0, 0, tag, 0, 0, 0, 0],
            index: 0,
            shoulder: None,
        }
    }
    #[test]
    fn transition_meets_both_approaches_without_a_center_seam() {
        let south = [Band {
            lo: -12.,
            hi: 12.,
            ..lane(1)
        }];
        let mut north = [Band {
            lo: -12.05,
            hi: 12.05,
            ..lane(1)
        }];
        let t = Transition {
            south: &south,
            north: &north,
            height: 12.,
        };
        assert!(t.compatible());
        for y in [-12., 0., 12.] {
            assert!((t.edge(12., 12.05, y) - (t.half() + t.slope() * y)).abs() < 1e-5);
        }
        assert!((t.edge(8., 7.05, -12.) - 8.).abs() < 1e-5);
        assert!((t.edge(8., 7.05, 12.) - 7.05).abs() < 1e-5);
        north[0].tags[2] = 2;
        assert!(
            !Transition {
                south: &south,
                north: &north,
                height: 12.
            }
            .compatible()
        );
    }
    #[test]
    fn continuous_model_keeps_uv_period_and_rejects_raised_geometry() {
        let mut model = MapModel {
            id: 7,
            positions: vec![-1., 0., 0., 1., 0., 0., -1., 16., 0.],
            uvs: vec![0., 0., 1., 0., 0., 1.],
            indices: vec![0, 1, 2],
            normals: vec![],
            diffuse_png_base64: String::new(),
        };
        let frame = Frame {
            center: [0.; 3],
            x: [1., 0.],
            y: [0., 1.],
            half: 12.,
        };
        let mut batch = Batch::default();
        continuous_side(&mut batch, &model, &frame, lane(1)).unwrap();
        assert_eq!(batch.vertices[2], [-12., -1., 0.12, 0., 1.5]);
        model.positions[2] = 0.5;
        assert!(continuous_side(&mut batch, &model, &frame, lane(1)).is_none());
        assert_eq!(batch.indices, vec![0, 1, 2]);
    }
    #[test]
    fn ordered_pair_fallback_and_first_complete_match() {
        let mut table = Table {
            pairs: BTreeMap::from([((1, 2), 31), ((0, 2), 32), ((1, 0), 33)]),
            parts: vec![
                (vec![33], 3, 0., 0.),
                (vec![32], 2, 0., 0.),
                (vec![31, 0x7d9a9b50], 1, 0., 0.),
            ],
        };
        let pick = |t: &Table, arms| t.select(lane(1), lane(2), arms).map(|r| r.0);
        assert_eq!(pick(&table, 4), Some(1));
        assert_eq!(pick(&table, 3), None);
        table.pairs.remove(&(1, 2));
        assert_eq!(pick(&table, 3), Some(2));
        table.pairs.remove(&(0, 2));
        assert_eq!(pick(&table, 3), Some(3));
        assert!(table.select(lane(0), lane(2), 4).is_none());
    }
    #[test]
    fn sections_require_continuous_symmetric_bands_and_invalidate_cache() {
        let mut v = vec![
            Band {
                lo: -3.,
                hi: -1.,
                ..lane(1)
            },
            lane(2),
            Band {
                lo: 1.,
                hi: 3.,
                ..lane(3)
            },
        ];
        assert!(checked_bands(v.clone()).is_some());
        let mut sections = Sections::from([(1, v.clone())]);
        let a = section_key([0; 32], &sections);
        sections.get_mut(&1).unwrap()[1].tags[2] += 1;
        assert_ne!(a, section_key([0; 32], &sections));
        v[2].lo = 1.25;
        assert!(checked_bands(v).is_none());
    }
}
