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
        let value = reference["tgi"][name].as_str()?;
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
        .take(4)
        .filter_map(model_key)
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
