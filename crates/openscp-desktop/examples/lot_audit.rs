//! Read-only census for the source asset viewer.
//! cargo run -p openscp-desktop --example lot_audit -- <SimCityData> <report.csv>
#[path = "../src/lot_contact.rs"]
mod geometry;
use anyhow::{Context, Result, ensure};
use dbpf::{IndexEntry, Package, ResourceId};
use openscp_app::package_service::viewer_lot_states as lots;
use sc_properties::{LotEditorDocument, PROPERTY_RESOURCE_TYPE as PROP, PropertyFile};
use std::{collections::HashMap, io::Write, path::PathBuf, sync::Arc};

const RW4: u32 = 0x2F4E_681B;
type Entry<'a> = (&'a Package, &'a IndexEntry);

fn read((p, e): Entry<'_>) -> Option<PropertyFile> {
    (e.decompressed_size <= 32 * 1024 * 1024).then_some(())?;
    PropertyFile::parse(&p.read(e).ok()?).ok()
}

// Intersect real triangles with the ground. A roof sign is not a foundation.
fn contact((p, e): Entry<'_>) -> Option<Vec<[f32; 2]>> {
    if e.decompressed_size > 512 * 1024 * 1024 {
        return None;
    }
    let bytes = p.read(e).ok()?;
    let file = rw4::Rw4File::parse(&bytes).ok()?;
    let mut points = vec![];
    for s in file.sections_of_type(rw4::SectionType::MESH) {
        let m = file.decode_mesh(&bytes, s.number).ok()?;
        if !m.is_exportable() {
            continue;
        }
        let vertices: Vec<_> = m.vertices.iter().map(|v| v.position()).collect();
        for tri in &m.triangles {
            let [Some(a), Some(b), Some(c)] =
                tri.map(|i| vertices.get(i as usize).copied().flatten())
            else {
                continue;
            };
            geometry::intersect([a, b, c], &mut points);
        }
    }
    Some(points)
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let dir = PathBuf::from(args.next().context("SimCityData")?);
    let output = PathBuf::from(args.next().context("report.csv")?);
    let names = [
        "SimCity_App",
        "SimCity_Game",
        "SimCityDataEP1",
        "SimCity_Graphics",
        "SimCity_DLC0",
    ];
    let packs: Vec<_> = names
        .iter()
        .map(|name| Package::open(dir.join(format!("{name}.package"))).map(Arc::new))
        .collect::<Result<_, _>>()?;
    let owners = lots::build(&packs);
    let mut all = HashMap::<(u32, u32), Vec<Entry>>::new();
    let mut leaves = vec![];
    for (n, p) in packs.iter().enumerate() {
        for e in p
            .entries()
            .iter()
            .filter(|e| matches!(e.id.type_id, PROP | RW4))
        {
            all.entry((e.id.type_id, e.id.instance))
                .or_default()
                .push((p, e));
            if e.id.type_id == PROP {
                leaves.push((n, e));
            }
        }
    }
    let lookup = |id: ResourceId, n: usize| {
        all.get(&(id.type_id, id.instance))?
            .iter()
            .copied()
            .filter(|(_, e)| id.group == 0 || id.group == e.id.group)
            .min_by_key(|(p, _)| p.path() != packs[n].path())
    };
    let mut checks = Vec::new();
    let mut models = HashMap::new();
    let mut skipped = [0usize; 4];
    for &(n, e) in &leaves {
        let Some(raw) = read((&packs[n], e)) else {
            skipped[0] += 1;
            continue;
        };
        let local = lots::Local::read(&raw);
        let props = sc_properties::flatten_parent_inheritance(raw, |key| {
            read(lookup(
                ResourceId {
                    type_id: PROP,
                    instance: key.instance,
                    group: key.group,
                },
                n,
            )?)
        });
        let doc = LotEditorDocument::from_property_file(props);
        if doc.lot_mask.as_ref().is_none_or(|m| m.instance == 0) || doc.model.is_none() {
            skipped[1] += 1;
            continue;
        }
        let Some(entry) = doc.model_lods.iter().flatten().find_map(|k| {
            lookup(
                ResourceId {
                    type_id: RW4,
                    group: k.group,
                    instance: k.instance,
                },
                n,
            )
        }) else {
            skipped[2] += 1;
            continue;
        };
        let Some(size) = doc
            .lot_size
            .filter(|v| v.iter().all(|x| x.is_finite() && *x > 0.))
        else {
            skipped[3] += 1;
            continue;
        };
        let owner = owners.get(&e.id).copied().flatten();
        let units = doc.assemble_units().units;
        let result = lots::inspect(&doc, local, &units, size, owner);
        let model = entry.1.id;
        models.insert(model, entry);
        checks.push((
            n,
            e.id,
            model,
            geometry::anchors(&units).collect::<Vec<_>>(),
            result,
        ));
    }
    println!(
        "properties={} lots={} models={} skipped[parse,noLotOrModel,noRW4,noSize]={skipped:?}",
        leaves.len(),
        checks.len(),
        models.len()
    );
    let models: Vec<_> = models.into_iter().collect();
    let footprints: HashMap<_, _> = std::thread::scope(|scope| {
        let jobs: Vec<_> = models
            .chunks(models.len().div_ceil(4).max(1))
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .filter_map(|&(key, entry)| Some((key, contact(entry)?)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    let mut out = std::io::BufWriter::new(std::fs::File::create_new(output)?);
    writeln!(
        out,
        "package,group,instance,model,groundProps,changed,estimated,beforeProps,afterProps,beforeMaxM,afterMaxM,beforeBaseM,afterBaseM,width,depth,extraMinusXM,extraMinusYM,extraPlusXM,extraPlusYM,frontage,parcelDepth,afterPaintPropM,afterPaintBaseM,spanXM,spanYM,fitWidthM,fitDepthM,review"
    )?;
    let mut totals = [0usize; 14];
    for (n, id, m, anchors, r) in &checks {
        let count = anchors.len();
        let prior = geometry::coverage(r.before, r.parcel);
        let a = prior.measure(anchors, &[]);
        let points = footprints.get(m).map_or(&[][..], Vec::as_slice);
        let corrected = geometry::resolve(*r, anchors, points);
        let native = geometry::coverage(corrected, r.parcel);
        let b = native.measure(anchors, &[]);
        let mut extra = geometry::margins(corrected, r.parcel, anchors, points);
        for (i, v) in extra.iter_mut().enumerate() {
            *v *= corrected.size[i % 2];
        }
        let uncovered = anchors.iter().chain(points).any(|&point| {
            let p = corrected.local(point);
            (0..2).any(|axis| {
                let side = axis + if p[axis] > 0. { 2 } else { 0 };
                p[axis].abs() > corrected.size[axis] * 0.5 + extra[side] + 0.0011
            })
        });
        let base = footprints.get(m).filter(|v| !v.is_empty());
        let measure = |frame: lots::Frame| {
            base.map(|v| v.iter().map(|p| frame.excess(*p)).fold(0f32, f32::max))
        };
        let (x, y) = (measure(prior), measure(native));
        let flag = |s: Option<f32>| s.is_some_and(|d| d > 1.);
        let changed = r.before != corrected;
        // Separate rigid misalignment from geometry which no translation
        // can contain. Measure against the parcel before extending terrain.
        let mut lo = [f32::INFINITY; 2];
        let mut hi = [f32::NEG_INFINITY; 2];
        for point in anchors.iter().chain(points) {
            let q = native.local(*point);
            for i in 0..2 {
                lo[i] = lo[i].min(q[i]);
                hi[i] = hi[i].max(q[i]);
            }
        }
        let span = [(hi[0] - lo[0]).max(0.), (hi[1] - lo[1]).max(0.)];
        let objects = b;
        let contact = measure(native);
        let review = if flag(contact) || objects.furthest > 1. {
            if (0..2).any(|i| span[i] > native.size[i] + 0.001) {
                "oversize"
            } else if base.is_none() {
                "no-contact"
            } else if objects.props == 1 && !flag(contact) {
                "isolated-prop"
            } else {
                "check-offset"
            }
        } else {
            ""
        };
        for (total, add) in totals.iter_mut().zip([
            changed,
            r.estimated,
            count > 0,
            a.furthest > 0.001,
            b.furthest > 0.001,
            a.furthest > 1.,
            b.furthest > 1.,
            base.is_some(),
            flag(x),
            flag(y),
            y.unwrap_or_default() > x.unwrap_or_default() + 0.001,
            b.props > a.props || b.furthest > a.furthest + 0.001,
            extra.iter().any(|v| *v > 0.),
            uncovered,
        ]) {
            *total += usize::from(add);
        }
        let fmt = |v: Option<f32>| v.map(|x| format!("{x:.3}")).unwrap_or_default();
        writeln!(
            out,
            "{},{:08X},{:08X},{:08X},{count},{changed},{},{},{},{:.3},{:.3},{},{},{},{},{:.3},{:.3},{:.3},{:.3},{},{},{:.3},{},{:.3},{:.3},{:.3},{:.3},{review}",
            names[*n],
            id.group,
            id.instance,
            m.instance,
            r.estimated,
            a.props,
            b.props,
            a.furthest,
            b.furthest,
            fmt(x),
            fmt(y),
            corrected.size[0],
            corrected.size[1],
            extra[0],
            extra[1],
            extra[2],
            extra[3],
            r.parcel[0],
            r.parcel[1],
            corrected.measure(anchors, &[]).furthest,
            fmt(measure(corrected)),
            span[0],
            span[1],
            native.size[0],
            native.size[1]
        )?;
    }
    out.flush()?;
    println!(
        "decoded={} [changed,estimated,withProps,propBefore,propAfter,over1mBefore,over1mAfter,contact,baseOver1mBefore,baseOver1mAfter,baseRegressions,propRegressions,extended,uncovered]={totals:?}",
        footprints.len()
    );
    ensure!(
        !checks.is_empty()
            && skipped[0] == 0
            && footprints.len() == models.len()
            && totals[10] == 0
            && totals[11] == 0
            && totals[13] == 0,
        "incomplete audit, new overflow or missing ground coverage"
    );
    Ok(())
}
