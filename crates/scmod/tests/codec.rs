use scmod::{manifest::*, *};
use std::{
    cell::Cell,
    collections::BTreeMap,
    io::{Cursor, Read, Write},
};
use zip::{ZipWriter, write::SimpleFileOptions};

#[path = "support/update_cases.rs"]
mod update_cases;

struct Sources(BTreeMap<String, Vec<u8>>);
impl ArtifactSource for Sources {
    fn open(&mut self, path: &str) -> Result<Box<dyn Read + '_>> {
        Ok(Box::new(Cursor::new(
            self.0.get(path).expect("fixture path").as_slice(),
        )))
    }
}

fn fixture() -> (Manifest, Sources) {
    let mut sources = Sources(BTreeMap::new());
    let mut files = Vec::new();
    for bytes in [
        b"synthetic building package bytes".as_slice(),
        b"synthetic second package bytes".as_slice(),
    ] {
        let digest = Sha256Digest::of(bytes);
        let path = format!("payload/packages/{}", digest.package_name());
        files.push(serde_json::json!({"path":path,"sha256":digest,"size":bytes.len(),"kind":"dbpf-package",
            "role":"building-main","target":"game-data","install_policy":"resource-deploy","naming_policy":"content-addressed"}));
        sources.0.insert(path, bytes.to_vec());
    }
    sources
        .0
        .insert("assets/icon.png".into(), b"synthetic image".to_vec());
    files.push(serde_json::json!({"path":"assets/icon.png","sha256":Sha256Digest::of(b"synthetic image"),"size":15,
        "kind":"image","role":"icon","target":"none"}));
    let manifest = serde_json::from_value(serde_json::json!({
        "format":"openscp.distribution","format_version":1,"id":"org.example.building","version":"1.2.3",
        "name":{"en-US":"Example","zh-CN":"示例"},"content_kinds":["building"],
        "runtime":{"game":{"id":"simcity-2013","platforms":["windows-x86"],"build_ids":["fixture-build"],"required_products":["base"]}},
        "files":files
    })).unwrap();
    (manifest, sources)
}

#[test]
fn optional_presentation_roundtrips_and_keeps_gallery_order() {
    let (mut manifest, mut sources) = fixture();
    let old = manifest.canonical_bytes(&Limits::default()).unwrap();
    let old_json: serde_json::Value = serde_json::from_slice(&old).unwrap();
    for field in ["description", "avatar", "gallery"] {
        assert!(old_json.get(field).is_none());
    }
    manifest.description = BTreeMap::from([
        ("en-US".into(), "Detailed mod information".into()),
        ("zh-CN".into(), "模组详细介绍".into()),
    ]);
    manifest.avatar = Some("assets/icon.png".into());
    let second = b"synthetic screenshot";
    sources.0.insert("assets/scene.png".into(), second.to_vec());
    manifest.files.push(FileEntry {
        path: "assets/scene.png".into(),
        sha256: Sha256Digest::of(second),
        size: second.len() as u64,
        kind: FileKind::Image,
        role: "gallery".into(),
        target: Target::None,
        install_policy: None,
        naming_policy: None,
        family_id: None,
    });
    manifest.gallery = vec![
        GalleryImage {
            path: "assets/scene.png".into(),
            caption: BTreeMap::from([("en-US".into(), "Daytime".into())]),
        },
        GalleryImage {
            path: "assets/icon.png".into(),
            caption: BTreeMap::new(),
        },
    ];
    let bytes = encode(&manifest, &mut sources);
    let preview = read_manifest(Cursor::new(&bytes), &Limits::default()).unwrap();
    assert_eq!(preview.manifest.avatar.as_deref(), Some("assets/icon.png"));
    assert_eq!(preview.manifest.description["zh-CN"], "模组详细介绍");
    assert_eq!(preview.manifest.gallery[0].path, "assets/scene.png");
    let mut verified = verify(
        Cursor::new(&bytes),
        &Limits::default(),
        &OperationContext::default(),
    )
    .unwrap();
    assert_eq!(verified.manifest().gallery[0].caption["en-US"], "Daytime");
    let mut copied = Vec::new();
    verified
        .copy_file(
            &verified.manifest().gallery[0].path.clone(),
            &mut copied,
            &OperationContext::default(),
        )
        .unwrap();
    assert_eq!(copied, second);
    assert_eq!(bytes, encode(&manifest, &mut sources));
    // Gallery is an ordered presentation list, not a canonicalized file set.
    manifest.gallery.reverse();
    assert_ne!(bytes, encode(&manifest, &mut sources));
    sources
        .0
        .insert("assets/icon.png".into(), b"altered".to_vec());
    assert!(
        write(
            Cursor::new(Vec::new()),
            &manifest,
            &mut sources,
            &Limits::default(),
            &OperationContext::default()
        )
        .is_err()
    );
}

