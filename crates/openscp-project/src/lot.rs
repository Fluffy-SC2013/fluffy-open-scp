//! Authored Lot interchange shared with the original workbench.
//! See lot-ground/{authored,lotDrawing,relief}.ts and authoredLotStore.ts.
//! A material channel is a selector. Never write composited preview colors to it.
use crate::{mod_flow::safe_path, write_atomic};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

const FILES: [&str; 4] = [
    "assets/lot/authored/edit.rgba",
    "assets/lot/authored/mask.rgba",
    "assets/lot/authored/ground.json",
    "asset.lot.json",
];
const MAX_PIXELS: usize = 4096 * 4096;
type Revision = [Option<Vec<u8>>; 4];
type Result<T> = std::result::Result<T, String>;

pub struct Ground {
    root: PathBuf,
    original: Revision,
    pub meta: Value,
    pub applied: bool,
    pub can_apply: bool,
    pub fresh: bool,
}
fn read(path: &Path, limit: u64) -> Result<Option<Vec<u8>>> {
    match fs::metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Ok(m) if m.is_file() && m.len() <= limit => {
            fs::read(path).map(Some).map_err(|e| e.to_string())
        }
        _ => Err("lot.file".into()),
    }
}
fn snapshot(root: &Path) -> Result<Revision> {
    let mut slots: Revision = Default::default();
    for (i, key) in FILES.iter().enumerate() {
        slots[i] = read(&safe_path(root, key)?, [90, 90, 4, 512][i] * 1024 * 1024)?;
    }
    Ok(slots)
}
fn dimensions(v: &Value) -> Option<[f64; 2]> {
    let size: [f64; 2] = serde_json::from_value(v.clone()).ok()?;
    size.iter()
        .all(|&x| x > 0. && x.is_finite())
        .then_some(size)
}
fn grid(size: [f64; 2], mpp: f64) -> ([u32; 2], f64) {
    let density = mpp.min(1. / 16.).max(size[0].max(size[1]) / 2048.);
    (
        size.map(|x| (x / density).round().clamp(1., 2048.) as u32),
        density,
    )
}
fn blank(size: [f64; 2]) -> Value {
    let ([w, h], density) = grid(size, 1. / 16.);
    json!({"format":"openscp.lot-ground","version":1,"name":"Lot","size":size,"width":w,"height":h,"metersPerPixel":density,"baseTile":8,"tilePeriod":null,
        "colors":[[128,128,128,0],[128,128,128,0],[128,128,128,0],[128,128,128,0]],"slots":[false,false,false,false],
        "borderColors":[[156,156,156],[156,156,156],[156,156,156],[156,156,156]],"borderWidths":[0,0,0,0],"borderPatternIndices":[0,0,0,0]})
}
fn validate(meta: &Value) -> Result<[u32; 2]> {
    let bad = "lot.invalid";
    if meta["format"] != "openscp.lot-ground"
        || meta["version"] != 1
        || dimensions(&meta["size"]).is_none()
        || !meta["metersPerPixel"].as_f64().is_some_and(|v| v > 0.)
        || !meta["baseTile"].as_u64().is_some_and(|v| v <= 15)
    {
        return Err(bad.into());
    }
    let colors: [[u8; 4]; 4] = serde_json::from_value(meta["colors"].clone()).map_err(|_| bad)?;
    let _: [bool; 4] = serde_json::from_value(meta["slots"].clone()).map_err(|_| bad)?;
    if colors.iter().any(|c| c[3] > 15) {
        return Err(bad.into());
    }
    for key in [
        "borderWidths",
        "borderHeights",
        "colorHeights",
        "borderColors",
        "borderPatternIndices",
        "outlineSlots",
    ] {
        if !meta[key].is_null() && !meta[key].as_array().is_some_and(|v| v.len() == 4) {
            return Err(bad.into());
        }
    }
    let w = meta["width"].as_u64().ok_or(bad)?;
    let h = meta["height"].as_u64().ok_or(bad)?;
    if w == 0 || h == 0 || w > 8192 || h > 8192 || w * h > MAX_PIXELS as u64 {
        return Err(bad.into());
    }
    Ok([w as u32, h as u32])
}
fn resample(data: &[u8], [w, h]: [u32; 2], [nw, nh]: [u32; 2]) -> Vec<u8> {
    let mut out = Vec::with_capacity(nw as usize * nh as usize * 4);
    let xs: Vec<_> = (0..nw).map(|x| (2 * x + 1) * w / (2 * nw)).collect();
    for y in 0..nh {
        let row = (2 * y + 1) * h / (2 * nh) * w;
        for x in &xs {
            let at = ((row + x) * 4) as usize;
            out.extend_from_slice(&data[at..at + 4])
        }
    }
    out
}
impl Ground {
    pub fn open(root: &Path, default_size: [f64; 2]) -> Result<(Self, [u32; 2], Vec<u8>)> {
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let manifest: Value = serde_json::from_slice(
            &read(&safe_path(&root, "package.json")?, 4 * 1024 * 1024)?.ok_or("lot.project")?,
        )
        .map_err(|_| "lot.project")?;
        if !matches!(
            manifest["mod_type"].as_str(),
            Some("assets" | "vanilla_variant")
        ) {
            return Err("lot.project".into());
        }
        let original = snapshot(&root)?;
        let scene = original[3]
            .as_deref()
            .and_then(|data| serde_json::from_slice::<Value>(data).ok());
        let scene = scene.as_ref().filter(|s| {
            s["$schema"] == "openscp.lot-asset/1"
                && s["lot"].is_object()
                && (s["editor"].is_null() || s["editor"].is_object())
                && (s["editor"]["workbench"].is_null() || s["editor"]["workbench"].is_object())
        });
        let can_apply = scene.is_some();
        let applied =
            scene.is_some_and(|s| s["editor"]["workbench"]["lotStyle"]["authored"] == true);
        let scene_size = scene.and_then(|s| dimensions(&s["lot"]["size"]));
        let fresh = original[2].is_none();
        if fresh && (applied || original[0].is_some() || original[1].is_some()) {
            return Err("lot.incomplete".into());
        }
        let mut meta = match &original[2] {
            Some(raw) => serde_json::from_slice(raw).map_err(|_| "lot.invalid")?,
            None => blank(scene_size.unwrap_or(default_size)),
        };
        let dims = validate(&meta)?;
        let n = dims[0] as usize * dims[1] as usize * 4;
        let mut data = if fresh {
            vec![0; n]
        } else {
            let index = if meta["editableMask"] == true { 0 } else { 1 };
            let bytes = original[index].as_deref().ok_or("lot.incomplete")?;
            if original[1].is_none() {
                return Err("lot.incomplete".into());
            }
            if bytes.len() == n {
                bytes.to_vec()
            } else {
                let decoded = STANDARD
                    .decode(std::str::from_utf8(bytes).map_err(|_| "lot.mask")?.trim())
                    .map_err(|_| "lot.mask")?;
                if decoded.len() != n {
                    return Err("lot.mask".into());
                }
                decoded
            }
        };
        let size = scene_size.unwrap_or(dimensions(&meta["size"]).unwrap());
        let (next, density) = grid(size, meta["metersPerPixel"].as_f64().unwrap());
        if next != dims {
            data = resample(&data, dims, next)
        }
        meta["size"] = json!(size);
        meta["width"] = json!(next[0]);
        meta["height"] = json!(next[1]);
        meta["metersPerPixel"] = json!(density);
        for (key, v) in blank(size).as_object().unwrap() {
            if meta[key].is_null() {
                meta[key] = v.clone()
            }
        }
        Ok((
            Self {
                root,
                original,
                meta,
                applied,
                can_apply,
                fresh,
            },
            next,
            data,
        ))
    }
    /// A stock variant has a Lot but no workbench metadata until the first edit.
    /// Expose only the snapshot that will be revision-checked at save time.
    pub fn source_scene(&self) -> Option<Value> {
        if !self.fresh || !self.can_apply {
            return None;
        }
        serde_json::from_slice(self.original[3].as_ref()?).ok()
    }
    /// Seed only a new drawing. Existing authored masks retain their exact
    /// channel weights and are never replaced by the original game texture.
    pub fn import_source(
        &mut self,
        meta: &Value,
        [w, h]: [u32; 2],
        data: &[u8],
    ) -> Result<Vec<u8>> {
        if !self.fresh
            || !self.can_apply
            || w == 0
            || h == 0
            || w > 8192
            || h > 8192
            || w as usize * h as usize > MAX_PIXELS
            || data.len() != w as usize * h as usize * 4
        {
            return Err("lot.mask".into());
        }
        let mut next = self.meta.clone();
        for key in [
            "colors",
            "slots",
            "baseTile",
            "tilePeriod",
            "borderColors",
            "borderWidths",
            "borderPatternIndices",
            "colorHeights",
            "borderHeights",
        ] {
            if !meta[key].is_null() {
                next[key] = meta[key].clone();
            }
        }
        let dims = validate(&next)?;
        self.meta = next;
        Ok(resample(data, [w, h], dims))
    }
    pub fn palette(&self) -> [[f32; 4]; 4] {
        std::array::from_fn(|i| {
            let c = &self.meta["colors"][i];
            [
                c[0].as_u64().unwrap_or(0) as f32 / 255.,
                c[1].as_u64().unwrap_or(0) as f32 / 255.,
                c[2].as_u64().unwrap_or(0) as f32 / 255.,
                if self.meta["slots"][i] == true {
                    1.
                } else {
                    0.
                },
            ]
        })
    }
    pub fn save(&mut self, data: &[u8]) -> Result<()> {
        let [w, h] = validate(&self.meta)?;
        if data.len() != w as usize * h as usize * 4 {
            return Err("lot.mask".into());
        }
        let mut meta = self.meta.clone();
        let mut next = self.original.clone();
        let rendered = edges(data, w as usize, &meta);
        if rendered != data {
            next[0] = Some(data.to_vec());
            meta["editableMask"] = json!(true)
        } else {
            meta.as_object_mut().unwrap().remove("editableMask");
        }
        next[1] = Some(rendered);
        next[2] = Some(serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?);
        if self.applied {
            if !self.can_apply {
                return Err("lot.scene".into());
            }
            let mut scene: Value =
                serde_json::from_slice(self.original[3].as_ref().ok_or("lot.scene")?)
                    .map_err(|_| "lot.scene")?;
            bind(&mut scene, &meta)?;
            next[3] = Some(serde_json::to_vec_pretty(&scene).map_err(|e| e.to_string())?)
        }
        if snapshot(&self.root)? != self.original {
            return Err("lot.changed".into());
        }
        let dir = safe_path(&self.root, "assets/lot/authored")?;
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut written = Vec::<usize>::new();
        for (i, key) in FILES.iter().enumerate() {
            if next[i] == self.original[i] {
                continue;
            }
            let bytes = next[i].as_deref().ok_or("lot.incomplete")?;
            let write = || -> Result<()> {
                let path = safe_path(&self.root, key)?;
                if read(&path, 512 * 1024 * 1024)? != self.original[i] {
                    return Err("lot.changed".into());
                }
                write_atomic(&path, bytes, self.original[i].is_some()).map_err(|e| e.to_string())
            };
            if let Err(e) = write() {
                for j in written.into_iter().rev() {
                    let path = safe_path(&self.root, FILES[j])?;
                    if read(&path, 512 * 1024 * 1024)? != next[j] {
                        return Err("lot.rollback".into());
                    }
                    if let Some(previous) = &self.original[j] {
                        write_atomic(&path, previous, true)
                    } else {
                        fs::remove_file(path)
                    }
                    .map_err(|_| "lot.rollback")?;
                }
                return Err(e);
            }
            written.push(i)
        }
        if snapshot(&self.root)? != next {
            return Err("lot.changed".into());
        }
        self.original = next;
        self.meta = meta;
        self.fresh = false;
        Ok(())
    }
}

