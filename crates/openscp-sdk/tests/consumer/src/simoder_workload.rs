//! Reproduces Simoder's format call patterns with synthetic original data.
use openscp_sdk::{
    Error, ResourceId, package,
    properties::{self, Kind, PropertyFile, Value},
};

#[test]
fn scalar_patch_locale_overlay_and_memory_preflight() {
    // Same scalar operation exercised by simoder-formats/tests/formats_tests.rs.
    let mut bytes = Vec::from(2u32.to_be_bytes());
    for (hash, ty, value) in [
        (0x09ae19d7u32, 13u16, 300f32.to_bits()),
        (0xdeadbeef, 10, 0x12345678),
    ] {
        bytes.extend(hash.to_be_bytes());
        bytes.extend(ty.to_be_bytes());
        bytes.extend(0u16.to_be_bytes());
        bytes.extend(value.to_be_bytes());
    }
    let mut prop = PropertyFile::parse(&bytes).unwrap();
    prop.values
        .iter_mut()
        .find(|p| p.hash == 0x09ae19d7)
        .unwrap()
        .kind = Kind::Scalar(Value::Float(345.0));
    let encoded = prop.encode_canonical().unwrap();
    let locale = properties::locale::serialize_locale_items(&[properties::locale::LocaleItem {
        key: "0x00000001".into(),
        id: Some(1),
        text: "测试 / Test".into(),
    }])
    .unwrap();
    let target = ResourceId {
        type_id: 0x00b1b104,
        group: 0x61efc000,
        instance: 0x719436bd,
    };
    let locale_id = ResourceId {
        type_id: properties::LOCALE_RESOURCE_TYPE,
        group: 0,
        instance: 42,
    };
    let overlay = package::write_uncompressed_overlay(&[
        package::OverlayEntry::new(target, encoded),
        package::OverlayEntry::new(locale_id, locale),
    ])
    .unwrap();
    let package = package::MemoryPackage::parse_with_limits(
        &overlay,
        package::MemoryParseLimits {
            max_input_bytes: overlay.len(),
            max_entries: 2,
        },
    )
    .unwrap();
    assert_eq!(
        openscp_sdk::resource::checked_id(target.type_id, target.group, u64::from(target.instance))
            .unwrap(),
        target
    );
    // The host, not the format writer, owns package-info admission policy.
    assert_eq!(
        package
            .entries()
            .iter()
            .filter(|e| e.id.type_id == 0x00b1b104 && e.id.group == 0x40404000)
            .count(),
        0
    );
    let entry = package.entry(target).unwrap();
    let decoded = PropertyFile::parse(&package.read(entry, 4096).unwrap()).unwrap();
    assert_eq!(
        decoded.get(0x09ae19d7).unwrap().kind,
        Kind::Scalar(Value::Float(345.0))
    );
    assert_eq!(
        decoded.get(0xdeadbeef).unwrap().kind,
        Kind::Scalar(Value::UInt32(0x12345678))
    );
    let locale = package
        .read(package.entry(locale_id).unwrap(), 4096)
        .unwrap();
    assert_eq!(
        properties::locale::parse_string_table(&locale).unwrap()[&1],
        "测试 / Test"
    );
    let error: Error = package.read(entry, 1).unwrap_err().into();
    assert_eq!(error.code(), "openscp.package.memory");
    let error: Error = package::erz_parse_summary(b"broken").unwrap_err().into();
    assert_eq!(error.code(), "openscp.erz");
}

