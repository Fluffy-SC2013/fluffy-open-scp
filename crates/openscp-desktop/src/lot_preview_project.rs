//! useWorkbenchAsset.ts restoreDraftGround: saved copies stay usable when
//! the original editor package handle no longer exists after a cold start.
use super::{GroundPixels, style};
use crate::lot_preview::png_size;
use serde_json::Value;
use std::{fs, path::Path};

fn asset(root: &Path, relative: &str, limit: u64) -> Option<Vec<u8>> {
    let path = openscp_project::safe_path(root, relative).ok()?;
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    fs::read(path).ok()
}
const IMAGE_LIMIT: u64 = 256 * 1024 * 1024;

pub(super) fn sheet(
    root: &Path,
    relative: &str,
    prefer_saved: bool,
    package: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    let saved = || {
        let bytes = asset(root, relative, IMAGE_LIMIT)?;
        let [w, h] = png_size(&bytes)?;
        (w.min(h) >= 4).then_some(bytes)
    };
    if prefer_saved {
        saved().or_else(package)
    } else {
        package().or_else(saved)
    }
}

pub(super) fn ground(root: &Path, scene: &Value) -> Option<GroundPixels> {
    let lot = &scene["lot"];
    let saved = &scene["editor"]["workbench"]["lotStyle"];
    if !saved.is_object() && lot["mask"]["kind"] != "source" {
        return None;
    }
    let mut meta = style(lot)?;
    for field in [
        "colors",
        "borderColors",
        "borderWidths",
        "borderPatternIndices",
        "colorHeights",
        "borderHeights",
        "baseTile",
        "tilePeriod",
    ] {
        if !saved[field].is_null() {
            meta[field] = saved[field].clone();
        }
    }
    let png = asset(root, "assets/lot/mask.png", IMAGE_LIMIT)?;
    let dims = png_size(&png)?;
    let len = dims[0] as usize * dims[1] as usize * 4;
    let mask = if let Some(raw) =
        asset(root, "assets/lot/mask.rgba", len as u64).filter(|raw| raw.len() == len)
    {
        // Already in the editor's row order. Preserve RGB at A=0.
        raw
    } else {
        // groundCompose.ts v1: nearest channel of the quantized mask, with
        // alpha below 16 left uncovered. Only raw masks have height data.
        let colors: [[u8; 4]; 4] = serde_json::from_value(meta["colors"].clone()).ok()?;
        let mut pixels = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
            .ok()?
            .into_rgba8()
            .into_raw();
        for p in pixels.chunks_exact_mut(4) {
            let mut weight = [0u8; 4];
            if p[3] >= 16 {
                let winner = (0..4).min_by_key(|&i| {
                    (0..3)
                        .map(|j| (i32::from(p[j]) - i32::from(colors[i][j])).pow(2))
                        .sum::<i32>()
                })?;
                weight[winner] = 255;
            }
            p.copy_from_slice(&weight);
        }
        meta["colorHeights"] = Value::Null;
        meta["borderHeights"] = Value::Null;
        pixels
    };
    Some(GroundPixels {
        meta,
        dims,
        mask,
        center: None,
    })
}
