//! First package contains models. Subsequent packages supply fallback textures.
use openscp_sdk::{ResourceId, package::Package, visual::*};
use std::{collections::HashMap, io};

struct Packages(Vec<Package>, HashMap<ResourceId, usize>);
impl Packages {
    fn source(&self, id: ResourceId) -> Source {
        Source {
            id,
            origin: self.0[self.1[&id]].path().display().to_string(),
        }
    }
}
impl Catalog for Packages {
    fn candidates(&self, _: ResourceId, _: u32, _: u8, instance: u32) -> Vec<Source> {
        self.1
            .keys()
            .filter(|id| id.instance == instance)
            .map(|&id| self.source(id))
            .collect()
    }
    fn read(&self, s: &Source) -> io::Result<Vec<u8>> {
        let i = self.1.get(&s.id).ok_or(io::ErrorKind::NotFound)?;
        let p = &self.0[*i];
        p.read(p.entry(s.id).ok_or(io::ErrorKind::NotFound)?)
            .map_err(io::Error::other)
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut host = Packages(Vec::new(), HashMap::new());
    for path in std::env::args_os().skip(1) {
        let p = Package::open(path)?;
        for e in p.entries() {
            host.1.entry(e.id).or_insert(host.0.len());
        }
        host.0.push(p);
    }
    let p = host
        .0
        .first()
        .ok_or("usage: draw_list MODEL.package [TEXTURES.package ...]")?;
    let mut draws = 0;
    let filter = std::env::var("MODEL_TGI").ok();
    for e in p.entries().iter().filter(|e| e.id.type_id == RW4) {
        if filter
            .as_ref()
            .is_some_and(|key| !key.eq_ignore_ascii_case(&e.id.to_string()))
        {
            continue;
        }
        let bytes = p.read(e)?;
        if bytes.get(28..32) != Some(&[1, 0, 0, 0]) {
            continue;
        }
        let scene = match scene(host.source(e.id), &host) {
            Ok(s) => s,
            Err(err) => {
                eprintln!("{}: {err}", e.id);
                continue;
            }
        };
        for (entry, mesh) in scene.manifest.iter().zip(&scene.meshes) {
            assert!(
                mesh.triangles
                    .iter()
                    .flatten()
                    .all(|&i| (i as usize) < mesh.vertices.len())
            );
            println!(
                "{} mesh={} tris={} material={}",
                e.id,
                entry.mesh,
                mesh.triangles.len(),
                entry.material
            );
            let Material::Known { shader, slots } = &entry.data else {
                println!("raw material");
                continue;
            };
            println!("shader={shader:08X}");
            for b in slots {
                match &b.texture {
                    Resolution::Ready(asset) => println!(
                        "slot {} {} {:?} bytes={}",
                        b.slot,
                        asset.source.id,
                        asset.format,
                        asset.bytes(&host)?.len()
                    ),
                    other => println!("slot {} {other:?}", b.slot),
                }
            }
            draws += 1;
        }
    }
    if draws == 0 {
        return Err("no decoded draws".into());
    }
    Ok(())
}
