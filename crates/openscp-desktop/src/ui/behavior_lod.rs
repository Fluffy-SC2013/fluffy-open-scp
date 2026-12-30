//! Native counterpart of simplifyBuildingMesh.ts and lodGenerator.worker.ts.
//! Reduce only Building40's packed stream layout. Each new container is
//! committed and read back by mod_flow_lod::save using the original materials.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::HashSet;

#[cfg(test)]
#[path = "behavior_lod_tests.rs"]
mod tests;

// simplifyBuildingMesh.ts::encode writes JSON.stringify(doc) into the GLB.
// In particular, f32 bounds become JS Numbers, with no ".0" on whole
// values. Even one extra digit can shift BIN alignment and the LOTM asset ID.
// Keep this representation local to the GLB header.
struct GlbJson;
impl serde_json::ser::Formatter for GlbJson {
    fn write_f64<W: ?Sized + std::io::Write>(
        &mut self,
        out: &mut W,
        value: f64,
    ) -> std::io::Result<()> {
        out.write_all(ryu_js::Buffer::new().format_finite(value).as_bytes())
    }
}
fn encode_header(doc: &Value) -> Option<Vec<u8>> {
    let mut header = Vec::new();
    let mut serializer = serde_json::Serializer::with_formatter(&mut header, GlbJson);
    serde::Serialize::serialize(doc, &mut serializer).ok()?;
    header.resize(header.len().next_multiple_of(4), b' ');
    Some(header)
}

