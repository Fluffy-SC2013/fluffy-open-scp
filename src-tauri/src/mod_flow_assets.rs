//! Project-local asset inputs. Native package passthrough preserves every TGI;
//! edited/foreign geometry stays a draft until the RW4 compiler is available.
use super::*;
use crate::blender_service;
use base64::Engine;

/// P2 地面贴图持久化:前端 base64 → 项目内文件(与 read-asset 对称)。
/// 资产编辑器的 lot 地面 = mask raster 驱动;贴图此前只活在会话里,
/// sourceLot.packageId 跨运行失效后冷启动首开地面即消失(2026-11-04
/// 用户实测)。白名单扩展名 + 8 MiB 上限 + safe_path 防穿越。
pub(super) fn write_asset(root: &Path, payload: &Value) -> Result<Value, String> {
    let relative = payload["asset"].as_str().ok_or("Missing asset path")?;
    let data = payload["data"].as_str().ok_or("Missing asset data")?;
    let lower = relative.to_ascii_lowercase();
    if !lower.ends_with(".png") && !lower.ends_with(".jpg") && !lower.ends_with(".rgba") {
        return Err("Only png/jpg/rgba assets are writable".into());
    }
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .map_err(|e| format!("invalid base64: {e}"))?;
    // lot_paint.py::export_resolution reaches 2048: RGBA selectors need 16MiB.
    // Keep the existing limit for all other assets, including alternate paths.
    let limit_mib = match relative {
        "assets/lot/authored/mask.rgba" | "assets/lot/authored/edit.rgba" | "assets/lot/mask.rgba" => 16,
        // Lossless PNG encoder uses stored DEFLATE: allow scanlines/headers.
        "assets/lot/mask.png" | "assets/lot/albedo.png" => 17,
        _ => 8,
    };
    if bytes.len() > limit_mib * 1024 * 1024 {
        return Err(format!("Asset exceeds {limit_mib} MiB"));
    }
    let path = super::safe_path(root, relative)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({
        "asset": relative,
        "bytes": bytes.len(),
    }))
}

/// 菜单图片预览读取项目绑定的路径，旧调用按类型查找默认文件。
pub(super) fn read_menu_image(root: &Path, payload: &Value) -> Result<Value, String> {
    let kind = payload["kind"].as_str().unwrap_or("icon");
    let default = match kind {
        "icon" => "assets/images/menu-icon.png",
        "marquee" => "assets/images/menu-marquee.jpg",
        _ => return Err("Unknown menu image kind".into()),
    };
    let mut relative = payload["asset"].as_str().unwrap_or(default);
    let mut path = safe_path(root, relative)?;
    if payload["asset"].is_null() && kind == "marquee" && !path.is_file() {
        relative = "assets/images/menu-marquee.png";
        path = safe_path(root, relative)?;
    }
    if !path.is_file() {
        return Ok(json!({ "asset": relative, "data": serde_json::Value::Null }));
    }
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mime = match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" if kind == "marquee" => "image/jpeg",
        _ => return Err("Unsupported menu image format".into()),
    };
    let image = describe(root, relative)?;
    let encoded = image["base64"].as_str().ok_or("Missing menu image data")?;
    Ok(json!({
        "asset": relative,
        "data": format!("data:{mime};base64,{encoded}"),
    }))
}

// Use separate assets for new crops so an unsaved replacement cannot change
// the image referenced by the saved recipe. Keep legacy path imports readable.
fn cropped_map_image(kind: &str, encoded: &str) -> Result<(String, Vec<u8>), String> {
    if encoded.len() > 8 * 1024 * 1024 {
        return Err("Cropped map image too large".into());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded).map_err(|e| e.to_string())?;
    map_image_bytes(kind, &bytes)
}

