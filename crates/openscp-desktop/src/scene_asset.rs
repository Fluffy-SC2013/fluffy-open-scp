//! Scene model references are identifiers, never file paths. Read only the
//! two stock packages under the game data folder supplied by the host.
use super::{Content, Document, Model, Open};
use serde_json::Value;
use std::{fs, path::Path};

const STOCK: [&str; 2] = ["SimCity_Game.package", "SimCity_Graphics.package"];

fn model_key(row: &Value) -> Option<(u64, dbpf::ResourceId)> {
    let lod = row["lod"].as_u64().filter(|v| (1..=4).contains(v))?;
    let reference = &row["ref"];
    if reference["kind"] != "tgi" {
        return None;
    }
    let part = |name: &str| {
        let part = &reference["tgi"][name];
        if let Some(value) = part.as_u64() {
            return u32::try_from(value).ok();
        }
        let value = part.as_str()?.trim();
        let hex = value
            .strip_prefix("0x")
            .or_else(|| value.strip_prefix("0X"))
            .unwrap_or(value);
        if hex.len() > 8 {
            return None;
        }
        u32::from_str_radix(hex, 16).ok()
    };
    let id = dbpf::ResourceId {
        type_id: part("typeId")?,
        group: part("group")?,
        instance: part("instance")?,
    };
    (id.type_id == 0x2f4e681b && id.instance != 0).then_some((lod, id))
}

pub(super) fn load(json: &Value, root: &Path, extent: f32) -> Option<(Box<Model>, f32)> {
    if json["$schema"] != "openscp.lot-asset/1" {
        return None;
    }
    let mut keys = json
        .pointer("/model/lods")?
        .as_array()?
        .iter()
        .filter_map(model_key)
        .take(4)
        .collect::<Vec<_>>();
    if keys.is_empty() {
        return None;
    }
    keys.sort_by_key(|(lod, _)| *lod);
    let root = root.canonicalize().ok()?;
    // Both files are also used for material lookups. Reject a redirected
    // companion before letting the resolver open any textures from it.
    let paths = STOCK.map(|name| root.join(name));
    for path in &paths {
        if let Ok(meta) = fs::symlink_metadata(path)
            && (!meta.is_file() || path.canonicalize().ok()?.parent() != Some(root.as_path()))
        {
            return None;
        }
    }
    let mut packages: [std::cell::OnceCell<Option<dbpf::Package>>; 2] = Default::default();
    // Like usePropertyEditorSession, choose the most detailed available LOD.
    // A stale reference must not break editing the rest of the authored Lot.
    for (_, id) in keys {
        for (path, cache) in paths.iter().zip(packages.iter_mut()) {
            let Some(package) = cache
                .get_or_init(|| dbpf::Package::open(path).ok())
                .as_ref()
            else {
                continue;
            };
            let Some(entry) = package.entries().iter().find(|e| e.id == id) else {
                continue;
            };
            if entry.decompressed_size > 512 * 1024 * 1024 {
                continue;
            }
            let Ok(bytes) = package.read(entry) else {
                continue;
            };
            let Ok(doc) = Document::decode_resource(
                id.to_string(),
                &bytes,
                Open::Auto,
                Some((package, None)),
                Some(extent),
            ) else {
                continue;
            };
            if let Content::Mesh(model) = doc.content {
                return Some((Box::new(model), doc.extent));
            }
        }
    }
    None
}

#[test]
fn scene_model_keys_keep_numeric_and_hex_tgis_identical() {
    use serde_json::json;
    let key = |instance: Value| {
        model_key(&json!({
            "lod":1,"ref":{"kind":"tgi","tgi":{"typeId":"0x2F4E681B","group":0,"instance":instance}}
        }))
    };
    assert_eq!(
        key(json!("0x94C243EB")).unwrap(),
        key(json!(0x94C243EBu32)).unwrap()
    );
    assert!(key(json!("../../scene.package")).is_none());
    assert!(key(json!(u64::MAX)).is_none());
}

#[test]
#[ignore = "requires OPENSCP_VARIANT_SCENE and OPENSCP_DESKTOP_GRAPHICS"]
fn scene_lod_order_prefers_full_model_then_falls_back() {
    let path = std::path::PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());
    let root = path.parent().unwrap();
    let data = fs::read(std::env::var_os("OPENSCP_VARIANT_SCENE").unwrap()).unwrap();
    let mut scene: Value = serde_json::from_slice(&data).unwrap();
    let lods = scene["model"]["lods"].as_array().unwrap();
    let mut counts = vec![];
    for row in lods {
        let (level, id) = model_key(row).unwrap();
        let mut one = scene.clone();
        one["model"]["lods"] = Value::Array(vec![row.clone()]);
        let (mesh, _) = load(&one, root, 1.).unwrap();
        eprintln!("LOD {level}: {id} has {} triangles", mesh.len() / 3);
        counts.push(mesh.len() / 3);
    }
    assert_eq!(counts[0], 2848);
    assert!(counts[1..].iter().all(|n| *n < counts[0]));
    scene["model"]["lods"].as_array_mut().unwrap().reverse();
    assert_eq!(load(&scene, root, 1.).unwrap().0.len() / 3, counts[0]);
    // Keep the TGI structurally valid but point at an absent resource.
    scene["model"]["lods"][3]["ref"]["tgi"]["instance"] = Value::from(u32::MAX);
    assert_eq!(load(&scene, root, 1.).unwrap().0.len() / 3, counts[1]);
}
