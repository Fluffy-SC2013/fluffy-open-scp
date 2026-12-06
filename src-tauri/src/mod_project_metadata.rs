//! Keep managed project records and authored packaging metadata in sync.
use super::*;

fn manifest_edit(
    root: &Path,
    name: &str,
    description: Option<&str>,
    sync_description: bool,
) -> Result<Option<(Vec<u8>, Vec<u8>)>, ModProjectError> {
    let path = crate::mod_flow::safe_path(root, "package.json")
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    if !path.exists() {
        return Ok(None);
    }
    let before = fs::read(&path)?;
    let mut value: serde_json::Value = serde_json::from_slice(&before)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid project manifest"))?;
    let description = description.unwrap_or("");
    if object.get("name").and_then(|v| v.as_str()) == Some(name)
        && (!sync_description
            || object
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                == description)
    {
        return Ok(None);
    }
    object.insert("name".into(), serde_json::json!(name));
    if sync_description {
        object.insert("description".into(), serde_json::json!(description));
    }
    let after = serde_json::to_vec_pretty(&value)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(Some((before, after)))
}

fn write_manifest(root: &Path, bytes: &[u8]) -> Result<(), ModProjectError> {
    crate::atomic_fs::write_atomic(&root.join("package.json"), bytes, true)?;
    Ok(())
}

pub(super) fn save(
    store: &Store,
    root: Option<&Path>,
    previous: &ModProject,
    input: &ModProjectInput,
) -> Result<ModProject, ModProjectError> {
    let source = root.map(|r| r.join(&previous.rel_path));
    let target = root.map(|r| r.join(&input.rel_path));
    let renamed = previous.rel_path != input.rel_path;
    if renamed {
        let from = source.as_ref().ok_or(ModProjectError::RootNotConfigured)?;
        let to = target.as_ref().unwrap();
        if !from.is_dir() {
            return Err(ModProjectError::NotFound);
        }
        if to.exists() {
            return Err(ModProjectError::ProjectExists(input.name.clone()));
        }
    }
    let edit = source
        .as_deref()
        .filter(|r| r.is_dir())
        .map(|r| {
            manifest_edit(
                r,
                &input.name,
                input.description.as_deref(),
                input.description != previous.description,
            )
        })
        .transpose()?
        .flatten();
    if renamed {
        fs::rename(source.as_ref().unwrap(), target.as_ref().unwrap())?;
    }
    let outcome = (|| {
        if let Some((before, after)) = &edit {
            let folder = target.as_ref().unwrap();
            if fs::read(folder.join("package.json"))? != *before {
                return Err(io::Error::other("Project manifest changed").into());
            }
            write_manifest(folder, after)?;
        }
        store
            .mod_project_save(previous.id, input)
            .map_err(ModProjectError::from)
    })();
    if let Err(original) = outcome {
        if let Some((before, after)) = &edit {
            let folder = target.as_ref().unwrap();
            let current = fs::read(folder.join("package.json"))?;
            if current == *after {
                write_manifest(folder, before)?;
            } else if current != *before {
                return Err(io::Error::other(format!(
                    "{original}; project manifest changed during rollback"
                ))
                .into());
            }
        }
        if renamed {
            fs::rename(target.as_ref().unwrap(), source.as_ref().unwrap())?;
        }
        return Err(original);
    }
    outcome
}

/// Repair older managed projects that were renamed without updating package.json.
/// Unmanaged CLI/workspace projects retain their authored metadata.
pub(super) fn sync_for_build(store: &Store, root: &Path) -> Result<(), ModProjectError> {
    let Some(base) = store.studio_config()?.mod_root.map(PathBuf::from) else {
        return Ok(());
    };
    let root = root.canonicalize()?;
    for project in store.mod_project_list()? {
        if base.join(&project.rel_path).canonicalize().ok().as_ref() == Some(&root) {
            if let Some((_, after)) = manifest_edit(&root, &project.name, None, false)? {
                write_manifest(&root, &after)?;
            }
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (PathBuf, Store, ModProject) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("tmp/project-metadata-20261206")
            .join(format!(
                "{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        fs::create_dir_all(root.join("Old/.openscp")).unwrap();
        let store = Store::open(root.join("db.sqlite")).unwrap();
        store
            .set_studio_config(Some(root.to_str().unwrap()), false)
            .unwrap();
        let project = store
            .mod_project_create(&ModProjectInput {
                name: "Old".into(),
                rel_path: "Old".into(),
                group_id: None,
                description: None,
                status: "active".into(),
            })
            .unwrap();
        fs::write(root.join("Old/package.json"),br#"{"name":"Old","version":"1.2.3","author":"Author","description":"Authored detail","distribution":{"id":"org.example.stable","version":"1.2.3"},"custom":{"keep":true}}"#).unwrap();
        fs::write(
            root.join("Old/.openscp/distribution.json"),
            br#"{"id":"org.example.stable"}"#,
        )
        .unwrap();
        (root, store, project)
    }
    fn input() -> ModProjectInput {
        ModProjectInput {
            name: "New".into(),
            rel_path: "New".into(),
            group_id: None,
            description: None,
            status: "released".into(),
        }
    }

    #[test]
    fn rename_synchronizes_manifest_and_record_without_changing_identity_or_authored_fields() {
        let (root, store, old) = fixture();
        let result = save(&store, Some(&root), &old, &input()).unwrap();
        assert_eq!(result.name, "New");
        assert!(!root.join("Old").exists());
        let value: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("New/package.json")).unwrap()).unwrap();
        assert_eq!(value["name"], "New");
        assert_eq!(value["author"], "Author");
        assert_eq!(value["version"], "1.2.3");
        assert_eq!(value["description"], "Authored detail");
        assert_eq!(value["custom"]["keep"], true);
        assert_eq!(value["distribution"]["id"], "org.example.stable");
        assert!(root.join("New/.openscp/distribution.json").is_file());
        assert_eq!(store.mod_project_get(old.id).unwrap().status, "released");
    }
    #[test]
    fn database_failure_restores_folder_and_exact_manifest_bytes() {
        let (root, store, old) = fixture();
        let before = fs::read(root.join("Old/package.json")).unwrap();
        let mut next = input();
        next.group_id = Some(999999);
        assert!(save(&store, Some(&root), &old, &next).is_err());
        assert!(!root.join("New").exists());
        assert_eq!(fs::read(root.join("Old/package.json")).unwrap(), before);
        assert_eq!(store.mod_project_get(old.id).unwrap().name, "Old");
    }
    #[test]
    fn build_repairs_legacy_name_without_replacing_description_or_version() {
        let (root, store, old) = fixture();
        store.mod_project_rename(old.id, "Renamed", "Old").unwrap();
        sync_for_build(&store, &root.join("Old")).unwrap();
        let value: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("Old/package.json")).unwrap()).unwrap();
        assert_eq!(value["name"], "Renamed");
        assert_eq!(value["description"], "Authored detail");
        assert_eq!(value["version"], "1.2.3");
    }
    #[test]
    fn invalid_manifest_prevents_rename_and_record_changes() {
        let (root, store, old) = fixture();
        fs::write(root.join("Old/package.json"), b"bad json").unwrap();
        assert!(save(&store, Some(&root), &old, &input()).is_err());
        assert!(!root.join("New").exists());
        assert_eq!(store.mod_project_get(old.id).unwrap().name, "Old");
    }
}
