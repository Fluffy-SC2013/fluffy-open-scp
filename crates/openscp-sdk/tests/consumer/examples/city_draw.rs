//! Offline WebGL2 inspection.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use openscp_sdk::restoration::facade::{self, Pixels};
use openscp_sdk::{
    package::Package,
    restoration,
    save::{Limits, Save},
};
use std::{
    fmt::Write as _,
    fs::File,
    io::{Read, Write},
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [egb, package, out, resources @ ..] = args.as_slice() else {
        return Err(
            "city_draw CITY.egb MAP.package NEW.html [SimCityData | RESOURCES.package ...]".into(),
        );
    };
    let limits = Limits::default();
    let mut input = Vec::new();
    File::open(egb)?
        .take(limits.max_input_bytes as u64 + 1)
        .read_to_end(&mut input)?;
    let save = Save::parse(&input, limits)?;
    let city = restoration::City::read(&save, 100_000, 200_000)?;
    let map = Package::open(package)?;
    let paths = match resources {
        [dir] if std::path::Path::new(dir).is_dir() => restoration::package_paths(dir.as_ref())?,
        _ => resources.iter().map(std::path::PathBuf::from).collect(),
    };
    let packs = paths
        .iter()
        .map(|p| Package::open(p).map_err(|e| format!("{}: {e}", p.display())))
        .collect::<Result<Vec<_>, _>>()?;
    let (view, atlas) = facade::inspection_with_interiors(
        &city,
        &map,
        &packs,
        2_000_000,
        128 << 20,
        128 << 20,
        192 << 20,
    )?;
    let mut rooms = 0;
    let mut normals = 0;
    let mut textured = 0;
    let mut data = format!(
        "const points={:?},lines={:?},vertices={:?},indices={:?},segments={},tick={},env='{:08X}',models=[",
        view.points,
        view.lines,
        view.terrain,
        view.indices,
        city.curves.len(),
        city.header.ticks,
        city.header.environment
    );
    let mut count = 0;
    let mut sources = std::collections::BTreeMap::new();
    let mut used = std::collections::HashSet::new();
    for batch in &view.batches {
        write!(data, "[{:?},{:?},[", batch.vertices, batch.indices)?;
        for i in &batch.instances {
            write!(
                data,
                "[{:?},{:?},{:?}],",
                i.matrix, i.bounds.center, i.bounds.extent
            )?;
            let b = i.binding;
            if b.normal_preview {
                println!(
                    "normal preview slot={} root={:08X} model={:08X}",
                    i.key as u32, b.root.instance, b.model.instance
                );
            }
            if b.graphics != b.lod_source {
                println!(
                    "inherited slot={} graphics={:08X}:{:08X} source={:08X}:{:08X} model={:08X}",
                    i.key as u32,
                    b.graphics.group,
                    b.graphics.instance,
                    b.lod_source.group,
                    b.lod_source.instance,
                    b.model.instance
                );
            }
            used.extend([b.root, b.graphics, b.lod_source, b.model]);
            *sources
                .entry([b.root_package, b.graphics_package, batch.package_index])
                .or_insert(0usize) += 1;
            count += 1;
        }
        let model = &atlas.models[&batch.model];
        assert_eq!(model.attributes.len(), batch.vertices.len());
        assert_eq!(
            model.surfaces.iter().map(|r| r.index_count).sum::<usize>(),
            batch.indices.len()
        );
        let bytes = model
            .attributes
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<_>>();
        write!(data, "],\"{}\",[", STANDARD.encode(bytes))?;
        for r in &model.surfaces {
            write!(data, "[{},{}", r.first_index, r.index_count)?;
            if let Some(ids) = r.maps {
                write!(data, ",{:?}", ids)?;
                if let Some(ix) = r.normal_map {
                    write!(data, ",{}", ix)?;
                } else {
                    data.push_str(",null");
                }
                if let Some(pair) = r.interiors {
                    write!(data, ",{:?}", pair)?;
                }
            }
            data.push_str("],");
        }
        if model.surfaces.iter().all(|r| r.maps.is_some()) {
            textured += batch.instances.len();
        }
        if model.surfaces.iter().all(|r| r.normal_map.is_some()) {
            normals += batch.instances.len();
        }
        if model.surfaces.iter().all(|r| r.interiors.is_some()) {
            rooms += batch.instances.len();
        }
        let frames = model
            .frames
            .iter()
            .flatten()
            .flatten()
            .map(|x| (x.clamp(-1., 1.) * 127.).round() as i8 as u8)
            .collect::<Vec<_>>();
        write!(
            data,
            "],\"{}\",\"{}\"],",
            STANDARD.encode(frames),
            STANDARD.encode(&model.seeds)
        )?;
    }
    data.push_str("],images=[");
    for t in &atlas.textures {
        write!(data, "[{},{},", t.width, t.height)?;
        match &t.pixels {
            Pixels::Params(v) => write!(data, "{:?}", v)?,
            Pixels::Rgba(v) => {
                let mut z =
                    flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
                z.write_all(v)?;
                write!(data, "\"{}\"", STANDARD.encode(z.finish()?))?;
            }
        }
        data.push_str("],");
    }
    data.push_str("];");
    println!(
        "textured={textured} normals={normals} rooms={rooms} textures={}",
        atlas.textures.len()
    );
    println!(
        "units={} models={} instances={} unresolved={} paths={}",
        city.units.len(),
        view.batches.len(),
        count,
        view.unresolved.len(),
        city.curves.len()
    );
    let name = |i: usize| {
        packs[i]
            .path()
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
    };
    for ([root, graphics, model], n) in sources {
        println!(
            "{n} {} -> {} -> {}",
            name(root),
            name(graphics),
            name(model)
        );
    }
    let mut seen = std::collections::HashMap::new();
    for (i, p) in packs.iter().enumerate() {
        for e in p.entries().iter().filter(|e| used.contains(&e.id)) {
            let first = *seen.entry(e.id).or_insert(i);
            if first != i {
                println!("overlap {:?} {} > {}", e.id, name(first), name(i));
            }
        }
    }
    for (key, reason) in &view.unresolved {
        println!("{key}: {reason:?}");
    }
    let html = include_str!("city_draw.html").replace("/*DATA*/", &data);
    let mut output = File::create_new(out)?;
    output.write_all(html.as_bytes())?;
    Ok(())
}