pub(super) fn map_image_bytes(kind: &str, bytes: &[u8]) -> Result<(String, Vec<u8>), String> {
    let (stem, size) = match kind {
        "thumb" => ("region-thumb", (640, 400)),
        "loadingBackdrop" => ("loading-backdrop", (1280, 720)),
        "browseSellSheet" => ("browse-sell-sheet", (1280, 720)),
        _ => return Err("Unknown map image kind".into()),
    };
    if bytes.len() > 6 * 1024 * 1024 {
        return Err("Cropped map image too large".into());
    }
    let dimensions = image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png)
        .into_dimensions().map_err(|e| e.to_string())?;
    if dimensions != size {
        return Err(format!("Expected {}x{} map image", size.0, size.1));
    }
    let png = sc_map::authored_artwork::normalize_png(&bytes)?;
    let hash = digest(&png);
    Ok((format!("assets/maps/images/{stem}-{}.png", &hash[..24]), png))
}

#[cfg(test)]
#[test]
fn cropped_map_image_checks_dimensions_before_import() {
    let sample = |w, h| {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(w, h).write_to(&mut out, image::ImageFormat::Png).unwrap();
        base64::engine::general_purpose::STANDARD.encode(out.into_inner())
    };
    let card = sample(640, 400);
    let wide = sample(1280, 720);
    assert!(cropped_map_image("thumb", &wide).is_err());
    assert!(cropped_map_image("thumb", "invalid").is_err());
    assert!(cropped_map_image("loadingBackdrop", &card).is_err());
    assert!(cropped_map_image("thumb", &card).unwrap().0.starts_with("assets/maps/images/region-thumb-"));
    for kind in ["loadingBackdrop", "browseSellSheet"] {
        let (_, png) = cropped_map_image(kind, &wide).unwrap();
        assert_eq!(image::load_from_memory(&png).unwrap().width(), 1280);
    }
}

pub(super) fn import_map_image(root: &Path, payload: &Value) -> Result<Value, String> {
    if let Some(data) = payload["croppedPng"].as_str() {
        let (relative, png) = cropped_map_image(payload["kind"].as_str().unwrap_or(""), data)?;
        let target = safe_path(root, &relative)?;
        fs::create_dir_all(target.parent().unwrap()).map_err(|e| e.to_string())?;
        crate::atomic_fs::write_atomic(&target, &png, true).map_err(|e| e.to_string())?;
        return Ok(json!({ "asset": relative }));
    }
    let source = PathBuf::from(payload["path"].as_str().ok_or("Missing source path")?);
    if fs::metadata(&source).map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024 {
        return Err("Map image exceeds 32 MiB".into());
    }
    let relative = match payload["kind"].as_str().unwrap_or("") {
        "loadingBackdrop" => "assets/maps/images/loading-backdrop.png",
        "browseSellSheet" => "assets/maps/images/browse-sell-sheet.png",
        "thumb" => "assets/maps/images/region-thumb.png",
        _ => return Err("Unknown map image kind".into()),
    };
    let bytes = fs::read(&source).map_err(|e| e.to_string())?;
    let png = sc_map::authored_artwork::normalize_png(&bytes)?;
    let target = safe_path(root, relative)?;
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    crate::atomic_fs::write_atomic(&target, &png, true).map_err(|e| e.to_string())?;
    Ok(json!({ "asset": relative }))
}

pub(super) fn read_map_image(root: &Path, payload: &Value) -> Result<Value, String> {
    let relative = payload["asset"].as_str().ok_or("Missing map image path")?;
    let path = safe_path(root, relative)?;
    if !path.is_file() {
        return Ok(json!({ "data": serde_json::Value::Null }));
    }
    let image = describe(root, relative)?;
    let encoded = image["base64"].as_str().ok_or("Missing map image data")?;
    Ok(json!({ "data": format!("data:image/png;base64,{encoded}") }))
}

