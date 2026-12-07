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
fn field(hash: u32, target: ResourceId) -> Property {
    Property {
        hash,
        prop_type: PropType::Key,
        kind: Kind::Scalar(PropValue::Key(Key {
            type_id: 0,
            group: target.group,
            instance: target.instance,
        })),
        encoding: PropertyEncoding::default(),
    }
}
fn file(values: Vec<Property>) -> PropertyFile {
    PropertyFile {
        claimed_count: values.len() as u32,
        values,
    }
}
#[test]
fn numeric_municipal_graphics_require_exact_reference_and_unique_menu_anchor() {
    let input = id(0x40E1C000, 1);
    let unit = id(0x40E0C000, 2);
    let menu = id(0x09878A01, 3);
    let mut files = HashMap::from([
        (input, file(vec![])),
        (unit, file(vec![field(0x08E17ED7, input)])),
        (menu, file(vec![field(0x0975695F, unit)])),
    ]);
    let resolve = |files: &HashMap<ResourceId, PropertyFile>| {
        let ids = files.keys().copied().collect::<Vec<_>>();
        let simulation = ids
            .iter()
            .filter(|i| i.group == 0x40E0C000)
            .copied()
            .collect::<HashSet<_>>();
        graphics_identity::resolve(input, &ids, &simulation, |id| {
            files
                .get(&id)
                .ok_or_else(|| "missing".to_string())?
                .encode_canonical()
                .map_err(error)
        })
    };
    assert_eq!(resolve(&files).unwrap().unwrap().0, unit);
    let unrelated = id(0x40E0C000, 90);
    files.insert(unrelated, file(vec![field(0x00B2CCCB, id(0x48E0C000, 91))]));
    files.insert(id(0x09878A01, 92), file(vec![field(0x0975695F, unrelated)]));
    assert_eq!(resolve(&files).unwrap().unwrap().0, unit);
    files.remove(&menu);
    assert!(resolve(&files).unwrap().is_none());
    files.insert(menu, file(vec![field(0x0975695F, unit)]));
    let second = id(0x40E0C000, 4);
    files.insert(second, files[&unit].clone());
    files.insert(id(0x09878A01, 5), file(vec![field(0x0975695F, second)]));
    assert!(resolve(&files).unwrap_err().contains("ambiguous"));
    files.remove(&second);
    files.get_mut(&unit).unwrap().values[0] = field(0x08E17ED7, id(0x41E1C000, 1));
    assert!(resolve(&files).unwrap().is_none());
}
#[test]
fn numeric_high_school_appearance_refreshes_and_exposes_real_editable_fields() {
    let game = std::env::var_os("OPENSCP_MAP_SOURCE_DIR").expect("fixed lib test runner");
    let f = Fixture::new();
    crate::mod_flow::map_sources::with_installation(Some(Path::new(&game)), || {
        let input = "00B1B104:40E1C000:64F750E2".to_string();
        let asset_id = digest(input.as_bytes())[..16].to_string();
        let old = Asset {
            id: asset_id.clone(),
            input,
            name: "High school".into(),
            core: None,
            source: None,
            source_hash: None,
            reason: Some("mappingPending".into()),
            kind_hint: None,
            edits: BTreeMap::new(),
        };
        write(
            &f.0,
            &Document {
                format: FORMAT.into(),
                version: 1,
                assets: vec![old],
            },
            false,
        )
        .unwrap();
        let prior = read(&f.0).unwrap();
        let updated = refresh(
            &f.0,
            &json!({"documentRevision":prior["documentRevision"],"id":asset_id}),
        )
        .unwrap();
        let asset = &updated["assets"][0];
        assert_eq!(asset["core"], "00B1B104:40E0C000:64F750E2");
        assert!(asset["reason"].is_null());
        let fields = asset["fields"].as_array().unwrap();
        for name in [
            "constructionCost",
            "maintenanceCost",
            "jobsW1",
            "jobsW2",
            "jobsW3",
            "minimumWorkers",
            "powerAmount",
            "powerInterval",
            "waterAmount",
            "waterInterval",
        ] {
            assert!(fields.iter().any(|f| f["id"] == name), "missing {name}");
        }
        assert_eq!(fields.len(), 10);
        assert!(
            asset["pendingFields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["id"] == "studentCapacity")
        );
        let value = fields
            .iter()
            .find(|f| f["id"] == "constructionCost")
            .unwrap()["original"]
            .as_f64()
            .unwrap()
            + 1.0;
        save(&f.0,&json!({"documentRevision":updated["documentRevision"],"assets":[{"id":asset_id,"name":"High school","edits":{"constructionCost":value}}]})).unwrap();
        let (doc, _) = load(&f.0).unwrap();
        let bytes = build::test_overlay(&f.0, &doc).unwrap();
        let path = f.0.join("school-check.package");
        fs::write(&path, bytes).unwrap();
        let package = Package::open(path).unwrap();
        assert_eq!(package.entries().len(), 1);
        let entry = &package.entries()[0];
        assert_eq!(entry.id, id(0x40E0C000, 0x64F750E2));
        let after = PropertyFile::parse(&package.read(entry).unwrap()).unwrap();
        assert_eq!(numeric(&after, 0x0A8A41DA), Some(value));
        let source = snapshot(&f.0, &doc.assets[0]).unwrap().unwrap();
        let before = PropertyFile::parse(
            &source
                .read(source.entries().iter().find(|e| e.id == entry.id).unwrap())
                .unwrap(),
        )
        .unwrap();
        for p in before.values {
            if p.hash != 0x0A8A41DA {
                assert_eq!(after.get(p.hash), Some(&p));
            }
        }
    });
}
