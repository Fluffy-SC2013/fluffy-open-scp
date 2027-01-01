//! Native Lot preview follows the same source-vs-authored selection as the
//! scene builder. Building and props stay in their unmodified Z-up coordinates.
use crate::{
    document::{Content, Document},
    lot_preview::{Atlas, SheetCache, material_params},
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
    /// Additional source-viewer terrain outside the measured Lot, in UV units.
    pub preview_margin: [f32; 4],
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

pub(crate) fn placement(lot: &Value, fallback: Option<[f32; 2]>) -> Option<[[f32; 4]; 3]> {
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
    // groundStage.ts: P^-1 * T(centerLocal), with ground.ts fillZ.
    let [x, y] = serde_json::from_value::<[f32; 2]>(lot["overlayBoxOffset"].clone())
        .ok()
        .or_else(|| serde_json::from_value(lot["modelBBoxCenter"].clone()).ok())
        .or(fallback)
        .filter(|center| center.iter().all(|p| p.is_finite()))
        .unwrap_or_default();
    let mut center = Vec3::new(0., 0., 0.02);
    if x.abs() > 1e-4 || y.abs() > 1e-4 {
        center.x = x;
        center.y = y;
    }
    let offset = offset + basis * center;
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

#[path = "lot_preview_project.rs"]
mod project;
struct GroundPixels {
    meta: Value,
    dims: [u32; 2],
    mask: Vec<u8>,
    center: Option<[f32; 2]>,
}

fn source(a: &Application, path: &str, scene: &Value) -> Option<GroundPixels> {
    let meta = style(&scene["lot"])?;
    let (w, h, mask, center) =
        openscp_app::editor_packages::scene_ground_with_center(&a.state, path, key(scene)?)?;
    if w == 0 || h == 0 || w > 8192 || h > 8192 || mask.len() != w as usize * h as usize * 4 {
        return None;
    }
    Some(GroundPixels {
        meta,
        dims: [w, h],
        mask,
        center,
    })
}

pub fn seed(doc: &mut Document, a: &Application, path: &str) -> anyhow::Result<()> {
    let Some(ground) = &mut doc.lot else {
        return Ok(());
    };
    let Some(scene) = ground.source_scene() else {
        return Ok(());
    };
    if let Some(GroundPixels {
        meta,
        dims,
        mask: pixels,
        ..
    }) = source(a, path, &scene)
    {
        let data = ground
            .import_source(&meta, dims, &pixels)
            .map_err(anyhow::Error::msg)?;
        doc.content = Content::Texture(data);
    }
    Ok(())
}

// Match groundCompose.ts groundOutputSize. Its virtual texel pitch sets
// overlayGetHeight's smoothing radius even though we shade directly on GPU.
fn normal_edge(dims: [u32; 2], tiles: [f32; 2], cell: u32) -> f32 {
    let longest = dims[0].max(dims[1]);
    let scale = (1024 / longest).clamp(1, 4);
    let mut out = dims.map(|n| (n * scale) as f32);
    let ideal = tiles.map(|n| (n * cell as f32).round());
    if cell >= 4 && ideal[0].min(ideal[1]) >= (longest * 2) as f32 {
        out = ideal;
    }
    let shrink = (4096. / out[0].max(out[1])).min(1.);
    10.5 / (out[0].min(out[1]) * shrink).round().max(1.)
}

impl Floor {
    /// Only the package viewer creates the two untextured/flat fallback
    /// modes. Project masks retain their original 1 (authored) and 2 (source)
    /// palette tags. Fallback planes retain the same authored placement.
    pub(crate) fn package_fallback(
        axes: [[f32; 4]; 3],
        flat: Option<image::RgbaImage>,
    ) -> (Self, [u32; 2]) {
        let (mask, dims, tag) = if let Some(p) = flat {
            let dims = [p.width(), p.height()];
            (p.into_raw(), dims, 4.)
        } else {
            // A single texel satisfies the common grid binding. Its value is
            // never sampled, including on white/refined switches.
            (vec![0; 4], [1, 1], 3.)
        };
        let mut palette = [[0.; 4]; 4];
        palette[0][3] = tag;
        (
            Self {
                mask,
                axes,
                palette,
                material: [0.; 36],
                preview_margin: [0.; 4],
            },
            dims,
        )
    }
    pub(crate) fn configure(&mut self, meta: &Value, dims: [u32; 2], atlas: Option<&Atlas>) {
        // The xyz rows transform the plane. Their spare w components carry
        // the two independent sheet dimensions without a second binding.
        let [sw, sh] = atlas.map(|a| a.surface_size).unwrap_or_default();
        let nw = atlas.map(|a| a.normal_width).unwrap_or_default();
        self.axes[0][3] = sw as f32;
        self.axes[1][3] = sh as f32;
        self.axes[2][3] = nw as f32;
        self.material.fill(0.);
        let m = &mut self.material;
        material_params(meta, dims, m);
        // refinedGround.ts uses repeats per plane and a 9.6 m fallback;
        // paintPreview.ts uses repeats per mask texel and an 8 m fallback.
        let tiles: [f32; 2] = std::array::from_fn(|j| {
            let period = meta["tilePeriod"][j]
                .as_f64()
                .filter(|v| *v > 0.)
                .unwrap_or(9.6);
            (meta["size"][j].as_f64().unwrap_or(period) / period).max(0.1) as f32
        });
        m[..2].copy_from_slice(&tiles);
        if m[3] != 0. {
            m[3] = normal_edge(dims, tiles, nw / 4);
        }
        for i in 0..4 {
            // Scene mask already contains shoulders. The shader can use
            // this component for the border's own normal pattern instead.
            m[21 + 4 * i] = meta["borderPatternIndices"][i]
                .as_f64()
                .unwrap_or_default()
                .round()
                .clamp(0., 15.) as f32;
        }
    }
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
    let authored = scene.pointer("/editor/workbench/lotStyle/authored") == Some(&Value::Bool(true));
    let mut offline = false;
    let GroundPixels {
        meta,
        dims,
        mask,
        center,
    } = if authored {
        let (paint, dims, mask) = Ground::open(root, [32., 32.]).ok()?;
        if !paint.applied {
            return None;
        }
        // Ground::open returns editable pixels, without the export-time
        // outline. Derive it once on open rather than on camera motion.
        let mask = if (0..4).any(|i| paint.meta["outlineSlots"][i] == true) {
            openscp_project::lot::edges(&mask, dims[0] as usize, &paint.meta)
        } else {
            mask
        };
        GroundPixels {
            meta: paint.meta,
            dims,
            mask,
            center: None,
        }
    } else if let Some(ground) = app.and_then(|a| source(a, dir, scene)) {
        ground
    } else {
        offline = true;
        project::ground(root, scene)?
    };
    let axes = placement(&scene["lot"], center)?;
    let palette = std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            if j == 3 {
                // The scene renderer reads all four authored channels.
                // White mode chooses authoredAlbedoDataUrl (1) or the
                // package's compose_lot_albedo_rgba (2).
                if authored { 1. } else { 2. }
            } else {
                meta["colors"][i][j].as_f64().unwrap_or(128.) as f32 / 255.
            }
        })
    });
    doc.size = dims;
    doc.lot_atlas = sheets.scene(
        project::sheet(root, "assets/lot/surface.png", offline, || {
            app.and_then(|a| openscp_app::editor_packages::lot_surface(&a.state, dir))
        }),
        project::sheet(root, "assets/lot/normal.png", offline, || {
            app.and_then(|a| openscp_app::editor_packages::lot_normal(&a.state, dir))
        }),
    );
    let mut surface = Floor {
        mask,
        palette,
        material: [0.; 36],
        preview_margin: [0.; 4],
        axes,
    };
    surface.configure(&meta, dims, doc.lot_atlas.as_deref());
    *floor = Some(Box::new(surface));
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_lot_inverse_placement_does_not_move_the_building() {
        let lot = json!({"size":[105.,72.],"placement":[1,0,0,0,1,0,0,0,1,0,12,0],"colors":[{"rgba":[153.,143.,125.,3.]}]});
        let axes = placement(&lot, None).unwrap();
        assert_eq!(axes[0], [105., 0., 0., 0.]);
        assert_eq!(axes[1], [0., 72., 0., 0.]);
        assert_eq!(axes[2], [0., -12., 0.02, 0.]);
        assert_eq!(style(&lot).unwrap()["colors"][0], json!([153, 143, 125, 3]));
        assert!(placement(&json!({"size":[10.,20.],"placement":vec![0;12]}), None).is_none());
    }

    #[test]
    fn scene_floor_center_period_density_and_explicit_zero() {
        let mut lot = json!({"size":[96.,48.],"placement":[0,1,0,-1,0,0,0,0,1,1,2,0]});
        // P^-1 ((3,6)-(1,2)) = (4,-2). The explicit zero wins over the bbox.
        assert_eq!(
            placement(&lot, Some([3., 6.])).unwrap()[2],
            [4., -2., 0.02, 0.]
        );
        lot["overlayBoxOffset"] = json!([0., 0.]);
        assert_eq!(
            placement(&lot, Some([3., 6.])).unwrap()[2],
            [-2., 1., 0.02, 0.]
        );
        let mut floor = Floor {
            mask: Vec::new(),
            palette: [[0.; 4]; 4],
            material: [0.; 36],
            preview_margin: [0.; 4],
            axes: placement(&lot, None).unwrap(),
        };
        let meta = json!({"size":[96.,48.],"borderPatternIndices":[7,6,5,4],"borderHeights":[0.,0.1,0.,0.]});
        floor.configure(&meta, [128, 64], None);
        assert_eq!(&floor.material[..2], &[10., 5.]);
        assert_eq!(floor.material[21], 7.);
        assert_eq!(floor.material[3], 10.5 / 256.);
        assert_eq!(normal_edge([128, 64], [20., 10.], 256), 10.5 / 2048.);
    }

    #[test]
    fn scene_floor_dual_resolution_pyramids_keep_every_tile_separate() {
        let cells = |size: u32| {
            image::RgbaImage::from_fn(size, size, |x, y| {
                image::Rgba([
                    (x / (size / 4)) as u8,
                    (y / (size / 4)) as u8,
                    size as u8,
                    255,
                ])
            })
        };
        let mut atlas = Atlas::scene(Some(cells(16)), Some(cells(32))).unwrap();
        assert_eq!(atlas.surface_size, [16, 16]);
        assert_eq!(atlas.normal_width, 32);
        assert_eq!(atlas.dimensions(), (48, 48));
        for j in 0..4 {
            for i in 0..4 {
                assert_eq!(
                    atlas.get_pixel(32 + i, 8 + j).0,
                    [i as u8, j as u8, 16, 255]
                );
                assert_eq!(
                    atlas.get_pixel(32 + i, 16 + 16 + 8 + j).0,
                    [i as u8, j as u8, 32, 255]
                );
            }
        }
        atlas = Atlas::scene(None, Some(cells(32))).unwrap();
        assert_eq!(atlas.surface_size, [0, 0]);
        assert_eq!(atlas.normal_width, 32);
    }
}