/// 菜单图标保留 PNG，背景图统一转成 JPG，重传覆盖固定文件。
pub(super) fn import_menu_image(root: &Path, payload: &Value) -> Result<Value, String> {
    let source = PathBuf::from(payload["path"].as_str().ok_or("Missing source path")?);
    let kind = payload["kind"].as_str().unwrap_or("icon");
    if fs::metadata(&source).map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024 {
        return Err("Menu image exceeds 32 MiB".into());
    }
    let extension = source
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut relative = match (kind, extension.as_str()) {
        ("icon", "png") => "assets/images/menu-icon.png".to_string(),
        ("marquee", "png") | ("marquee", "jpg") | ("marquee", "jpeg") => {
            "assets/images/menu-marquee.jpg".to_string()
        }
        _ => return Err("Menu icon must be PNG; marquee must be PNG or JPG".into()),
    };
    let mut bytes = fs::read(&source).map_err(|e| e.to_string())?;
    // rollover 要求 JPG：任意格式读入 → RGB 重编码（85 质量）。图标保持 PNG 原样。
    if kind == "marquee" {
        let image = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
        let mut jpg: Vec<u8> = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 85)
            .encode_image(&image::DynamicImage::ImageRgb8(image.to_rgb8()))
            .map_err(|e| e.to_string())?;
        bytes = jpg;
    }
    if payload["contentAddressed"] == true {
        relative = format!("assets/images/road-{kind}-{}.{}", digest(&bytes),
            if kind == "icon" { "png" } else { "jpg" });
    }
    let target = safe_path(root, &relative)?;
    fs::create_dir_all(target.parent().unwrap()).map_err(|e| e.to_string())?;
    crate::atomic_fs::write_atomic(&target, &bytes, true).map_err(|e| e.to_string())?;
    describe(root, &relative)
}

pub(super) fn import(root: &Path, payload: &Value, blend_atlas: Option<&Path>) -> Result<Value, String> {
    let source = PathBuf::from(payload["path"].as_str().ok_or("Missing source path")?);
    if fs::metadata(&source).map_err(|e| e.to_string())?.len() > 128 * 1024 * 1024 {
        return Err("Asset exceeds 128 MiB".into());
    }
    let extension = source
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if extension == "blend" {
        return import_blend(root, &source, blend_atlas);
    }
    if ![
        "package", "glb", "lotm", "png", "jpg", "jpeg", "json", "rw4", "dds",
    ]
    .contains(&extension.as_str())
    {
        return Err("Unsupported asset format".into());
    }
    let bytes = fs::read(&source).map_err(|e| e.to_string())?;
    if extension == "package" {
        dbpf::Package::open(&source).map_err(|e| e.to_string())?;
    }
    let folder = if ["png", "jpg", "jpeg", "dds", "json"].contains(&extension.as_str()) {
        "textures"
    } else {
        "models"
    };
    let relative = format!("assets/{folder}/{}.{}", digest(&bytes), extension);
    let target = safe_path(root, &relative)?;
    fs::create_dir_all(target.parent().unwrap()).map_err(|e| e.to_string())?;
    if !target.exists() {
        crate::atomic_fs::write_atomic(&target, &bytes, false).map_err(|e| e.to_string())?;
    }
    describe(root, &relative)
}

