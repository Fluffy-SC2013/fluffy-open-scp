use super::*;
use sc_properties::{Key, Kind, PropType, Property, PropertyFile, Value};

fn key(group: u32, instance: u32) -> Value {
    Value::Key(Key {
        type_id: PROP,
        group,
        instance,
    })
}
fn p(hash: u32, ty: PropType, kind: Kind) -> Property {
    Property {
        hash,
        prop_type: ty,
        encoding: sc_properties::PropertyEncoding {
            flags: if matches!(kind, Kind::Array(_)) {
                0x30
            } else {
                0
            },
            array_item_size: if matches!(kind, Kind::Array(_)) {
                Some(if ty == PropType::Key { 12 } else { 4 })
            } else {
                None
            },
        },
        kind,
    }
}
fn array(hash: u32, group: u32, ids: &[u32]) -> Property {
    p(
        hash,
        PropType::Key,
        Kind::Array(ids.iter().map(|&i| key(group, i)).collect()),
    )
}
fn record(props: Vec<Property>) -> Record {
    Record {
        owner: "SimCity".into(),
        path: "fixture".into(),
        sha256: "fixture".into(),
        file: PropertyFile {
            claimed_count: props.len() as u32,
            values: props,
        },
    }
}
#[test]
fn table_anchor_ignores_child_override_and_rejects_mixed_owner() {
    let parent = (PROP, 0x48E0C000, 1);
    let child = (PROP, 0x40E0C000, 2);
    let mut s = Store::default();
    s.records.insert(
        parent,
        record(vec![
            array(10, 0, &[3]),
            p(11, PropType::Int32, Kind::Array(vec![Value::Int32(7)])),
        ]),
    );
    s.records.insert(
        child,
        record(vec![
            p(
                0x00B2CCCB,
                PropType::Key,
                Kind::Scalar(key(parent.1, parent.2)),
            ),
            p(11, PropType::Int32, Kind::Array(vec![Value::Int32(99)])),
        ]),
    );
    let spec = [(10, PropType::Key, false), (11, PropType::Int32, false)];
    let t = table(&s, child, &spec).unwrap().unwrap();
    assert_eq!(t[0][1], Some(Value::Int32(7)));
    s.records
        .get_mut(&child)
        .unwrap()
        .file
        .values
        .push(array(10, 0, &[3]));
    s.records
        .get_mut(&child)
        .unwrap()
        .file
        .values
        .retain(|p| p.hash != 11);
    assert!(
        table(&s, child, &spec)
            .unwrap_err()
            .starts_with("TABLE_REQUIRED_OWNER")
    );
    let t = table(
        &s,
        child,
        &[(10, PropType::Key, false), (11, PropType::Int32, true)],
    )
    .unwrap()
    .unwrap();
    assert_eq!(t[0][1], None);
}
#[test]
fn table_length_and_type_mismatch_are_visible() {
    let k = (PROP, 1, 1);
    let mut s = Store::default();
    s.records.insert(
        k,
        record(vec![
            array(10, 0, &[1]),
            p(11, PropType::Int32, Kind::Array(vec![])),
        ]),
    );
    assert!(
        table(
            &s,
            k,
            &[(10, PropType::Key, false), (11, PropType::Int32, false)]
        )
        .unwrap_err()
        .starts_with("TABLE_LENGTH")
    );
    assert!(
        table(&s, k, &[(10, PropType::Float, false)])
            .unwrap_err()
            .starts_with("TABLE_TYPE")
    );
}
fn rules_fixture() -> Vec<u8> {
    let mut d = vec![];
    for v in [5u32, 2, 14] {
        d.extend(v.to_be_bytes())
    }
    d.push(0);
    d.extend(2u32.to_be_bytes());
    for id in [1, 2] {
        let mut raw = [0u32; 36];
        raw[0] = id;
        if id == 1 {
            raw[10] = 1;
            raw[19] = 2;
        }
        for w in raw {
            d.extend(w.to_be_bytes());
        }
    }
    // map/global/zone, one prop mapping to a resource-op override.
    for v in [
        5u32,
        0,
        8,
        0,
        2,
        0,
        1,
        1,
        0,
        1,
        1,
        0x100,
        2f32.to_bits(),
        0,
        0,
    ] {
        d.extend(v.to_be_bytes());
    }
    d.extend([0, 0, 0, 7]); // data16=0, data8=0, opId=7 (local resource input).
    d.extend(0u32.to_be_bytes());
    d.extend(12u32.to_be_bytes());
    for v in [0x777u32, 1, 1] {
        d.extend(v.to_le_bytes());
    }
    d
}
#[test]
fn transports_precede_tail_handler_and_transport_ids() {
    let mut d = rules_fixture();
    // First rule begins at 17, T at word 33. Insert a real transport before
    // its tail and preserve the subsequent rule and sections unchanged.
    d[17 + 33 * 4..17 + 34 * 4].copy_from_slice(&1u32.to_be_bytes());
    let mut transport = vec![];
    for w in [0xDEADBEEFu32, 1f32.to_bits(), (-1f32).to_bits()] {
        transport.extend(w.to_be_bytes());
    }
    d.splice(17 + 34 * 4..17 + 34 * 4, transport);
    d[17 + 34 * 4 + 12..17 + 34 * 4 + 20]
        .copy_from_slice(&[0x12345678u32.to_be_bytes(), 0x87654321u32.to_be_bytes()].concat());
    let lib = aeb::parse(&d).unwrap();
    let r = &lib.rules[&1];
    assert_eq!(r.transport_ops, vec![(0xDEADBEEF, 1.0, -1.0)]);
    assert_eq!(&r.raw[34..], &[0x12345678, 0x87654321]);
    assert!(lib.rules.contains_key(&2));
}

