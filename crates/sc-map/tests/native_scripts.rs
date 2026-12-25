//! Explicit real-data candidate validation; does not deploy or launch the game.
use dbpf::{Package, ResourceId};
use sc_properties::{Kind, PropertyFile, Value};
use std::{fs, io::Read, path::PathBuf};

fn unpack(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    flate2::read::GzDecoder::new(bytes)
        .read_to_end(&mut out)
        .unwrap();
    out
}

#[test]
#[ignore = "requires explicit real map sample root and retail script package"]
fn isolates_both_real_cities_without_overwriting_stock_resources() {
    let root =
        PathBuf::from(std::env::var_os("OPENSCP_MAP_PACKAGING_SAMPLES").expect("sample root"));
    let scripts = Package::open(
        "D:/real-ea/SimCity/SimCityUserData/EcoGame/SimCity-Scripts_257365692.package",
    )
    .unwrap();
    let game = Package::open("D:/real-ea/SimCity/SimCityData/SimCity_Game.package").unwrap();
    let output = root.join("native-script-candidates");
    fs::create_dir_all(&output).unwrap();
    for (sample, namespace) in [("sf", "OpenSCPSanFrancisco"), ("lz", "OpenSCPLanZhou")] {
        let build = root.join("samples").join(sample).join("build");
        let inputs: Vec<_> = fs::read_dir(build)
            .unwrap()
            .map(|e| e.unwrap().path().join("mod.package"))
            .filter(|p| p.is_file())
            .collect();
        assert_eq!(inputs.len(), 1, "select a single proven native source");
        let source = Package::open(&inputs[0]).unwrap();
        assert!(
            sc_map::native_scripts::isolate(&source, &game, &game, namespace).is_err(),
            "wrong script source must fail"
        );
        assert!(sc_map::native_scripts::isolate(&source, &scripts, &game, "").is_err());
        let bytes = sc_map::native_scripts::isolate(&source, &scripts, &game, namespace).unwrap();
        let path = output.join(format!("{sample}.package"));
        fs::write(&path, &bytes).unwrap();
        let result = Package::open(&path).unwrap();
        let bindings = sc_properties::region_bootstrap::catalog(&source).unwrap();
        let city_ids: Vec<_> = bindings
            .into_iter()
            .flat_map(|b| b.sites)
            .filter(|(site, _)| site != "0")
            .map(|(_, k)| ResourceId {
                type_id: k.type_id,
                group: k.group,
                instance: k.instance,
            })
            .collect();
        for e in source.entries() {
            let before = source.read(e).unwrap();
            let after = result.read(result.entry(e.id).unwrap()).unwrap();
            if city_ids.contains(&e.id) {
                let a = unpack(&before);
                let b = unpack(&after);
                assert_eq!(&a[..4], &b[..4]);
                assert_eq!(&a[8..], &b[8..]);
                assert_ne!(&a[4..8], &b[4..8]);
                let script = u32::from_be_bytes(b[4..8].try_into().unwrap());
                let original_script=u32::from_be_bytes(a[4..8].try_into().unwrap());
                let rule_id=ResourceId{type_id:0x08068aeb,group:0x40800200,instance:script};
                let source_rule=ResourceId{instance:original_script,..rule_id};
                assert_eq!(result.read(result.entry(rule_id).expect("private compiled rules required")).unwrap(),
                           scripts.read(scripts.entry(source_rule).unwrap()).unwrap(),
                           "compiled simulation rules must survive identity isolation byte-for-byte");
                let id = ResourceId {
                    type_id: 0x00b1b104,
                    group: 0x40800200,
                    instance: script,
                };
                let sim =
                    PropertyFile::parse(&result.read(result.entry(id).unwrap()).unwrap()).unwrap();
                assert_eq!(
                    sim.get(0x0d4ae7fe).unwrap().kind,
                    Kind::Array(vec![Value::Int32(512); 2])
                );
                assert!(
                    matches!(&sim.get(0x07e0ac05).unwrap().kind,Kind::Array(v) if matches!(&v[0],Value::BoundingBox{min,max} if min[0]==-4096. && max[0]==4096.))
                );
            } else {
                assert!(before == after, "unrelated resource changed: {:?}", e.id);
            }
        }
        let added: Vec<_> = result
            .entries()
            .iter()
            .filter(|e| source.entry(e.id).is_none())
            .collect();
        assert!(added.len() >= 3);
        for e in &added {
            assert!(game.entry(e.id).is_none());
            assert!(scripts.entry(e.id).is_none());
        }
        assert!(added.iter().any(|e| {
            PropertyFile::parse(&result.read(e).unwrap())
                .ok()
                .is_some_and(|p| {
                    p.get(0xb8f6b4cf)
                        .is_some_and(|v| v.kind == Kind::Scalar(Value::Float(4096.)))
                })
        }));
        assert!(
            sc_map::native_scripts::isolate(&result, &scripts, &game, namespace).is_err(),
            "cannot silently repatch candidates"
        );
        println!(
            "{sample}: validated {} unchanged resources, {} private configuration resources; {}",
            source.entries().len() - city_ids.len(),
            added.len(),
            path.display()
        );
    }
}
