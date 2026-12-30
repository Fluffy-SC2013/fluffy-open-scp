//! useModelExport.ts::buildExportScene (textured). Keep the shared white exporter
//! responsible for geometry validation, UV sanitization and all mesh names.
use super::*;
fn blob<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    let len = word(input)?;
    take(input, len)
}
pub(in super::super) fn textured_glb(lotm: &[u8]) -> Result<Vec<u8>> {
    let white = white_glb(lotm)?;
    let mut cursor = &white[12..];
    let mut root: Value = serde_json::from_slice(chunk(&mut cursor, b"JSON")?)?;
    let mut bin = chunk(&mut cursor, b"BIN\0")?.to_vec();
    let mut raw = &lotm[4..];
    let version = word(&mut raw)?;
    let count = word(&mut raw)?;
    for _ in 0..count {
        blob(&mut raw)?;
    }
    let n = word(&mut raw)?;
    ensure!(n <= raw.len() / 40, "model.materials");
    let mut sources = Vec::with_capacity(n);
    for _ in 0..n {
        let mut slots = [&[][..]; 4];
        for i in 0..if version == 9 { 8 } else { 9 } {
            let bytes = blob(&mut raw)?;
            if i < 4 {
                slots[i] = bytes;
            }
        }
        blob(&mut raw)?;
        word(&mut raw)?;
        sources.push(slots);
    }
    let mut materials = Vec::new();
    let mut images = Vec::new();
    let mut textures = Vec::new();
    let mut by_key = std::collections::HashMap::new();
    for m in 0..count {
        let index = word(&mut raw)?;
        let uv = take(&mut raw, 1)?[0];
        let key = (index, uv == 1);
        let slot = if let Some(&slot) = by_key.get(&key) {
            slot
        } else {
            let mut mat = json!({"doubleSided":true,"pbrMetallicRoughness":{"roughnessFactor":0.82,"metallicFactor":0.0}});
            // Facade tint lookup cannot be represented by glTF PBR. Use COLOR_0.
            if uv == 1
                && let Some(slots) = sources.get(index).or_else(|| sources.first())
            {
                for (i, png) in slots.iter().enumerate() {
                    if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
                        continue;
                    }
                    ensure!(png.len() <= MAX - bin.len(), "model.size");
                    let views = root["bufferViews"].as_array_mut().context("model.view")?;
                    images.push(json!({"mimeType":"image/png","bufferView":views.len()}));
                    views.push(json!({"buffer":0,"byteOffset":bin.len(),"byteLength":png.len()}));
                    bin.extend_from_slice(png);
                    bin.resize(bin.len().next_multiple_of(4), 0);
                    let binding = json!({"index":textures.len()});
                    textures.push(json!({"source":images.len()-1}));
                    match i {
                        0 => mat["pbrMetallicRoughness"]["baseColorTexture"] = binding,
                        1 => mat["normalTexture"] = binding,
                        2 => {
                            mat["pbrMetallicRoughness"]["roughnessFactor"] = json!(1.);
                            mat["pbrMetallicRoughness"]["metallicRoughnessTexture"] = binding;
                        }
                        _ => mat["occlusionTexture"] = binding,
                    }
                }
            }
            let slot = materials.len();
            materials.push(mat);
            by_key.insert(key, slot);
            slot
        };
        root["meshes"][m]["primitives"][0]["material"] = json!(slot);
    }
    root["buffers"][0]["byteLength"] = json!(bin.len());
    root["materials"] = Value::Array(materials);
    if !images.is_empty() {
        root["images"] = Value::Array(images);
        root["textures"] = Value::Array(textures);
    }
    write_glb(&root, &bin)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    #[ignore = "OPENSCP_STUDIO_MODEL"]
    fn studio_building_glb_export() {
        let raw = std::fs::read(std::env::var("OPENSCP_STUDIO_MODEL").unwrap()).unwrap();
        let white = white_glb(&raw).unwrap();
        let colored = textured_glb(&raw).unwrap();
        let read = |v: &[u8]| {
            serde_json::from_slice::<Value>(chunk(&mut &v[12..], b"JSON").unwrap()).unwrap()
        };
        let w = read(&white);
        let c = read(&colored);
        assert_eq!(w["nodes"], c["nodes"]);
        assert_eq!(w["accessors"], c["accessors"]);
        assert_ne!(w["materials"], c["materials"]);
        for m in c["meshes"].as_array().unwrap() {
            let k = m["primitives"][0]["material"].as_u64().unwrap();
            assert!(c["materials"][k as usize].is_object());
        }
        // This fixture is a facade, which uses vertex tint. Keep its real geometry and
        // also exercise a standard UV material with all four PNG bindings.
        let mut payload = &raw[8..];
        let n = word(&mut payload).unwrap();
        for _ in 0..n {
            blob(&mut payload).unwrap();
        }
        let mut standard = raw[..raw.len() - payload.len()].to_vec();
        standard[4..8].copy_from_slice(&10u32.to_le_bytes());
        standard.extend_from_slice(&1u32.to_le_bytes());
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(2, 2, image::Rgba([128, 128, 128, 255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        for _ in 0..4 {
            standard.extend_from_slice(&(out.get_ref().len() as u32).to_le_bytes());
            standard.extend_from_slice(out.get_ref());
        }
        standard.extend_from_slice(&[0; 7 * 4]);
        for _ in 0..n {
            standard.extend_from_slice(&[0, 0, 0, 0, 1]);
        }
        let glb = textured_glb(&standard).unwrap();
        let doc = read(&glb);
        assert_eq!(doc["images"].as_array().unwrap().len(), 4);
        assert_eq!(doc["materials"][0]["normalTexture"]["index"], 1);
        assert_eq!(doc["materials"][0]["occlusionTexture"]["index"], 3);
        let mut desc = &glb[12..];
        chunk(&mut desc, b"JSON").unwrap();
        let bin = chunk(&mut desc, b"BIN\0").unwrap();
        for image in doc["images"].as_array().unwrap() {
            let view = &doc["bufferViews"][image["bufferView"].as_u64().unwrap() as usize];
            let start = view["byteOffset"].as_u64().unwrap() as usize;
            assert_eq!(
                &bin[start..start + out.get_ref().len()],
                out.get_ref().as_slice()
            );
        }
        eprintln!(
            "meshes={} materials={} images={}",
            c["meshes"].as_array().unwrap().len(),
            c["materials"].as_array().unwrap().len(),
            c["images"].as_array().map_or(0, Vec::len)
        );
    }
}
