use sc_launch::{BoxId, Error, LaunchPlan, OfficialClientUri, Options, Target};
use std::{ffi::OsStr, path::PathBuf};
fn executable() -> PathBuf {
    std::env::current_dir()
        .unwrap()
        .join("游戏 安装")
        .join("SimCity")
        .join("SimCity.exe")
}
#[test]
fn plans_preserve_executable_working_directory_and_argument_boundaries() {
    let exe = executable();
    let id = BoxId::try_from(18).unwrap();
    let plan = LaunchPlan::direct(
        &exe,
        Target::LoadBox(id),
        Options {
            no_updates: true,
            user_id: Some(123),
        },
    )
    .unwrap();
    let command = plan.command();
    assert_eq!(command.get_program(), exe.as_os_str());
    assert_eq!(command.get_current_dir(), exe.parent());
    assert_eq!(
        command.get_args().collect::<Vec<_>>(),
        ["-noUpdates", "-userID", "123", "-loadBox", "18"].map(OsStr::new)
    );
    assert_eq!(plan.target(), Target::LoadBox(id));
    let protocol = LaunchPlan::direct(&exe, Target::ProtocolBox(id), Options::default()).unwrap();
    assert_eq!(
        protocol.args().collect::<Vec<_>>(),
        [OsStr::new("gb:loadbox/18")]
    );
    let main = LaunchPlan::direct(exe, Target::MainMenu, Options::default()).unwrap();
    assert_eq!(main.args().len(), 0);
}
#[test]
fn rejects_ambiguous_identifiers_and_non_game_paths_without_spawning() {
    assert!(matches!(BoxId::try_from(0), Err(Error::InvalidBoxId)));
    assert!(BoxId::try_from(u64::from(u32::MAX) + 1).is_err());
    assert_eq!(
        BoxId::try_from(u64::from(u32::MAX)).unwrap().get(),
        u32::MAX
    );
    for path in [
        PathBuf::from("SimCity.exe"),
        executable().with_file_name("_Loader.exe"),
        executable().with_file_name("run.bat"),
    ] {
        assert!(LaunchPlan::direct(path, Target::MainMenu, Options::default()).is_err());
    }
    assert_eq!(
        OfficialClientUri::new("DR:1234").unwrap().as_str(),
        "Origin://launchgame/DR:1234"
    );
    for id in ["", "123?x=y", "123/../../x", "123\0", "123&foo"] {
        assert!(OfficialClientUri::new(id).is_err());
    }
}
