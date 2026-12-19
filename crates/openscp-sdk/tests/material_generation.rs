#![cfg(all(feature = "package", feature = "properties", feature = "distribution"))]
//! Offline size measurements. No files are published or installed.
use openscp_sdk::{
    distribution::*,
    package::{self, OverlayEntry, ResourceId},
    properties::Value,
    resource::*,
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
    time::Instant,
};

struct Files(BTreeMap<String, Vec<u8>>);
impl ArtifactSource for Files {
    fn open(&mut self, path: &str) -> Result<Box<dyn Read + '_>> {
        Ok(Box::new(Cursor::new(&self.0[path])))
    }
}
fn patch(data: &[u8]) -> Vec<u8> {
    let source = OverlayEntry::new(
        ResourceId {
            type_id: 0x00b1b104,
            group: 9,
            instance: 42,
        },
        data,
    );
    compose_resource(
        &source,
        &[ResourceChange {
            owner: "test.example".into(),
            order: 0,
            edit: Edit::Property {
                hash: 1,
                edit: ScalarEdit::Add(Value::UInt32(10)),
            },
        }],
    )
    .unwrap()
    .entry
    .data
}

fn measure(kind: &str, resources: Vec<OverlayEntry>) {
    let mut prop = vec![0, 0, 0, 1, 0, 0, 0, 1, 0, 10, 128, 0, 0, 0, 0, 100];
    let original = prop.clone();
    prop[15] = 110;
    let mut rows = vec![OverlayEntry::new(
        ResourceId {
            type_id: 0x00b1b104,
            group: 9,
            instance: 42,
        },
        prop,
    )];
    rows.extend(resources);
    let reference = package::write_uncompressed_overlay(&rows).unwrap();
    let digest = Sha256Digest::of(&reference);
    let path = format!("payload/packages/{}", digest.package_name());
    let mut files = Files([(path.clone(), reference.clone())].into());
    let mut m:Manifest=serde_json::from_value(json!({
        "format":"openscp.distribution","format_version":1,"id":"test.example","version":"1.0.0",
        "name":{"en-US":"Benchmark"},"content_kinds":[kind],
        "runtime":{"game":{"id":"simcity-2013","platforms":["windows-x86"],"build_ids":["fixture"],"required_products":["base"]}},
        "files":[{"path":path,"sha256":digest,"size":reference.len(),"kind":"dbpf-package","role":"main","target":"game-data","install_policy":"resource-deploy","naming_policy":"content-addressed"}]
    })).unwrap();
    let limits = Limits::default();
    let ctx = OperationContext::default();
    let (_, full) = write(Cursor::new(vec![]), &m, &mut files, &limits, &ctx).unwrap();
    m.files.clear();
    m.required_features.push(MATERIALS_V1.into());
    let mut spec = json!({"base":{"source":[[1,2,3],Sha256Digest::of(&original)]},"assets":{},
        "capabilities":{"resource.register":1},"recipes":[{"id":"test.add-ten","version":"1.0.0","output":[0x00b1b104,9,42],"inputs":["source"]}]});
    let mut base: BTreeMap<_, _> = [([1, 2, 3], original)].into();
    for (i, row) in rows.iter().enumerate().skip(1) {
        let name = format!("row{i}");
        let id = [row.id.type_id, row.id.group, row.id.instance];
        if i == 1 || row.id.type_id == 0x00b1b104 {
            let path = format!("assets/{name}.bin");
            files.0.insert(path.clone(), row.data.clone());
            m.files.push(serde_json::from_value(json!({"path":path,"sha256":Sha256Digest::of(&row.data),"size":row.data.len(),"kind":"opaque","role":"static","target":"none"})).unwrap());
            spec["assets"][&name] = json!(path);
        } else {
            spec["base"][&name] = json!([id, Sha256Digest::of(&row.data)]);
            base.insert(id, row.data.clone());
        }
        spec["recipes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"test.copy","version":"1.0.0","output":id,"inputs":[name]}));
    }
    m.extensions.insert(MATERIALS_V1.into(), spec);
    let mut host = MaterialCatalog {
        capabilities: [("resource.register".into(), 1)].into(),
        recipes: [
            ("test.copy".into(), "1.0.0".into()),
            ("test.add-ten".into(), "1.0.0".into()),
        ]
        .into(),
        base: base
            .iter()
            .map(|(id, b)| (*id, Sha256Digest::of(b)))
            .collect(),
        ..Default::default()
    };
    let (bytes, thin) = host
        .write(Cursor::new(vec![]), &m, &mut files, &limits, &ctx)
        .unwrap();
    let mut archive = host.verify(bytes, &limits, &ctx).unwrap();
    let mut cache = StaticPackageCache::default();
    let budget = 64 << 20;
    let start = Instant::now();
    let built = cache
        .generate(
            &mut archive,
            &host,
            "compiler-1",
            &base,
            budget,
            |r, args| match r.id.as_str() {
                "test.copy" => Ok(args[0].to_vec()),
                "test.add-ten" => Ok(patch(args[0])),
                _ => Err(r.id.clone()),
            },
        )
        .unwrap();
    let cold = start.elapsed();
    assert_eq!(Sha256Digest::of(built), digest);
    assert_eq!(built, reference);
    let start = Instant::now();
    let warm = cache
        .generate(&mut archive, &host, "compiler-1", &base, budget, |_, _| {
            panic!("unexpected recompile")
        })
        .unwrap();
    let hot = start.elapsed();
    assert_eq!(warm, reference);
    println!(
        "{kind} full={} thin={} installed={} cold={cold:?} warm={hot:?}",
        full.archive_bytes,
        thin.archive_bytes,
        reference.len()
    );
    assert!(matches!(
        cache.generate(
            &mut archive,
            &host,
            "compiler-2",
            &base,
            budget,
            |_, _| Err("recompile".into())
        ),
        Err(GenerationError::Recipe(_))
    ));
    base.get_mut(&[1, 2, 3]).unwrap()[0] ^= 1;
    assert!(matches!(
        cache.generate(
            &mut archive,
            &host,
            "compiler-1",
            &base,
            budget,
            |_, _| unreachable!()
        ),
        Err(GenerationError::Input(_))
    ));
    host.recipes.clear();
    assert!(matches!(
        cache.generate(
            &mut archive,
            &host,
            "compiler-1",
            &base,
            budget,
            |_, _| unreachable!()
        ),
        Err(GenerationError::Archive(_))
    ));
}
#[test]
fn property_only() {
    measure("property", vec![])
}
#[test]
fn asset_and_base() {
    measure(
        "mixed",
        (1..=2)
            .map(|instance| {
                OverlayEntry::new(
                    ResourceId {
                        type_id: 2,
                        group: 8,
                        instance,
                    },
                    vec![instance as u8; 64],
                )
            })
            .collect(),
    );
}
#[test]
fn retail_resource_samples() {
    let Some(root) = std::env::var_os("OPENSCP_GAME_DATA") else {
        eprintln!("retail sample unavailable");
        return;
    };
    for (kind, file) in [
        ("building", "SimCity_Graphics.package"),
        ("map", "SimCity_RegionTerrain0.package"),
    ] {
        let p = package::Package::open(std::path::Path::new(&root).join(file)).unwrap();
        let mut rows: Vec<_> = p
            .entries()
            .iter()
            .filter(|e| {
                (kind == "map" || e.id.type_id == 0x2f4e681b)
                    && (4096..=1048576).contains(&e.decompressed_size)
            })
            .take(4)
            .map(|e| OverlayEntry::new(e.id, p.read(e).unwrap()))
            .collect();
        assert_eq!(rows.len(), 4, "{file}");
        if kind == "building"
            && let Some(path) = std::env::var_os("OPENSCP_BENCH_BUILDING")
        {
            let game = package::Package::open(path).unwrap();
            for hash in [0x08E17ED7, 0x08080D58] {
                let sample = game
                    .entries()
                    .iter()
                    .filter(|e| e.id.type_id == 0x00b1b104 && e.decompressed_size < (1 << 20))
                    .find_map(|e| {
                        let bytes = game.read(e).ok()?;
                        if !bytes.windows(4).any(|v| v == u32::to_be_bytes(hash)) {
                            return None;
                        }
                        openscp_sdk::properties::PropertyFile::parse(&bytes)
                            .ok()?
                            .get(hash)?;
                        Some(OverlayEntry::new(e.id, bytes))
                    })
                    .unwrap_or_else(|| panic!("missing binding {hash:08X}"));
                if !rows.iter().any(|e| e.id == sample.id) {
                    rows.push(sample);
                }
            }
        }
        measure(kind, rows);
    }
}