/// Read the Blend file with Blender and convert it to LOTM with Rust.
fn import_blend(root: &Path, source: &Path, blend_atlas: Option<&Path>) -> Result<Value, String> {
    let atlas_extension = crate::blend_native::atlas_extension::AtlasExtension::read(source)?;
    let mut cache_key = blend_cache_key(source)?;
    if let Some(extension) = &atlas_extension {
        cache_key.push('-');
        cache_key.push_str(&extension.fingerprint);
    }
    if let Some(mut cached) = read_blend_cache(root, &cache_key) {
        cached["cache"] = json!("hit");
        crate::blend_native::trace::emit(
            "cache_hit",
            json!({
                "asset": cached.get("asset").cloned().unwrap_or(Value::Null),
                "source": cached.get("source").cloned().unwrap_or(Value::Null),
            }),
        );
        return Ok(cached);
    }
    crate::blend_native::trace::emit(
        "import_start",
        json!({
            "source": source.display().to_string(),
            "blend_bytes": fs::metadata(source).map(|meta| meta.len()).unwrap_or(0),
            "cache_key": cache_key,
        }),
    );
    let atlas = blend_atlas
        .filter(|path| path.join("catalog.json").is_file())
        .ok_or("blend_atlas_missing")?;
    crate::blend_native::trace::emit(
        "atlas_found",
        json!({ "path": atlas.display().to_string() }),
    );
    let temp = root.join(".openscp-blend-import");
    // Previous failed imports leave this dir around; wipe so extract/bundle
    // writes never collide with stale temps (Windows os error 183).
    let _ = fs::remove_dir_all(&temp);
    fs::create_dir_all(&temp).map_err(|e| e.to_string())?;
    let lotm_bytes = match blender_service::export_native_rust(&atlas, source, &temp, atlas_extension) {
        Ok(bytes) => {
            crate::blend_native::trace::emit("native_ok", json!({ "lotm_bytes": bytes.len() }));
            bytes
        }
        Err(detail) => {
            crate::blend_native::trace::emit(
                "native_failed",
                json!({ "kind": "native-rust", "detail": detail }),
            );
            return Err(format!("原生导出失败：{detail}"));
        }
    };
    let mut result = import_native_bundle(root, lotm_bytes)?;
    match crate::blend_scene::initialize(root, source, &temp) {
        Ok(scene) => result["scene"] = scene,
        Err(detail) => result["sceneError"] = json!(detail),
    }
    let _ = fs::remove_dir_all(&temp);
    if result["sceneError"].is_null() {
        if let Err(detail) = write_blend_cache(root, &cache_key, &result) {
            result["sceneError"] = json!(detail);
        }
    }
    Ok(result)
}

// Older exports could flatten authored cutout faces into opaque walls.
const BLEND_CACHE_VERSION: &str = "openscp.blender.2026-12-17.native-lights";

fn blend_cache_key(source: &Path) -> Result<String, String> {
    let bytes = fs::read(source).map_err(|error| error.to_string())?;
    Ok(format!("{}-{}", BLEND_CACHE_VERSION, digest(&bytes)))
}

fn blend_cache_dir(root: &Path, key: &str) -> PathBuf {
    root.join(".openscp-blend-cache").join(key)
}

fn read_blend_cache(root: &Path, key: &str) -> Option<Value> {
    let path = blend_cache_dir(root, key).join("result.json");
    let result: Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    let asset = result.get("asset")?.as_str()?;
    if result["source"] != "blend-native"
        || result["nativeAdapter"]["status"] != "native-rust"
        || result["lotm"].as_str() != Some(asset)
    {
        return None;
    }
    if !safe_path(root, asset).ok()?.is_file() {
        return None;
    }
    if !safe_path(root, result["scene"]["asset"].as_str()?).ok()?.is_file() {
        return None;
    }
    Some(result)
}

fn write_blend_cache(root: &Path, key: &str, result: &Value) -> Result<(), String> {
    let dir = blend_cache_dir(root, key);
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let bytes = serde_json::to_vec_pretty(result).map_err(|error| error.to_string())?;
    // replace=true: cache miss after deleting the LOTM still leaves result.json;
    // create-new then surfaces Windows os error 183 and blocks every re-import.
    crate::atomic_fs::write_atomic(&dir.join("result.json"), &bytes, true)
        .map_err(|error| error.to_string())
}

