use super::*;
use scmod::update::{ModChange, ModRevision, classify_change};

fn revision(manifest: &Manifest, archive: &[u8]) -> ModRevision {
    ModRevision::from_manifest(manifest, Sha256Digest::of(archive), &Limits::default()).unwrap()
}

#[test]
fn stable_identity_distinguishes_versions_content_metadata_and_zip_repacking() {
    let (mut manifest, _) = fixture();
    let first = revision(&manifest, b"archive one");
    assert_eq!(classify_change(None, &first).unwrap(), ModChange::Install);
    assert_eq!(
        classify_change(Some(&first), &first).unwrap(),
        ModChange::Unchanged
    );
    let repacked = revision(&manifest, b"same manifest, different zip encoding");
    assert_eq!(
        classify_change(Some(&first), &repacked).unwrap(),
        ModChange::Unchanged
    );
    manifest.files.reverse();
    assert_eq!(
        first.content_sha256,
        revision(&manifest, b"reordered manifest").content_sha256
    );
    manifest.version = "1.2.4".into();
    let version = revision(&manifest, b"version change");
    assert!(matches!(
        classify_change(Some(&first), &version).unwrap(),
        ModChange::Update {
            version_changed: true,
            content_changed: Some(false),
            archive_changed: true
        }
    ));
    manifest
        .name
        .insert("en-US".into(), "Updated description".into());
    let metadata = revision(&manifest, b"metadata change");
    assert!(matches!(
        classify_change(Some(&version), &metadata).unwrap(),
        ModChange::Update {
            version_changed: false,
            content_changed: Some(true),
            ..
        }
    ));
    manifest.version = "1.0.0".into();
    assert!(matches!(
        classify_change(Some(&metadata), &revision(&manifest, b"lower version")).unwrap(),
        ModChange::Update {
            version_changed: true,
            ..
        }
    ));
    manifest.id = "org.example.different".into();
    assert_eq!(
        classify_change(Some(&first), &revision(&manifest, b"different id"))
            .unwrap_err()
            .code,
        "mod_identity_mismatch"
    );
    let mut invalid = first.clone();
    invalid.version = "not-semver".into();
    assert_eq!(
        classify_change(None, &invalid).unwrap_err().code,
        "invalid_mod_revision"
    );
}

#[test]
fn legacy_archive_fallback_does_not_invent_a_content_fingerprint() {
    let (manifest, _) = fixture();
    let current = revision(&manifest, b"old archive");
    let mut legacy = current.clone();
    legacy.content_sha256 = None;
    assert_eq!(
        classify_change(Some(&legacy), &current).unwrap(),
        ModChange::Unchanged
    );
    let next = revision(&manifest, b"different archive");
    assert!(matches!(
        classify_change(Some(&legacy), &next).unwrap(),
        ModChange::Update {
            version_changed: false,
            content_changed: None,
            archive_changed: true
        }
    ));
    assert_eq!(
        serde_json::to_value(classify_change(Some(&legacy), &next).unwrap()).unwrap()["kind"],
        "update"
    );
}
