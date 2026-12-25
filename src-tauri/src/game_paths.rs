use std::path::{Path, PathBuf};

/// Accept the data folder itself or a mistaken selection of its parent.
/// An arbitrary folder containing mod packages is not a game data source.
pub(crate) fn simcity_data(path: &Path) -> Result<PathBuf, String> {
    for candidate in [path.to_path_buf(), path.join("SimCityData")] {
        if ["SimCity_App.package", "SimCity_Game.package"].iter().any(|name| candidate.join(name).is_file()) {
            return Ok(candidate);
        }
    }
    Err("directories.invalidData".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn community_guidance_simcity_data_resolves_root_and_rejects_userdata_and_unrelated_packages() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("tmp/community-guidance-20261206").join(format!("game-paths-{}",std::process::id()));
        let data=root.join("SimCityData"); let user=root.join("SimCityUserData");
        std::fs::create_dir_all(&data).unwrap();std::fs::create_dir_all(&user).unwrap();
        std::fs::write(data.join("SimCity_Game.package"),b"fixture").unwrap();
        std::fs::write(user.join("mod.package"),b"fixture").unwrap();
        assert_eq!(simcity_data(&root).unwrap(),data);
        assert_eq!(simcity_data(&data).unwrap(),data);
        assert!(simcity_data(&user).is_err());
    }
}