#[test]
fn legacy_history_scan_reads_all_unit_ids_without_claiming_later_sections() {
    let mut d = Vec::new();
    for w in [4u32, 2, 13] {
        d.extend(w.to_be_bytes());
    }
    d.push(0);
    d.extend(2u32.to_be_bytes());
    for (id, count) in [(0x123u32, 1u32), (0x456, 0)] {
        let mut prefix = [0u32; 38];
        prefix[0] = id;
        prefix[37] = count;
        for w in prefix {
            d.extend(w.to_be_bytes());
        }
        for _ in 0..count {
            for w in [0x111u32, (-1f32).to_bits(), (-1f32).to_bits()] {
                d.extend(w.to_be_bytes());
            }
        }
        for w in [0x222u32, 0x333] {
            d.extend(w.to_be_bytes());
        }
    }
    let end = d.len();
    for w in [4u32, 0] {
        d.extend(w.to_be_bytes());
    }
    let (ids, parsed_end) = aeb::legacy_unit_ids(&d).unwrap();
    assert_eq!(ids, BTreeSet::from([0x123, 0x456]));
    assert_eq!(parsed_end, end);
    assert!(aeb::legacy_unit_ids(&d[..end + 7]).is_err());
}

#[test]
fn from_bin_pool_fields_keep_flags_slot_and_resource() {
    let mut d = rules_fixture();
    d[17 + 11 * 4..17 + 12 * 4].copy_from_slice(&12u32.to_be_bytes());
    d[17 + 12 * 4..17 + 13 * 4].copy_from_slice(&1u32.to_be_bytes());
    let at = d.len() - 16;
    d[at..at + 4].copy_from_slice(&20u32.to_be_bytes());
    d.extend([0x11, 0x20, 3, 0]);
    d.extend(0x98765432u32.to_le_bytes());
    let lib = aeb::parse(&d).unwrap();
    let op = &lib.rules[&1].from_bin_ops[0];
    assert_eq!(
        (
            op.source_flags,
            op.target_flags,
            op.target_operation,
            op.source_resource
        ),
        (0x11, 0x20, 3, 0x98765432)
    );
    assert_eq!(lib.rules[&1].from_bin_resources, vec![0x98765432]);
}

