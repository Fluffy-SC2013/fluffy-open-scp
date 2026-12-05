use super::*;
use std::path::PathBuf;

fn saved(root: &Path) -> Result<Option<(Document, String)>, String> {
    let path = safe_path(root, SCHEMA_PATH)?;
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let document: Document = serde_json::from_slice(&bytes).map_err(|_| "filter_schema_invalid")?;
    model::validate(&document)?;
    Ok(Some((document, digest(&bytes))))
}
fn existing(paths: impl IntoIterator<Item = PathBuf>) -> String {
    paths
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into())
        .unwrap_or_default()
}
pub fn discover(root: &Path, host_app: Option<&Path>, payload: &Json) -> Result<Json, String> {
    let prior = saved(root)?;
    let manifest: Json = serde_json::from_slice(
        &fs::read(safe_path(root, "package.json")?).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if manifest["mod_type"] != "picture_filter" {
        return Err("filter_project_invalid".into());
    }
    let directory = payload["directory"].as_str().filter(|s| !s.is_empty());
    let saved_paths = if directory.is_none() {
        prior.as_ref().and_then(|(d, _)| d.source.paths.clone())
    } else {
        None
    };
    let project_app = manifest
        .pointer("/distribution/deployment_directory")
        .and_then(Json::as_str)
        .map(|s| Path::new(s).join("SimCity_App.package"));
    let app = directory
        .map(|p| existing([Path::new(p).join("SimCity_App.package")]))
        .unwrap_or_else(|| {
            saved_paths
                .as_ref()
                .map(|p| p.app_path.clone())
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| {
                    existing(
                        project_app
                            .into_iter()
                            .chain(host_app.map(Path::to_path_buf)),
                    )
                })
        });
    let data = Path::new(&app).parent().unwrap_or(Path::new(""));
    let installation = data.parent().unwrap_or(Path::new(""));
    let locale = |code: &str| {
        existing([
            installation.join(format!("SimCity/Locale/{code}/Data.package")),
            installation.join(format!("Locale/{code}/Data.package")),
            data.join(format!("Locale/{code}/Data.package")),
        ])
    };
    let paths = saved_paths.unwrap_or_else(|| SourcePaths {
        app_path: app.clone(),
        menu_path: existing([data.join("000_LauncherTweak.package"), PathBuf::from(&app)]),
        en_path: locale("en-us"),
        zh_path: {
            let cn = locale("zh-cn");
            if cn.is_empty() { locale("zh-tw") } else { cn }
        },
    });
    let mut missing = Vec::new();
    for (key, value) in [
        ("appPath", &paths.app_path),
        ("menuPath", &paths.menu_path),
        ("enPath", &paths.en_path),
        ("zhPath", &paths.zh_path),
    ] {
        if value.is_empty() || !Path::new(value).is_file() {
            missing.push(key)
        }
    }
    Ok(
        json!({"paths":paths,"directory":directory.map(str::to_owned).unwrap_or_else(||data.to_string_lossy().into()),"ready":missing.is_empty(),"missing":missing,"documentRevision":prior.as_ref().map(|(_,r)|r),"hasDocument":prior.is_some()}),
    )
}
/// Reconfigure source resources without discarding the authored collection or menu overrides.
pub fn configure(root: &Path, payload: &Json) -> Result<Json, String> {
    let prior = saved(root)?;
    if prior.as_ref().map(|(_, r)| r.as_str()) != payload["documentRevision"].as_str() {
        return Err("filter_project_changed".into());
    }
    let imported = project::import(root, payload)?;
    let mut document: Document = serde_json::from_value(imported["document"].clone())
        .map_err(|_| "filter_schema_invalid")?;
    if let Some((mut previous, _)) = prior {
        for i in 0..21 {
            let old = &previous.source.names[i];
            let edited = &mut previous.original_names[i];
            let new = &document.source.names[i];
            if edited.zh == old.zh {
                edited.zh = new.zh.clone()
            }
            if edited.en == old.en {
                edited.en = new.en.clone()
            }
        }
        previous.source = document.source;
        document = previous;
    }
    project::save(
        root,
        &json!({"documentRevision":payload["documentRevision"],"document":document}),
    )
}
