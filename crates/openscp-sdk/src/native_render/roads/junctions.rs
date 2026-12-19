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
        let tags = [
            *self.pairs.get(&(a.surface, b.surface))?,
            self.pairs
                .get(&(a.role, b.role))
                .copied()
                .unwrap_or_default(),
            if arms == 3 { 0xd622ba81 } else { 0x7d9a9b50 },
        ];
        self.parts
            .iter()
            .find(|(set, ..)| set.iter().all(|v| tags.contains(v)))
            .map(|(_, id, angle, z)| (*id, *angle, *z))
    }
}
#[derive(Clone, Copy)]
struct Band {
    lo: f32,
    hi: f32,
    role: u32,
    surface: u32,
    index: usize,
}
fn bands(game: &Package, id: u32, assets: &RoadAssets) -> Option<Vec<Band>> {
    let path = prop(game, 0x40e1c400, id)?;
    let Value::Key(k) = column(&path, 0x09532375).first()? else {
        return None;
    };
    let p = prop(game, k.group, k.instance)?;
    let mut bands = vec![];
    for (index, r) in assets.ribbons.get(&id)?.iter().enumerate() {
        if r.rotation[1].abs() == 90. {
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
            role: key(&p, 0xa49aea4, i)?,
            surface: key(&p, 0xa49b275, i)?,
            index,
        });
    }
    bands.sort_by(|a, b| a.lo.total_cmp(&b.lo));
    if !(3..=8).contains(&bands.len())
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

fn patch(
    batch: &mut Batch,
    m: &MapModel,
    frame: &Frame,
    a: Band,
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
        let [x, y, h] = frame.at(axis(0, a), axis(1, b), z + m.positions[i * 3 + 2]);
        batch
            .vertices
            .push([x, y, h, m.uvs[2 * i], m.uvs[2 * i + 1]]);
    }
    batch.indices.extend(m.indices.iter().map(|i| i + base));
    Some(())
}

fn junction(
    game: &Package,
    table: &Table,
    columns: &[Band],
    bands: &[Band],
    ribbons: &[RoadRibbon],
    frame: &Frame,
    arms: &[Arm],
    models: &mut BTreeMap<u32, MapModel>,
) -> Option<BTreeMap<Atlas, Batch>> {
    let mut batches = BTreeMap::<Atlas, Batch>::new();
    for &b in bands {
        if arms.len() == 3 && b.index == bands[0].index {
            // tIntersectionSide reuses the unbroken shoulder opposite the branch.
            let r = &ribbons[b.index];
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
        for &a in columns {
            let (id, angle, z) = table.select(a, b, arms.len())?;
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
                a,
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
    for (key, arms) in nodes {
        if arms.len() < 3 {
            continue;
        }
        out.unmatched_nodes += 1;
        if arms.len() > 4 {
            continue;
        }
        let Some((x, y)) = axes(&arms) else { continue };
        let horizontal = |a: &Arm| dot(a.dir, x).abs() > dot(a.dir, y).abs();
        let entry = |a: &Arm| curves[a.index].entry_id;
        let Some(row_id) = arms.iter().find(|a| horizontal(a)).map(entry) else {
            continue;
        };
        let Some(col_id) = arms.iter().find(|a| !horizontal(a)).map(entry) else {
            continue;
        };
        if arms
            .iter()
            .any(|a| entry(a) != if horizontal(a) { row_id } else { col_id })
        {
            continue;
        }
        for id in [row_id, col_id] {
            sections
                .entry(id)
                .or_insert_with(|| bands(game, id, assets));
        }
        let (Some(rows), Some(columns)) = (&sections[&row_id], &sections[&col_id]) else {
            continue;
        };
        let width = columns.last().unwrap().hi;
        let height = rows.last().unwrap().hi;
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
                    (x, y, width, height)
                } else {
                    (y, x, height, width)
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
        let Some(cuts) = cuts else { continue };
        let Some(batches) = junction(
            game,
            &table,
            columns,
            rows,
            &assets.ribbons[&row_id],
            &frame,
            &arms,
            &mut layout.models,
        ) else {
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
        layout.ends.insert(key, cuts);
        out.unmatched_nodes -= 1;
        out.junctions += 1;
    }
    Ok(layout)
}
