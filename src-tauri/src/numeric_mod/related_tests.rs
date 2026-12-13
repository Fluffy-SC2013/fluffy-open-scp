use super::tests::Fixture;
use super::*;
#[test]
fn numeric_annotation_library_uses_sdk_through_capture_saved_read_and_old_refresh() {
    let game = std::env::var_os("OPENSCP_MAP_SOURCE_DIR").expect("fixed lib test runner");
    let f = Fixture::new();
    let cases: Value =
        serde_json::from_str(include_str!("fixtures/annotation-inputs-20261208.json")).unwrap();
    crate::mod_flow::map_sources::with_installation(Some(Path::new(&game)), || {
        let mut doc = Document {
            format: FORMAT.into(),
            version: 1,
            assets: vec![],
        };
        let mut resolved = 0;
        let mut read_only = 0;
        for case in cases.as_array().unwrap() {
            let input = case["input"].as_str().unwrap();
            let name = case["title"].as_str().unwrap();
            let asset = source::capture(
                &f.0,
                source::tgi(input).unwrap(),
                digest(input.as_bytes())[..16].into(),
                name,
            )
            .unwrap_or_else(|e| panic!("{input} {name}: {e}"));
            assert_eq!(
                asset.core.as_deref(),
                case["core"].as_str(),
                "{input} {name}"
            );
            let info = inspection::describe(&f.0, &asset).unwrap();
            assert!(info["propertyCount"].as_u64().unwrap() > 0, "{input}");
            if asset.core.is_some() {
                resolved += 1;
            } else {
                read_only += 1;
                assert_eq!(asset.reason.as_deref(), Some("resourceOnly"));
                assert!(pending::describe(&f.0, &asset, &[]).unwrap().is_empty());
            }
            doc.assets.push(asset);
        }
        assert_eq!((resolved, read_only), (83, 3));
        write(&f.0, &doc, false).unwrap();
        let view = read(&f.0).unwrap();
        assert_eq!(view["assets"].as_array().unwrap().len(), 86);
        let maglev = view["assets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["input"] == "00B1B104:61F0C000:A32FF078")
            .unwrap();
        assert_eq!(maglev["core"], "00B1B104:61EFC000:D7F20C14");
        // Existing projects only need the normal refresh action; no raw-schema
        // editor or manual group correction is involved.
        let id = maglev["id"].clone();
        let refreshed = refresh(
            &f.0,
            &json!({"documentRevision":view["documentRevision"],"id":id}),
        )
        .unwrap();
        assert_eq!(refreshed["assets"].as_array().unwrap().len(), 86);
    });
}
