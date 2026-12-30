//! Workbench GLB and LOTM geometry uses the compiler's node transforms and
//! placement origin. Feed the same facade shader as the stock package viewer.
use super::{Diffuse, Model, Part, Vertex, bounds};
use glam::{Mat3, Vec3};
use image::RgbaImage;
use openscp_app::{
    asset_build_m1::{lotm::LotmMaterial, native_model::placement_from_bounds},
    package_service::native_render::{Facade, Maps},
    workflow::project_model,
};
use serde_json::Value;
use std::{fs, io::Cursor, path::Path, sync::Arc};

fn asset(root: &Path, relative: &Value) -> Option<Vec<u8>> {
    let path = openscp_project::safe_path(root, relative.as_str()?).ok()?;
    if fs::metadata(&path).ok()?.len() > 32 * 1024 * 1024 {
        return None;
    }
    fs::read(path).ok()
}
fn bound(root: &Path, slots: &Value) -> Option<LotmMaterial> {
    let params: Value = serde_json::from_slice(&asset(root, &slots["params"])?).ok()?;
    let values = params.get("values").unwrap_or(&params["paramsF32"]);
    let rows = values.as_array()?;
    let (cols, values) = if rows.first()?.is_array() {
        (
            rows.len() as u32,
            rows.iter()
                .flat_map(|row| row.as_array().into_iter().flatten())
                .collect::<Vec<_>>(),
        )
    } else {
        (
            u32::try_from(
                params
                    .get("width")
                    .unwrap_or(&params["paramCols"])
                    .as_u64()?,
            )
            .ok()?,
            rows.iter().collect(),
        )
    };
    if !(1..=8192).contains(&cols) || values.len() != cols as usize * 16 {
        return None;
    }
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for x in values {
        bytes.extend_from_slice(&(x.as_f64()? as f32).to_le_bytes());
    }
    let mut pngs = vec![None; 9];
    for (i, key) in [
        (4, "slot1"),
        (1, "slot2"),
        (6, "slot3"),
        (5, "slot4"),
        (7, "slot5"),
    ] {
        pngs[i] = asset(root, &slots[key]);
    }
    if pngs[4].is_none() || pngs[5].is_none() {
        return None;
    }
    Some(LotmMaterial {
        params_f32: Some(bytes),
        param_cols: cols,
        pngs,
    })
}
fn decode(data: &[u8], budget: &mut usize) -> Option<Arc<RgbaImage>> {
    let (w, h) = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()?;
    bounds(w, h).ok()?;
    *budget = budget.checked_sub(w as usize * h as usize * 4)?;
    Some(Arc::new(image::load_from_memory(data).ok()?.into_rgba8()))
}
fn facade(material: &LotmMaterial, budget: &mut usize) -> Option<Arc<Maps>> {
    let columns = material.param_cols;
    let src = material.params_f32.as_deref()?;
    if !(1..=8192).contains(&columns) || src.len() != columns as usize * 64 {
        return None;
    }
    let params = src
        .chunks_exact(16)
        .map(|row| {
            std::array::from_fn::<f32, 4, _>(|i| {
                f32::from_le_bytes(row[i * 4..i * 4 + 4].try_into().unwrap())
            })
        })
        .collect::<Vec<_>>();
    if !params.iter().flatten().all(|x| x.is_finite()) {
        return None;
    }
    let mut png = |i: usize| decode(material.pngs.get(i)?.as_deref()?, budget);
    Some(Arc::new(Maps {
        params,
        columns,
        tint: png(LotmMaterial::PNG_TINT)?,
        palette: png(LotmMaterial::PNG_PALETTE)?,
        normal: png(LotmMaterial::PNG_NORMAL),
        shader: png(LotmMaterial::PNG_SHADER),
        interior: png(LotmMaterial::PNG_INTERIOR),
    }))
}
pub(super) fn load(json: &Value, root: &Path, scene_extent: f32) -> Option<(Box<Model>, f32)> {
    let wb = &json["editor"]["workbench"];
    if wb["modelRemoved"] == true || wb["source"] == "native" {
        return None;
    }
    let relative = wb.get("assetPath").unwrap_or(&wb["nativeLotm"]).as_str()?;
    let source = project_model(root, relative).ok()?;
    let mut placement = placement_from_bounds(source.meshes.iter().map(|(mesh, _)| mesh));
    placement.transform = serde_json::from_value(wb["modelTransform"].clone()).ok();
    let linear = placement
        .transform
        .map(|m| Mat3::from_cols_array(&std::array::from_fn(|i| m[i])))
        .unwrap_or(Mat3::IDENTITY);
    let normals = linear.inverse().transpose();
    let mut budget = 512usize * 1024 * 1024;
    let override_maps = bound(root, &wb["materialSlots"]).and_then(|mat| facade(&mat, &mut budget));
    let mut mats = std::collections::HashMap::new();
    let mut model = Model {
        parts: vec![],
        vertices: vec![],
        colored: 0,
        radius: 0.,
    };
    let mut extent = scene_extent;
    for (mesh, index) in source.meshes {
        let (maps, diffuse) = mats.entry(index).or_insert_with(|| {
            let material = source.materials.get(index);
            let maps = override_maps
                .clone()
                .or_else(|| material.and_then(|m| facade(m, &mut budget)));
            let diffuse = if maps.is_none() {
                material
                    .and_then(|m| m.pngs.first()?.as_deref())
                    .and_then(|data| decode(data, &mut budget))
            } else {
                None
            };
            (maps, diffuse)
        });
        let mut facade = maps.as_ref().map(|maps| Facade {
            maps: maps.clone(),
            vertices: Vec::with_capacity(mesh.indices.len()),
        });
        let mut texture = diffuse.as_ref().map(|image| Diffuse {
            vehicle: None,
            image: image.clone(),
            uv: Vec::with_capacity(mesh.indices.len()),
        });
        let start = model.vertices.len() as u32;
        for idx in mesh.indices {
            let i = idx as usize;
            let pos = Vec3::from(placement.apply(*mesh.positions.get(i)?));
            if !pos.is_finite() {
                return None;
            }
            let normal = (normals * Vec3::from(*mesh.normals.get(i)?))
                .try_normalize()
                .unwrap_or(Vec3::Z);
            extent = extent.max(pos.abs().max_element() * 2.6);
            model.vertices.push(Vertex {
                pos: pos.into(),
                normal: normal.into(),
                color: [0.52, 0.68, 0.72],
            });
            if let Some(texture) = texture.as_mut() {
                texture.uv.push(*mesh.uvs.get(i)?);
            }
            if let Some(facade) = facade.as_mut() {
                let [u, v, s, t] = *mesh.facade_uvs.get(i)?;
                let [x, y, z] = mesh
                    .tangents
                    .get(i)
                    .map(|t| (linear * Vec3::from(*t)).normalize_or_zero().to_array())
                    .unwrap_or([0.; 3]);
                facade.vertices.push([
                    u,
                    v,
                    s,
                    t,
                    *mesh.tint_column.get(i)? as f32 + 0.5,
                    *mesh.seeds.get(i)? as f32 / 255.,
                    x,
                    y,
                    z,
                ]);
            }
        }
        if facade.is_some() {
            model.colored += 1;
        }
        model.parts.push(Part {
            range: start..model.vertices.len() as u32,
            texture,
            facade,
        });
    }
    if !extent.is_finite() {
        return None;
    }
    for v in &mut model.vertices {
        let pos = Vec3::from(v.pos) / extent;
        model.radius = model.radius.max(pos.length());
        v.pos = pos.into();
    }
    Some((Box::new(model), extent))
}

pub(super) fn segments(json: &Value, units: &[super::Unit]) -> Vec<[usize; 2]> {
    let mut ids = std::collections::HashMap::new();
    for (i, unit) in units
        .iter()
        .enumerate()
        .filter(|(_, u)| u.family == "paths")
    {
        if let Some(id) = json["units"][unit.index]["id"].as_str() {
            ids.insert(id, i);
        }
    }
    let mut segments = Vec::new();
    for path in json["editor"]["workbench"]["paths"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(points) = path["pointIds"].as_array() {
            for edge in points.windows(2) {
                if let (Some(&a), Some(&b)) = (
                    edge[0].as_str().and_then(|v| ids.get(v)),
                    edge[1].as_str().and_then(|v| ids.get(v)),
                ) {
                    segments.push([a, b]);
                }
            }
        }
    }
    segments
}
