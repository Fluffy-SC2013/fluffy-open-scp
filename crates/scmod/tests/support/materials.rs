use super::*;

fn sample(mixed: bool) -> (Manifest, Sources, MaterialCatalog) {
    let (mut m, sources) = fixture();
    let hash = Sha256Digest::of(b"retail");
    let mut data = serde_json::json!({
        "base":{"lot":[[1,2,3],hash]},
        "capabilities":{"resource.register":1},
        "recipes":[{"id":"example.building","version":"1.0.0","output":[1,2,4],"inputs":["lot"],"parameters":{"jobs":42}}]
    });
    if mixed {
        data["assets"] = serde_json::json!({"icon":"assets/icon.png"});
        data["recipes"][0]["inputs"] = serde_json::json!(["lot", "icon"]);
    } else {
        m.files.clear();
    }
    m.runtime.requires.push(Dependency {
        id: "example.panel".into(),
        version: ">=1.0.0 <2.0.0".into(),
    });
    m.required_features.push(MATERIALS_V1.into());
    m.extensions.insert(MATERIALS_V1.into(), data);
    let host = MaterialCatalog {
        base: [([1, 2, 3], hash)].into(),
        recipes: [("example.building".into(), "1.0.0".into())].into(),
        dependencies: [("example.panel".into(), "1.1.0".into())].into(),
        capabilities: [("resource.register".into(), 1)].into(),
    };
    (m, sources, host)
}

#[test]
fn pure_and_mixed_archives_require_opt_in_even_with_native_payloads() {
    for mixed in [false, true] {
        let (m, mut src, host) = sample(mixed);
        let limits = Limits::default();
        let ctx = OperationContext::default();
        let (out, report) = host
            .write(Cursor::new(vec![]), &m, &mut src, &limits, &ctx)
            .unwrap();
        assert_eq!(report.file_count, if mixed { 4 } else { 1 });
        assert_eq!(
            read_manifest(out.clone(), &limits).unwrap_err().code,
            "unsupported_feature"
        );
        assert_eq!(
            verify(out.clone(), &limits, &ctx).err().unwrap().code,
            "unsupported_feature"
        );
        let preview = read_material_manifest(out.clone(), &limits).unwrap();
        let spec = MaterialSpec::from_manifest(&preview.manifest).unwrap();
        assert_eq!(spec.recipes[0].parameters["jobs"], 42);
        assert_eq!(spec.assets.len(), usize::from(mixed));
        assert!(
            MaterialCatalog::default()
                .verify(out.clone(), &limits, &ctx)
                .is_err()
        );
        let archive = host.verify(out, &limits, &ctx).unwrap();
        assert_eq!(archive.manifest().files.len(), m.files.len());
    }
}

#[test]
fn old_packages_are_identical_through_both_paths() {
    let (m, mut src) = fixture();
    let host = MaterialCatalog::default();
    let limits = Limits::default();
    let ctx = OperationContext::default();
    let (a, _) = write(Cursor::new(vec![]), &m, &mut src, &limits, &ctx).unwrap();
    let (b, _) = host
        .write(Cursor::new(vec![]), &m, &mut src, &limits, &ctx)
        .unwrap();
    assert_eq!(a, b);
    assert_eq!(host.verify(a, &limits, &ctx).unwrap().manifest().id, m.id);
}

#[test]
fn invalid_or_unresolved_requirements_leave_output_empty() {
    for case in 0..14 {
        let (mut m, mut src, mut host) = sample(true);
        let spec = m.extensions.get_mut(MATERIALS_V1).unwrap();
        match case {
            0 => host.dependencies.clear(),
            1 => host.capabilities.clear(),
            2 => host.recipes.clear(),
            3 => host.base.clear(),
            4 => m.required_features.push("unknown".into()),
            5 => m.required_features.clear(),
            6 => spec["recipes"][0]["output"] = serde_json::json!([1, 2, 4294967296u64]),
            7 => spec["recipes"][0]["version"] = "*".into(),
            8 => spec["recipes"][0]["command"] = "arbitrary".into(),
            9 => spec["assets"]["icon"] = "missing".into(),
            10 => {
                let r = spec["recipes"][0].clone();
                spec["recipes"].as_array_mut().unwrap().push(r);
            }
            11 => {
                host.base.insert([1, 2, 3], Sha256Digest::of(b"other"));
            }
            12 => {
                host.dependencies
                    .insert("example.panel".into(), "2.0.0".into());
            }
            _ => spec["base"]["lot"][1] = "bad-hash".into(),
        }
        let mut output = Cursor::new(vec![]);
        assert!(
            host.write(
                &mut output,
                &m,
                &mut src,
                &Limits::default(),
                &OperationContext::default()
            )
            .is_err(),
            "{case}"
        );
        assert!(output.into_inner().is_empty(), "{case}");
    }
}

#[test]
fn declared_static_asset_is_still_hash_checked() {
    let (m, mut src, host) = sample(true);
    src.0.get_mut("assets/icon.png").unwrap()[0] ^= 1;
    assert!(
        host.write(
            Cursor::new(vec![]),
            &m,
            &mut src,
            &Limits::default(),
            &OperationContext::default()
        )
        .is_err()
    );
}

#[test]
fn authoring_comparison_uses_the_same_material_model() {
    let canonical = include_str!("../authoring/material.json").trim();
    let (mut manifest, _, _) = sample(true);
    manifest.extensions.insert(
        MATERIALS_V1.into(),
        serde_json::from_str(canonical).unwrap(),
    );
    let parsed = MaterialSpec::from_manifest(&manifest).unwrap();
    assert_eq!(parsed.base["slot"].0[2], u32::MAX);
    assert_eq!(parsed.base["slot"].1.as_str(), "0".repeat(64));
    assert_eq!(serde_json::to_string(&parsed).unwrap(), canonical);
}
