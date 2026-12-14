#![cfg(feature = "save-share")]
use openscp_sdk::{
    distribution::{install::archive_install::*, manifest::Game},
    save::share::*,
};
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

fn root() -> PathBuf {
    let dir = PathBuf::from(std::env::var_os("TMP").expect("explicit test root")).join(format!(
        "save-share-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    dir
}
fn snapshot(side: u32) -> Vec<u8> {
    let mut bytes: Vec<_> = [20, 1, 1, 0, 123, 0, 56, 10, 1, 4, 0xd779c976, side * side]
        .into_iter()
        .flat_map(u32::to_be_bytes)
        .collect();
    for v in 0..side * side {
        bytes.extend(v.to_be_bytes());
    }
    bytes.extend((i64::from(side * side) * i64::from(side * side - 1) / 2).to_be_bytes());
    bytes
}
fn region(path: &Path, side: u32) {
    for dir in ["misc", "0", "1026"] {
        fs::create_dir_all(path.join(dir)).unwrap();
    }
    fs::write(
        path.join("misc/MetaData"),
        br#"{"id":7,"boxId":12,"boxes":[{"id":4,"uid":1026,"type":"CITY","ticks":56}]}"#,
    )
    .unwrap();
    fs::write(path.join("0/state_file_56_1.egb"), snapshot(128)).unwrap();
    fs::write(path.join("1026/state_file_56_1.egb"), snapshot(side)).unwrap();
    fs::write(path.join("1026/0x9eba74ad"), b"opaque").unwrap();
    fs::write(path.join("SLDelta4_1.mfs"), b"delta").unwrap();
}
fn game() -> Game {
    Game {
        id: "simcity-2013".into(),
        platforms: vec!["windows-x86".into()],
        build_ids: vec!["openscp-local-development".into()],
        required_products: vec!["base".into()],
    }
}
fn roundtrip(path: &Path, big: bool) {
    let dir = root();
    let mut family = RegionArchive::read(path).unwrap();
    let (archive, report) = family
        .write(
            Cursor::new(Vec::new()),
            "org.example.share",
            "1.0.0",
            "City",
            game(),
        )
        .unwrap();
    let verified = scmod::verify(
        Cursor::new(archive.get_ref()),
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    assert_eq!(report.archive_sha256, verified.report().archive_sha256);
    let m = verified.manifest();
    assert_eq!(m.runtime.requires.len(), usize::from(big));
    if big {
        assert_eq!(m.runtime.requires[0].id, NATIVE_8K);
        assert_eq!(m.runtime.requires[0].version, ">=1.0.0 <2.0.0");
        assert!(!m.extensions.contains_key(NATIVE_8K));
    }
    assert!(
        m.files
            .iter()
            .all(|f| f.target == scmod::manifest::Target::SaveFamily)
    );
    let targets = Targets {
        game_data: dir.join("game/SimCityData"),
        saves: dir.join("saves"),
        updates: Default::default(),
    };
    let staging = dir.join("stage");
    for d in [&targets.game_data, &targets.saves, &staging] {
        fs::create_dir_all(d).unwrap()
    }
    let output = dir.join("test.scmod");
    fs::write(&output, archive.into_inner()).unwrap();
    let plan = prepare_archive(
        &output,
        &targets,
        &staging,
        &Default::default(),
        &Default::default(),
    )
    .unwrap();
    install_archive(&plan, &staging, |_| Ok(())).unwrap();
    let mut saved = fs::read_dir(&targets.saves).unwrap();
    let imported = saved.next().unwrap().unwrap().path();
    assert!(saved.next().is_none());
    assert_eq!(
        save_fingerprint(path).unwrap(),
        save_fingerprint(&imported).unwrap()
    );
    assert!(!dir.join("game/SimCity/d3d9.dll").exists());
}
#[test]
fn stock_and_large_save_import_as_distinct_new_regions() {
    for size in [128, 512] {
        let dir = root();
        region(&dir, size);
        roundtrip(&dir, size == 512);
    }
}
#[test]
fn fail_closed_on_incomplete_or_foreign_files() {
    let dir = root();
    region(&dir, 128);
    fs::write(dir.join("secret.txt"), b"private").unwrap();
    assert!(RegionArchive::read(&dir).is_err());
    fs::remove_file(dir.join("secret.txt")).unwrap();
    fs::remove_file(dir.join("1026/state_file_56_1.egb")).unwrap();
    assert!(RegionArchive::read(&dir).is_err());
}
#[test]
#[ignore = "explicit real region fixtures"]
fn real_regions() {
    for (key, big) in [("SDK_TEST_STOCK", false), ("SDK_TEST_8K", true)] {
        roundtrip(Path::new(&std::env::var_os(key).unwrap()), big);
    }
}
