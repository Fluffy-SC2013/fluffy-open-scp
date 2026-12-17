//! Run verify_oracle_lights <built.package> <Oracle v006 audit.json>.
//! Compare the actual DBPF columns to the Blender author's independent audit.
use dbpf::Package;
use sc_properties::{Kind, PropertyFile, Value, lot_unit::*};
use serde_json::Value as Json;
use std::{collections::HashSet, env, fs};

fn column(file: &PropertyFile, hash: u32) -> &[Value] {
    let property = file
        .get(hash)
        .unwrap_or_else(|| panic!("missing {hash:08X}"));
    let Kind::Array(values) = &property.kind else {
        panic!("expected array {hash:08X}")
    };
    assert_eq!(values.len(), 14, "column {hash:08X}");
    values
}

fn matches(actual: &[f32], expected: &Json) -> bool {
    let expected = expected.as_array().unwrap();
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(&a, b)| (f64::from(a) - b.as_f64().unwrap()).abs() < 1e-5)
}

fn main() {
    let mut args = env::args_os().skip(1);
    let package = Package::open(args.next().expect("package")).unwrap();
    let audit: Json =
        serde_json::from_slice(&fs::read(args.next().expect("audit.json")).unwrap()).unwrap();
    let site = &audit["site"];
    let parameters = site["parameters"].as_object().unwrap();
    assert_eq!(parameters.len(), 14);
    let mut assets = 0;
    for entry in package
        .entries()
        .iter()
        .filter(|e| e.id.type_id == 0x00B1B104 && e.id.group == 0x40E1C000)
    {
        let file = PropertyFile::parse(&package.read(entry).unwrap()).unwrap();
        if file.get(LIGHT_TYPES).is_none() {
            continue;
        }
        assets += 1;
        let mut seen = HashSet::new();
        let mut lines = 0;
        for (i, transform) in column(&file, LIGHT_TRANSFORMS).iter().enumerate() {
            let Value::Transform(t) = transform else {
                panic!("invalid transform {i}")
            };
            // Debug labels can be truncated to 24 characters. Match by position.
            let name = parameters
                .keys()
                .find(|name| matches(&t.matrix[9..], &site["positions"][*name]))
                .unwrap_or_else(|| panic!("unexpected position {:?}", &t.matrix[9..]));
            assert!(seen.insert(name), "duplicate {name}");
            let p = &parameters[name];
            let row = |hash| &column(&file, hash)[i];
            let key = |hash| match row(hash) {
                Value::Key(k) => k.instance,
                other => panic!("{name} expected key, got {other:?}"),
            };
            let kind = match p["type"].as_str().unwrap() {
                "LINE" => {
                    lines += 1;
                    LIGHT_TYPE_LINE
                }
                "SPOT" => LIGHT_TYPE_SPOT,
                other => panic!("unexpected type {other}"),
            };
            assert_eq!(key(LIGHT_TYPES), kind, "{name}");
            assert_eq!(p["cull"], "Max");
            assert_eq!(key(LIGHT_CULL_DISTANCES), CULL_MAX, "{name}");
            assert!(
                matches(&t.matrix[3..6], &p["direction"]),
                "{name} direction"
            );
            let Value::ColorRgb { r, g, b } = row(LIGHT_COLORS) else {
                panic!("{name} color")
            };
            assert!(matches(&[*r, *g, *b], &p["color"]), "{name} color");
            for (hash, field) in [
                (LIGHT_LENGTHS, "length"),
                (LIGHT_RADII, "radius"),
                (LIGHT_INNER_RADII, "innerRadius"),
                (LIGHT_DIFFUSE_LEVELS, "intensity"),
                (LIGHT_SPEC_LEVELS, "specular"),
            ] {
                let Value::Float(actual) = row(hash) else {
                    panic!("{name} {field}")
                };
                assert!(
                    (f64::from(*actual) - p[field].as_f64().unwrap()).abs() < 1e-5,
                    "{name} {field}: {actual} vs {}",
                    p[field]
                );
            }
        }
        assert_eq!(lines, 10);
        assert_eq!(seen.len() - lines, 4);
    }
    assert_eq!(assets, 1);
    println!("Oracle DBPF verified: 10 LINE, 4 SPOT, all Max, all native parameters match");
}
