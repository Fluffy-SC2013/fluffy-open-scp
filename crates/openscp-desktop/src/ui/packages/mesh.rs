//! White mesh shortcut in pages/packages/index.vue. The generic GLB command
//! exports one section only. Assemble every mesh from the existing LOTM service,
//! keeping its indexed geometry and stripping facade-only UV channels exactly
//! as useModelExport.ts sanitizeGeometry does.
use super::*;
use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};

const MAX: usize = 512 * 1024 * 1024;

fn take<'a>(cursor: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (chunk, rest) = cursor.split_at_checked(n).context("model.truncated")?;
    *cursor = rest;
    Ok(chunk)
}
fn word(cursor: &mut &[u8]) -> Result<usize> {
    Ok(u32::from_le_bytes(take(cursor, 4)?.try_into()?) as usize)
}
fn chunk<'a>(cursor: &mut &'a [u8], tag: &[u8]) -> Result<&'a [u8]> {
    let n = word(cursor)?;
    ensure!(take(cursor, 4)? == tag, "model.chunk");
    take(cursor, n)
}

pub(super) fn white_glb(mut lotm: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        take(&mut lotm, 4)? == b"LOTM" && matches!(word(&mut lotm)?, 8..=10),
        "model.header"
    );
    let count = word(&mut lotm)?;
    ensure!(count > 0 && count <= lotm.len() / 32, "model.empty");
    let mut bin = Vec::new();
    let mut views = vec![];
    let mut accessors = vec![];
    let mut meshes = vec![];
    let mut nodes = vec![];
    for i in 0..count {
        let n = word(&mut lotm)?;
        let mut glb = take(&mut lotm, n)?;
        ensure!(
            take(&mut glb, 4)? == b"glTF" && word(&mut glb)? == 2 && word(&mut glb)? == n,
            "model.glb"
        );
        let source: Value = serde_json::from_slice(chunk(&mut glb, b"JSON")?)?;
        let data = chunk(&mut glb, b"BIN\0")?;
        let primitive = &source["meshes"][0]["primitives"][0];
        let mut attrs = json!({});
        let mut indices = None;
        for name in ["POSITION", "NORMAL", "TEXCOORD_0", "COLOR_0", "indices"] {
            let src = if name == "indices" {
                &primitive[name]
            } else {
                &primitive["attributes"][name]
            };
            let Some(index) = src.as_u64() else { continue };
            let mut a = source["accessors"][index as usize].clone();
            let v = a["bufferView"].as_u64().context("model.view")? as usize;
            let mut view = source["bufferViews"][v].clone();
            let offset = view["byteOffset"].as_u64().unwrap_or(0) as usize;
            let len = view["byteLength"].as_u64().context("model.length")? as usize;
            let bytes = data
                .get(offset..)
                .and_then(|rest| rest.get(..len))
                .context("model.range")?;
            ensure!(len > 0 && bin.len() + len <= MAX, "model.size");
            if name == "TEXCOORD_0" {
                ensure!(a["type"] == "VEC2", "model.uv");
            }
            if name == "indices" {
                indices = Some(accessors.len())
            } else {
                attrs[name] = accessors.len().into();
            }
            a["bufferView"] = views.len().into();
            accessors.push(a);
            view["byteOffset"] = bin.len().into();
            views.push(view);
            bin.extend_from_slice(bytes);
            bin.resize(bin.len().next_multiple_of(4), 0);
        }
        ensure!(
            attrs.get("POSITION").is_some() && indices.is_some(),
            "model.geometry"
        );
        meshes.push(
            json!({"primitives":[{"attributes":attrs,"indices":indices,"mode":4,"material":0}]}),
        );
        // LOTM is Z-up. three-gltf.ts removes the individual X rotations.
        nodes.push(json!({"mesh":i}));
    }
    let srgb = |c: f64| ((c / 255. + 0.055) / 1.055).powf(2.4);
    let mut desc = serde_json::to_vec(&json!({
        "asset":{"version":"2.0","generator":"OpenSCP"},"scene":0,
        "scenes":[{"name":"openscp-export","nodes":(0..count).collect::<Vec<_>>()}],
        "meshes":meshes,"nodes":nodes,"buffers":[{"byteLength":bin.len()}],
        "bufferViews":views,"accessors":accessors,
        "materials":[{"doubleSided":true,"pbrMetallicRoughness":{
            "baseColorFactor":[srgb(184.),srgb(194.),srgb(204.),1.0],
            "roughnessFactor":0.55,"metallicFactor":0.12}}]
    }))?;
    desc.resize(desc.len().next_multiple_of(4), b' ');
    let length = 28 + desc.len() + bin.len();
    ensure!(length <= MAX, "model.size");
    let mut out = Vec::with_capacity(length);
    out.extend_from_slice(b"glTF\x02\0\0\0");
    out.extend_from_slice(&(length as u32).to_le_bytes());
    for (tag, bytes) in [(b"JSON", desc), (b"BIN\0", bin)] {
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(&bytes);
    }
    Ok(out)
}

impl Studio {
    pub(super) fn mesh_targets(&mut self, cx: &mut Context<Self>) {
        let b = &mut self.shell.browser;
        let Some((package_id, tgi)) = b.selected() else {
            return;
        };
        if b.workspace.mesh_targets.take().is_some() {
            cx.notify();
            return;
        }
        if tgi.type_id == rows::RW4 {
            b.workspace.mesh_targets = Some(vec![(
                "RW4".to_owned(),
                package::LodModelRef { package_id, tgi },
            )]);
            cx.notify();
            return;
        }
        self.service(
            cx,
            move |app| {
                let session = app.block_on(package::read_lot_editor_session(
                    &app.state,
                    package::LotEditorSessionRequest { package_id, tgi },
                ))?;
                Ok(session
                    .model_lods
                    .into_iter()
                    .enumerate()
                    .filter_map(|(i, lod)| lod.map(|m| (format!("LOD{}", i + 1), m)))
                    .collect::<Vec<_>>())
            },
            |s, models, _| s.shell.browser.workspace.mesh_targets = Some(models),
        );
    }
    pub(super) fn save_white_mesh(&mut self, model: package::LodModelRef, cx: &mut Context<Self>) {
        let name = format!("0x{:08x}-white.glb", model.tgi.instance);
        let path =
            cx.prompt_for_new_path(&std::env::current_dir().unwrap_or_default(), Some(&name));
        self.shell.browser.workspace.mesh_targets = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(file))) = path.await else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                s.service(
                    cx,
                    move |app| {
                        let payload = app.block_on(package::read_lot_model_meshes(
                            &app.state,
                            package::LotModelMeshesRequest {
                                package_id: model.package_id,
                                tgi: model.tgi,
                            },
                        ))?;
                        let glb = white_glb(&payload).map_err(support::invalid)?;
                        std::fs::write(file, glb).map_err(support::invalid)
                    },
                    |s, _, _| s.saved = true,
                )
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::white_glb;
    #[test]
    fn package_mesh_rejects_missing_or_invalid_sections() {
        for input in [
            &b"LOTM"[..],
            b"LOTM\x0a\0\0\0\0\0\0\0",
            b"LOTM\x0a\0\0\0\xff\xff\xff\xff",
        ] {
            assert!(white_glb(input).is_err());
        }
    }
}