fn bind(scene: &mut Value, meta: &Value) -> Result<()> {
    let wb = &mut scene["editor"]["workbench"];
    if wb.is_null() {
        *wb = json!({});
    }
    if !wb.is_object() || (!wb["lotStyle"].is_null() && !wb["lotStyle"].is_object()) {
        return Err("lot.scene".into());
    }
    if wb["lotSize"].is_array() {
        wb["lotSize"] = meta["size"].clone()
    }
    let style = &mut wb["lotStyle"];
    style["authored"] = json!(true);
    style["colorsAuthored"] = json!([true, true, true, true]);
    for key in [
        "colors",
        "borderColors",
        "borderWidths",
        "borderPatternIndices",
        "colorHeights",
        "borderHeights",
        "baseTile",
        "tilePeriod",
    ] {
        if meta.get(key).is_some() {
            style[key] = meta[key].clone()
        }
    }
    let lot = &mut scene["lot"];
    lot["colors"] = json!(
        (0..4)
            .map(|i| json!({"rgba":meta["colors"][i],"authored":true}))
            .collect::<Vec<_>>()
    );
    lot["borderPatterns"] = meta["borderPatternIndices"].clone();
    for key in [
        "size",
        "baseTile",
        "tilePeriod",
        "borderColors",
        "borderWidths",
        "colorHeights",
        "borderHeights",
    ] {
        if meta.get(key).is_some() {
            lot[key] = meta[key].clone()
        }
    }
    Ok(())
}

