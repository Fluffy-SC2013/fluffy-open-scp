use super::*;
use dbpf::{OverlayEntry, write_uncompressed_overlay};
use sc_properties::{Kind, PropType, Property, PropertyEncoding};
pub(crate) struct Fixture(pub(crate) std::path::PathBuf);
impl Fixture {
    pub(crate) fn new() -> Self {
        let root = std::path::PathBuf::from(
            std::env::var_os("TMP").expect("TMP must be inside project tmp"),
        )
        .join(format!(
            "numeric-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("package.json"),br#"{"format":"openscp.mod","manifest_version":2,"mod_type":"numeric_tuning","name":"Numeric","version":"1.0.0","author":"Test"}"#).unwrap();
        Self(root)
    }
    pub(super) fn document(&self) -> Document {
        let core = ResourceId {
            type_id: TYPE,
            group: 0x40E0C000,
            instance: 1,
        };
        let parent = ResourceId {
            type_id: TYPE,
            group: 0x48E0C000,
            instance: 2,
        };
        let prop = |hash, kind, prop_type| Property {
            hash,
            kind,
            prop_type,
            encoding: PropertyEncoding::default(),
        };
        let leaf = PropertyFile {
            claimed_count: 2,
            values: vec![
                prop(
                    0x00B2CCCB,
                    Kind::Scalar(PropValue::Key(sc_properties::Key {
                        type_id: TYPE,
                        group: parent.group,
                        instance: parent.instance,
                    })),
                    PropType::Key,
                ),
                prop(
                    0x12345678,
                    Kind::Scalar(PropValue::Bool(true)),
                    PropType::Bool,
                ),
            ],
        };
        let source = PropertyFile {
            claimed_count: 2,
            values: vec![
                prop(
                    0x0A8A41DA,
                    Kind::Scalar(PropValue::Float(100.0)),
                    PropType::Float,
                ),
                prop(
                    0x09AE19D7,
                    Kind::Scalar(PropValue::Float(10.0)),
                    PropType::Float,
                ),
            ],
        };
        let bytes = write_uncompressed_overlay(&[
            OverlayEntry::new(core, leaf.encode_canonical().unwrap()),
            OverlayEntry::new(parent, source.encode_canonical().unwrap()),
        ])
        .unwrap();
        let hash = digest(&bytes);
        let relative = format!("assets/numeric_tuning/{hash}.package");
        let path = self.0.join(&relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
        let input = core.to_string();
        let asset = Asset {
            id: digest(input.as_bytes())[..16].into(),
            input: input.clone(),
            name: "Test asset".into(),
            core: Some(input),
            source: Some(relative),
            source_hash: Some(hash),
            reason: None,
            kind_hint: None,
            edits: BTreeMap::from([("constructionCost".into(), 125.0)]),
        };
        Document {
            format: FORMAT.into(),
            version: 1,
            assets: vec![asset],
        }
    }
    pub(crate) fn saved_project(&self) {
        write(&self.0, &self.document(), false).unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn drafts_restore_originals_keep_unknown_fields_and_build_only_target() {
    let f = Fixture::new();
    let doc = f.document();
    write(&f.0, &doc, false).unwrap();
    let view = read(&f.0).unwrap();
    assert_eq!(view["assets"][0]["fields"][0]["original"], 100.0);
    let bytes = build::test_overlay(&f.0, &doc).unwrap();
    let output = f.0.join("result.package");
    fs::write(&output, bytes).unwrap();
    let p = Package::open(output).unwrap();
    assert_eq!(p.entries().len(), 1);
    assert_eq!(p.entries()[0].id.group, 0x40E0C000);
    let leaf = PropertyFile::parse(&p.read(&p.entries()[0]).unwrap()).unwrap();
    assert_eq!(numeric(&leaf, 0x0A8A41DA), Some(125.0));
    assert_eq!(
        leaf.get(0x12345678).unwrap().scalar(),
        Some(&PropValue::Bool(true))
    );
    assert!(leaf.get(0x00B2CCCB).is_some());
    assert!(leaf.get(0x09AE19D7).is_none());
    let snap = snapshot(&f.0, &doc.assets[0]).unwrap().unwrap();
    let e = snap
        .entries()
        .iter()
        .find(|e| e.id.group == 0x48E0C000)
        .unwrap();
    assert_eq!(
        numeric(
            &PropertyFile::parse(&snap.read(e).unwrap()).unwrap(),
            0x0A8A41DA
        ),
        Some(100.0)
    );
    let saved=save(&f.0,&json!({"documentRevision":view["documentRevision"],"assets":[{"id":doc.assets[0].id,"name":"Renamed","edits":{"constructionCost":100}}]})).unwrap();
    assert_eq!(saved["assets"][0]["edits"], json!({}));
    assert_eq!(read(&f.0).unwrap(), saved);
}
#[test]
fn rejects_unknown_fields_invalid_values_concurrent_edits_and_source_drift() {
    let f = Fixture::new();
    let doc = f.document();
    write(&f.0, &doc, false).unwrap();
    let view = read(&f.0).unwrap();
    for edits in [
        json!({"jobsW1":1}),
        json!({"constructionCost":-1}),
        json!({"constructionCost":1.5}),
        json!({"constructionCost":16777217}),
    ] {
        assert!(save(&f.0,&json!({"documentRevision":view["documentRevision"],"assets":[{"id":doc.assets[0].id,"name":"Test","edits":edits}]})).is_err());
    }
    assert!(
        save(&f.0, &json!({"documentRevision":"stale","assets":[]}))
            .unwrap_err()
            .contains("changed")
    );
    fs::write(f.0.join(doc.assets[0].source.as_ref().unwrap()), b"changed").unwrap();
    assert!(read(&f.0).unwrap_err().contains("sourceChanged"));
}
#[test]
fn empty_and_pending_assets_can_reopen_but_cannot_invent_parameters() {
    let f = Fixture::new();
    assert_eq!(read(&f.0).unwrap()["assets"], json!([]));
    let input = "00B1B104:41E1C000:72B5FD9C".to_string();
    let mut doc = Document {
        format: FORMAT.into(),
        version: 1,
        assets: vec![Asset {
            id: digest(input.as_bytes())[..16].into(),
            input,
            name: "Pending".into(),
            core: None,
            source: None,
            source_hash: None,
            reason: Some("mappingPending".into()),
            kind_hint: None,
            edits: BTreeMap::new(),
        }],
    };
    write(&f.0, &doc, false).unwrap();
    assert_eq!(read(&f.0).unwrap()["assets"][0]["fields"], json!([]));
    doc.assets[0].edits.insert("constructionCost".into(), 100.0);
    assert!(build::test_overlay(&f.0, &doc).is_err());
}
#[test]
fn cycles_missing_parents_and_wrong_tgis_fail_closed() {
    let id = source::tgi("00b1b104:40e0c000:00000001").unwrap();
    assert_eq!(id.to_string(), "00B1B104:40E0C000:00000001");
    for value in [
        "00B1B104:1:1",
        "FFFFFFFF:00000000:00000000",
        "00B1B104:00000000:100000000",
    ] {
        assert!(source::tgi(value).is_err())
    }
    assert!(source::chain(id, |_| Err("missing".into())).is_err());
    let f = Fixture::new();
    let doc = f.document();
    let pkg = snapshot(&f.0, &doc.assets[0]).unwrap().unwrap();
    let leaf = pkg.read(&pkg.entries()[0]).unwrap();
    assert!(source::chain(id, |_| Ok(leaf.clone())).is_err());
}
#[test]
fn actions_build_emits_native_failure_or_verified_artifact() {
    let f = Fixture::new();
    let doc = f.document();
    let (tx, rx) = std::sync::mpsc::channel();
    let built = build(&f.0, &serde_json::to_string(&doc).unwrap(), tx).unwrap();
    assert_eq!(built.scope, "numeric_tuning");
    assert_eq!(built.resource_count, 1);
    assert!(rx.try_iter().any(|e| e.stage == "numeric::package"));
    let (tx, rx) = std::sync::mpsc::channel();
    assert!(build(&f.0, "invalid", tx).is_err());
    assert!(rx.try_iter().any(|e| matches!(
        e.kind,
        crate::asset_build_m1::events::StageEventKind::Failed
    )));
}

#[test]
fn conflicting_aliases_and_unpreservable_source_bytes_are_rejected() {
    let f = Fixture::new();
    let mut doc = f.document();
    let mut alias = doc.assets[0].clone();
    alias.edits.insert("constructionCost".into(), 150.0);
    doc.assets.push(alias);
    assert!(
        build::test_overlay(&f.0, &doc)
            .unwrap_err()
            .contains("conflict")
    );
    doc.assets.pop();
    let pkg = snapshot(&f.0, &doc.assets[0]).unwrap().unwrap();
    let entries: Vec<_> = pkg
        .entries()
        .iter()
        .map(|e| {
            let mut bytes = pkg.read(e).unwrap();
            if e.id.group == 0x40E0C000 {
                bytes.extend_from_slice(b"opaque trailing bytes");
            }
            OverlayEntry::new(e.id, bytes)
        })
        .collect();
    let bytes = write_uncompressed_overlay(&entries).unwrap();
    let hash = digest(&bytes);
    let relative = format!("assets/numeric_tuning/{hash}.package");
    fs::write(f.0.join(&relative), bytes).unwrap();
    doc.assets[0].source = Some(relative);
    doc.assets[0].source_hash = Some(hash);
    assert!(
        build::test_overlay(&f.0, &doc)
            .unwrap_err()
            .contains("sourceEncoding")
    );
}

pub(super) fn with_labor(f: &Fixture, doc: &mut Document, excluded: bool, bound: bool) {
    let pkg = snapshot(&f.0, &doc.assets[0]).unwrap().unwrap();
    let property = |hash, prop_type, kind| {
        let array_item_size = matches!(&kind, Kind::Array(_))
            .then_some(if prop_type == PropType::Key { 12 } else { 4 });
        Property {
            hash,
            prop_type,
            kind,
            encoding: PropertyEncoding {
                array_item_size,
                ..Default::default()
            },
        }
    };
    let key = |instance| {
        PropValue::Key(sc_properties::Key {
            type_id: TYPE,
            group: 0x40E0C700,
            instance,
        })
    };
    let mut entries: Vec<_> = pkg
        .entries()
        .iter()
        .map(|e| {
            let mut file = PropertyFile::parse(&pkg.read(e).unwrap()).unwrap();
            if e.id.group == 0x48E0C000 {
                file.values.push(property(
                    if excluded { 0x0A0209B2 } else { 0x0A0209A3 },
                    PropType::Key,
                    Kind::Array(vec![key(0x30645625)]),
                ));
                for (hash, value) in [
                    (0x0A7917C5, 20.0),
                    (0x0A7917C6, 5.0),
                    (0x0A7917C7, 0.0),
                    (0x0A7917C8, 5.0),
                ] {
                    file.values.push(property(
                        hash,
                        PropType::Float,
                        Kind::Scalar(PropValue::Float(value)),
                    ));
                }
                for (i, n) in [0, 0, 2, 9, 3, 0, 4, 0].into_iter().enumerate() {
                    file.values.push(property(
                        0x0D00853A + i as u32,
                        PropType::Int32,
                        Kind::Scalar(PropValue::Int32(n)),
                    ));
                }
            }
            OverlayEntry::new(e.id, file.encode_canonical().unwrap())
        })
        .collect();
    let bundle = PropertyFile {
        claimed_count: 2,
        values: vec![
            property(
                0x0A6FE749,
                PropType::Key,
                Kind::Array(vec![
                    key(if bound { 0x5378D6F9 } else { 1 }),
                    key(0x54B5A6C6),
                ]),
            ),
            property(
                0x0A6FE74A,
                PropType::UInt32,
                Kind::Array(vec![PropValue::UInt32(0x0A7917C8); 2]),
            ),
        ],
    };
    entries.push(OverlayEntry::new(
        labor::profile_id(),
        bundle.encode_canonical().unwrap(),
    ));
    let bytes = write_uncompressed_overlay(&entries).unwrap();
    let hash = digest(&bytes);
    let relative = format!("assets/numeric_tuning/{hash}.package");
    fs::write(f.0.join(&relative), bytes).unwrap();
    doc.assets[0].source = Some(relative);
    doc.assets[0].source_hash = Some(hash);
}

#[test]
fn labor_recipe_preserves_source_schedule_and_writes_original_types() {
    let f = Fixture::new();
    let mut doc = f.document();
    with_labor(&f, &mut doc, false, true);
    let found = fields(&f.0, &doc.assets[0]).unwrap();
    assert_eq!(found.iter().filter(|f| f.group == "labor").count(), 9);
    assert_eq!(
        found.iter().find(|f| f.id == "shift0").unwrap().original,
        0.0
    );
    assert_eq!(
        found.iter().find(|f| f.id == "shift3").unwrap().original,
        9.0
    );
    doc.assets[0].edits.insert("minimumWorkers".into(), 1.0);
    doc.assets[0].edits.insert("shift0".into(), 2.0);
    let path = f.0.join("labor.package");
    fs::write(&path, build::test_overlay(&f.0, &doc).unwrap()).unwrap();
    let p = Package::open(path).unwrap();
    let file = PropertyFile::parse(&p.read(&p.entries()[0]).unwrap()).unwrap();
    assert_eq!(
        file.get(0x0A7917C8).unwrap().scalar(),
        Some(&PropValue::Float(1.0))
    );
    assert_eq!(
        file.get(0x0D00853A).unwrap().scalar(),
        Some(&PropValue::Int32(2))
    );
    assert!(file.get(0x0D00853D).is_none()); // unchanged inherited shift stays inherited
    doc.assets[0].edits.insert("minimumWorkers".into(), 26.0);
    assert!(build::test_overlay(&f.0, &doc).is_err());
}

#[test]
fn excluded_or_unbound_labor_profiles_do_not_offer_dead_numeric_fields() {
    for (excluded, bound) in [(true, true), (false, false)] {
        let f = Fixture::new();
        let mut doc = f.document();
        with_labor(&f, &mut doc, excluded, bound);
        assert!(
            fields(&f.0, &doc.assets[0])
                .unwrap()
                .iter()
                .all(|f| f.group != "labor")
        );
        doc.assets[0].edits.insert("minimumWorkers".into(), 1.0);
        assert!(build::test_overlay(&f.0, &doc).is_err());
    }
}

#[test]
fn cost_only_snapshots_without_labor_proof_remain_readable() {
    let f = Fixture::new();
    let mut doc = f.document();
    with_labor(&f, &mut doc, false, true);
    let pkg = snapshot(&f.0, &doc.assets[0]).unwrap().unwrap();
    let entries: Vec<_> = pkg
        .entries()
        .iter()
        .filter(|e| e.id != labor::profile_id())
        .map(|e| OverlayEntry::new(e.id, pkg.read(e).unwrap()))
        .collect();
    let bytes = write_uncompressed_overlay(&entries).unwrap();
    let hash = digest(&bytes);
    let relative = format!("assets/numeric_tuning/{hash}.package");
    fs::write(f.0.join(&relative), bytes).unwrap();
    doc.assets[0].source = Some(relative);
    doc.assets[0].source_hash = Some(hash);
    write(&f.0, &doc, false).unwrap();
    assert_eq!(
        read(&f.0).unwrap()["assets"][0]["fields"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(build::test_overlay(&f.0, &doc).is_ok());
}

#[test]
fn configured_stock_menu_and_graphics_capture_portable_sources() {
    let game = std::env::var_os("OPENSCP_MAP_SOURCE_DIR")
        .expect("run with scripts/run_lib_tests.py --source-dir");
    let f = Fixture::new();
    crate::mod_flow::map_sources::with_installation(Some(Path::new(&game)), || {
        let view=add(&f.0,&json!({"documentRevision":null,"tgi":"00B1B104:09878A01:1A90129D","name":"Coal plant"})).unwrap();
        let asset = &view["assets"][0];
        assert_eq!(asset["core"], "00B1B104:40E0C000:94C243EB");
        assert!(
            asset["fields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["id"] == "constructionCost")
        );
        let cost = asset["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == "constructionCost")
            .unwrap()["original"]
            .as_f64()
            .unwrap();
        let saved=save(&f.0,&json!({"documentRevision":view["documentRevision"],"assets":[{"id":asset["id"],"name":"Coal plant","edits":{"constructionCost":cost+1.0}}]})).unwrap();
        let pending=add(&f.0,&json!({"documentRevision":saved["documentRevision"],"tgi":"00B1B104:41E1C000:72B5FD9C","name":"Residential appearance"})).unwrap();
        assert_eq!(pending["assets"][1]["core"], "00B1B104:40E0C000:B41FFC03");
        assert!(pending["assets"][1]["reason"].is_null());
        let direct=add(&f.0,&json!({"documentRevision":pending["documentRevision"],"tgi":"00B1B104:40E0C000:94C243EB","name":"Direct Unit"})).unwrap();
        assert_eq!(direct["assets"][2]["core"], "00B1B104:40E0C000:94C243EB");
        let school=add(&f.0,&json!({"documentRevision":direct["documentRevision"],"tgi":"00B1B104:40E0C000:C264A268","name":"Elementary school"})).unwrap();
        let school = &school["assets"][3];
        assert_eq!(school["core"], "00B1B104:40E0C000:C264A268");
        assert!(
            school["fields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|field| field["id"] == "minimumWorkers"),
            "school fields: {}",
            school["fields"]
        );
        let raw = project_schema(&f.0).unwrap().unwrap();
        let (tx, _) = std::sync::mpsc::channel();
        let built = build(&f.0, &raw, tx).unwrap();
        assert_eq!(built.resource_count, 1);
        assert!(
            read(&f.0).unwrap()["assets"][0]["source"]
                .as_str()
                .unwrap()
                .starts_with("assets/numeric_tuning/")
        );
    });
}