#[test]
fn presentation_rejects_unsafe_missing_wrong_kind_and_duplicate_images() {
    let (manifest, _) = fixture();
    for path in [
        "../avatar.png",
        "https://example.org/image.png",
        "assets/missing.png",
        &manifest.files[0].path,
    ] {
        let mut bad = manifest.clone();
        bad.avatar = Some(path.into());
        assert!(bad.validate(&Limits::default()).is_err(), "path {path}");
        bad.avatar = None;
        bad.gallery = vec![GalleryImage {
            path: path.into(),
            caption: BTreeMap::new(),
        }];
        assert!(bad.validate(&Limits::default()).is_err(), "gallery {path}");
    }
    let entry = GalleryImage {
        path: "assets/icon.png".into(),
        caption: BTreeMap::new(),
    };
    let mut bad = manifest.clone();
    bad.gallery = vec![entry.clone(), entry];
    assert!(bad.validate(&Limits::default()).is_err());
    for map in [
        BTreeMap::from([("".into(), "text".into())]),
        BTreeMap::from([("en-US".into(), " ".into())]),
    ] {
        let mut bad = manifest.clone();
        bad.description = map.clone();
        assert!(bad.validate(&Limits::default()).is_err());
        bad.description.clear();
        bad.gallery = vec![GalleryImage {
            path: "assets/icon.png".into(),
            caption: map,
        }];
        assert!(bad.validate(&Limits::default()).is_err());
    }
    let mut value = serde_json::to_value(&manifest).unwrap();
    value["gallery"] = serde_json::json!([{"path":"assets/icon.png","unexpected":true}]);
    assert!(
        Manifest::from_slice(&serde_json::to_vec(&value).unwrap(), &Limits::default()).is_err()
    );
}

fn encode(manifest: &Manifest, sources: &mut Sources) -> Vec<u8> {
    write(
        Cursor::new(Vec::new()),
        manifest,
        sources,
        &Limits::default(),
        &OperationContext::default(),
    )
    .unwrap()
    .0
    .into_inner()
}

fn raw_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        writer
            .start_file(
                *name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn code<T>(result: Result<T>) -> &'static str {
    match result {
        Err(e) => e.code,
        Ok(_) => panic!("expected rejection"),
    }
}

#[test]
fn multi_package_roundtrip_preserves_every_payload_and_hash() {
    let (manifest, mut sources) = fixture();
    let bytes = encode(&manifest, &mut sources);
    let mut verified = verify(
        Cursor::new(&bytes),
        &Limits::default(),
        &OperationContext::default(),
    )
    .unwrap();
    assert_eq!(verified.report().archive_sha256, Sha256Digest::of(&bytes));
    assert_eq!(verified.report().writer_profile, None);
    assert_eq!(verified.report().file_count, 4);
    for file in &manifest.files {
        let mut copied = Vec::new();
        verified
            .copy_file(&file.path, &mut copied, &OperationContext::default())
            .unwrap();
        assert_eq!(copied, sources.0[&file.path]);
    }
    assert_eq!(
        code(verified.copy_file(
            "package.json",
            &mut Vec::new(),
            &OperationContext::default()
        )),
        "undeclared_file"
    );
}

