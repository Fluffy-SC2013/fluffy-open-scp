//! Rebase verified, precompiled archive members onto the selected installation.
use crate::*;
pub const EXTENSION: &str = "org.openscp.bundled-runtime";
pub fn prepare(bundle: &Value, directory: &Path, staging: &Path) -> Result<InstallPlan, String> {
    if bundle["version"] != 1 {
        return Err("unsupported_bundled_runtime".into());
    }
    let mut runtime = bundle["runtime"].clone();
    let member = |value: &Value| -> Result<PathBuf, String> {
        let name = value.as_str().ok_or("Missing bundled member")?;
        if !name.starts_with("payload/runtime/") || name.contains("..") || name.contains('\\') {
            return Err("Invalid bundled member".into());
        }
        let path = staging.join(name);
        check_file(&path)?;
        Ok(path)
    };
    let mut backups = vec![];
    if !runtime.is_null() {
        let candidate = member(&runtime["candidate"])?;
        let baseline = member(&runtime["baselineCandidate"])?;
        runtime = crate::runtime_native::bundled_plan(&runtime, &candidate, &baseline, directory)?;
        if runtime["changed"] == true {
            backups.push(backup(
                PathBuf::from(runtime["executable"].as_str().ok_or("Missing executable")?),
                runtime["sourceSha256"].as_str(),
                runtime["sha256"].as_str().ok_or("Missing runtime hash")?,
            )?);
        }
    }
    let mut ui = bundle["ui"].clone();
    for row in ui.as_array_mut().into_iter().flatten() {
        let name = row["name"].as_str().ok_or("Missing UI name")?.to_owned();
        if ![
            "000_LauncherTweak.package",
            "openscp-panel-runtime-v1.package",
        ]
        .contains(&name.as_str())
        {
            return Err("Invalid shared UI target".into());
        }
        let candidate = member(&row["candidate"])?;
        let bytes = fs::read(&candidate).map_err(error)?;
        if row["sha256"] != digest(&bytes) {
            return Err("Bundled UI hash mismatch".into());
        }
        let target = directory.join(name);
        check_file(&target)?;
        let previous = if target.is_file() {
            Some(digest(&fs::read(&target).map_err(error)?))
        } else {
            None
        };
        if previous.as_deref().is_some_and(|p| {
            Some(p) != row["sha256"].as_str() && Some(p) != row["baseSha256"].as_str()
        }) {
            return Err("shared_runtime_conflict_rebuild_bundle".into());
        }
        backups.push(backup(
            target,
            previous.as_deref(),
            row["sha256"].as_str().unwrap(),
        )?);
        row["candidate"] = json!(candidate);
        row["directory"] = json!(directory);
        row["previousSha256"] = json!(previous);
    }
    let receipt = if !runtime.is_null() {
        let path = directory
            .parent()
            .ok_or("Missing game root")?
            .join(".openscp-map-runtime.json");
        check_file(&path)?;
        let bytes=serde_json::to_vec_pretty(&json!({"format":"openscp.map-runtime/1","executable":runtime["executable"],"sha256":runtime["sha256"],"environments":runtime["environments"]})).map_err(error)?;
        let previous = if path.is_file() {
            Some(digest(&fs::read(&path).map_err(error)?))
        } else {
            None
        };
        backups.push(backup(path.clone(), previous.as_deref(), &digest(&bytes))?);
        Some((path, bytes))
    } else {
        None
    };
    Ok(InstallPlan {
        runtime,
        ui,
        backups,
        receipt,
        game_root: directory.parent().ok_or("Missing game root")?.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_ui_reuses_one_name_and_rejects_unknown_existing_bytes() {
        let root=PathBuf::from(std::env::var_os("TMP").expect("tests require project TMP"))
            .join(format!("bundled-ui-{}",std::process::id()));
        let game=root.join("SimCityData");let staging=root.join("stage");
        fs::create_dir_all(&game).unwrap();fs::create_dir_all(staging.join("payload/runtime")).unwrap();
        let bytes=dbpf::write_uncompressed_overlay(&[]).unwrap();
        let name="openscp-panel-runtime-v1.package";
        fs::write(staging.join("payload/runtime").join(name),&bytes).unwrap();
        let bundle=json!({"version":1,"runtime":null,"ui":[{"name":name,"candidate":format!("payload/runtime/{name}"),"sha256":digest(&bytes)}]});
        let plan=prepare(&bundle,&game,&staging).unwrap();
        transaction(&plan,&staging,||Ok(())).unwrap();
        let plan=prepare(&bundle,&game,&staging).unwrap();
        transaction(&plan,&staging,||Ok(())).unwrap();
        assert_eq!(fs::read_dir(&game).unwrap().count(),1);
        fs::write(game.join(name),b"foreign runtime").unwrap();
        assert!(prepare(&bundle,&game,&staging).is_err());
        assert_eq!(fs::read(game.join(name)).unwrap(),b"foreign runtime");
    }
}
