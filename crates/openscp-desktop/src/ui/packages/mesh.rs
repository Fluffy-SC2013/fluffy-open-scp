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

pub(super) fn white_glb(lotm: &[u8]) -> Result<Vec<u8>> {
    assemble(lotm, None)
}

pub(super) fn vehicle_glb(lotm: &[u8], png: &[u8]) -> Result<Vec<u8>> {
    ensure!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "model.texture");
    assemble(lotm, Some(png))
}

#[path="studio_mesh_export.rs"]
mod studio;
pub(super) use studio::textured_glb;
fn assemble(mut lotm: &[u8], paint: Option<&[u8]>) -> Result<Vec<u8>> {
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
            // The source colors are a preview tint. Multiplying the authored
            // vehicle albedo by them again would wash out the paint.
            if paint.is_some() && name == "COLOR_0" {
                continue;
            }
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
                if paint.is_some() {
                    ensure!(
                        a["componentType"] == 5126
                            && a["byteOffset"].as_u64().unwrap_or(0) == 0
                            && view["byteStride"].as_u64().unwrap_or(8) == 8
                            && len % 8 == 0
                            && a["count"].as_u64() == Some((len / 8) as u64),
                        "model.uv"
                    );
                }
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
            let start = bin.len();
            bin.extend_from_slice(bytes);
            if paint.is_some() && name == "TEXCOORD_0" {
                // sc_exporter::gltf negates V for the old GLB loader. Use
                // the native UVs with the original top-down vehicle PNG.
                for uv in bin[start..].chunks_exact_mut(8) {
                    let v = f32::from_le_bytes(uv[4..].try_into()?);
                    uv[4..].copy_from_slice(&(-v).to_le_bytes());
                }
            }
            bin.resize(bin.len().next_multiple_of(4), 0);
        }
        ensure!(
            attrs.get("POSITION").is_some() && indices.is_some(),
            "model.geometry"
        );
        ensure!(
            paint.is_none() || attrs.get("TEXCOORD_0").is_some(),
            "model.uv"
        );
        meshes.push(
            json!({"primitives":[{"attributes":attrs,"indices":indices,"mode":4,"material":0}]}),
        );
        // LOTM is Z-up. three-gltf.ts removes the individual X rotations.
        nodes.push(json!({"mesh":i}));
    }
    let srgb = |c: f64| ((c / 255. + 0.055) / 1.055).powf(2.4);
    let mut root = json!({
        "asset":{"version":"2.0","generator":"OpenSCP"},"scene":0,
        "scenes":[{"name":"openscp-export","nodes":(0..count).collect::<Vec<_>>()}],
        "meshes":meshes,"nodes":nodes,"buffers":[{"byteLength":bin.len()}],
        "bufferViews":views,"accessors":accessors,
        "materials":[{"doubleSided":true,"pbrMetallicRoughness":{
            "baseColorFactor":[srgb(184.),srgb(194.),srgb(204.),1.0],
            "roughnessFactor":0.55,"metallicFactor":0.12}}]
    });
    if let Some(png) = paint {
        ensure!(png.len() <= MAX - bin.len(), "model.size");
        let views = root["bufferViews"].as_array_mut().context("model.view")?;
        let index = views.len();
        views.push(json!({"buffer":0, "byteOffset":bin.len(), "byteLength":png.len()}));
        bin.extend_from_slice(png);
        root["buffers"][0]["byteLength"] = bin.len().into();
        bin.resize(bin.len().next_multiple_of(4), 0);
        root["images"] = json!([{"mimeType":"image/png","bufferView":index}]);
        root["textures"] = json!([{"source":0}]);
        root["materials"][0]["pbrMetallicRoughness"] = json!({
            "baseColorTexture":{"index":0}, "roughnessFactor":0.55,"metallicFactor":0.12
        });
    }
    write_glb(&root,&bin)
}
fn write_glb(root:&Value,bin:&[u8])->Result<Vec<u8>> {
    let mut desc = serde_json::to_vec(&root)?;
    desc.resize(desc.len().next_multiple_of(4), b' ');
    let length = 28 + desc.len() + bin.len();
    ensure!(length <= MAX, "model.size");
    let mut out = Vec::with_capacity(length);
    out.extend_from_slice(b"glTF\x02\0\0\0");
    out.extend_from_slice(&(length as u32).to_le_bytes());
    for (tag, bytes) in [(b"JSON", desc.as_slice()), (b"BIN\0", bin)] {
        out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(&bytes);
    }
    Ok(out)
}

impl Studio {
    pub(super) fn save_mesh_glb(
        &mut self,
        model: package::LodModelRef,
        vehicle: Option<properties::slots::vehicle_export::Slots>,
        cx: &mut Context<Self>,
    ) {
        let sources = self.shell.browser.deck.prop.model_sources();
        let suffix = if vehicle.is_some() {
            "textured"
        } else {
            "white"
        };
        let name = format!("0x{:08x}-{suffix}.glb", model.tgi.instance);
        let path =
            crate::ui::path_dialog::save(cx, &std::env::current_dir().unwrap_or_default(), Some(&name));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(file))) = path.await else {
                return;
            };
            let _ = this.update(cx, |s, cx| {
                s.service(
                    cx,
                    move |app| {
                        let _sources = sources;
                        let payload = app.block_on(package::read_lot_model_meshes(
                            &app.state,
                            package::LotModelMeshesRequest {
                                package_id: model.package_id,
                                tgi: model.tgi,
                            },
                        ))?;
                        let glb = match vehicle {
                            Some(slots) => slots
                                .base_color_png()
                                .and_then(|png| vehicle_glb(&payload, &png)),
                            None => white_glb(&payload),
                        }
                        .map_err(support::invalid)?;
                        sections::save_new(&file, &glb).map_err(support::invalid)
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
