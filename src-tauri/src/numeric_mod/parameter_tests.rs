use super::tests::{Fixture, with_labor};
use super::*;
use dbpf::{OverlayEntry, write_uncompressed_overlay};
use sc_properties::{Key, Kind, PropType, Property, PropertyEncoding};
fn prop(hash: u32, kind: Kind, ty: PropType) -> Property {
    let size = matches!(&kind, Kind::Array(_)).then_some(if ty == PropType::Key { 12 } else { 4 });
    Property {
        hash,
        prop_type: ty,
        kind,
        encoding: PropertyEncoding {
            array_item_size: size,
            ..Default::default()
        },
    }
}
fn key(instance: u32) -> PropValue {
    PropValue::Key(Key {
        type_id: TYPE,
        group: 0x40E0C700,
        instance,
    })
}
fn rewrite(
    f: &Fixture,
    doc: &mut Document,
    mut edit: impl FnMut(ResourceId, &mut PropertyFile),
    extra: Vec<OverlayEntry>,
) {
    let package = snapshot(&f.0, &doc.assets[0]).unwrap().unwrap();
    let mut entries: Vec<_> = package
        .entries()
        .iter()
        .map(|e| {
            let mut file = PropertyFile::parse(&package.read(e).unwrap()).unwrap();
            edit(e.id, &mut file);
            OverlayEntry::new(e.id, file.encode_canonical().unwrap())
        })
        .collect();
    entries.extend(extra);
    let bytes = write_uncompressed_overlay(&entries).unwrap();
    let hash = digest(&bytes);
    let relative = format!("assets/numeric_tuning/{hash}.package");
    fs::write(f.0.join(&relative), bytes).unwrap();
    doc.assets[0].source = Some(relative);
    doc.assets[0].source_hash = Some(hash);
}
fn decoded_output(f: &Fixture, doc: &Document) -> PropertyFile {
    let (tx, _) = std::sync::mpsc::channel();
    let built = build(&f.0, &serde_json::to_string(doc).unwrap(), tx).unwrap();
    let pkg = Package::open(built.path).unwrap();
    assert_eq!(pkg.entries().len(), 1);
    PropertyFile::parse(&pkg.read(&pkg.entries()[0]).unwrap()).unwrap()
}
#[test]
fn job_tiers_update_total_and_reject_threshold_conflicts() {
    let f = Fixture::new();
    let mut doc = f.document();
    with_labor(&f, &mut doc, false, true);
    rewrite(
        &f,
        &mut doc,
        |id, file| {
            if id == labor::profile_id() {
                file.values.extend([
                    prop(
                        0x0A6FE74B,
                        Kind::Array(
                            [0xD3A424B9, 0xD3A424BA, 0xD3A424BB]
                                .map(|instance| {
                                    PropValue::Key(Key {
                                        type_id: 0,
                                        group: 0,
                                        instance,
                                    })
                                })
                                .to_vec(),
                        ),
                        PropType::Key,
                    ),
                    prop(
                        0x0A6FE74C,
                        Kind::Array(
                            [0x0A7917C5, 0x0A7917C6, 0x0A7917C7]
                                .map(PropValue::UInt32)
                                .to_vec(),
                        ),
                        PropType::UInt32,
                    ),
                    prop(
                        0x0A6FE74E,
                        Kind::Array(vec![PropValue::Float(1.0); 3]),
                        PropType::Float,
                    ),
                ]);
            } else if id.group == 0x48E0C000 {
                file.values.push(prop(
                    0x0A7917C3,
                    Kind::Scalar(PropValue::Float(25.0)),
                    PropType::Float,
                ));
            }
        },
        vec![],
    );
    let found = fields(&f.0, &doc.assets[0]).unwrap();
    assert!(found.iter().any(|f| f.id == "jobsW3"));
    for id in ["jobsW1", "jobsW2", "jobsW3", "minimumWorkers"] {
        doc.assets[0].edits.insert(id.into(), 1.0);
    }
    let out = decoded_output(&f, &doc);
    assert_eq!(numeric(&out, 0x0A7917C3), Some(3.0));
    assert_eq!(numeric(&out, 0x0A7917C8), Some(1.0));
    assert_eq!(
        out.get(0x12345678).unwrap().scalar(),
        Some(&PropValue::Bool(true))
    );
    doc.assets[0].edits.insert("minimumWorkers".into(), 4.0);
    assert!(
        validate(&doc.assets[0], &found)
            .unwrap_err()
            .contains("jobs")
    );
    doc.assets[0].edits.insert("__jobsTotal".into(), 100.0);
    assert!(validate(&doc.assets[0], &found).is_err());
    rewrite(
        &f,
        &mut doc,
        |id, file| {
            if id == labor::profile_id() {
                if let Kind::Array(v) = &mut file
                    .values
                    .iter_mut()
                    .find(|p| p.hash == 0x0A6FE74E)
                    .unwrap()
                    .kind
                {
                    v[0] = PropValue::Float(2.0);
                }
            }
        },
        vec![],
    );
    assert!(
        !fields(&f.0, &doc.assets[0])
            .unwrap()
            .iter()
            .any(|f| f.id == "jobsW1")
    );
}
fn service_source(f: &Fixture, doc: &mut Document, proof: bool) {
    let consumer = ResourceId {
        type_id: TYPE,
        group: 0x40E0C700,
        instance: 0x825B4CA4,
    };
    let bundle = PropertyFile {
        claimed_count: 2,
        values: vec![
            prop(0x0A6FE749, Kind::Array(vec![key(1), key(2)]), PropType::Key),
            prop(
                0x0A6FE74A,
                Kind::Array(vec![
                    PropValue::UInt32(0x0C09DA65),
                    PropValue::UInt32(0x0C09DA5A),
                ]),
                PropType::UInt32,
            ),
        ],
    };
    rewrite(
        f,
        doc,
        |id, file| {
            if id.group == 0x48E0C000 {
                file.values.push(prop(
                    0x0A0209A3,
                    Kind::Array(vec![key(consumer.instance)]),
                    PropType::Key,
                ));
                for (hash, v) in [
                    (0x0C09DA65, 10.0),
                    (0x0C09DA5A, 40.0),
                    (0x0C09DA6E, 80.0),
                    (0x0C09DA6A, 30.0),
                ] {
                    file.values.push(prop(
                        hash,
                        Kind::Scalar(PropValue::Float(v)),
                        PropType::Float,
                    ));
                }
            }
        },
        if proof {
            vec![OverlayEntry::new(
                consumer,
                bundle.encode_canonical().unwrap(),
            )]
        } else {
            vec![]
        },
    );
}
#[test]
fn water_edits_require_consumer_proof_and_keep_original_buffers() {
    let f = Fixture::new();
    let mut doc = f.document();
    service_source(&f, &mut doc, true);
    let found = fields(&f.0, &doc.assets[0]).unwrap();
    assert!(found.iter().any(|f| f.id == "waterAmount"));
    assert!(!found.iter().any(|f| f.id == "waterCapacity"));
    doc.assets[0].edits.insert("waterAmount".into(), 15.0);
    doc.assets[0].edits.insert("waterInterval".into(), 60.0);
    let out = decoded_output(&f, &doc);
    assert_eq!(numeric(&out, 0x0C09DA65), Some(15.0));
    assert_eq!(numeric(&out, 0x0C09DA6A), Some(60.0));
    assert!(out.get(0x0C09DA5A).is_none());
    assert!(out.get(0x0C09DA6E).is_none());
    let view =
        serde_json::to_value(pending::describe(&f.0, &doc.assets[0], &found).unwrap()).unwrap();
    assert!(
        view.as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "waterCapacity" && p["original"] == 40.0)
    );
    doc.assets[0].edits.insert("waterAmount".into(), 41.0);
    assert!(validate(&doc.assets[0], &found).is_err());
}
#[test]
fn absent_proof_and_unknown_semantics_are_visible_but_never_writable() {
    let f = Fixture::new();
    let mut doc = f.document();
    service_source(&f, &mut doc, false);
    let found = fields(&f.0, &doc.assets[0]).unwrap();
    assert!(!found.iter().any(|f| f.id == "waterAmount"));
    let view =
        serde_json::to_value(pending::describe(&f.0, &doc.assets[0], &found).unwrap()).unwrap();
    assert!(
        view.as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "waterAmount" && p["original"] == 10.0)
    );
    doc.assets[0].edits.insert("waterAmount".into(), 15.0);
    assert!(validate(&doc.assets[0], &found).is_err());
    doc.assets[0].edits.clear();
    doc.assets[0].source = None;
    doc.assets[0].source_hash = None;
    doc.assets[0].core = None;
    doc.assets[0].reason = Some("mappingPending".into());
    doc.assets[0].kind_hint = Some("residence".into());
    let view = serde_json::to_value(pending::describe(&f.0, &doc.assets[0], &[]).unwrap()).unwrap();
    assert!(
        view.as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "population" && p["original"].is_null())
    );
}
#[test]
fn malformed_child_numeric_value_does_not_fall_back_to_parent() {
    let chain = vec![
        (
            ResourceId {
                type_id: TYPE,
                group: 1,
                instance: 1,
            },
            PropertyFile {
                claimed_count: 1,
                values: vec![prop(
                    4,
                    Kind::Scalar(PropValue::Bool(false)),
                    PropType::Bool,
                )],
            },
        ),
        (
            ResourceId {
                type_id: TYPE,
                group: 2,
                instance: 2,
            },
            PropertyFile {
                claimed_count: 1,
                values: vec![prop(
                    4,
                    Kind::Scalar(PropValue::Float(10.0)),
                    PropType::Float,
                )],
            },
        ),
    ];
    assert!(inherited_number(&chain, 4).is_none());
}

