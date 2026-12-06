use openscp_sdk::{
    distribution::{self as scmod, install::archive_install::*, update::ModChange},
    package,
};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read},
    path::PathBuf,
};

struct Source {
    path: String,
    bytes: Vec<u8>,
}
impl scmod::ArtifactSource for Source {
    fn open(&mut self, path: &str) -> scmod::Result<Box<dyn Read + '_>> {
        assert_eq!(path, self.path);
        Ok(Box::new(Cursor::new(self.bytes.as_slice())))
    }
}

#[test]
fn host_updates_one_inventory_identity_using_only_the_public_sdk() {
    let root = PathBuf::from(std::env::var_os("TMP").expect("project scratch TMP")).join(format!(
        "sdk-mod-update-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let targets = Targets {
        game_data: root.join("game/SimCityData"),
        saves: root.join("saves"),
        updates: BTreeMap::new(),
    };
    fs::create_dir_all(&targets.game_data).unwrap();
    fs::create_dir(&targets.saves).unwrap();
    let mut inventory = BTreeMap::new();
    let mut previous = None;
    for (index, payload) in [b"version one".as_slice(), b"version two".as_slice()]
        .into_iter()
        .enumerate()
    {
        let bytes = package::write_uncompressed_overlay(&[package::OverlayEntry::new(
            package::ResourceId {
                type_id: 1,
                group: 2,
                instance: 3,
            },
            payload,
        )])
        .unwrap();
        let hash = scmod::Sha256Digest::of(&bytes);
        let path = format!("payload/packages/{}", hash.package_name());
        let text = format!(
            r#"{{"format":"openscp.distribution","format_version":1,"id":"org.example.sdk-update","version":"1.0.0","name":{{"en-US":"Update fixture"}},"content_kinds":["building"],"runtime":{{"game":{{"id":"simcity-2013","platforms":["windows-x86"],"build_ids":["test"],"required_products":["base"]}}}},"files":[{{"path":"{path}","sha256":"{hash}","size":{},"kind":"dbpf-package","role":"native-main","target":"game-data","install_policy":"resource-deploy","naming_policy":"content-addressed"}}]}}"#,
            bytes.len()
        );
        let limits = scmod::Limits::default();
        let context = scmod::OperationContext::default();
        let manifest = scmod::Manifest::from_slice(text.as_bytes(), &limits).unwrap();
        let (archive, _) = scmod::write(
            Cursor::new(Vec::new()),
            &manifest,
            &mut Source { path, bytes },
            &limits,
            &context,
        )
        .unwrap();
        let file = root.join(format!("{index}.scmod"));
        fs::write(&file, archive.into_inner()).unwrap();
        let staging = root.join(format!("staging-{index}"));
        let plan = prepare_archive(&file, &targets, &staging, &limits, &context).unwrap();
        if index == 0 {
            assert_eq!(plan.event().change, ModChange::Install);
        } else {
            assert!(matches!(
                plan.event().change,
                ModChange::Update {
                    version_changed: false,
                    content_changed: Some(true),
                    ..
                }
            ));
        }
        install_archive_with_event(&plan, &staging, |event, files| {
            inventory.insert(event.current.id.clone(), files[0].destination.clone());
            Ok(())
        })
        .unwrap();
        if let Some(old) = previous {
            assert!(!PathBuf::from(old).exists());
        }
        previous = Some(plan.files[0].destination.clone());
        assert_eq!(inventory.len(), 1);
    }
}
