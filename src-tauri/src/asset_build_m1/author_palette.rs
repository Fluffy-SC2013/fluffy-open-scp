//! Packager material_groups.py::assign_palette_pair: legacy layout through
//! 128 rows; larger tables share exact pairs of palette columns (all 16 rows).
use super::lotm::{LotmDocument, LotmMaterial};
use std::collections::HashMap;

pub fn targets(
    doc: &LotmDocument,
    sources: &[usize],
    columns: &[[u32; 2]],
    write_order: &[usize],
) -> Result<Vec<[u32; 2]>, String> {
    if sources.len() <= 128 {
        return Ok((0..sources.len())
            .map(|row| [(row * 4) as u32, (row * 4 + 2) as u32])
            .collect());
    }
    let mut pairs = HashMap::<Vec<u8>, u32>::new();
    let mut result = vec![[0; 2]; sources.len()];
    for &row in write_order {
        let source = sources[row];
        let bytes = doc.materials[source].pngs[LotmMaterial::PNG_PALETTE]
            .as_ref()
            .ok_or("author palette: missing source palette")?;
        let image = image::load_from_memory(bytes)
            .map_err(|e| e.to_string())?
            .to_rgba8();
        if image.width() < 512 || image.height() != 16 {
            return Err("author palette: source palette must be at least 512 by 16".into());
        }
        let mut target = [0; 2];
        for layer in 0..2 {
            let mut key = Vec::with_capacity(128);
            for y in 0..16 {
                for offset in 0..2 {
                    key.extend_from_slice(
                        &image.get_pixel((columns[row][layer] + offset) % 512, y).0,
                    );
                }
            }
            let next = pairs.len() as u32 * 2;
            let column = *pairs.entry(key).or_insert(next);
            if column >= 512 {
                return Err(
                    "author palette: more than 256 distinct palette pairs; merge source colors"
                        .into(),
                );
            }
            target[layer] = column;
        }
        result[row] = target;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_exact_pairs_and_rejects_palette_overflow() {
        let mut image = image::RgbaImage::new(512, 16);
        for y in 0..16 {
            for x in 0..512 {
                image.put_pixel(
                    x,
                    y,
                    image::Rgba([(x % 256) as u8, (x / 256) as u8, 0, 255]),
                );
            }
        }
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let mut maps = vec![None; 8];
        maps[LotmMaterial::PNG_PALETTE] = Some(png.into_inner());
        let doc = LotmDocument {
            version: 9,
            meshes: vec![],
            mesh_material: vec![],
            diagnostics: "{}".into(),
            materials: vec![LotmMaterial {
                pngs: maps,
                params_f32: None,
                param_cols: 1,
            }],
        };
        let sources = vec![0; 129];
        let order: Vec<_> = (0..129).collect();
        let shared = targets(&doc, &sources, &vec![[0, 0]; 129], &order).unwrap();
        assert!(shared.iter().all(|pair| *pair == [0, 0]));
        let columns: Vec<_> = (0..129).map(|i| [i * 2, i * 2 + 1]).collect();
        assert!(
            targets(&doc, &sources, &columns, &order)
                .unwrap_err()
                .contains("256 distinct")
        );
        let legacy = targets(&doc, &sources[..128], &columns[..128], &order[..128]).unwrap();
        assert_eq!(legacy[127], [508, 510]);
    }
}