// Exact authored edge weights, including the narrow-stripe exclusion in relief.ts.
/// Derive the exported LotMask from editable RGBA rows. Width must be nonzero.
pub fn edges(data: &[u8], w: usize, meta: &Value) -> Vec<u8> {
    let mut result = data.to_vec();
    let h = data.len() / 4 / w;
    for channel in 0..4 {
        if meta["outlineSlots"][channel] != true {
            continue;
        }
        let limit =
            ((meta["borderWidths"][channel].as_f64().unwrap_or(0.) * 32.).ceil() as usize).min(8);
        if limit == 0 {
            continue;
        }
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4 + channel;
                if data[i] != 255 {
                    continue;
                }
                for d in 1..=limit {
                    let l = x >= d && data[i - d * 4] == 0;
                    let r = x + d < w && data[i + d * 4] == 0;
                    let u = y >= d && data[i - d * w * 4] == 0;
                    let b = y + d < h && data[i + d * w * 4] == 0;
                    if l || r || u || b {
                        if !(l && r || u && b) {
                            result[i] = 128 + 8 * (d as u8 - 1)
                        }
                        break;
                    }
                }
            }
        }
    }
    result
}

// LotDrawingShelf.vue. Library entries are independent copies. Only editing
// the current drawing (Ground::save) may update the bound scene.
pub mod drawings {
    use super::*;
    const LIB: &str = "assets/lot/library";
    fn paths(root: &Path, id: &str) -> Result<[PathBuf; 2]> {
        if id.len() != 36 || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return Err("lot.invalid".into());
        }
        Ok([
            safe_path(root, &format!("{LIB}/{id}.json"))?,
            safe_path(root, &format!("{LIB}/{id}.rgba"))?,
        ])
    }
    fn metadata(path: &Path) -> Result<Value> {
        let doc = serde_json::from_slice(&read(path, 4 * 1024 * 1024)?.ok_or("lot.incomplete")?)
            .map_err(|_| "lot.invalid")?;
        validate(&doc)?;
        Ok(doc)
    }
    pub fn list(root: &Path) -> Result<Vec<(String, Value)>> {
        let path = safe_path(root, LIB)?;
        if !path.exists() {
            return Ok(vec![]);
        }
        let mut rows = vec![];
        for f in fs::read_dir(path).map_err(|e| e.to_string())?.flatten() {
            let name = f.file_name();
            let Some(id) = name.to_str().and_then(|s| s.strip_suffix(".json")) else {
                continue;
            };
            let Ok([path, _]) = paths(root, id) else {
                continue;
            };
            if let Ok(meta) = metadata(&path)
                && meta["thumb"]
                    .as_str()
                    .is_some_and(|v| v.starts_with("data:image/png;base64,"))
            {
                rows.push((id.to_owned(), meta));
            }
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(rows)
    }
    pub fn store(root: &Path, id: &str, meta: &Value, mask: &[u8]) -> Result<()> {
        let [w, h] = validate(meta)?;
        if mask.len() != w as usize * h as usize * 4 {
            return Err("lot.mask".into());
        }
        let [doc, rgba] = paths(root, id)?;
        let bytes = serde_json::to_vec(meta).map_err(|e| e.to_string())?;
        if bytes.len() > 4 * 1024 * 1024 {
            return Err("lot.invalid".into());
        }
        fs::create_dir_all(doc.parent().ok_or("lot.project")?).map_err(|e| e.to_string())?;
        write_atomic(&rgba, mask, false).map_err(|e| e.to_string())?;
        if let Err(e) = write_atomic(&doc, &bytes, false) {
            if read(&rgba, 90 * 1024 * 1024)?.as_deref() == Some(mask) {
                let _ = fs::remove_file(&rgba);
            }
            return Err(e.to_string());
        }
        Ok(())
    }
    pub fn open(root: &Path, id: &str) -> Result<(Value, Vec<u8>)> {
        let [doc, rgba] = paths(root, id)?;
        let mut meta = metadata(&doc)?;
        let [w, h] = validate(&meta)?;
        let bytes = read(&rgba, 90 * 1024 * 1024)?.ok_or("lot.incomplete")?;
        if bytes.len() != w as usize * h as usize * 4 {
            return Err("lot.mask".into());
        }
        meta.as_object_mut().unwrap().remove("thumb");
        Ok((meta, bytes))
    }
    pub fn fit(size: [f64; 2], drawing: Option<(Value, Vec<u8>)>) -> Result<(Value, Vec<u8>)> {
        if !size.iter().all(|n| n.is_finite() && *n > 0.) {
            return Err("lot.invalid".into());
        }
        let Some((mut meta, mut bytes)) = drawing else {
            let meta = blank(size);
            let [w, h] = validate(&meta)?;
            return Ok((meta, vec![0; w as usize * h as usize * 4]));
        };
        let dims = validate(&meta)?;
        if bytes.len() != dims[0] as usize * dims[1] as usize * 4 {
            return Err("lot.mask".into());
        }
        let (next, density) = grid(size, meta["metersPerPixel"].as_f64().ok_or("lot.invalid")?);
        if dims != next {
            bytes = resample(&bytes, dims, next)
        }
        meta["width"] = json!(next[0]);
        meta["height"] = json!(next[1]);
        meta["size"] = json!(size);
        meta["metersPerPixel"] = json!(density);
        Ok((meta, bytes))
    }
}