/// Persist the Rust exporter's LOTM as the project model.
fn import_native_bundle(root: &Path, lotm_bytes: Vec<u8>) -> Result<Value, String> {
    let lotm_bytes = lotm_bytes;
    let document = crate::asset_build_m1::lotm::parse(&lotm_bytes).map_err(|error| {
        crate::blend_native::trace::emit(
            "lotm_invalid",
            json!({ "bytes": lotm_bytes.len(), "detail": error }),
        );
        format!("导出器产出的 LOTM 无效：{error}")
    })?;
    let lotm_relative = format!("assets/models/{}.lotm", digest(&lotm_bytes));
    let target = safe_path(root, &lotm_relative)?;
    fs::create_dir_all(target.parent().unwrap()).map_err(|e| e.to_string())?;
    // Same digest ⇒ same bytes; replace keeps re-imports idempotent.
    crate::atomic_fs::write_atomic(&target, &lotm_bytes, true).map_err(|e| e.to_string())?;
    let mut uv_kinds: Vec<u8> = document
        .mesh_material
        .iter()
        .map(|item| item.uv_kind)
        .collect();
    uv_kinds.sort_unstable();
    uv_kinds.dedup();
    crate::blend_native::trace::emit(
        "lotm_persisted",
        json!({
            "asset": lotm_relative,
            "bytes": lotm_bytes.len(),
            "sha256": digest(&lotm_bytes),
            "meshes": document.meshes.len(),
            "materials": document.materials.len(),
            "uv_kinds": uv_kinds,
        }),
    );
    Ok(json!({
        "asset": lotm_relative,
        "lotm": lotm_relative,
        "source": "blend-native",
        "nativeAdapter": {"status": "native-rust"}
    }))
}

pub(super) fn describe(root: &Path, relative: &str) -> Result<Value, String> {
    let path = safe_path(root, relative)?;
    let size = fs::metadata(&path).map_err(|e| e.to_string())?.len();
    if size > 128 * 1024 * 1024 {
        return Err("Asset exceeds 128 MiB".into());
    }
    if path.extension().is_some_and(|s| s == "package") {
        let package = dbpf::Package::open(&path).map_err(|e| e.to_string())?;
        let resources: Vec<_> = package
            .entries()
            .iter()
            .map(|e| {
                json!({
                    "typeId":e.id.type_id,"group":e.id.group,"instance":e.id.instance
                })
            })
            .collect();
        return Ok(json!({"asset":relative,"path":path,"size":size,"resources":resources}));
    }
    let bytes = fs::read(&path).map_err(|e| e.to_string())?;
    Ok(
        json!({"asset":relative,"path":path,"size":size,"base64":base64::engine::general_purpose::STANDARD.encode(bytes)}),
    )
}

pub(super) fn validate(root: &Path, schema: &Schema) -> Option<&'static str> {
    let file = schema.config["asset"].as_str().unwrap_or("");
    if schema.kind == "texture-input" {
        if !schema.config["document"].as_str().unwrap_or("").is_empty() {
            return Some("rasterEditor.buildUnsupported");
        }
        return if file.is_empty() || safe_path(root, file).is_ok_and(|p| p.is_file()) {
            None
        } else {
            Some("Texture input is missing")
        };
    }
    if !file.ends_with(".package") {
        return Some("模型草稿可预览；构建目前需要原生 .package，GLB/LOTM → RW4 编译尚未接入");
    }
    if !schema.config["document"].as_str().unwrap_or("").is_empty() {
        return Some(
            "Property schema 已保存；编辑后的 Property/RW4 编译尚未接入，不能按未编辑原包构建",
        );
    }
    if safe_path(root, file)
        .ok()
        .and_then(|p| dbpf::Package::open(p).ok())
        .is_none()
    {
        return Some("Select a valid native asset package");
    }
    None
}

pub(super) fn validate_links(
    schemas: &[Schema],
    deps: &BTreeMap<String, Vec<String>>,
    out: &mut Vec<Diagnostic>,
) {
    for building in schemas.iter().filter(|s| s.kind == "building-asset") {
        for slot in 0..6 {
            let key = format!("slot{slot}");
            let source = building.config[&key].as_str().unwrap_or("");
            let input = schemas
                .iter()
                .find(|s| s.id == source && s.kind == "texture-input");
            if input.is_none()
                || !deps
                    .get(&building.id)
                    .is_some_and(|v| v.iter().any(|id| id == source))
            {
                diagnostic(
                    out,
                    Some(&building.id),
                    "slot",
                    &format!("{key} must connect to a texture input"),
                );
            } else if !input.unwrap().config["asset"]
                .as_str()
                .unwrap_or("")
                .is_empty()
            {
                diagnostic(
                    out,
                    Some(&building.id),
                    "compile",
                    "贴图预览已绑定；替换材质槽的 RW4 写回尚未接入，禁止静默忽略贴图构建",
                );
            }
        }
    }
}

