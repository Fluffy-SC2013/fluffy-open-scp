use super::*;

#[test]
fn picture_filter_setup_discovers_host_and_project_paths_and_handles_missing_configuration() {
    let fixture=Fixture::new();let imported=fixture.imported();
    let view=discover(&fixture.0,Some(&fixture.0.join("App.package")),&json!({})).unwrap();
    assert_eq!(view["paths"]["appPath"],fixture.0.join("App.package").to_string_lossy().as_ref());
    assert_eq!(view["paths"]["menuPath"],view["paths"]["appPath"]);
    assert_eq!(view["ready"],true);assert!(view["missing"].as_array().unwrap().is_empty());
    let empty=discover(&fixture.0,None,&json!({})).unwrap();assert_eq!(empty["paths"]["appPath"],"");assert_eq!(empty["hasDocument"],false);
    let doc:Document=serde_json::from_value(imported["document"].clone()).unwrap();assert!(doc.source.paths.is_some());
}
#[test]
fn picture_filter_source_settings_preserve_collection_names_and_revision() {
    let fixture=Fixture::new();let saved=fixture.saved();let doc=&saved["document"];let paths=doc["source"]["paths"].clone();let mut request=paths.clone();request["documentRevision"]=saved["documentRevision"].clone();
    let configured=configure(&fixture.0,&request).unwrap();assert_eq!(configured["document"]["entries"],doc["entries"]);assert_eq!(configured["document"]["id"],doc["id"]);assert_eq!(configured["document"]["originalNames"],doc["originalNames"]);
    let discovery=discover(&fixture.0,None,&json!({})).unwrap();assert_eq!(discovery["paths"],paths);assert_eq!(discovery["ready"],true);assert_eq!(discovery["hasDocument"],true);
    request["documentRevision"]=json!("stale");assert!(configure(&fixture.0,&request).unwrap_err().contains("filter_project_changed"));assert_eq!(read(&fixture.0).unwrap()["document"]["entries"],doc["entries"]);
}
use sc_properties::locale::{LocaleItem, serialize_locale_items};
pub(crate) struct Fixture(pub(crate) std::path::PathBuf);
impl Fixture {
    pub(crate) fn new() -> Self {
        let root = std::path::PathBuf::from(
            std::env::var_os("TMP").expect("TMP must point into project tmp"),
        )
        .join(format!(
            "filter-project-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("package.json"),br#"{"format":"openscp.mod","manifest_version":2,"origin":"openscp","mod_type":"picture_filter","name":"Filter fixture","author":"Test","version":"1.0.0","engine":{"enabled":true,"version":1}}"#).unwrap();
        Self(root)
    }
    pub(crate) fn imported(&self) -> Json {
        let array = |hash, values: Vec<u32>| Property {
            hash,
            prop_type: PropType::UInt32,
            kind: Kind::Array(values.into_iter().map(Value::UInt32).collect()),
            encoding: PropertyEncoding {
                flags: 0x30,
                array_item_size: Some(4),
            },
        };
        let master = PropertyFile {
            claimed_count: 3,
            values: vec![
                array(IDS, vec![0xAA, OPTION, 0xBB]),
                array(STARTS, vec![0, 0, 0]),
                array(ENDS, vec![3, 21, 2]),
            ],
        };
        let mut header = Vec::new();
        for v in [21u32, 8, 0] {
            header.extend(v.to_le_bytes())
        }
        header.extend(32u16.to_le_bytes());
        header.extend(1024u16.to_le_bytes());
        for v in [0xB08u32, 0, 0, 1] {
            header.extend(v.to_le_bytes())
        }
        let mut blob = Vec::new();
        let (mut w, mut h) = (32usize, 1024usize);
        for _ in 0..11 {
            blob.extend(vec![80u8; w * h * 4]);
            w = (w / 2).max(1);
            h = (h / 2).max(1)
        }
        let lut = rw4::build_file(
            0x04000000,
            &[
                rw4::writer_section(rw4::SectionType::TEXTURE, header),
                rw4::writer_section(rw4::SectionType::BLOB, blob),
            ],
            &[],
        );
        let keys = (1..=21)
            .map(|n| format!("0x{n:08x}"))
            .collect::<Vec<_>>()
            .join(" ");
        let menu = format!(
            "var preservedHook='keep';simcity.OptionItems.kGraphicsTab.kOptionPictureFilter={{optionStrings:\"{keys}\".split(\" \"),firstIndex:0}};"
        );
        let mut entries = vec![
            OverlayEntry::new(MASTER, master.encode_canonical().unwrap()),
            OverlayEntry::new(MENU, menu.into_bytes()),
            OverlayEntry::new(texture(0x1234), lut),
        ];
        for slot in 0..21 {
            let f = PropertyFile {
                claimed_count: 3,
                values: vec![
                    prop(ENABLE, Kind::Scalar(Value::Bool(slot != 0)), PropType::Bool),
                    prop(
                        CLUT,
                        Kind::Scalar(Value::Key(sc_properties::Key {
                            instance: 0x1234,
                            type_id: 0,
                            group: 0,
                        })),
                        PropType::Key,
                    ),
                    prop(
                        COLOR_BLIND,
                        Kind::Scalar(Value::Bool(slot >= 18)),
                        PropType::Bool,
                    ),
                ],
            };
            entries.push(OverlayEntry::new(
                profile(slot),
                f.encode_canonical().unwrap(),
            ));
        }
        let app = self.0.join("App.package");
        fs::write(&app, write_uncompressed_overlay(&entries).unwrap()).unwrap();
        fs::write(
            self.0.join("SimCity_Game.package"),
            write_uncompressed_overlay(&[OverlayEntry::new(
                GAME_MENU,
                b"var panelHook='preserved';"
                    .iter()
                    .copied()
                    .chain(resource(&Package::open(&app).unwrap(), MENU).unwrap())
                    .collect::<Vec<u8>>(),
            )])
            .unwrap(),
        )
        .unwrap();
        let mut paths = json!({"appPath":app});
        for (key, lang) in [("enPath", "en"), ("zhPath", "zh")] {
            let items = (1..=21)
                .map(|n| LocaleItem {
                    key: format!("0x{n:08x}"),
                    id: Some(n),
                    text: format!("{lang} {n}"),
                })
                .collect::<Vec<_>>();
            let path = self.0.join(format!("{lang}.package"));
            fs::write(
                &path,
                write_uncompressed_overlay(&[OverlayEntry::new(
                    ResourceId {
                        type_id: 0x0A98EAF0,
                        group: 0x02FABF01,
                        instance: 0xAD7B2086,
                    },
                    serialize_locale_items(&items).unwrap(),
                )])
                .unwrap(),
            )
            .unwrap();
            paths[key] = json!(path);
        }
        import(&self.0, &paths).unwrap()
    }
    pub(crate) fn saved(&self) -> Json {
        let mut imported = self.imported();
        let doc = &mut imported["document"];
        doc["entries"] = json!([{"id":"warm","base":1,"names":{"zh":"暖色新滤镜","en":"Warm new filter"},"parameters":Parameters{temperature:0.2,..Default::default()}}]);
        doc["originalNames"][1] = json!({"zh":"自然修改","en":"Edited natural"});
        save(&self.0, &json!({"documentRevision":null,"document":doc})).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn picture_filter_saved_collection_builds_and_reads_back_localized_menu() {
    let f = Fixture::new();
    let saved = f.saved();
    let doc: Document = serde_json::from_value(saved["document"].clone()).unwrap();
    let source = source::open(&f.0, &doc.source).unwrap();
    let source_before = fs::read(source.path()).unwrap();
    let raw = project_schema(&f.0).unwrap().unwrap();
    let (tx, _) = std::sync::mpsc::channel();
    let result = build(&f.0, &raw, tx).unwrap();
    assert_eq!(result.scope, "picture_filter");
    assert_eq!(result.resource_count, 7);
    let output = Package::open(&result.path).unwrap();
    let original = bag(&source, MASTER).unwrap();
    let compiled = bag(&output, MASTER).unwrap();
    assert_eq!(uints(&compiled, ENDS).unwrap(), vec![3, 22, 2]);
    assert_eq!(
        uints(&compiled, IDS).unwrap(),
        uints(&original, IDS).unwrap()
    );
    assert_eq!(
        uints(&compiled, STARTS).unwrap(),
        uints(&original, STARTS).unwrap()
    );
    assert!(output.entry(profile(0)).is_none());
    assert!(output.entry(profile(20)).is_none());
    assert!(output.entry(texture(0x1234)).is_none());
    assert_eq!(fs::read(source.path()).unwrap(), source_before);
    let text = String::from_utf8(resource(&output, MENU).unwrap()).unwrap();
    assert!(text.starts_with("var preservedHook='keep';"));
    assert!(text.contains(compile::MARKER));
    assert!(text.contains("mLocaleCode"));
    let city = String::from_utf8(resource(&output, GAME_MENU).unwrap()).unwrap();
    assert!(city.starts_with("var panelHook='preserved';"));
    assert!(city.contains(compile::MARKER));
    assert!(!city.contains("optionStrings:"));
    assert!(!text.contains("optionStrings:"));
    let tables = output
        .entries()
        .iter()
        .filter(|e| e.id.type_id == 0x0A98EAF0)
        .map(|e| sc_properties::locale::parse_string_table(&output.read(e).unwrap()).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(tables.len(), 2);
    assert!(tables.iter().all(|t| t.len() == 22));
    assert!(
        tables
            .iter()
            .any(|t| t.values().any(|s| s == "暖色新滤镜") && t.values().any(|s| s == "自然修改"))
    );
    assert!(
        tables
            .iter()
            .any(|t| t.values().any(|s| s == "Warm new filter"))
    );
    let props = bag(&output, profile(21)).unwrap();
    assert!(
        props
            .values
            .iter()
            .any(|p| p.hash == ENABLE && p.kind == Kind::Scalar(Value::Bool(true)))
    );
    assert!(
        props
            .values
            .iter()
            .any(|p| p.hash == COLOR_BLIND && p.kind == Kind::Scalar(Value::Bool(false)))
    );
    crate::distribution::finalize(&f.0, &result).unwrap();
    assert!(f.0.join(".build/releases/latest.json").exists());
}
#[test]
fn picture_filter_existing_project_recaptures_both_menus_without_losing_edits() {
    let Ok(path) = std::env::var("OPENSCP_FILTER_EXISTING_PROJECT") else {
        return;
    };
    let original_root = Path::new(&path);
    let bytes = fs::read(original_root.join(SCHEMA_PATH)).unwrap();
    let original: Document = serde_json::from_slice(&bytes).unwrap();
    let f = Fixture::new();
    fs::write(
        f.0.join("package.json"),
        fs::read(original_root.join("package.json")).unwrap(),
    )
    .unwrap();
    for relative in
        std::iter::once(original.source.bundle.as_str()).chain(original.preview.as_deref())
    {
        let destination = f.0.join(relative);
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::copy(original_root.join(relative), destination).unwrap();
    }
    fs::create_dir_all(f.0.join("schemas/picture_filter")).unwrap();
    fs::write(f.0.join(SCHEMA_PATH), &bytes).unwrap();
    let mut payload = serde_json::to_value(original.source.paths.as_ref().unwrap()).unwrap();
    payload["documentRevision"] = json!(digest(&bytes));
    let updated = configure(&f.0, &payload).unwrap();
    assert_eq!(
        updated["document"]["entries"],
        serde_json::to_value(&original.entries).unwrap()
    );
    assert_eq!(updated["document"]["id"], original.id);
    let (tx, _) = std::sync::mpsc::channel();
    let result = build(&f.0, &project_schema(&f.0).unwrap().unwrap(), tx).unwrap();
    let contract = publication(&f.0).unwrap();
    let target = Path::new(&original.source.paths.as_ref().unwrap().app_path)
        .parent()
        .unwrap();
    verify_game_menu(target, &contract).unwrap();
    assert!(verify_game_menu(target, &json!({"sourceGameMenuSha256":"changed"})).is_err());
    let output = Package::open(&result.path).unwrap();
    let source = source::open(
        &f.0,
        &serde_json::from_value::<Document>(updated["document"].clone())
            .unwrap()
            .source,
    )
    .unwrap();
    for id in [MENU, GAME_MENU] {
        let before = String::from_utf8(resource(&source, id).unwrap()).unwrap();
        let (span, _) = source::menu_keys(&before).unwrap();
        let after = String::from_utf8(resource(&output, id).unwrap()).unwrap();
        assert!(after.starts_with(&before[..span.start]));
        assert!(after.ends_with(&before[span.end..]));
        assert!(after.contains(compile::MARKER));
    }
    if let Ok(directory) = std::env::var("OPENSCP_FILTER_VALIDATION_OUTPUT") {
        let out = Path::new(&directory);
        assert!(
            out.starts_with(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .parent()
                    .unwrap()
                    .join("tmp")
            )
        );
        fs::create_dir_all(out).unwrap();
        fs::copy(&result.path, out.join("filter-repaired.package")).unwrap();
        fs::write(
            out.join("updated-document.json"),
            serde_json::to_vec_pretty(&updated["document"]).unwrap(),
        )
        .unwrap();
        let updated: Document = serde_json::from_value(updated["document"].clone()).unwrap();
        fs::copy(
            f.0.join(updated.source.bundle),
            out.join("source-repaired.package"),
        )
        .unwrap();
    }
}
#[test]
fn picture_filter_revisions_paths_and_schema_validation_fail_closed() {
    let f = Fixture::new();
    let saved = f.saved();
    let revision = saved["documentRevision"].clone();
    let doc = saved["document"].clone();
    assert!(
        save(&f.0, &json!({"documentRevision":null,"document":doc}))
            .unwrap_err()
            .contains("filter_project_changed")
    );
    for (path, value, expected) in [
        ("/entries/0/names/en", json!(""), "filter_name_invalid"),
        (
            "/entries/0/names/zh",
            json!("<script>"),
            "filter_name_invalid",
        ),
        (
            "/entries/0/parameters/gamma",
            json!(0),
            "filter_parameters_invalid",
        ),
        ("/entries/0/base", json!(18), "filter_entry_invalid"),
    ] {
        let mut d = doc.clone();
        *d.pointer_mut(path).unwrap() = value;
        assert!(
            save(&f.0, &json!({"documentRevision":revision,"document":d}))
                .unwrap_err()
                .contains(expected)
        );
    }
    let mut d = doc.clone();
    d["source"]["bundle"] = json!("../outside.package");
    assert!(save(&f.0, &json!({"documentRevision":revision,"document":d})).is_err());
    fs::write(
        safe_path(&f.0, doc["source"]["bundle"].as_str().unwrap()).unwrap(),
        b"changed",
    )
    .unwrap();
    assert!(
        project_schema(&f.0)
            .unwrap_err()
            .contains("filter_source_changed")
    );
}

#[test]
fn picture_filter_legacy_snapshot_upgrades_before_actions_ticket() {
    let f = Fixture::new();
    let saved = f.saved();
    let mut doc: Document = serde_json::from_value(saved["document"].clone()).unwrap();
    let source = source::open(&f.0, &doc.source).unwrap();
    let entries = source.entries().iter().filter(|e| e.id != GAME_MENU)
        .map(|e| OverlayEntry::new(e.id, source.read(e).unwrap())).collect::<Vec<_>>();
    let bytes = write_uncompressed_overlay(&entries).unwrap();
    doc.source.revision = digest(&bytes);
    doc.source.bundle = format!("assets/picture_filter/source-{}.package", doc.source.revision);
    fs::write(f.0.join(&doc.source.bundle), bytes).unwrap();
    save(&f.0, &json!({"documentRevision":saved["documentRevision"],"document":doc})).unwrap();
    let ticket = project_schema(&f.0).unwrap().unwrap();
    let upgraded: Document = serde_json::from_str(&ticket).unwrap();
    assert_eq!(serde_json::to_value(&upgraded.entries).unwrap(), serde_json::to_value(&doc.entries).unwrap());
    assert_eq!(upgraded.original_names, doc.original_names);
    assert_eq!(upgraded.id, doc.id);
    let source = source::open(&f.0, &upgraded.source).unwrap();
    assert!(source.entry(GAME_MENU).is_some());
    for entry in entries { assert_eq!(resource(&source, entry.id).unwrap(), entry.data); }
    assert_eq!(project_schema(&f.0).unwrap().unwrap(), ticket);
    let (tx, _) = std::sync::mpsc::channel();
    build(&f.0, &ticket, tx).unwrap();
}
#[test]
fn picture_filter_multiple_entries_are_stable_portable_and_preserve_unmodified_luts() {
    let f = Fixture::new();
    let saved = f.saved();
    let mut doc: Document = serde_json::from_value(saved["document"].clone()).unwrap();
    for i in 0..2 {
        let mut e = doc.entries[0].clone();
        e.id = format!("new-{i}");
        e.parameters = Parameters::default();
        doc.entries.push(e)
    }
    let a = compile::entries(&f.0, &doc, &doc.id).unwrap();
    let b = compile::entries(&f.0, &doc, &doc.id).unwrap();
    assert_eq!(
        write_uncompressed_overlay(&a).unwrap(),
        write_uncompressed_overlay(&b).unwrap()
    );
    let p = source::open(&f.0, &doc.source).unwrap();
    let original = resource(&p, texture(0x1234)).unwrap();
    assert_eq!(
        a.iter()
            .filter(|e| e.id.type_id == 0x2F4E681B && e.data == original)
            .count(),
        2
    );
    assert!(a.iter().any(|e| e.id == profile(23)));
    assert!(!a.iter().any(|e| e.id == profile(24)));
    fs::remove_file(f.0.join("App.package")).unwrap();
    fs::remove_file(f.0.join("en.package")).unwrap();
    fs::remove_file(f.0.join("zh.package")).unwrap();
    source::open(&f.0, &doc.source).unwrap();
    doc.entries[1].id = doc.entries[0].id.clone();
    assert!(
        model::validate(&doc)
            .unwrap_err()
            .contains("filter_entry_invalid")
    );
}
#[test]
fn picture_filter_baking_neutral_and_parameter_contracts() {
    let f = Fixture::new();
    let view = f.imported();
    let doc: Document = serde_json::from_value(view["document"].clone()).unwrap();
    let p = source::open(&f.0, &doc.source).unwrap();
    let raw = resource(&p, texture(0x1234)).unwrap();
    assert_eq!(lut::bake(&raw, 1, Parameters::default()).unwrap(), raw);
    let changed = lut::bake(
        &raw,
        1,
        Parameters {
            exposure: 0.5,
            ..Default::default()
        },
    )
    .unwrap();
    assert_ne!(changed, raw);
    let (_, tex) = lut::decoded(&changed).unwrap();
    assert_eq!(tex.mip_count(), 11);
    assert_eq!(lut::identity(0, 1023), [0., 0., 0.]);
    assert_eq!(
        lut::grade([0.2, 0.4, 0.6], Parameters::default()),
        [0.2, 0.4, 0.6]
    );
    let neutral = lut::bake(&raw, 0, Parameters::default()).unwrap();
    let (_, tex) = lut::decoded(&neutral).unwrap();
    let rgba = tex.decode_top_mip_rgba().unwrap();
    assert_eq!(&rgba[(1023 * 32) * 4..(1023 * 32) * 4 + 4], &[0, 0, 0, 255]);
}
#[test]
fn picture_filter_real_source_and_existing_menu_overlay_roundtrip() {
    let (Ok(data), Ok(locales)) = (
        std::env::var("OPENSCP_MAP_SOURCE_DIR"),
        std::env::var("OPENSCP_FILTER_LOCALE_ROOT"),
    ) else {
        eprintln!(
            "Real filter fixture requires OPENSCP_MAP_SOURCE_DIR and OPENSCP_FILTER_LOCALE_ROOT"
        );
        return;
    };
    let f = Fixture::new();
    let paths = json!({"appPath":Path::new(&data).join("SimCity_App.package"),"enPath":Path::new(&locales).join("en-us/Data.package"),"zhPath":Path::new(&locales).join("zh-tw/Data.package")});
    let imported = import(&f.0, &paths).unwrap();
    let mut doc: Document = serde_json::from_value(imported["document"].clone()).unwrap();
    doc.entries = vec![
        Entry {
            id: "real-warm".into(),
            base: 1,
            names: Names {
                zh: "城市暖调".into(),
                en: "City warmth".into(),
            },
            parameters: Parameters {
                temperature: 0.2,
                ..Default::default()
            },
        },
        Entry {
            id: "real-vivid".into(),
            base: 5,
            names: Names {
                zh: "清晰艳彩".into(),
                en: "Clear vivid".into(),
            },
            parameters: Parameters {
                saturation: 0.8,
                ..Default::default()
            },
        },
    ];
    doc.original_names[1] = Names {
        zh: "自然（原版）".into(),
        en: "Natural (original)".into(),
    };
    let saved = save(&f.0, &json!({"documentRevision":null,"document":doc})).unwrap();
    let raw = project_schema(&f.0).unwrap().unwrap();
    let (tx, _) = std::sync::mpsc::channel();
    let result = build(&f.0, &raw, tx).unwrap();
    assert_eq!(result.resource_count, 9);
    crate::distribution::finalize(&f.0, &result).unwrap();
    if let Ok(output) = std::env::var("OPENSCP_FILTER_VALIDATION_OUTPUT") {
        let out = Path::new(&output);
        assert!(
            out.starts_with(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .parent()
                    .unwrap()
                    .join("tmp")
            )
        );
        fs::create_dir_all(out).unwrap();
        fs::write(
            out.join("real-view.json"),
            serde_json::to_vec(&saved).unwrap(),
        )
        .unwrap();
        fs::copy(&result.path, out.join("filter-validation.package")).unwrap();
        fs::write(out.join("real-build.json"),serde_json::to_vec_pretty(&json!({"sha256":result.sha256,"resources":result.resource_count,"sourceRevision":doc.source.revision,"menuSource":doc.source.menu_source,"gameRuntimeAcceptance":false})).unwrap()).unwrap();
    }
}
#[test]
fn picture_filter_optional_locales_support_every_installation_and_build_both_tables() {
    for (english, chinese) in [(false, true), (true, false), (true, true), (false, false)] {
        let f = Fixture::new();
        f.imported();
        let request = json!({"appPath": f.0.join("App.package"),
            "enPath": if english { f.0.join("en.package").to_string_lossy().into_owned() } else { String::new() },
            "zhPath": if chinese { f.0.join("zh.package").to_string_lossy().into_owned() } else { String::new() },
            "documentRevision": null});
        let configured = configure(&f.0, &request).unwrap();
        let mut doc: Document = serde_json::from_value(configured["document"].clone()).unwrap();
        assert_eq!(doc.source.names[1].en, if english { "en 2" } else { "Natural" });
        assert_eq!(doc.source.names[1].zh, if chinese { "zh 2" } else { "自然" });
        assert_eq!(doc.source.paths.as_ref().unwrap().en_path.is_empty(), !english);
        assert_eq!(doc.source.paths.as_ref().unwrap().zh_path.is_empty(), !chinese);
        assert_eq!(discover(&f.0, None, &json!({})).unwrap()["ready"], true);
        doc.original_names[1] = Names { en: "Edited name".into(), zh: "编辑名称".into() };
        doc.entries.push(Entry { id: "new-filter".into(), base: 1,
            names: Names { en: "New filter".into(), zh: "新增滤镜".into() }, parameters: Parameters::default() });
        save(&f.0, &json!({"documentRevision": configured["documentRevision"], "document": doc})).unwrap();
        let (tx, _) = std::sync::mpsc::channel();
        let result = build(&f.0, &project_schema(&f.0).unwrap().unwrap(), tx).unwrap();
        let output = Package::open(&result.path).unwrap();
        let tables = output.entries().iter().filter(|e| e.id.type_id == 0x0A98EAF0)
            .map(|e| sc_properties::locale::parse_string_table(&output.read(e).unwrap()).unwrap()).collect::<Vec<_>>();
        assert_eq!(tables.len(), 2);
        assert!(tables.iter().all(|t| t.len() == 22));
        for name in ["Edited name", "编辑名称", "New filter", "新增滤镜"] {
            assert!(tables.iter().any(|t| t.values().any(|value| value == name)), "{name}");
        }
        let invalid = json!({"appPath":f.0.join("App.package"), "enPath":f.0.join("missing.package")});
        assert!(import(&f.0, &invalid).unwrap_err().contains("filter_locale_missing"));
    }
}
