//! Native Lot preview follows the same source-vs-authored selection as the
//! scene builder. Building and props stay in their unmodified Z-up coordinates.
use crate::{
    document::{Content, Document},
    lot_preview::{SheetCache, material_params},
};
use glam::{Mat3, Vec3};
use openscp_app::Application;
use openscp_project::lot::Ground;
use serde_json::{Value, json};
use std::path::Path;

pub struct Floor {
    pub mask: Vec<u8>,
    pub palette: [[f32; 4]; 4],
    pub material: [f32; 36],
    pub axes: [[f32; 4]; 3],
}

fn key(scene: &Value) -> Option<dbpf::ResourceId> {
    if scene.pointer("/lot/mask/kind")?.as_str()? != "source" {
        return None;
    }
    let tgi = scene
        .pointer("/editor/workbench/lotStyle/sourceLot/tgi")
        .or_else(|| scene.pointer("/meta/source/tgi"))?;
    let parse = |name: &str| {
        let v = &tgi[name];
        if let Some(n) = v.as_u64() {
            return u32::try_from(n).ok();
        }
        let text = v.as_str()?.trim();
        let hex = text
            .strip_prefix("0x")
            .or_else(|| text.strip_prefix("0X"))
            .unwrap_or(text);
        if hex.len() > 8 {
            return None;
        }
        u32::from_str_radix(hex, 16).ok()
    };
    Some(dbpf::ResourceId {
        type_id: parse("typeId")?,
        group: parse("group")?,
        instance: parse("instance")?,
    })
}

fn dimensions(lot: &Value) -> Option<[f32; 2]> {
    let size: [f32; 2] = serde_json::from_value(lot["size"].clone()).ok()?;
    size.iter()
        .all(|n| n.is_finite() && *n > 0.)
        .then_some(size)
}

fn placement(lot: &Value) -> Option<[[f32; 4]; 3]> {
    let [w, h] = dimensions(lot)?;
    let (basis, offset) = if lot["placement"].is_null() {
        (Mat3::IDENTITY, Vec3::ZERO)
    } else {
        let m: [f32; 12] = serde_json::from_value(lot["placement"].clone()).ok()?;
        let a = Mat3::from_cols_slice(&m[..9]);
        if a.determinant().abs() < 1e-7 {
            return None;
        }
        let inv = a.inverse();
        (inv, inv * -Vec3::from_slice(&m[9..]))
    };
    if !basis.is_finite() || !offset.is_finite() {
        return None;
    }
    Some([
        (basis.x_axis * w).extend(0.).to_array(),
        (basis.y_axis * h).extend(0.).to_array(),
        offset.extend(0.).to_array(),
    ])
}

// Source color channels in an exported scene may be integer-valued JSON
// floats. Keep values in the same sRGB byte domain as the authored palette.
fn style(lot: &Value) -> Option<Value> {
    let size = dimensions(lot)?;
    let colors = std::array::from_fn::<[u8; 4], 4, _>(|i| {
        let c = &lot["colors"][i];
        let c = c.get("rgba").unwrap_or(c);
        std::array::from_fn(|j| {
            c[j].as_f64()
                .unwrap_or(if j == 3 { 0. } else { 128. })
                .round()
                .clamp(0., if j == 3 { 15. } else { 255. }) as u8
        })
    });
    let mut meta = json!({"size":size,"colors":colors,"baseTile":lot["baseTile"].as_f64().unwrap_or(8.).round().clamp(0.,15.) as u8,
        "slots":[true,true,true,true],"borderPatternIndices":lot["borderPatterns"]});
    for field in [
        "borderColors",
        "borderWidths",
        "borderHeights",
        "colorHeights",
        "tilePeriod",
    ] {
        if !lot[field].is_null() {
            meta[field] = lot[field].clone();
        }
    }
    Some(meta)
}

fn source(a: &Application, path: &str, scene: &Value) -> Option<(Value, [u32; 2], Vec<u8>)> {
    let meta = style(&scene["lot"])?;
    let (w, h, mask) = openscp_app::editor_packages::scene_ground(&a.state, path, key(scene)?)?;
    if w == 0 || h == 0 || w > 8192 || h > 8192 || mask.len() != w as usize * h as usize * 4 {
        return None;
    }
    Some((meta, [w, h], mask))
}

pub fn seed(doc: &mut Document, a: &Application, path: &str) -> anyhow::Result<()> {
    let Some(ground) = &mut doc.lot else {
        return Ok(());
    };
    let Some(scene) = ground.source_scene() else {
        return Ok(());
    };
    if let Some((meta, dims, pixels)) = source(a, path, &scene) {
        let data = ground
            .import_source(&meta, dims, &pixels)
            .map_err(anyhow::Error::msg)?;
        doc.content = Content::Texture(data);
    }
    Ok(())
}

pub fn attach(
    doc: &mut Document,
    root: &Path,
    app: Option<&Application>,
    dir: &str,
    sheets: &SheetCache,
) -> Option<()> {
    let Content::Scene {
        json: scene, floor, ..
    } = &mut doc.content
    else {
        return None;
    };
    let axes = placement(&scene["lot"])?;
    let (meta, dims, mask) =
        if scene.pointer("/editor/workbench/lotStyle/authored") == Some(&Value::Bool(true)) {
            let (paint, dims, mask) = Ground::open(root, [32., 32.]).ok()?;
            if !paint.applied {
                return None;
            }
            (paint.meta, dims, mask)
        } else {
            source(app?, dir, scene)?
        };
    let palette = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            if j == 3 {
                if meta["slots"][i] == true { 1. } else { 0. }
            } else {
                meta["colors"][i][j].as_f64().unwrap_or(128.) as f32 / 255.
            }
        })
    });
    let mut material = [0.; 36];
    material_params(&meta, dims, &mut material);
    doc.size = dims;
    doc.lot_atlas =
        app.and_then(|a| sheets.decode(openscp_app::editor_packages::lot_surface(&a.state, dir)?));
    *floor = Some(Box::new(Floor {
        mask,
        palette,
        material,
        axes,
    }));
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_lot_inverse_placement_does_not_move_the_building() {
        let lot = json!({"size":[105.,72.],"placement":[1,0,0,0,1,0,0,0,1,0,12,0],"colors":[{"rgba":[153.,143.,125.,3.]}]});
        let axes = placement(&lot).unwrap();
        assert_eq!(axes[0], [105., 0., 0., 0.]);
        assert_eq!(axes[1], [0., 72., 0., 0.]);
        assert_eq!(axes[2], [0., -12., 0., 0.]);
        assert_eq!(style(&lot).unwrap()["colors"][0], json!([153, 143, 125, 3]));
        assert!(placement(&json!({"size":[10.,20.],"placement":vec![0;12]})).is_none());
    }
}
