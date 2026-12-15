use sc_launch::*;
use std::{env, ffi::OsString, path::PathBuf};

fn intent() -> LaunchIntent {
    let exe = env::current_exe().unwrap();
    LaunchIntent::new(exe, env::current_dir().unwrap(), vec![]).unwrap()
}

#[test]
fn renamed_entries_preserve_installation_args_and_cwd() {
    let base = env::current_dir().unwrap();
    for install in ["城市 A", "城市 B"] {
        let dir = base.join(install);
        let exe = dir.join("任意 名称.exe");
        let args = vec![
            OsString::from("x & y"),
            OsString::from("-loadBox"),
            OsString::from("23"),
        ];
        let cmd = LaunchIntent::new(exe.clone(), base.clone(), args.clone())
            .unwrap()
            .command();
        assert_eq!(cmd.get_program(), exe);
        assert_eq!(cmd.get_current_dir(), Some(base.as_path()));
        assert!(cmd.get_args().eq(args.iter()));
        assert!(LaunchPlan::direct(exe, Target::MainMenu, Options::default()).is_err());
    }
    assert!(LaunchIntent::new(PathBuf::from("relative"), base, vec![]).is_err());
}

#[test]
fn distinguish_host_image_and_runtime() {
    let evidence = RuntimeEvidence {
        process_arch: Some(Architecture::X86),
        graphics: Some("D3D9".into()),
        build: Some("community".into()),
        libraries: [("renderer".into(), "3.2".into())].into(),
        ..Default::default()
    };
    let f = intent().inspect(evidence.clone());
    assert_eq!(f.host_os, env::consts::OS);
    assert_eq!(f.evidence, evidence);
    #[cfg(all(target_arch = "x86_64", target_os = "windows"))]
    assert_eq!(f.image_arch, Some(Architecture::X64));
    let dir = env::current_dir().unwrap();
    let unknown = LaunchIntent::new(dir.join("SimCity.exe"), dir, vec![])
        .unwrap()
        .inspect(Default::default());
    assert_eq!(unknown.image_arch, None);
    assert_eq!(unknown.evidence, RuntimeEvidence::default());
}