#[test]
fn addon_delivery_joins_mounted_receiver_and_keeps_timeout_separate() {
    let mut s = Store::default();
    let mut lib = aeb::parse(&rules_fixture()).unwrap();
    let sender = lib.rules.get_mut(&1).unwrap();
    sender.raw[19] = 0;
    sender.raw[35] = 0xABC;
    sender.transport_ops = vec![(9, -1.0, -1.0), (0, 10.0, 10.0)];
    s.rules.insert("Addon".into(), lib.rules);
    let master = (PROP, 0x40800201, 0);
    let source = (PROP, 0x61EFC000, 1);
    let target = (PROP, 0x61EFC000, 2);
    let sink = (PROP, 0x61EFC500, 9);
    for (k, ps) in [
        (master, vec![array(0x0A30A557, sink.1, &[0])]),
        (source, vec![array(0x08080D58, 0, &[1])]),
        (
            target,
            vec![
                array(0x0A2725CE, 0, &[9]),
                array(0x0A2725CF, 0, &[2]),
                array(0x0AF38802, 0, &[0x777]),
            ],
        ),
        (sink, vec![array(0x0C7CB094, 0, &[0xABC])]),
    ] {
        let mut r = record(ps);
        r.owner = "Addon".into();
        s.records.insert(k, r);
    }
    let mut src = analyze(
        &s,
        source,
        "producer".into(),
        "producer".into(),
        vec![],
        BTreeSet::new(),
    )
    .unwrap();
    src.protocol_entries
        .push(json!({"kind":"transport","id":0,"handlers":[0xDEF]}));
    let dst = analyze(
        &s,
        target,
        "consumer".into(),
        "consumer".into(),
        vec![],
        BTreeSet::new(),
    )
    .unwrap();
    assert!(
        src.protocol_entries
            .iter()
            .filter(|e| e["kind"] == "sink")
            .all(|e| e["id"] != 0)
    );
    let mut outside = dst.clone();
    outside.owner = "OtherAddon".into();
    outside.tgi = "outside".into();
    let graph = contracts::delivery_candidates(
        &s,
        &[src.clone(), dst, outside],
        &BTreeSet::from([src.tgi.clone()]),
    )
    .unwrap();
    let link = &graph["sources"][0]["addon_route_candidates"][0];
    assert_eq!(link["mount_origins"][0]["bundle"], tgi(source));
    assert_eq!(link["mount_origins"][0]["success_fail_path"], json!([1]));
    assert_eq!(link["source_handler_candidates"], json!([0xABC]));
    assert_eq!(
        link["route"]["raw_destination_plan"][1]["action"],
        "destroy_transaction"
    );
    let candidates = link["destinations"][0]["mounted_receiver_candidates"]
        .as_array()
        .unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0]["unit"], tgi(target));
    assert_eq!(candidates[0]["receiver_rule"]["id"], 2);
    assert_eq!(candidates[0]["handler_intersection"], json!([0xABC]));
}
#[test]
fn direct_package_entrypoint_inheritance_closure_binding_and_diff() {
    let dir = std::env::temp_dir().join(format!(
        "openscp-behavior-probe-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let package = dir.join("fixture.package");
    let out = dir.join("out");
    let master = (PROP, 0x40800200, 0);
    let unit = (PROP, 0x40E0C000, 0x55);
    let parent = (PROP, 0x48E0C000, 0x56);
    let bundle = (PROP, 0x40E0C700, 0x66);
    let entries: Vec<_> = [
        (
            master,
            vec![
                array(0x07E0AC00, unit.1, &[0]),
                array(0x0A30A559, bundle.1, &[0]),
            ],
        ),
        (
            unit,
            vec![
                p(
                    0x00B2CCCB,
                    PropType::Key,
                    Kind::Scalar(key(parent.1, parent.2)),
                ),
                p(
                    0x08E17ED7,
                    PropType::Key,
                    Kind::Scalar(key(0x40E1C000, 0x70)),
                ),
                p(0x100, PropType::Float, Kind::Scalar(Value::Float(7.0))),
            ],
        ),
        (parent, vec![array(0x0A0209A5, 0, &[bundle.2])]),
        (
            bundle,
            vec![array(0x08080D58, 0, &[1, 1]), array(0x08327D48, 0, &[2, 2])],
        ),
    ]
    .into_iter()
    .map(|(k, ps)| {
        dbpf::OverlayEntry::new(
            dbpf::ResourceId {
                type_id: k.0,
                group: k.1,
                instance: k.2,
            },
            record(ps).file.encode_canonical().unwrap(),
        )
    })
    .chain(std::iter::once(dbpf::OverlayEntry::new(
        dbpf::ResourceId {
            type_id: 0x08068AEB,
            group: master.1,
            instance: 0,
        },
        rules_fixture(),
    )))
    .collect();
    std::fs::write(
        &package,
        dbpf::write_uncompressed_overlay(&entries).unwrap(),
    )
    .unwrap();
    let a = Args {
        data: dir.clone(),
        scripts: dir.clone(),
        out: out.clone(),
        registry: Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("src-tauri/resources/database_main.s3db"),
        locale: None,
        packages: vec![("SimCity".into(), package.clone())],
        left: Some(tgi(unit)),
        right: Some(tgi(unit)),
        pairs: vec![(tgi(unit), tgi(unit))],
        zh: false,
    };
    let before = file_sha(&package).unwrap();
    report(&a).unwrap();
    assert_eq!(before, file_sha(&package).unwrap());
    let snap: Json =
        serde_json::from_slice(&std::fs::read(out.join("comparison.json")).unwrap()).unwrap();
    assert_eq!(
        snap["diff"]["property_changes"].as_array().unwrap().len(),
        0
    );
    assert_eq!(snap["left_snapshot"]["reached"], json!([1, 2]));
    assert_eq!(
        snap["left_snapshot"]["events"][0x08327D48u32.to_string()],
        json!([2, 2])
    );
    assert_eq!(
        snap["left_snapshot"]["parameter_bindings"][0]["owner"],
        tgi(unit)
    );
    assert_eq!(snap["left_snapshot"]["operation_resources"], json!([0x777]));
    let parsed = aeb::parse(&rules_fixture()).unwrap();
    let mut s = Store::default();
    s.rules.insert("SimCity".into(), parsed.rules.clone());
    s.rules.insert("Addon".into(), parsed.rules);
    assert!(
        s.rule(1, &BTreeSet::from(["SimCity".into(), "Addon".into()]))
            .unwrap_err()
            .starts_with("AMBIGUOUS_RULE_OWNER")
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
