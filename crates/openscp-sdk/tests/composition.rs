#![cfg(all(feature = "package", feature = "properties"))]
use openscp_sdk::{
    ResourceId,
    package::*,
    properties::{Kind, PropertyFile, Value::*},
    resource::*,
};

fn base() -> OverlayEntry {
    let mut bytes = 2u32.to_be_bytes().to_vec();
    for (hash, value) in [(1u32, 100u32), (2, 20)] {
        bytes.extend(hash.to_be_bytes());
        bytes.extend([0, 10, 0x80, 0]);
        bytes.extend(value.to_be_bytes());
    }
    OverlayEntry::new(
        ResourceId {
            type_id: 0x00b1b104,
            group: 1,
            instance: 2,
        },
        bytes,
    )
}

fn patch(owner: &str, order: i32, hash: u32, edit: ScalarEdit) -> ResourceChange {
    ResourceChange {
        owner: owner.into(),
        order,
        edit: Edit::Property { hash, edit },
    }
}

#[test]
fn independent_mods_survive_dbpf_and_removal() {
    let original = base();
    let a = patch("mod.jobs", 0, 1, ScalarEdit::Set(UInt32(500)));
    let b = patch("mod.power", 0, 2, ScalarEdit::Set(UInt32(5)));
    let mut active = vec![a.clone(), b];
    let view = compose_resource(&original, &active).unwrap();
    let bytes = write_uncompressed_overlay(&[view.entry]).unwrap();
    let db = MemoryPackage::parse_with_limits(
        &bytes,
        MemoryParseLimits {
            max_entries: 1,
            max_input_bytes: bytes.len(),
        },
    )
    .unwrap();
    let prop =
        PropertyFile::parse(&db.read(db.entry(original.id).unwrap(), 4096).unwrap()).unwrap();
    assert_eq!(prop.get(1).unwrap().kind, Kind::Scalar(UInt32(500)));
    assert_eq!(prop.get(2).unwrap().kind, Kind::Scalar(UInt32(5)));
    assert_eq!(view.sources[&Some(1)], ["mod.jobs"]);
    active.pop();
    assert_eq!(
        compose_resource(&original, &active).unwrap(),
        compose_resource(&base(), &[a]).unwrap()
    );
    assert_eq!(compose_resource(&original, &[]).unwrap().entry, base());
}

#[test]
fn numeric_order_is_reproducible() {
    let mut ops = [
        patch("mod.multiply", 2, 1, ScalarEdit::Multiply(UInt32(3))),
        patch("mod.add", 1, 1, ScalarEdit::Add(UInt32(2))),
    ];
    let view = compose_resource(&base(), &ops).unwrap();
    ops.reverse();
    assert_eq!(compose_resource(&base(), &ops).unwrap(), view);
    assert_eq!(view.sources[&Some(1)], ["mod.add", "mod.multiply"]);
    assert_eq!(
        PropertyFile::parse(&view.entry.data)
            .unwrap()
            .get(1)
            .unwrap()
            .kind,
        Kind::Scalar(UInt32(306))
    );
}

#[test]
fn conflicting_writes_name_both_owners() {
    let mut ops = [
        patch("a", 0, 1, ScalarEdit::Set(UInt32(2))),
        patch("b", 0, 1, ScalarEdit::Set(UInt32(3))),
    ];
    assert!(
        matches!(compose_resource(&base(),&ops),Err(CompositionError::Conflict{first,second,property:Some(1),..}) if first=="a" && second=="b")
    );
    let mut row = base();
    row.id.type_id = 0x0469a3f7;
    assert!(compose_resource(&row, &ops[..1]).is_err());
    for op in &mut ops {
        op.edit = Edit::Replace(vec![1]);
    }
    for ty in [0x0469a3f7, 0x2f4e681b] {
        row.id.type_id = ty;
        assert!(matches!(
            compose_resource(&row, &ops),
            Err(CompositionError::Conflict { property: None, .. })
        ));
        assert_eq!(compose_resource(&row, &ops[..1]).unwrap().entry.data, [1]);
    }
}

#[test]
fn invalid_edits_are_atomic() {
    let mut row = base();
    for (hash, edit) in [
        (3, ScalarEdit::Set(UInt32(1))),
        (1, ScalarEdit::Add(UInt32(u32::MAX))),
        (1, ScalarEdit::Set(Int32(3))),
    ] {
        assert!(matches!(
            compose_resource(&row, &[patch("a", 0, hash, edit)]),
            Err(CompositionError::InvalidEdit { .. })
        ));
    }
    assert_eq!(row, base());
    row.data.push(0);
    assert!(matches!(
        compose_resource(&row, &[patch("a", 0, 1, ScalarEdit::Add(UInt32(1)))]),
        Err(CompositionError::NonCanonical(_))
    ));
}