#[test]
fn deterministic_writer_and_report() {
    let (mut manifest, mut sources) = fixture();
    let (a, report) = write(
        Cursor::new(Vec::new()),
        &manifest,
        &mut sources,
        &Limits::default(),
        &OperationContext::default(),
    )
    .unwrap();
    manifest.files.reverse();
    let b = encode(&manifest, &mut sources);
    assert_eq!(a.into_inner(), b);
    assert_eq!(report.writer_profile, Some(WRITER_PROFILE));
    assert_eq!(report.archive_bytes, b.len() as u64);
    let zip = zip::ZipArchive::new(Cursor::new(&b)).unwrap();
    for i in 0..zip.len() {
        let entry = zip.by_index_data(i).unwrap();
        assert_eq!(entry.last_modified().unwrap(), zip::DateTime::default());
        assert_eq!(entry.unix_mode().unwrap() & 0o777, 0o644);
    }
}

#[test]
fn hash_naming_uses_known_sha256_vector() {
    let digest = Sha256Digest::of(b"abc");
    assert_eq!(
        digest.as_str(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(digest.package_name(), format!("OpenSCP_{digest}.package"));
    assert_eq!(digest.archive_name(), format!("OpenSCP_{digest}.scmod"));
    assert!(Sha256Digest::try_from("A".repeat(64)).is_err());
}

#[test]
fn rejects_changed_short_and_long_artifact_sources() {
    for replacement in [b"x".to_vec(), vec![1; 32], vec![1; 100]] {
        let (manifest, mut sources) = fixture();
        let first = manifest.files[0].path.clone();
        sources.0.insert(first, replacement);
        assert!(
            write(
                Cursor::new(Vec::new()),
                &manifest,
                &mut sources,
                &Limits::default(),
                &OperationContext::default()
            )
            .is_err()
        );
    }
    let (manifest, mut sources) = fixture();
    let first = manifest.files[0].path.clone();
    sources.0.get_mut(&first).unwrap()[0] ^= 1;
    assert_eq!(
        code(write(
            Cursor::new(Vec::new()),
            &manifest,
            &mut sources,
            &Limits::default(),
            &OperationContext::default()
        )),
        "hash_mismatch"
    );
}

#[test]
fn preview_does_not_pretend_to_verify_payload() {
    let (manifest, sources) = fixture();
    let json = manifest.canonical_bytes(&Limits::default()).unwrap();
    let entries: Vec<_> = std::iter::once(("package.json", json.as_slice()))
        .chain(
            sources
                .0
                .keys()
                .map(|name| (name.as_str(), b"wrong bytes".as_slice())),
        )
        .collect();
    let bytes = raw_zip(&entries);
    assert!(read_manifest(Cursor::new(&bytes), &Limits::default()).is_ok());
    assert!(
        verify(
            Cursor::new(&bytes),
            &Limits::default(),
            &OperationContext::default()
        )
        .is_err()
    );
}

#[test]
fn rejects_undeclared_and_missing_payloads() {
    let (manifest, sources) = fixture();
    let json = manifest.canonical_bytes(&Limits::default()).unwrap();
    for extra in [false, true] {
        let mut entries = vec![("package.json", json.as_slice())];
        if extra {
            entries.extend(sources.0.iter().map(|(p, b)| (p.as_str(), b.as_slice())));
            entries.push(("extra.bin", b"extra"));
        }
        assert_eq!(
            code(verify(
                Cursor::new(raw_zip(&entries)),
                &Limits::default(),
                &OperationContext::default()
            )),
            "file_set_mismatch"
        );
    }
}

#[test]
fn rejects_duplicate_json_keys_at_any_depth_and_unknown_schema() {
    let (manifest, _) = fixture();
    let json = String::from_utf8(manifest.canonical_bytes(&Limits::default()).unwrap()).unwrap();
    for changed in [
        format!("{{\"id\":\"other.id\",{}", &json[1..]),
        json.replace("\"game\":{", "\"game\":{\"id\":\"duplicate\","),
        json.replace("\"format_version\":1", "\"format_version\":2"),
        json.replace("\"format_version\":1", "\"format_version\":1,\"unknown\":0"),
    ] {
        assert!(Manifest::from_slice(changed.as_bytes(), &Limits::default()).is_err());
    }
    assert!(
        Manifest::from_slice(format!("\u{feff}{json}").as_bytes(), &Limits::default()).is_err()
    );
}

#[test]
fn rejects_paths_and_unicode_case_collisions() {
    for path in [
        "../file",
        "/file",
        "C:/file",
        "a\\b",
        "a//b",
        "a/./b",
        "a/../b",
        "a/b.",
        "a/b ",
        "a/NUL.txt",
        "COM1",
        "LPT¹.txt",
        "x:y",
        "a\0b",
        "cafe\u{301}",
    ] {
        assert!(validate_path(path).is_err(), "{path:?}");
    }
    validate_path("assets/封面.png").unwrap();
    for names in [["A.txt", "a.txt"], ["a", "a/b"], ["Straße", "STRASSE"]] {
        let bytes = raw_zip(&[(names[0], b"x"), (names[1], b"y")]);
        assert_eq!(
            code(read_manifest(Cursor::new(bytes), &Limits::default())),
            "path_collision"
        );
    }
}

#[test]
fn entry_budgets_are_checked_before_decompression() {
    let (manifest, mut sources) = fixture();
    let bytes = encode(&manifest, &mut sources);
    for limits in [
        Limits {
            max_files: 2,
            ..Limits::default()
        },
        Limits {
            max_archive_bytes: 10,
            ..Limits::default()
        },
        Limits {
            max_total_bytes: 1,
            ..Limits::default()
        },
        Limits {
            max_manifest_bytes: 10,
            ..Limits::default()
        },
        Limits {
            max_zip_metadata_bytes: 5,
            ..Limits::default()
        },
    ] {
        assert!(verify(Cursor::new(&bytes), &limits, &OperationContext::default()).is_err());
    }
}

#[test]
fn compressed_bomb_is_rejected_by_writer_self_readback() {
    let (mut manifest, mut sources) = fixture();
    let bytes = vec![0; 2 << 20];
    let file = &mut manifest.files[0];
    sources.0.remove(&file.path);
    file.sha256 = Sha256Digest::of(&bytes);
    file.size = bytes.len() as u64;
    file.path = format!("payload/packages/{}", file.sha256.package_name());
    sources.0.insert(file.path.clone(), bytes);
    assert_eq!(
        code(write(
            Cursor::new(Vec::new()),
            &manifest,
            &mut sources,
            &Limits::default(),
            &OperationContext::default()
        )),
        "compression_ratio_limit"
    );
}

#[test]
fn cancellation_and_nonempty_target_fail_explicitly() {
    let (manifest, mut sources) = fixture();
    let cancel = || true;
    let context = OperationContext {
        is_cancelled: Some(&cancel),
        progress: None,
    };
    assert_eq!(
        code(write(
            Cursor::new(Vec::new()),
            &manifest,
            &mut sources,
            &Limits::default(),
            &context
        )),
        "cancelled"
    );
    assert_eq!(
        code(write(
            Cursor::new(vec![1]),
            &manifest,
            &mut sources,
            &Limits::default(),
            &OperationContext::default()
        )),
        "nonempty_target"
    );
    let ticks = Cell::new(0);
    let count = |_: Progress<'_>| ticks.set(ticks.get() + 1);
    write(
        Cursor::new(Vec::new()),
        &manifest,
        &mut sources,
        &Limits::default(),
        &OperationContext {
            is_cancelled: None,
            progress: Some(&count),
        },
    )
    .unwrap();
    assert!(ticks.get() > 5);
}

#[test]
fn explicit_version_range_grammar_and_prerelease_rules() {
    let range = VersionRange::parse(">=1.0.0 <2.0.0 || =3.0.0").unwrap();
    for version in ["1.0.0", "1.9.9", "3.0.0+build"] {
        assert!(range.matches(&semver::Version::parse(version).unwrap()));
    }
    for version in ["0.9.0", "2.0.0", "1.1.0-alpha"] {
        assert!(!range.matches(&semver::Version::parse(version).unwrap()));
    }
    assert!(
        VersionRange::parse(">=1.1.0-alpha <2.0.0")
            .unwrap()
            .matches(&semver::Version::parse("1.1.0-beta").unwrap())
    );
    for text in [
        "",
        "*",
        "1.0.0",
        "^1.0.0",
        ">=1",
        ">=1.0.0, <2.0.0",
        "[1,2)",
        "=1.0.0+build",
        "=1.0.0 ||",
    ] {
        assert!(VersionRange::parse(text).is_err(), "{text}");
    }
}

#[test]
fn self_dependencies_bad_names_and_unknown_features_fail() {
    let (manifest, _) = fixture();
    let mut bad = manifest.clone();
    bad.required_features.push("future.feature".into());
    assert_eq!(
        code(bad.validate(&Limits::default())),
        "unsupported_feature"
    );
    let mut bad = manifest.clone();
    bad.runtime.requires.push(Dependency {
        id: bad.id.clone(),
        version: "=1.0.0".into(),
    });
    assert!(bad.validate(&Limits::default()).is_err());
    let mut bad = manifest.clone();
    bad.files[0].path = "payload/packages/asset.package".into();
    assert!(bad.validate(&Limits::default()).is_err());
    let mut bad = manifest.clone();
    bad.files.clear();
    assert!(bad.validate(&Limits::default()).is_err());
    let mut bad = manifest;
    bad.runtime.game.build_ids = vec!["*".into()];
    assert!(bad.validate(&Limits::default()).is_err());
}

#[test]
fn corrupt_header_encryption_non_utf8_and_truncation_fail_closed() {
    let (manifest, mut sources) = fixture();
    let original = encode(&manifest, &mut sources);
    let mut changed = original.clone();
    changed[30] ^= 1;
    assert!(
        verify(
            Cursor::new(changed),
            &Limits::default(),
            &OperationContext::default()
        )
        .is_err()
    );
    for operation in 0..3 {
        let mut changed = original.clone();
        let central = changed.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        match operation {
            0 => changed[central + 8] |= 1,
            1 => changed[central + 46] = 0xff,
            _ => changed.truncate(changed.len() - 12),
        }
        assert!(
            verify(
                Cursor::new(changed),
                &Limits::default(),
                &OperationContext::default()
            )
            .is_err()
        );
    }
}

#[test]
fn save_family_members_keep_original_relative_names() {
    let (mut manifest, mut sources) = fixture();
    let path = "payload/saves/city-a/misc/MetaData";
    sources.0.insert(path.into(), b"save metadata".to_vec());
    manifest.files.push(FileEntry {
        path: path.into(),
        sha256: Sha256Digest::of(b"save metadata"),
        size: 13,
        kind: FileKind::SaveMetadata,
        role: "save-metadata".into(),
        target: Target::SaveFamily,
        install_policy: None,
        naming_policy: None,
        family_id: Some("city-a".into()),
    });
    manifest.save_families.push(SaveFamily {
        family_id: "city-a".into(),
        members: vec![path.into()],
        install_policy: SavePolicy::NewSaveImport,
        region_id: None,
        city_id: None,
        baseline_sha256: None,
    });
    let bytes = encode(&manifest, &mut sources);
    verify(
        Cursor::new(bytes),
        &Limits::default(),
        &OperationContext::default(),
    )
    .unwrap();
    manifest.save_families.clear();
    assert!(manifest.validate(&Limits::default()).is_err());
}

#[test]
fn zip64_entry_headers_roundtrip_without_large_fixture() {
    let (manifest, sources) = fixture();
    let json = manifest.canonical_bytes(&Limits::default()).unwrap();
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file(
            "package.json",
            SimpleFileOptions::default().large_file(true),
        )
        .unwrap();
    writer.write_all(&json).unwrap();
    for (name, bytes) in sources.0 {
        writer
            .start_file(name, SimpleFileOptions::default().large_file(true))
            .unwrap();
        writer.write_all(&bytes).unwrap();
    }
    verify(
        writer.finish().unwrap(),
        &Limits::default(),
        &OperationContext::default(),
    )
    .unwrap();
}

#[test]
fn zip64_end_record_roundtrip_and_bad_locator() {
    let (manifest, mut sources) = fixture();
    let mut bytes = encode(&manifest, &mut sources);
    let eocd = bytes.len() - 22;
    let mut end = bytes[eocd..].to_vec();
    let count = u16::from_le_bytes(end[10..12].try_into().unwrap()) as u64;
    let size = u32::from_le_bytes(end[12..16].try_into().unwrap()) as u64;
    let start = u32::from_le_bytes(end[16..20].try_into().unwrap()) as u64;
    let mut zip64 = b"PK\x06\x06".to_vec();
    zip64.extend(44u64.to_le_bytes());
    zip64.extend(45u16.to_le_bytes());
    zip64.extend(45u16.to_le_bytes());
    zip64.extend(0u32.to_le_bytes());
    zip64.extend(0u32.to_le_bytes());
    for value in [count, count, size, start] {
        zip64.extend(value.to_le_bytes());
    }
    zip64.extend(b"PK\x06\x07");
    zip64.extend(0u32.to_le_bytes());
    zip64.extend((eocd as u64).to_le_bytes());
    zip64.extend(1u32.to_le_bytes());
    end[8..12].fill(0xff);
    end[12..20].fill(0xff);
    bytes.truncate(eocd);
    bytes.extend(zip64);
    bytes.extend(end);
    verify(
        Cursor::new(&bytes),
        &Limits::default(),
        &OperationContext::default(),
    )
    .unwrap();
    bytes[eocd + 56 + 16] = 2;
    assert!(
        verify(
            Cursor::new(bytes),
            &Limits::default(),
            &OperationContext::default()
        )
        .is_err()
    );
}

#[test]
fn duplicate_raw_names_and_overlapping_data_are_rejected() {
    let mut bytes = raw_zip(&[("AA", b"first"), ("BB", b"second")]);
    let positions: Vec<_> = bytes
        .windows(2)
        .enumerate()
        .filter_map(|(i, w)| (w == b"BB").then_some(i))
        .collect();
    for pos in positions {
        bytes[pos..pos + 2].copy_from_slice(b"AA");
    }
    assert_eq!(
        code(read_manifest(Cursor::new(bytes), &Limits::default())),
        "path_collision"
    );
    let mut bytes = raw_zip(&[("AA", b"first"), ("BB", b"second")]);
    let central: Vec<_> = bytes
        .windows(4)
        .enumerate()
        .filter_map(|(i, w)| (w == b"PK\x01\x02").then_some(i))
        .collect();
    let first_offset = bytes[central[0] + 42..central[0] + 46].to_vec();
    bytes[central[1] + 42..central[1] + 46].copy_from_slice(&first_offset);
    assert!(read_manifest(Cursor::new(bytes), &Limits::default()).is_err());
}

#[test]
fn symlinks_and_unsupported_compression_are_rejected() {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file(
            "link",
            SimpleFileOptions::default()
                .system(zip::System::Unix)
                .external_attributes(0o120777 << 16),
        )
        .unwrap();
    writer.write_all(b"target").unwrap();
    assert!(read_manifest(writer.finish().unwrap(), &Limits::default()).is_err());
    let mut bytes = raw_zip(&[("AA", b"first")]);
    let pos = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    bytes[pos + 10..pos + 12].copy_from_slice(&93u16.to_le_bytes());
    assert_eq!(
        code(read_manifest(Cursor::new(bytes), &Limits::default())),
        "unsupported_compression"
    );
}

#[test]
fn mutated_source_after_verification_cannot_be_copied_successfully() {
    use std::{
        cell::RefCell,
        io::{Seek, SeekFrom},
        rc::Rc,
    };
    struct Shared {
        bytes: Rc<RefCell<Vec<u8>>>,
        pos: u64,
    }
    impl Read for Shared {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let bytes = self.bytes.borrow();
            let n = buf.len().min(bytes.len().saturating_sub(self.pos as usize));
            buf[..n].copy_from_slice(&bytes[self.pos as usize..self.pos as usize + n]);
            self.pos += n as u64;
            Ok(n)
        }
    }
    impl Seek for Shared {
        fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
            let next = match from {
                SeekFrom::Start(n) => n as i128,
                SeekFrom::End(n) => self.bytes.borrow().len() as i128 + n as i128,
                SeekFrom::Current(n) => self.pos as i128 + n as i128,
            };
            if !(0..=u64::MAX as i128).contains(&next) {
                return Err(std::io::ErrorKind::InvalidInput.into());
            }
            self.pos = next as u64;
            Ok(self.pos)
        }
    }
    let (manifest, sources) = fixture();
    let json = manifest.canonical_bytes(&Limits::default()).unwrap();
    let entries: Vec<_> = std::iter::once(("package.json", json.as_slice()))
        .chain(sources.0.iter().map(|(p, b)| (p.as_str(), b.as_slice())))
        .collect();
    let bytes = Rc::new(RefCell::new(raw_zip(&entries)));
    let source = Shared {
        bytes: bytes.clone(),
        pos: 0,
    };
    let mut archive = verify(source, &Limits::default(), &OperationContext::default()).unwrap();
    let payload = &sources.0[&manifest.files[0].path];
    let pos = bytes
        .borrow()
        .windows(payload.len())
        .position(|w| w == payload)
        .unwrap();
    bytes.borrow_mut()[pos] ^= 1;
    assert!(
        archive
            .copy_file(
                &manifest.files[0].path,
                &mut Vec::new(),
                &OperationContext::default()
            )
            .is_err()
    );
}
#[test]
fn future_classifications_and_optional_extensions_roundtrip_without_new_sdk_code() {
    let (mut manifest, mut sources) = fixture();
    for kind in ["camera", "picture-filter", "org.future.weather-controller"] {
        manifest.content_kinds = vec![ContentKind::try_from(kind.to_owned()).unwrap()];
        manifest.extensions.insert("org.future.metadata".into(), serde_json::json!({"version":7,"label":"Future authored data","nested":{"unchanged":true}}));
        for file in manifest.files.iter_mut().filter(|f|f.target==Target::GameData) { file.naming_policy=Some("priority:17".into()); }
        let (archive, _) = write(Cursor::new(Vec::new()), &manifest, &mut sources, &Limits::default(), &OperationContext::default()).unwrap();
        let archive=verify(Cursor::new(archive.into_inner()),&Limits::default(),&OperationContext::default()).unwrap();
        assert_eq!(archive.manifest().content_kinds[0].as_str(),kind);
        assert_eq!(archive.manifest().extensions,manifest.extensions);
    }
    for value in ["", "../escape", "A", "bad kind"] { assert!(ContentKind::try_from(value.to_owned()).is_err()); }
    let hash=Sha256Digest::of(b"same native bytes");
    for (policy,prefix) in [("priority:0","000_00000_"),("priority:17","000_00017_"),("priority:65535","000_65535_")] {
        assert!(PackageNaming::parse(policy).unwrap().file_name(&hash).starts_with(prefix));
    }
    for value in ["priority:","priority:-1","priority:65536","priority:1/../x","priority:1.5","future-executable-hook"] { assert!(PackageNaming::parse(value).is_none()); }
}

#[path = "support/materials.rs"]
mod materials;