fn index(x: &Value) -> Option<usize> {
    usize::try_from(x.as_u64()?).ok()
}
fn compact(glb: &[u8], level: usize) -> Option<Option<Vec<u8>>> {
    let word = |i| -> Option<usize> {
        Some(u32::from_le_bytes(glb.get(i..i + 4)?.try_into().ok()?) as usize)
    };
    if word(0)? != 0x46546c67 || word(4)? != 2 || word(8)? != glb.len() || word(16)? != 0x4e4f534a {
        return None;
    }
    let end = 20 + word(12)?;
    let mut doc: Value = serde_json::from_slice(glb.get(20..end)?).ok()?;
    let bytes = glb.get(end + 8..)?;
    if word(end + 4)? != 0x004e4942 || word(end)? != bytes.len() {
        return None;
    }
    let prim = &doc["meshes"][0]["primitives"][0];
    let attrs = prim["attributes"].as_object()?;
    let indices = index(&prim["indices"])?;
    let pos = index(&attrs["POSITION"])?;
    let access = &doc["accessors"];
    let count = index(&access[pos]["count"])?;
    let n = index(&access[indices]["count"])?;
    let stride = match access[indices]["componentType"].as_u64()? {
        5123 => 2,
        5125 => 4,
        _ => return None,
    };
    if array(&doc["buffers"]).len() != 1
        || array(&doc["meshes"]).len() != 1
        || array(&doc["meshes"][0]["primitives"]).len() != 1
        || !prim["targets"].is_null()
        || prim["mode"].as_u64().unwrap_or(4) != 4
        || access[pos]["type"] != "VEC3"
        || access[indices]["type"] != "SCALAR"
        || count == 0
        || n == 0
        || n % 3 != 0
        || count > 4_000_000
        || n > 12_000_000
        || attrs.len() + 1 != array(access).len()
    {
        return None;
    }
    let mut streams = vec![];
    for view in array(&doc["bufferViews"]) {
        if view["buffer"] != 0 || index(&view["byteStride"]).unwrap_or(0) != 0 {
            return None;
        }
        let off = index(&view["byteOffset"]).unwrap_or(0);
        let len = index(&view["byteLength"])?;
        streams.push(bytes.get(off..off.checked_add(len)?)?);
    }
    let mut columns = vec![];
    let mut seen = HashSet::new();
    let mut views = HashSet::new();
    for slot in attrs.values().map(index).chain([Some(indices)]) {
        let slot = slot?;
        let a = &access[slot];
        let view = index(&a["bufferView"])?;
        if !seen.insert(slot)
            || !views.insert(view)
            || index(&a["byteOffset"]).unwrap_or(0) != 0
            || !a["sparse"].is_null()
        {
            return None;
        }
        if slot == indices {
            continue;
        }
        let width = match a["type"].as_str()? {
            "SCALAR" => 4,
            "VEC2" => 8,
            "VEC3" => 12,
            "VEC4" => 16,
            _ => return None,
        };
        if a["componentType"] != 5126
            || index(&a["count"])? != count
            || streams.get(view)?.len() != count * width
        {
            return None;
        }
        columns.push((slot, view, width));
    }
    let ib = index(&access[indices]["bufferView"])?;
    let input = streams.get(ib)?;
    if input.len() != n * stride {
        return None;
    }
    // Exact attribute matches only, including every UV seam, tangent and seed.
    let mut weld = Vec::with_capacity(count);
    let mut unique = HashMap::new();
    for i in 0..count {
        let mut key = Vec::new();
        for &(_, v, w) in &columns {
            for b in streams[v][i * w..(i + 1) * w].chunks_exact(4) {
                let f = f32::from_le_bytes(b.try_into().ok()?);
                if !f.is_finite() {
                    return None;
                }
                key.push(if f == 0. { 0 } else { f.to_bits() });
            }
        }
        weld.push(*unique.entry(key).or_insert(i as u32));
    }
    drop(unique);
    let mut ids = Vec::with_capacity(n);
    for index in input.chunks_exact(stride) {
        let i = if stride == 2 {
            u16::from_le_bytes(index.try_into().ok()?) as usize
        } else {
            u32::from_le_bytes(index.try_into().ok()?) as usize
        };
        ids.push(*weld.get(i)?);
    }
    let position = streams[index(&access[pos]["bufferView"])?];
    let adapter = meshopt::VertexDataAdapter::new(position, 12, 0).ok()?;
    let result = meshopt::simplify(
        &ids,
        &adapter,
        3 * (n / 6).max(1),
        match level {
            2 => 0.01,
            3 => 0.02,
            _ => 0.04,
        },
        meshopt::SimplifyOptions::Prune,
        None,
    );
    if result.is_empty() || result.len() >= n {
        return Some(None);
    }
    let mut remap = HashMap::new();
    let mut used = vec![];
    let mut ib_out = Vec::new();
    for &i in &result {
        let idx = *remap.entry(i).or_insert_with(|| {
            used.push(i as usize);
            (used.len() - 1) as u32
        });
        if stride == 2 && idx > u16::MAX as u32 {
            return None;
        }
        ib_out.extend_from_slice(&idx.to_le_bytes()[..stride]);
    }
    let mut output = Vec::with_capacity(streams.len());
    if streams
        .iter()
        .try_fold(0usize, |s, x| s.checked_add(x.len()))?
        > glb.len()
    {
        return None;
    }
    output.extend(streams.iter().map(|s| s.to_vec()));
    output[ib] = ib_out;
    for (slot, v, w) in columns {
        let mut data = Vec::with_capacity(used.len() * w);
        for &i in &used {
            data.extend_from_slice(streams[v].get(i * w..(i + 1) * w)?);
        }
        let a = &mut doc["accessors"][slot];
        a["count"] = json!(used.len());
        if !a["min"].is_null() || !a["max"].is_null() {
            let mut lo = vec![f32::INFINITY; w / 4];
            let mut hi = vec![f32::NEG_INFINITY; w / 4];
            for (i, b) in data.chunks_exact(4).enumerate() {
                let axis = i % (w / 4);
                let f = f32::from_le_bytes(b.try_into().ok()?);
                lo[axis] = lo[axis].min(f);
                hi[axis] = hi[axis].max(f);
            }
            a["min"] = json!(lo);
            a["max"] = json!(hi);
        }
        output[v] = data;
    }
    let idx = &mut doc["accessors"][indices];
    idx["count"] = json!(result.len());
    if !idx["min"].is_null() {
        idx["min"] = json!([0]);
    }
    if !idx["max"].is_null() {
        idx["max"] = json!([used.len() - 1]);
    }
    let mut bin = vec![];
    for (i, data) in output.iter().enumerate() {
        let view = &mut doc["bufferViews"][i];
        view["byteOffset"] = json!(bin.len());
        view["byteLength"] = json!(data.len());
        bin.extend_from_slice(data);
        bin.resize(bin.len().next_multiple_of(4), 0);
    }
    doc["buffers"][0]["byteLength"] = json!(bin.len());
    let header = encode_header(&doc)?;
    let mut out = Vec::new();
    for word in [
        0x46546c67,
        2,
        (28 + header.len() + bin.len()) as u32,
        header.len() as u32,
        0x4e4f534a,
    ] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out.extend(header);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004e4942u32.to_le_bytes());
    out.extend(bin);
    Some(Some(out))
}
pub(super) fn generate(
    a: &Services,
    project: &str,
    primary: &str,
    lods: Vec<Value>,
    l: Locale,
) -> Result<Vec<Value>, CommandError> {
    generate_until(a, project, primary, lods, l, 3)
}
fn generate_until(
    a: &Services,
    project: &str,
    primary: &str,
    mut lods: Vec<Value>,
    l: Locale,
    limit: usize,
) -> Result<Vec<Value>, CommandError> {
    let flow = |action: &str, payload: Value| {
        a.block_on(code_flow(
            &a.state,
            FlowRequest {
                project: project.into(),
                action: action.into(),
                payload,
            },
        ))
    };
    let invalid = || {
        support::invalid(l.t(
            "不支持的建筑网格布局。",
            "Unsupported building mesh layout.",
        ))
    };
    while lods.len() < limit {
        let source = lods.last().and_then(Value::as_str).unwrap_or(primary);
        let file = flow("read-asset", json!({"asset":source}))?;
        let bytes = STANDARD
            .decode(file["base64"].as_str().ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        let parsed = service::asset_build_m1::lotm::parse(&bytes).map_err(support::invalid)?;
        let mut reduced = false;
        let mut meshes = vec![];
        for glb in &parsed.meshes {
            let mesh = compact(glb, lods.len() + 2).ok_or_else(invalid)?;
            reduced |= mesh.is_some();
            meshes.push(STANDARD.encode(mesh.as_ref().unwrap_or(glb)));
        }
        if !reduced {
            break;
        }
        let next = flow(
            "save-generated-lod",
            json!({"source":source,"meshes":meshes}),
        )?;
        lods.push(
            next.get("asset")
                .filter(|x| x.is_string())
                .ok_or_else(invalid)?
                .clone(),
        );
    }
    Ok(lods)
}
pub(super) fn start(s: &mut Studio, cx: &mut Context<Studio>) {
    let Some(b) = s.shell.flow.behavior.as_mut() else {
        return;
    };
    let l = s.language;
    if let Err(e) = b.flush(cx, l) {
        s.failed = Some(e);
        cx.notify();
        return;
    }
    let project = b.project.clone();
    let data = &b.draft.data;
    let Some(path) = data
        .get("assetPath")
        .unwrap_or(&data["nativeLotm"])
        .as_str()
        .map(str::to_owned)
    else {
        return;
    };
    let old = array(&data["lodModels"]).to_vec();
    let count = old.len();
    let single = !b.assets.child && !b.assets.editing_primary;
    s.service(
        cx,
        move |a| {
            if single {
                generate_until(a, &project, &path, old, l, count + 1)
            } else {
                generate(a, &project, &path, old, l)
            }
        },
        move |s, levels, cx| {
            if count == levels.len() {
                s.failed = Some(
                    l.t(
                        "当前模型无法继续安全减面，请手动导入下一档。",
                        "No further reduction is possible. Import the next level manually.",
                    )
                    .to_owned(),
                );
                cx.notify();
            } else if single {
                s.commit_lod(json!(levels), 0, cx)
            } else {
                s.edit_behavior(cx, |b, _| b.mutate(|d| d.data["lodModels"] = json!(levels)));
            }
        },
    )
}
