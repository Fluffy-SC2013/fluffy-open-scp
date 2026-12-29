use super::*;
use crate::asset_build_m1::{M1BuildResult, events};
use std::sync::mpsc::Sender;
pub const SCHEMA_PATH: &str = "schemas/picture_filter/filters.json";
pub(super) fn project(root: &Path) -> Result<Json, String> {
    if root
        .components()
        .any(|p| p.as_os_str().eq_ignore_ascii_case("SimCityData"))
    {
        return Err("filter_project_game_folder".into());
    }
    let m: Json = serde_json::from_slice(
        &fs::read(safe_path(root, "package.json")?).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if m["mod_type"] != "picture_filter" {
        return Err("filter_project_invalid".into());
    }
    Ok(m)
}
pub(super) fn raw(root: &Path) -> Result<Option<Vec<u8>>, String> {
    let path = safe_path(root, SCHEMA_PATH)?;
    match fs::read(path) {
        Ok(b) if b.len() <= 2 * 1024 * 1024 => Ok(Some(b)),
        Ok(_) => Err("filter_schema_invalid".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}
pub(super) fn parse(bytes: &[u8]) -> Result<Document, String> {
    let doc: Document = serde_json::from_slice(bytes).map_err(|_| "filter_schema_invalid")?;
    model::validate(&doc)?;
    Ok(doc)
}
fn view(root: &Path, doc: &Document, revision: Option<String>) -> Result<Json, String> {
    let p = source::open(root, &doc.source)?;
    let bases = doc
        .source
        .textures
        .iter()
        .enumerate()
        .map(|(slot, id)| Ok(json!({"slot":slot,"png":lut::png(&resource(&p,texture(*id))?)?})))
        .collect::<Result<Vec<_>, String>>()?;
    let preview = doc
        .preview
        .as_ref()
        .map(|relative| -> Result<String, String> {
            use base64::Engine;
            let bytes =
                fs::read(safe_path(root, relative)?).map_err(|_| "filter_preview_missing")?;
            if bytes.len() > 16 * 1024 * 1024 {
                return Err("filter_preview_invalid".into());
            }
            Ok(format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            ))
        })
        .transpose()?;
    Ok(json!({"documentRevision":revision,"document":doc,"bases":bases,"preview":preview}))
}
pub fn read(root: &Path) -> Result<Json, String> {
    project(root)?;
    let Some(raw) = raw(root)? else {
        return Ok(json!({"documentRevision":null,"document":null,"bases":[],"preview":null}));
    };
    view(root, &parse(&raw)?, Some(digest(&raw)))
}
pub fn import(root: &Path, payload: &Json) -> Result<Json, String> {
    project(root)?;
    let source = source::capture(root, payload)?;
    let original_names = source.names.clone();
    let doc = Document {
        format: FORMAT.into(),
        version: 1,
        id: digest(
            format!(
                "{}:{}:{}",
                root.display(),
                source.revision,
                events::now_ms()
            )
            .as_bytes(),
        )[..32]
            .into(),
        source,
        original_names,
        entries: vec![],
        preview: None,
    };
    let revision = raw(root)?.map(|b| digest(&b));
    view(root, &doc, revision)
}
pub fn save(root: &Path, payload: &Json) -> Result<Json, String> {
    project(root)?;
    let observed = raw(root)?.map(|b| digest(&b));
    if observed.as_deref() != payload["documentRevision"].as_str() {
        return Err("filter_project_changed".into());
    }
    let doc: Document =
        serde_json::from_value(payload["document"].clone()).map_err(|_| "filter_schema_invalid")?;
    model::validate(&doc)?;
    source::open(root, &doc.source)?;
    if let Some(preview) = &doc.preview {
        let path = safe_path(root, preview)?;
        if !preview.starts_with("assets/picture_filter/") || !path.is_file() {
            return Err("filter_preview_missing".into());
        }
    }
    let bytes = serde_json::to_vec_pretty(&doc).map_err(|e| e.to_string())?;
    let path = safe_path(root, SCHEMA_PATH)?;
    fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    crate::atomic_fs::write_atomic(&path, &bytes, observed.is_some()).map_err(|e| e.to_string())?;
    view(root, &doc, Some(digest(&bytes)))
}
pub fn import_preview(root: &Path, payload: &Json) -> Result<Json, String> {
    project(root)?;
    let path = Path::new(payload["path"].as_str().ok_or("filter_preview_invalid")?);
    if fs::metadata(path)
        .map_err(|_| "filter_preview_invalid")?
        .len()
        > 16 * 1024 * 1024
    {
        return Err("filter_preview_invalid".into());
    }
    let bytes = fs::read(path).map_err(|_| "filter_preview_invalid")?;
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "filter_preview_invalid")?;
    let image = reader.decode().map_err(|_| "filter_preview_invalid")?;
    if image.width() > 8192 || image.height() > 8192 {
        return Err("filter_preview_invalid".into());
    }
    let image = image
        .resize(1600, 1200, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let mut bytes = Vec::new();
    use image::ImageEncoder;
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(
            &image,
            image.width(),
            image.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
    let relative = format!("assets/picture_filter/preview-{}.png", digest(&bytes));
    let target = safe_path(root, &relative)?;
    fs::create_dir_all(target.parent().unwrap()).map_err(|e| e.to_string())?;
    if !target.exists() {
        crate::atomic_fs::write_atomic(&target, &bytes, false).map_err(|e| e.to_string())?;
    }
    use base64::Engine;
    Ok(
        json!({"path":relative,"png":format!("data:image/png;base64,{}",base64::engine::general_purpose::STANDARD.encode(bytes))}),
    )
}
pub fn is_schema(raw: &str) -> bool {
    serde_json::from_str::<Json>(raw)
        .ok()
        .is_some_and(|v| v["$schema"] == FORMAT)
}
pub fn project_schema(root: &Path) -> Result<Option<String>, String> {
    let Ok(m) = fs::read(safe_path(root, "package.json")?) else {
        return Ok(None);
    };
    let m: Json = serde_json::from_slice(&m).map_err(|e| e.to_string())?;
    if m["mod_type"] != "picture_filter" {
        return Ok(None);
    }
    project(root)?;
    let mut raw = raw(root)?.ok_or("filter_save_required")?;
    let mut doc = parse(&raw)?;
    if let Some(upgraded) = source::upgrade(root, &doc.source)? {
        doc.source = upgraded;
        save(root, &json!({"documentRevision":digest(&raw),"document":doc}))?;
        raw = self::raw(root)?.ok_or("filter_save_required")?;
        doc = parse(&raw)?;
    }
    source::open(root, &doc.source)?;
    String::from_utf8(raw).map(Some).map_err(|e| e.to_string())
}
pub fn build(
    root: &Path,
    raw: &str,
    tx: Sender<events::StageEvent>,
) -> Result<M1BuildResult, String> {
    let started = events::now_ms();
    let stage = "filter::package";
    let mut log = Vec::new();
    let mut emit = |e: events::StageEvent| {
        let _ = tx.send(e.clone());
        log.push(e);
    };
    emit(events::started(stage, json!({"schema":SCHEMA_PATH})));
    let outcome: Result<(std::path::PathBuf, String, usize, String), String> = (|| {
        project(root)?;
        let doc = parse(raw.as_bytes())?;
        let entries = compile::entries(root, &doc, &doc.id)?;
        let bytes = write_uncompressed_overlay(&entries).map_err(|e| e.to_string())?;
        let hash = digest(&bytes);
        let path = safe_path(
            root,
            &format!("build/000_0_PictureFilters-{}.package", &hash[..16]),
        )?;
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        if path.exists() {
            if fs::read(&path).map_err(|e| e.to_string())? != bytes {
                return Err("filter_readback_failed".into());
            }
        } else {
            crate::atomic_fs::write_atomic(&path, &bytes, false).map_err(|e| e.to_string())?;
        }
        compile::verify(&path, &entries)?;
        if digest(&fs::read(&path).map_err(|e| e.to_string())?) != hash {
            return Err("filter_readback_failed".into());
        }
        Ok((path, hash, entries.len(), doc.source.revision))
    })();
    let (path, hash, count, source_hash) = match outcome {
        Ok(v) => {
            emit(events::finished(
                stage,
                Json::Null,
                events::now_ms() - started,
            ));
            v
        }
        Err(e) => {
            emit(events::failed(stage, &e, events::now_ms() - started));
            return Err(e);
        }
    };
    let finished = events::now_ms();
    Ok(M1BuildResult {
        requires_panel_runtime: false,
        path,
        schema_hash: digest(raw.as_bytes()),
        build_hash: hash.clone(),
        source_hash,
        sha256: hash,
        resource_count: count,
        delta_mode: true,
        menu_instance: None,
        patched_resources: count,
        scope: "picture_filter",
        scene: Default::default(),
        events: log,
        started_at_ms: started,
        finished_at_ms: finished,
        duration_ms: finished - started,
    })
}
