use super::tests::Fixture;
use super::*;
use sc_properties::{Key, Kind, PropType, Property, PropertyEncoding};
use std::collections::{HashMap, HashSet};
fn id(group: u32, instance: u32) -> ResourceId {
    ResourceId {
        type_id: TYPE,
        group,
        instance,
    }
}
fn k(id: ResourceId) -> PropValue {
    PropValue::Key(Key {
        type_id: 0,
        group: id.group,
        instance: id.instance,
    })
}
fn prop(hash: u32, kind: Kind, prop_type: PropType) -> Property {
    Property {
        hash,
        prop_type,
        encoding: PropertyEncoding {
            array_item_size: matches!(&kind, Kind::Array(_)).then_some(12),
            ..Default::default()
        },
        kind,
    }
}
fn file(values: Vec<Property>) -> PropertyFile {
    PropertyFile {
        claimed_count: values.len() as u32,
        values,
    }
}
fn fixture() -> (ResourceId, ResourceId, HashMap<ResourceId, PropertyFile>) {
    let input = id(0x41E1C000, 10);
    let parent = id(0x40E1C000, 20);
    let a = id(0x41A3A15B, 30);
    let b = id(0x40A3A115, 30);
    let unit = id(0x40E0C000, 40);
    let lot = |owner, leaf| {
        file(vec![
            prop(0x00B2CCCB, Kind::Scalar(k(parent)), PropType::Key),
            prop(
                0x0CA5CF4A,
                Kind::Array(vec![k(leaf), k(owner)]),
                PropType::Key,
            ),
            prop(
                0x0CA5CF4B,
                Kind::Array(vec![k(id(0, 1)), k(id(0, 2))]),
                PropType::Key,
            ),
            prop(
                0x0BBBCDED,
                Kind::Scalar(PropValue::Float(32.0)),
                PropType::Float,
            ),
            prop(
                0x0BBBCE2A,
                Kind::Scalar(PropValue::Float(48.0)),
                PropType::Float,
            ),
        ])
    };
    let files = HashMap::from([
        (input, file(vec![])),
        (parent, file(vec![])),
        (a, lot(a, input)),
        (b, lot(b, id(0x41E1C000, 11))),
        (
            unit,
            file(vec![
                prop(0x092F9CB4, Kind::Scalar(k(id(0, 50))), PropType::Key),
                prop(0x08E17ED7, Kind::Scalar(k(b)), PropType::Key),
            ]),
        ),
    ]);
    (input, unit, files)
}
fn resolve(
    input: ResourceId,
    files: &HashMap<ResourceId, PropertyFile>,
) -> Result<Option<(ResourceId, Vec<ResourceId>)>, String> {
    let ids = files.keys().copied().collect::<Vec<_>>();
    let sim = ids
        .iter()
        .filter(|i| i.group == 0x40E0C000)
        .copied()
        .collect::<HashSet<_>>();
    graphics_identity::resolve(input, &ids, &sim, |id| {
        files
            .get(&id)
            .ok_or_else(|| "missing".to_string())?
            .encode_canonical()
            .map_err(error)
    })
}
#[test]
fn numeric_graphics_reverse_requires_unique_owner_and_matching_variant_signature() {
    let (input, unit, mut files) = fixture();
    let (found, proof) = resolve(input, &files).unwrap().unwrap();
    assert_eq!(found, unit);
    assert!(proof.contains(&input));
    files.insert(id(0x40E0C000, 41), files[&unit].clone());
    assert!(resolve(input, &files).unwrap_err().contains("ambiguous"));
    files.remove(&id(0x40E0C000, 41));
    files
        .get_mut(&id(0x40A3A115, 30))
        .unwrap()
        .values
        .iter_mut()
        .find(|p| p.hash == 0x0BBBCDED)
        .unwrap()
        .kind = Kind::Scalar(PropValue::Float(64.0));
    assert!(resolve(input, &files).unwrap().is_none());
    let (_, _, mut files) = fixture();
    files
        .get_mut(&unit)
        .unwrap()
        .values
        .retain(|p| p.hash != 0x092F9CB4);
    assert!(resolve(input, &files).unwrap().is_none());
    let (_, _, mut files) = fixture();
    files
        .get_mut(&id(0x41A3A15B, 30))
        .unwrap()
        .values
        .retain(|p| p.hash != 0x0CA5CF4B);
    assert!(resolve(input, &files).unwrap().is_none());
}
#[test]
fn numeric_park_capacity_is_not_students_and_old_hints_are_recomputed() {
    let f = Fixture::new();
    let mut doc = f.document();
    doc.assets[0].kind_hint = Some("education".into());
    let pending = serde_json::to_value(
        pending::describe(&f.0, &doc.assets[0], &fields(&f.0, &doc.assets[0]).unwrap()).unwrap(),
    )
    .unwrap();
    assert!(
        !pending
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "studentCapacity")
    );
    let mut chain = vec![(
        id(0x40E0C000, 1),
        file(vec![prop(
            0x0AD7FAC9,
            Kind::Scalar(PropValue::Int32(8)),
            PropType::Int32,
        )]),
    )];
    assert_ne!(pending::kind(&chain).as_deref(), Some("education"));
    chain[0].1.values.push(prop(
        0x0AFE27B1,
        Kind::Scalar(k(id(0, 0x95A9D6FD))),
        PropType::Key,
    ));
    assert_eq!(pending::kind(&chain).as_deref(), Some("education"));
    chain.insert(
        0,
        (
            id(0x40E0C000, 2),
            file(vec![prop(
                0x0AFE27B1,
                Kind::Scalar(k(id(0, 0x899BEA70))),
                PropType::Key,
            )]),
        ),
    );
    assert_ne!(pending::kind(&chain).as_deref(), Some("education"));
}
#[test]
fn numeric_alias_identity_proofs_merge_only_when_shared_payloads_match() {
    let f = Fixture::new();
    let mut doc = f.document();
    let mut alias = doc.assets[0].clone();
    alias.id = "alias".into();
    let package = snapshot(&f.0, &alias).unwrap().unwrap();
    let mut entries = package
        .entries()
        .iter()
        .map(|e| dbpf::OverlayEntry::new(e.id, package.read(e).unwrap()))
        .collect::<Vec<_>>();
    entries.push(dbpf::OverlayEntry::new(
        id(0x41E1C000, 99),
        file(vec![]).encode_canonical().unwrap(),
    ));
    let bytes = dbpf::write_uncompressed_overlay(&entries).unwrap();
    let hash = digest(&bytes);
    let path = format!("assets/numeric_tuning/{hash}.package");
    fs::write(f.0.join(&path), bytes).unwrap();
    alias.source = Some(path);
    alias.source_hash = Some(hash);
    doc.assets.push(alias);
    assert!(build::test_overlay(&f.0, &doc).is_ok());
    doc.assets[1].edits.insert("constructionCost".into(), 150.0);
    assert!(
        build::test_overlay(&f.0, &doc)
            .unwrap_err()
            .contains("conflict")
    );
}
#[test]
fn numeric_real_graphics_samples_resolve_and_preserve_rendering_on_writeback() {
    let game = std::env::var_os("OPENSCP_MAP_SOURCE_DIR").expect("fixed lib test runner");
    let f = Fixture::new();
    crate::mod_flow::map_sources::with_installation(Some(Path::new(&game)), || {
        for (input, owner) in [
            ("41E1C000:624AFAC7", "38EB937F"),
            ("41E1C000:2E03E55A", "BB3479F1"),
            ("41E1C000:56C56211", "976FB55A"),
            ("42E1C000:2D927C05", "888EB47E"),
            ("42E1C000:93BF5864", "3857FA8A"),
            ("42E1C000:526C6FAF", "AECF457D"),
            ("43E1C000:88218292", "E9276E86"),
            ("43E1C000:20A179DA", "01B1C9B6"),
            ("41E1C000:72B5FD9C", "B41FFC03"),
        ] {
            let asset = source::capture(
                &f.0,
                source::tgi(&format!("00B1B104:{input}")).unwrap(),
                owner.into(),
                input,
            )
            .unwrap();
            assert_eq!(
                asset.core.as_deref(),
                Some(format!("00B1B104:40E0C000:{owner}").as_str())
            );
            assert!(asset.reason.is_none());
            let package = snapshot(&f.0, &asset).unwrap().unwrap();
            assert!(
                package
                    .entries()
                    .iter()
                    .any(|e| e.id == source::tgi(&asset.input).unwrap())
            );
            let mut asset = asset;
            let fields = fields(&f.0, &asset).unwrap();
            if input.starts_with("42") || input.starts_with("43") {
                assert!(
                    fields.iter().any(|f| f.id == "jobsW1"),
                    "{input} must expose verified RCI jobs"
                );
            }
            if let Some(field) = fields.iter().find(|f| f.id == "jobsW1") {
                let value = field.original + 1.0;
                asset.edits.insert(field.id.clone(), value);
                if value != field.original {
                    let bytes = build::test_overlay(
                        &f.0,
                        &Document {
                            format: FORMAT.into(),
                            version: 1,
                            assets: vec![asset.clone()],
                        },
                    )
                    .unwrap();
                    let path = f.0.join("rci-check.package");
                    fs::write(&path, bytes).unwrap();
                    let output = Package::open(path).unwrap();
                    assert_eq!(output.entries().len(), 1);
                    let entry = &output.entries()[0];
                    assert_eq!(entry.id, source::tgi(asset.core.as_ref().unwrap()).unwrap());
                    let before = PropertyFile::parse(
                        &package
                            .read(package.entries().iter().find(|e| e.id == entry.id).unwrap())
                            .unwrap(),
                    )
                    .unwrap();
                    let after = PropertyFile::parse(&output.read(entry).unwrap()).unwrap();
                    assert_eq!(numeric(&after, field.hash), Some(value));
                    for prop in &before.values {
                        if prop.hash != field.hash && prop.hash != 0x0A7917C3 {
                            assert_eq!(after.get(prop.hash), Some(prop));
                        }
                    }
                }
            }
        }
        // A common park capacity must not be presented as students, while the school remains educational.
        for (unit, education) in [("03C62B7B", false), ("C264A268", true)] {
            let asset = source::capture(
                &f.0,
                source::tgi(&format!("00B1B104:40E0C000:{unit}")).unwrap(),
                unit.into(),
                unit,
            )
            .unwrap();
            assert_eq!(asset.kind_hint.as_deref() == Some("education"), education);
        }
    });
}