#[test]
fn stock_plant_classification_exposes_unimplemented_output_without_fake_values() {
    let chain = vec![(
        ResourceId {
            type_id: TYPE,
            group: 0x40E0C000,
            instance: 0xB5923139,
        },
        PropertyFile::default(),
    )];
    assert_eq!(pending::kind(&chain).as_deref(), Some("powerPlant"));
    let f = Fixture::new();
    let mut doc = f.document();
    doc.assets[0].kind_hint = Some("powerPlant".into());
    let view = serde_json::to_value(
        pending::describe(&f.0, &doc.assets[0], &fields(&f.0, &doc.assets[0]).unwrap()).unwrap(),
    )
    .unwrap();
    assert!(
        view.as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "electricityOutput" && p["original"].is_null())
    );
    assert!(
        view.as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "sharedBuildLimit" && p["original"].is_null())
    );
    doc.assets[0]
        .edits
        .insert("electricityOutput".into(), 100.0);
    assert!(validate(&doc.assets[0], &fields(&f.0, &doc.assets[0]).unwrap()).is_err());
}

#[test]
fn real_parameter_refresh_retains_edits_and_rejects_source_drift() {
    let game = std::env::var_os("OPENSCP_MAP_SOURCE_DIR").expect("run the fixed lib test runner");
    let f = Fixture::new();
    crate::mod_flow::map_sources::with_installation(Some(Path::new(&game)), || {
        let view=add(&f.0,&json!({"documentRevision":null,"tgi":"00B1B104:09878A01:1A90129D","name":"Refresh fixture"})).unwrap();
        let asset = &view["assets"][0];
        let value = asset["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|field| field["id"] == "constructionCost")
            .unwrap()["original"]
            .as_f64()
            .unwrap()
            + 1.0;
        let saved=save(&f.0,&json!({"documentRevision":view["documentRevision"],"assets":[{"id":asset["id"],"name":"Refresh fixture","edits":{"constructionCost":value}}]})).unwrap();
        let updated = refresh(
            &f.0,
            &json!({"documentRevision":saved["documentRevision"],"id":asset["id"]}),
        )
        .unwrap();
        assert_eq!(updated["assets"][0]["edits"]["constructionCost"], value);
        let (mut doc, _) = load(&f.0).unwrap();
        let old = &doc.assets[0];
        let core = source::tgi(old.core.as_ref().unwrap()).unwrap();
        let pkg = snapshot(&f.0, old).unwrap().unwrap();
        let entries: Vec<_> = pkg
            .entries()
            .iter()
            .map(|entry| {
                let mut bytes = pkg.read(entry).unwrap();
                if entry.id == core {
                    bytes.extend_from_slice(b"simulated source drift");
                }
                OverlayEntry::new(entry.id, bytes)
            })
            .collect();
        let bytes = write_uncompressed_overlay(&entries).unwrap();
        let hash = digest(&bytes);
        let path = format!("assets/numeric_tuning/{hash}.package");
        fs::write(f.0.join(&path), bytes).unwrap();
        doc.assets[0].source = Some(path);
        doc.assets[0].source_hash = Some(hash);
        write(&f.0, &doc, true).unwrap();
        let before = fs::read(f.0.join(SCHEMA_PATH)).unwrap();
        let observed = digest(&before);
        assert!(
            refresh(&f.0, &json!({"documentRevision":observed,"id":asset["id"]}))
                .unwrap_err()
                .contains("refreshSourceChanged")
        );
        assert_eq!(fs::read(f.0.join(SCHEMA_PATH)).unwrap(), before);
    });
}