#[cfg(test)]
mod raster_draft_tests {
    use super::*;

    #[test]
    fn authored_ground_precision_storage_is_bounded_and_path_scoped() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent().unwrap().join("tmp/lot-precision-20261205")
            .join(format!("storage-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let bytes = vec![128u8; 2048 * 2048 * 4];
        let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
        let result = write_asset(&root, &json!({
            "asset": "assets/lot/authored/mask.rgba", "data": data,
        })).unwrap();
        assert_eq!(result["bytes"], bytes.len());
        assert_eq!(fs::read(root.join("assets/lot/authored/mask.rgba")).unwrap(), bytes);
        for asset in ["assets/lot/authored/edit.rgba", "assets/lot/mask.rgba", "assets/lot/mask.png", "assets/lot/albedo.png"] {
            write_asset(&root, &json!({"asset":asset, "data":data})).unwrap();
        }
        assert!(write_asset(&root, &json!({"asset":"other.rgba", "data":data}))
            .unwrap_err().contains("8 MiB"));
        let oversized = base64::engine::general_purpose::STANDARD.encode(vec![0u8; bytes.len() + 1]);
        assert!(write_asset(&root, &json!({"asset":"assets/lot/authored/edit.rgba", "data":oversized}))
            .unwrap_err().contains("16 MiB"));
        assert!(write_asset(&root, &json!({"asset":"assets/lot/authored/mask.rgba", "data":oversized}))
            .unwrap_err().contains("16 MiB"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn raster_schema_cannot_be_silently_omitted_from_a_build() {
        let mut schema: Schema = serde_json::from_value(json!({
            "schema_version": 1, "id": "texture-input-1", "kind": "texture-input",
            "config": { "asset": "", "slot": 0, "document": "{\"format\":\"openscp.raster\"}" }
        }))
        .unwrap();
        assert_eq!(
            validate(Path::new("."), &schema),
            Some("rasterEditor.buildUnsupported")
        );
        schema.config["document"] = json!("");
        assert!(validate(Path::new("."), &schema).is_none());
    }
}

#[cfg(test)]
mod native_import_tests {
    use super::*;

    /// Manual end-to-end check of the .blend → LOTM path.
    ///
    /// ```text
    /// OPENSCP_TEST_BLEND=<file.blend> \
    /// cargo test -p fluffy-open-scp native_blend_import_writes_lotm_only -- --ignored
    /// ```
    #[test]
    #[ignore = "requires Blender and the staged atlas data"]
    fn native_blend_import_writes_lotm_only() {
        let source =
            std::env::var("OPENSCP_TEST_BLEND").expect("set OPENSCP_TEST_BLEND to a .blend file");
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "native-import-test-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        fs::create_dir_all(&root).unwrap();
        let atlas = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/blend-atlas");
        let payload = json!({ "path": source });
        let result = import(&root, &payload, Some(&atlas)).expect("native import");
        let asset = result["asset"].as_str().expect("asset");
        assert!(asset.ends_with(".lotm"), "asset must be LOTM: {asset}");
        assert_eq!(result["source"], "blend-native");
        assert_eq!(result["nativeAdapter"]["status"], "native-rust");
        let bytes = fs::read(root.join(asset)).unwrap();
        crate::asset_build_m1::lotm::parse(&bytes).expect("valid LOTM container");
        assert_eq!(import(&root, &payload, Some(&atlas)).unwrap()["cache"], "hit");
        fs::remove_file(root.join(asset)).unwrap();
        let reimported = import(&root, &payload, Some(&atlas)).unwrap();
        assert_eq!(reimported["asset"], asset);
        assert!(reimported.get("cache").is_none());
        assert_eq!(fs::read(root.join(asset)).unwrap(), bytes);
        // Byte hashes intentionally not compared: the native pipeline's PNG
        // compression level differs from the plug-in's zlib-6.  Structure is
        // verified above; visual parity is covered by tmp/final samples.
        let models = fs::read_dir(root.join("assets/models")).unwrap();
        assert!(
            models
                .flatten()
                .all(|entry| !entry.file_name().to_string_lossy().ends_with(".glb")),
            "the project must not contain a GLB model"
        );
        let _ = fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod full_scene_acceptance {
    use super::*;
    #[test]
    #[ignore = "requires Blender, staged atlas and OPENSCP_TEST_BLEND pointing to Oracle v006 site"]
    fn oracle_native_lights() {
        let root = std::env::temp_dir().join(format!("oracle-lights-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let atlas = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/blend-atlas");
        let payload = json!({"path": std::env::var("OPENSCP_TEST_BLEND").unwrap()});
        let result = import(&root, &payload, Some(&atlas)).unwrap();
        assert_eq!(result["sceneError"], Value::Null);
        let scene = &result["scene"]["document"];
        assert_eq!(scene["errors"], json!([]));
        let units = scene["units"].as_array().unwrap();
        assert_eq!(units.len(), 14);
        for (kind, count) in [("Line", 10), ("Spot", 4)] {
            assert_eq!(units.iter().filter(|u| u["lightType"] == kind).count(), count);
        }
        assert!(units.iter().all(|u| u["cullDistance"] == "Max"));
        assert_eq!(scene["lot"]["meta"]["format"], "openscp.lot-ground");
        assert_eq!(scene["lot"]["meta"]["width"], 512);
        let bytes = fs::read(root.join(result["asset"].as_str().unwrap())).unwrap();
        crate::asset_build_m1::lotm::parse(&bytes).unwrap();
        let cached = import(&root, &payload, Some(&atlas)).unwrap();
        assert_eq!(cached["cache"], "hit");
        assert_eq!(cached["scene"]["asset"], result["scene"]["asset"]);
        println!("Oracle scene: {}", root.display());
    }

    #[test]
    #[ignore = "requires Blender and user acceptance blend"]
    fn full_elements_blend_scene() {
        let root=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/full-elements-acceptance");
        fs::create_dir_all(&root).unwrap();
        let atlas=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/blend-atlas");
        let source=std::env::var("OPENSCP_TEST_BLEND").unwrap();
        let result=import(&root,&json!({"path":source}),Some(&atlas)).unwrap();
        assert!(result["sceneError"].is_null(),"{result}");
        let scene=&result["scene"]["document"];
        assert_eq!(scene["errors"],json!([]),"{scene}");
        let units=scene["units"].as_array().unwrap();
        for (kind,count) in [("light",31),("prop",8),("effect",1)] {
            assert_eq!(units.iter().filter(|u|u["kind"]==kind).count(),count,"{kind}");
        }
        assert_eq!(scene["lot"]["meta"]["format"],"openscp.lot-ground");
        assert!(root.join(result["asset"].as_str().unwrap()).is_file());
        assert!(root.join(result["scene"]["asset"].as_str().unwrap()).is_file());
        let cached=import(&root,&json!({"path":std::env::var("OPENSCP_TEST_BLEND").unwrap()}),Some(&atlas)).unwrap();
        assert_eq!(cached["cache"],"hit");
        assert_eq!(cached["scene"]["asset"], result["scene"]["asset"]);
        let cached_units = cached["scene"]["document"]["units"].as_array().unwrap();
        assert_eq!(cached_units.len(), units.len());
        for (before, after) in units.iter().zip(cached_units) {
            assert_eq!(before["kind"], after["kind"]);
            for (a,b) in before["transform"]["matrix"].as_array().unwrap().iter().zip(after["transform"]["matrix"].as_array().unwrap()) {
                assert!((a.as_f64().unwrap()-b.as_f64().unwrap()).abs()<1e-10);
            }
        }
        println!("ACCEPTANCE {} lights=31 props=8 effects=1 lot=1 cache=hit",root.display());
    }
}

#[cfg(test)]
#[test]
fn annex_import_set() {
    let Some(directory) = std::env::var_os("OPENSCP_ANNEX_BLEND_DIR") else { return };
    let root = PathBuf::from(std::env::var_os("OPENSCP_ANNEX_IMPORT_ROOT").unwrap());
    fs::create_dir_all(&root).unwrap();
    let atlas = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/blend-atlas");
    let mut paths = Vec::new();
    for item in fs::read_dir(directory).unwrap() {
        let source = item.unwrap().path();
        if source.extension().is_some_and(|s| s.eq_ignore_ascii_case("blend")) {
            paths.push(source);
        }
    }
    paths.sort();
    assert!(!paths.is_empty());
    let mut catalog = serde_json::Map::new();
    for source in paths {
        let name = source.file_stem().unwrap().to_str().unwrap();
        let result = import(&root, &json!({"path": source}), Some(&atlas)).unwrap();
        assert_eq!(result["sceneError"], Value::Null, "{name}");
        assert_eq!(result["scene"]["document"]["errors"], json!([]), "{name}");
        let bytes = fs::read(root.join(result["asset"].as_str().unwrap())).unwrap();
        crate::asset_build_m1::lotm::parse(&bytes).unwrap();
        println!("{} {} {}", name, result["asset"], result["scene"]["asset"]);
        catalog.insert(name.to_owned(), json!({"model": result["asset"], "scene":result["scene"]["asset"]}));
        fs::write(root.join("imported.json"), serde_json::to_vec_pretty(&catalog).unwrap()).unwrap();
    }
}

pub(super) fn create_annex(root: &Path, payload: &Value) -> Result<Value, String> {
    let id = payload["id"].as_str().ok_or("Missing annex id")?;
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid annex id".into());
    }
    let relative = payload["model"].as_str().ok_or("Missing annex model")?;
    if !relative.starts_with("assets/models/") || !relative.ends_with(".lotm") {
        return Err("Invalid annex model".into());
    }
    let name = payload["name"].as_str().ok_or("Missing title")?;
    let bytes = fs::read(safe_path(root, relative)?).map_err(|e| e.to_string())?;
    let dir = safe_path(root, &format!("annexes/{id}"))?;
    fs::create_dir_all(dir.parent().unwrap()).map_err(|e| e.to_string())?;
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    initialize_new_asset_project(&dir, name, "", "")?;
    let model = import_native_bundle(&dir, bytes)?;
    Ok(json!({"asset":model["asset"]}))
}

#[cfg(test)]
#[test]
fn annex_project_creation_is_isolated() {
    let Some(project) = std::env::var_os("OPENSCP_ANNEX_PROJECT") else { return };
    let source = PathBuf::from(project);
    let doc = read_json(&source.join("asset.lot.json")).unwrap();
    let model = doc["editor"]["workbench"]["assetPath"].as_str().unwrap();
    let root = crate::test_scratch::scratch_base().join(format!("annex-init-{}",std::process::id()));
    fs::create_dir_all(root.join("assets/models")).unwrap();
    fs::copy(source.join(model),root.join(model)).unwrap();
    let id = "c".repeat(32);
    let payload = json!({"name":"B","id":id,"model":model});
    let created = create_annex(&root,&payload).unwrap();
    let child = root.join("annexes").join(id);
    assert!(child.join("package.json").is_file());
    assert!(!root.join("package.json").exists());
    assert_eq!(fs::read(child.join(created["asset"].as_str().unwrap())).unwrap(),fs::read(root.join(model)).unwrap());
    assert!(create_annex(&root,&payload).is_err());
    assert!(create_annex(&root,&json!({"id":"../bad","model":model})).is_err());
}