#[cfg(feature = "extensions")]
#[test]
fn ordered_package_publication_uses_the_same_loader_for_disk_and_overlay() {
    use openscp_sdk::{
        launch::*,
        resource::{LoadError, PackageSource, ResourceQueue},
    };
    use std::time::{Duration, Instant};
    let id = LOAD_BURST;
    let intent = LaunchIntent::new(
        std::env::current_exe().unwrap(),
        std::env::current_dir().unwrap(),
        vec![],
    )
    .unwrap();
    let mut evidence = RuntimeEvidence {
        build: Some("consumer".into()),
        execution_os: Some(std::env::consts::OS.into()),
        graphics: Some("offline".into()),
        interfaces: [("load".into(), 1)].into(),
        ..Default::default()
    };
    evidence.set_adapter_revision(id, "r1");
    let facts = intent.inspect(evidence);
    let offer = CapabilityOffer {
        id: id.into(),
        authorized: true,
        verified_for: Some(facts.clone()),
        interfaces: [("load".into(), 1..=1)].into(),
        ..Default::default()
    };
    let mut rt = CooperativeRuntime::<(), ()>::bind(
        r#"{"session":"consumer","capabilities":["city.load.burst"]}"#,
        &facts,
        &[offer],
        Instant::now() + Duration::from_secs(30),
    )
    .unwrap();
    assert!(rt.active(id));
    let entries: Vec<_> = (0..40)
        .map(|instance| {
            package::OverlayEntry::new(
                ResourceId {
                    type_id: 1,
                    group: 2,
                    instance,
                },
                instance.to_be_bytes().to_vec(),
            )
        })
        .collect();
    let bytes = package::write_uncompressed_overlay(&entries).unwrap();
    let overlay = package::MemoryPackage::parse(&bytes).unwrap();
    let path = std::path::PathBuf::from(std::env::var_os("TMP").unwrap())
        .join(format!("queue-{}.package", std::process::id()));
    let mut file = std::fs::File::create_new(&path).unwrap();
    std::io::Write::write_all(&mut file, &bytes).unwrap();
    drop(file);
    let disk = package::Package::open(&path).unwrap();
    for source in [&overlay as &dyn PackageSource, &disk] {
        let mut seen = vec![];
        let mut q = ResourceQueue::new(
            source,
            6,
            12,
            |i, entry: &package::IndexEntry, data: &[u8]| {
                assert_eq!(data, entry.id.instance.to_be_bytes());
                seen.push(i);
                Ok::<_, std::io::Error>(())
            },
        );
        rt.update_load(&mut q, Duration::from_millis(2)).unwrap();
        assert_eq!(q.published(), 40);
        assert!(!q.state().pending);
        drop(q);
        assert_eq!(seen, (0..40).collect::<Vec<usize>>());
    }
    drop(disk);
    std::fs::remove_file(path).unwrap();
    let mut q = ResourceQueue::new(&overlay, 6, 3, |_, _: &package::IndexEntry, _: &[u8]| {
        Ok::<_, std::io::Error>(())
    });
    assert!(matches!(
        q.pump(Duration::from_secs(1)),
        Err(LoadError::Limit { index: 0, .. })
    ));
    let mut q = ResourceQueue::new(
        &overlay,
        6,
        1024,
        |i, _: &package::IndexEntry, _: &[u8]| if i == 2 { Err("stop") } else { Ok(()) },
    );
    assert!(matches!(
        rt.update_load(&mut q, Duration::from_secs(1)),
        Err(LoadError::Publish { index: 2, .. })
    ));
    assert_eq!(q.published(), 2);
    assert!(matches!(q.drain(), Err(LoadError::Stopped)));
}

#[cfg(feature = "extensions")]
#[test]
fn refpack_and_stored_duplicates_retain_index_order() {
    use openscp_sdk::{
        launch::LoadQueue,
        resource::{LoadError, ResourceQueue},
    };
    use std::time::Duration;
    let id = ResourceId {
        type_id: 1,
        group: 2,
        instance: 3,
    };
    let mut bytes = package::write_uncompressed_overlay(&[
        package::OverlayEntry::new(id, vec![0x10, 0xfb, 0, 0, 4, 0xe0, 1, 2, 3, 4, 0xfc]),
        package::OverlayEntry::new(ResourceId { instance: 4, ..id }, vec![5, 6, 7, 8]),
    ])
    .unwrap();
    // The writer deliberately rejects duplicate TGIs. Emulate an existing
    // package by changing the second instance and first compression fields.
    let first = 96 + 8;
    let second = first + 28;
    bytes[first + 20..first + 24].copy_from_slice(&4u32.to_le_bytes());
    bytes[first + 24..first + 26].copy_from_slice(&(-1i16).to_le_bytes());
    bytes[second + 8..second + 12].copy_from_slice(&id.instance.to_le_bytes());
    let mut seen = Vec::new();
    let offset = {
        let source = package::MemoryPackage::parse(&bytes).unwrap();
        let mut q = ResourceQueue::new(
            &source,
            2,
            4,
            |_, entry: &package::IndexEntry, data: &[u8]| {
                assert_eq!(entry.id, id);
                seen.extend_from_slice(data);
                Ok::<_, std::io::Error>(())
            },
        );
        q.update(Duration::from_secs(1)).unwrap();
        assert_eq!(q.published(), 1);
        q.update(Duration::from_secs(1)).unwrap();
        assert_eq!(q.published(), 2);
        source.entries()[0].offset as usize
    };
    assert_eq!(seen, [1, 2, 3, 4, 5, 6, 7, 8]);
    bytes[offset] = 0;
    let source = package::MemoryPackage::parse(&bytes).unwrap();
    let mut q = ResourceQueue::new(&source, 2, 8, |_, _: &package::IndexEntry, _: &[u8]| {
        Ok::<_, std::io::Error>(())
    });
    assert!(matches!(
        q.update(Duration::from_secs(1)),
        Err(LoadError::Decode { index: 0, .. })
    ));
    assert_eq!(q.published(), 0);
}
