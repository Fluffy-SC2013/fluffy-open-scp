//! Project-owned distribution artwork, independent from game/menu artwork.
use super::*;
use base64::Engine;
use std::{collections::BTreeMap, io::Read};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Presentation {
    #[serde(default)]
    pub avatar: Option<String>,
    #[serde(default)]
    pub gallery: Vec<scmod::manifest::GalleryImage>,
}

pub(super) fn from_project(project: &Value) -> Result<Presentation, CommandError> {
    serde_json::from_value(json!({"avatar":project.get("avatar"),"gallery":project.get("gallery").cloned().unwrap_or(json!([]))})).map_err(error)
}
fn bytes(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("Mod image exceeds 8 MiB".into());
    }
    Ok(bytes)
}
fn image(root: &Path, relative: &str) -> Result<Vec<u8>, String> {
    if !relative.starts_with("assets/mod/") || !relative.ends_with(".png") {
        return Err("Invalid mod image path".into());
    }
    let bytes = bytes(&crate::mod_flow::safe_path(root, relative)?)?;
    let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let (w, h) = reader.into_dimensions().map_err(|e| e.to_string())?;
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return Err("Mod image must be 1..=4096 px per side".into());
    }
    Ok(bytes)
}
pub(crate) fn validate(root: &Path, p: &Presentation) -> Result<(), CommandError> {
    if p.gallery.len() > 32 {
        return Err(error("mod_gallery_limit"));
    }
    let mut paths = std::collections::BTreeSet::new();
    for entry in &p.gallery {
        if !paths.insert(&entry.path)
            || entry
                .caption
                .iter()
                .any(|(k, v)| k.trim().is_empty() || v.trim().is_empty())
        {
            return Err(error("invalid_mod_gallery"));
        }
        image(root, &entry.path).map_err(error)?;
    }
    if let Some(path) = &p.avatar {
        image(root, path).map_err(error)?;
    }
    Ok(())
}
pub(crate) fn import(root: &Path, payload: &Value) -> Result<Value, String> {
    let source = Path::new(payload["path"].as_str().ok_or("Missing image path")?);
    let bytes = bytes(source)?;
    // Check dimensions before decoding to bound allocation.
    let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let (w, h) = reader.into_dimensions().map_err(|e| e.to_string())?;
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return Err("Mod image must be 1..=4096 px per side".into());
    }
    let png = sc_map::authored_artwork::normalize_png(&bytes)?;
    if png.len() > 8 * 1024 * 1024 {
        return Err("Mod image exceeds 8 MiB".into());
    }
    let relative = format!("assets/mod/{}.png", crate::mod_flow::digest(&png));
    let target = crate::mod_flow::safe_path(root, &relative)?;
    fs::create_dir_all(target.parent().unwrap()).map_err(|e| e.to_string())?;
    crate::atomic_fs::write_atomic(&target, &png, true).map_err(|e| e.to_string())?;
    read(root, &json!({"asset":relative}))
}
pub(crate) fn read(root: &Path, payload: &Value) -> Result<Value, String> {
    let relative = payload["asset"].as_str().ok_or("Missing mod image")?;
    let bytes = image(root, relative)?;
    Ok(
        json!({"asset":relative,"data":format!("data:image/png;base64,{}",base64::engine::general_purpose::STANDARD.encode(bytes))}),
    )
}
pub(super) fn append(
    root: &Path,
    project: &Value,
    spec: &mut Value,
    sources: &mut BTreeMap<String, PathBuf>,
) -> Result<(), CommandError> {
    let p = from_project(project)?;
    validate(root, &p)?;
    let mut paths = std::collections::BTreeSet::new();
    paths.extend(p.avatar.iter().cloned());
    paths.extend(p.gallery.iter().map(|g| g.path.clone()));
    for path in paths {
        let input = crate::mod_flow::safe_path(root, &path).map_err(error)?;
        let bytes = image(root, &path).map_err(error)?;
        spec["files"].as_array_mut().unwrap().push(json!({"path":path,"sha256":scmod::Sha256Digest::of(&bytes),"size":bytes.len(),"kind":"image","role":"mod-presentation","target":"none"}));
        sources.insert(path, input);
    }
    if let Some(avatar) = p.avatar {
        spec["avatar"] = json!(avatar);
    }
    spec["gallery"] = json!(p.gallery);
    for key in ["description", "name"] {
        if let Some(value) = project.get(key) {
            if let Some(text) = value.as_str().filter(|s| !s.trim().is_empty()) {
                spec[key] = json!({"zh-CN":text,"en-US":text});
            } else if value.is_object() {
                spec[key] = value.clone();
            }
        }
    }
    if let Some(authors) = project.get("authors").and_then(Value::as_array) {
        spec["authors"] = json!(authors);
    } else if let Some(author) = project.get("author") {
        if let Some(name) = author.as_str().filter(|s| !s.trim().is_empty()) {
            spec["authors"] = json!([{"name":name}]);
        } else if author["name"].is_string() {
            spec["authors"] = json!([{"name":author["name"]}]);
        }
    }
    if let Some(license) = project.get("license").filter(|v| v.is_string()) {
        spec["license"] = license.clone();
    }
    Ok(())
}
