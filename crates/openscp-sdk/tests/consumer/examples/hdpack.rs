//! Offline round trip using a caller-confirmed Building40 model and a
//! synthetic normal-map fixture. The destination must not exist.
use openscp_sdk::{
    ResourceId,
    hdpack::{self, Archive, Limits},
    package::Package,
    rw4::RasterImage,
    visual::*,
};
use std::{fs::File, io};

struct Host {
    package: Package,
    model: ResourceId,
    normal: ResourceId,
    fixture: Vec<u8>,
}
impl Host {
    fn source(&self, id: ResourceId) -> Source {
        Source {
            id,
            origin: self.package.path().display().to_string(),
        }
    }
}
impl Catalog for Host {
    fn candidates(&self, _: ResourceId, _: u32, _: u8, instance: u32) -> Vec<Source> {
        self.package
            .entries()
            .iter()
            .filter(|e| e.id.instance == instance)
            .map(|e| self.source(e.id))
            .collect()
    }
    fn read(&self, s: &Source) -> io::Result<Vec<u8>> {
        if s.origin == "fixture" && s.id == self.normal {
            return Ok(self.fixture.clone());
        }
        let entry = self.package.entry(s.id).ok_or(io::ErrorKind::NotFound)?;
        self.package.read(entry).map_err(io::Error::other)
    }
    fn role(&self, model: ResourceId, shader: u32, slot: u8, s: &Source) -> Role {
        if model == self.model && shader == 0x259e950f && slot == 2 && s.id == self.normal {
            Role::Normal
        } else {
            Role::Unknown
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [package, model, mesh, normal, output] = args.as_slice() else {
        return Err("usage: hdpack PACKAGE MODEL_TGI MESH NORMAL_TGI NEW_OUTPUT".into());
    };
    let package = Package::open(package)?;
    let find = |key: &str| {
        package
            .entries()
            .iter()
            .find(|e| key.eq_ignore_ascii_case(&e.id.to_string()))
            .map(|e| e.id)
            .ok_or("missing TGI")
    };
    let model = find(model)?;
    let normal = find(normal)?;
    let mesh = mesh.parse::<u32>()?;
    let mut host = Host {
        package,
        model,
        normal,
        fixture: vec![],
    };
    let scene = scene(host.source(model), &host)?;
    let original = RasterImage::parse(&host.read(&host.source(normal))?)?;
    if original.width > 2048
        || original.height > 2048
        || original.width == 0
        || original.height == 0
    {
        return Err("unsupported fixture size".into());
    }
    let (w, h) = (original.width * 2, original.height * 2);
    host.fixture =
        RasterImage::build_raw_bgra(w, h, &[128, 128, 255, 255].repeat((w * h) as usize), true)?
            .to_bytes();
    let proposal = scene.replacement(
        &host,
        mesh,
        2,
        Source {
            id: normal,
            origin: "fixture".into(),
        },
    )?;
    let limits = Limits {
        entries: 1,
        texture_bytes: 128 << 20,
        archive_bytes: 129 << 20,
    };
    let size = hdpack::write(
        File::create_new(output)?,
        scene.model.clone(),
        &host,
        &[proposal],
        limits,
    )?;
    let mut archive = Archive::open(File::open(output)?, limits)?;
    let bytes = archive.texture(&scene, mesh, 2)?.ok_or("missing binding")?;
    assert_eq!(bytes, host.fixture);
    println!("{model} mesh={mesh} slot=2 {w}x{h} verified {size} bytes");
    Ok(())
}
