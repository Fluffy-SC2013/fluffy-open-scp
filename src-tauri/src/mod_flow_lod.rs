//! Keep the source material table, mesh bindings and diagnostics byte-for-byte.
use super::{digest, safe_path};
use crate::asset_build_m1::{lotm, native_model::parse_glb_primitives};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn indices(mesh: &[u8]) -> Result<usize, String> {
    let primitives = parse_glb_primitives(mesh)?;
    if primitives.len() != 1 || primitives[0].indices.is_empty() {
        return Err("Expected one nonempty primitive per mesh".into());
    }
    Ok(primitives[0].indices.len())
}

pub(super) fn save(root: &Path, payload: &Value) -> Result<Value, String> {
    let path = payload["source"]
        .as_str()
        .filter(|s| s.starts_with("assets/models/") && s.ends_with(".lotm"))
        .ok_or("Expected LOTM source")?;
    let source = fs::read(safe_path(root, path)?).map_err(|e| e.to_string())?;
    if !lotm::is_container(&source) {
        return Err("Expected a Building40 container".into());
    }
    let doc = lotm::parse(&source)?;
    let meshes = payload["meshes"].as_array().ok_or("Missing meshes")?;
    if meshes.len() != doc.meshes.len() {
        return Err("Mesh count changed".into());
    }
    let mut output = source[..12].to_vec();
    let mut cursor = 12;
    let mut reduced = false;
    for (old, data) in doc.meshes.iter().zip(meshes) {
        let mesh = STANDARD
            .decode(data.as_str().ok_or("Expected base64 GLB")?)
            .map_err(|e| e.to_string())?;
        let before = indices(old)?;
        let after = indices(&mesh)?;
        if after > before {
            return Err("LOD mesh gained triangles".into());
        }
        reduced |= after < before;
        output.extend_from_slice(
            &u32::try_from(mesh.len())
                .map_err(|_| "GLB too large")?
                .to_le_bytes(),
        );
        output.extend_from_slice(&mesh);
        cursor += 4 + old.len();
    }
    if !reduced {
        return Err("No simplification possible".into());
    }
    output.extend_from_slice(&source[cursor..]);
    let relative = format!("assets/models/{}.lotm", digest(&output));
    let target = safe_path(root, &relative)?;
    if !target.exists() {
        crate::atomic_fs::write_atomic(&target, &output, false).map_err(|e| e.to_string())?;
    }
    if fs::read(target).map_err(|e| e.to_string())? != output {
        return Err("LOD readback mismatch".into());
    }
    Ok(json!({"asset": relative}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires LOD_TEST_ROOT with generated LOD2..4 mesh payloads"]
    fn generated_lod_roundtrip() {
        let root = std::path::PathBuf::from(std::env::var_os("LOD_TEST_ROOT").unwrap());
        for level in 2..=4 {
            let payload: Value =
                serde_json::from_slice(&fs::read(root.join(format!("lod{level}.json"))).unwrap())
                    .unwrap();
            let source = root.join(payload["source"].as_str().unwrap());
            let before = lotm::parse(&fs::read(&source).unwrap()).unwrap();
            let result = save(&root, &payload).unwrap();
            assert_eq!(save(&root, &payload).unwrap(), result);
            let after =
                lotm::parse(&fs::read(root.join(result["asset"].as_str().unwrap())).unwrap())
                    .unwrap();
            assert_eq!(before.materials, after.materials);
            assert_eq!(before.mesh_material, after.mesh_material);
            assert_eq!(before.diagnostics, after.diagnostics);
            assert!(save(&root, &json!({"source":payload["source"],"meshes":[]})).is_err());
            println!("LOD{level} {}", result["asset"]);
        }
    }
}
