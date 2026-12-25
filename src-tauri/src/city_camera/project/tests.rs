use super::*;
use std::path::PathBuf;
pub(crate) struct Fixture(pub(crate) PathBuf);
impl Fixture {
    pub(crate) fn new() -> Self {
        let root = PathBuf::from(std::env::var_os("TMP").expect("TMP must point into project tmp"))
            .join(format!(
                "camera-project-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("package.json"),br#"{"name":"Camera fixture","version":"1.0.0","mod_type":"camera","format":"openscp.mod","manifest_version":2,"author":"Test"}"#).unwrap();
        Self(root)
    }
    fn source(&self) -> PathBuf {
        let values = [
            vec![75., 100., 200.],
            vec![35.],
            vec![1.],
            vec![12000.],
            vec![14.],
            vec![80.],
            vec![270., 315.],
        ];
        let properties = PropertyFile {
            claimed_count: 7,
            values: CURVES
                .into_iter()
                .zip(values)
                .map(|(hash, samples)| Property {
                    hash,
                    prop_type: PropType::Float,
                    kind: Kind::Array(samples.into_iter().map(Value::Float).collect()),
                    encoding: PropertyEncoding {
                        flags: 0,
                        array_item_size: Some(4),
                    },
                })
                .collect(),
        };
        let mut entries = vec![OverlayEntry::new(
            ResourceId {
                type_id: 0x00B1B104,
                group: 0x40410100,
                instance: MAIN,
            },
            properties.encode_canonical().unwrap(),
        )];
        entries.extend(motion::entry(None, Some(1.)).unwrap());
        let path = self.0.join("original.package");
        fs::write(&path, write_uncompressed_overlay(&entries).unwrap()).unwrap();
        path
    }
    pub(crate) fn payload(&self) -> Json {
        let path = self.source();
        let view = source(&path).unwrap();
        json!({"documentRevision":null,"sourcePath":path,"revision":view.revision,"edits":[{"instance":MAIN,"hash":CURVES[0],"samples":[80.,100.,200.]}],"motionStrength":0.25})
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn camera_project_roundtrip_is_portable_and_matches_existing_encoder() {
    let fixture = Fixture::new();
    let payload = fixture.payload();
    let original = fs::read(fixture.0.join("original.package")).unwrap();
    let expected = build_overlay(&CameraExport {
        source_path: fixture.0.join("original.package").to_string_lossy().into(),
        output_directory: String::new(),
        revision: payload["revision"].as_str().unwrap().into(),
        edits: serde_json::from_value(payload["edits"].clone()).unwrap(),
        motion_strength: Some(0.25),
    })
    .unwrap();
    let saved = save(&fixture.0, &payload).unwrap();
    assert_eq!(saved["edits"], payload["edits"]);
    assert_eq!(saved["motionStrength"], 0.25);
    assert_eq!(
        fs::read(fixture.0.join("original.package")).unwrap(),
        original
    );
    assert!(saved["sourcePath"].as_str().unwrap().contains("assets"));
    // Portable snapshot survives deletion of the originally imported file.
    fs::remove_file(fixture.0.join("original.package")).unwrap();
    assert_eq!(
        read(&fixture.0).unwrap()["documentRevision"],
        saved["documentRevision"]
    );
    let raw = project_schema(&fixture.0).unwrap().unwrap();
    assert!(is_schema(&raw));
    let (tx, rx) = std::sync::mpsc::channel();
    let result = build(&fixture.0, &raw, tx).unwrap();
    assert_eq!(fs::read(&result.path).unwrap(), expected);
    assert_eq!(result.scope, "camera");
    assert_eq!(result.resource_count, 2);
    assert_eq!(rx.into_iter().count(), 2);
    let release = crate::distribution::finalize(&fixture.0, &result)
        .unwrap()
        .unwrap();
    assert!(!release.is_null());
}
#[test]
fn camera_project_rejects_unsaved_stale_invalid_or_escaped_sources() {
    let fixture = Fixture::new();
    assert!(read(&fixture.0).unwrap()["source"].is_null());
    assert!(
        project_schema(&fixture.0)
            .unwrap_err()
            .contains("save_required")
    );
    let payload = fixture.payload();
    let saved = save(&fixture.0, &payload).unwrap();
    assert!(
        save(&fixture.0, &payload)
            .unwrap_err()
            .contains("camera_project_changed")
    );
    let mut invalid = payload.clone();
    invalid["documentRevision"] = saved["documentRevision"].clone();
    invalid["edits"][0]["samples"] = json!([-1.]);
    assert!(
        save(&fixture.0, &invalid)
            .unwrap_err()
            .contains("camera_edit_invalid")
    );
    let mut schema: Json =
        serde_json::from_str(&project_schema(&fixture.0).unwrap().unwrap()).unwrap();
    schema["source"] = json!("../escape.package");
    let (tx, _) = std::sync::mpsc::channel();
    assert!(
        build(&fixture.0, &schema.to_string(), tx)
            .unwrap_err()
            .contains("escapes")
    );
    let snapshot = PathBuf::from(saved["sourcePath"].as_str().unwrap());
    fs::write(snapshot, b"changed").unwrap();
    assert!(project_schema(&fixture.0).is_err());
}
#[test]
fn camera_project_without_edits_preserves_raw_camera_payloads() {
    let fixture = Fixture::new();
    let mut payload = fixture.payload();
    payload["edits"] = json!([]);
    payload["motionStrength"] = Json::Null;
    save(&fixture.0, &payload).unwrap();
    let raw = project_schema(&fixture.0).unwrap().unwrap();
    let (tx, _) = std::sync::mpsc::channel();
    let result = build(&fixture.0, &raw, tx).unwrap();
    let input = Package::open(fixture.0.join("original.package")).unwrap();
    let output = Package::open(result.path).unwrap();
    let id = ResourceId {
        type_id: 0x00B1B104,
        group: 0x40410100,
        instance: MAIN,
    };
    assert_eq!(
        input.read(input.entry(id).unwrap()).unwrap(),
        output.read(output.entry(id).unwrap()).unwrap()
    );
}

#[test]
fn camera_project_real_camera_snapshot_matches_native_export() {
    let Some(directory) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
        return;
    };
    let path = PathBuf::from(directory).join("SimCity_App.package");
    let view = source(&path).unwrap();
    let fixture = Fixture::new();
    let expected = build_overlay(&CameraExport {
        source_path: path.to_string_lossy().into(),
        output_directory: String::new(),
        revision: view.revision.clone(),
        edits: vec![],
        motion_strength: Some(0.5),
    })
    .unwrap();
    save(&fixture.0,&json!({"documentRevision":null,"sourcePath":path,"revision":view.revision,"edits":[],"motionStrength":0.5})).unwrap();
    let raw = project_schema(&fixture.0).unwrap().unwrap();
    let (tx, _) = std::sync::mpsc::channel();
    let result = build(&fixture.0, &raw, tx).unwrap();
    assert_eq!(fs::read(result.path).unwrap(), expected);
    assert!(result.resource_count >= 2);
}
