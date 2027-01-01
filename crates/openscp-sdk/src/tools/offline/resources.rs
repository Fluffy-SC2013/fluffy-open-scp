use super::*;
use crate::{
    building,
    properties::{self, Kind, PropertyFile},
    rw4, visual,
};
use std::borrow::Cow;

const MAX_ENTRY: usize = 32 << 20;
fn entry_bytes(p: &Package, id: ResourceId) -> Result<Vec<u8>, ToolError> {
    let e = p.entry(id).ok_or_else(|| fail("resource.missing"))?;
    if e.decompressed_size as usize > MAX_ENTRY || e.stored_len() as usize > MAX_ENTRY {
        return Err(ToolError::LimitExceeded);
    }
    p.read(e).map_err(|_| fail("resource.read"))
}

fn bytes<'a>(s: &'a OfflineInputs, key: &str) -> Result<Cow<'a, [u8]>, ToolError> {
    if key == "asset" {
        let data = s.asset.as_deref().ok_or_else(|| fail("asset.missing"))?;
        if data.len() > MAX_ENTRY {
            return Err(ToolError::LimitExceeded);
        }
        return Ok(Cow::Borrowed(data));
    }
    let package = s.package.as_ref().ok_or_else(|| fail("package.missing"))?;
    Ok(Cow::Owned(entry_bytes(package, tgi(key)?)?))
}
fn props(data: &[u8]) -> Result<PropertyFile, ToolError> {
    PropertyFile::parse_with_limits(
        data,
        properties::ParseLimits {
            max_entries: 32768,
            max_array_items: 65536,
            max_string_bytes: 1 << 20,
        },
    )
    .map_err(|_| fail("properties.invalid"))
}
fn kind_count(k: &Kind) -> usize {
    match k {
        Kind::Empty => 0,
        Kind::Scalar(_) => 1,
        Kind::Array(v) => v.len(),
    }
}
fn model(data: &[u8]) -> Result<rw4::Rw4File, ToolError> {
    visual::parse(data).map_err(|_| fail("rw4.invalid"))
}

// The scene reader guards mesh counts and understands flagged six-slot materials.
// Section inspection must not implicitly follow references to other resources.
fn static_model(s: &OfflineInputs, key: &str) -> Result<visual::Scene, ToolError> {
    struct ModelOnly<'a>(&'a [u8]);
    impl visual::Catalog for ModelOnly<'_> {
        fn candidates(&self, _: ResourceId, _: u32, _: u8, _: u32) -> Vec<visual::Source> {
            Vec::new()
        }
        fn read(&self, _: &visual::Source) -> std::io::Result<Vec<u8>> {
            Ok(self.0.to_vec())
        }
    }
    let id = if key == "asset" {
        ResourceId {
            type_id: visual::RW4,
            group: 0,
            instance: 0,
        }
    } else {
        tgi(key)?
    };
    let data = bytes(s, key)?;
    visual::scene(
        visual::Source {
            id,
            origin: key.into(),
        },
        &ModelOnly(&data),
    )
    .map_err(|e| fail(e.code()))
}

pub(super) fn register(t: &mut ToolRegistry, b: &Bound) -> Registry {
    add_package(t, b)?;
    if b.inputs.package.is_none() && b.inputs.asset.is_none() {
        return Ok(());
    }
    let key = || ("resource", string(26));
    b.add(
        t,
        "rw4.mesh",
        "读取指定 RW4 网格的顶点数和三角形数。",
        "Read vertex and triangle counts for an RW4 mesh section by hex TGI or asset.",
        object([key(), ("section", word())]),
        object([("vertices", size()), ("triangles", size())]),
        |_, s, a| {
            let scene = static_model(s, str_at(a, "resource"))?;
            let mesh = scene
                .meshes
                .iter()
                .find(|m| m.number == uint(a, "section"))
                .ok_or_else(|| fail("rw4.invalid_mesh"))?;
            Ok(json!({"vertices":mesh.vertices.len(),"triangles":mesh.triangles.len()}))
        },
    )?;
    b.add(
        t,
        "rw4.texture",
        "查询尺寸、格式和层数。RW4 指定区段，独立 Raster 省略区段。",
        "Read dimensions, format and mip count. Supply section for RW4, omit for Raster.",
        optional(object([key(), ("section", word())]), &["section"]),
        object([("width", word()), ("height", word()), ("format", string(64)), ("mips", word())]),
        |_, s, a| {
            let data = bytes(s, str_at(a, "resource"))?;
            if a["section"].is_null() {
                let texture = rw4::RasterImage::parse(&data).map_err(|_| fail("rw4.invalid_raster"))?;
                return Ok(json!({"width":texture.width,"height":texture.height,
                    "format":format!("D3DFMT_{}",texture.pixel_format),"mips":texture.mip_count}));
            }
            let texture = model(&data)?.decode_texture(&data, uint(a, "section")).map_err(|_| fail("rw4.invalid_texture"))?;
            Ok(json!({"width":texture.width,"height":texture.height,"format":format!("{:?}",texture.format()),"mips":texture.mip_count()}))
        },
    )?;
    b.add(
        t,
        "resource.inspect",
        "检查十六进制 TGI 或 asset 的签名、长度和摘要。",
        "Read format, length and SHA-256 for a hex TGI or asset.",
        object([key()]),
        object([("format", string(32)), ("bytes", size()), ("sha256", string(64))]),
        |_, s, a| {
            let data = bytes(s, str_at(a, "resource"))?;
            let format = crate::format::probe(&data).map_err(|_| fail("format.invalid_input"))?;
            Ok(json!({"format":format!("{format:?}"),"bytes":data.len(),"sha256":crate::distribution::Sha256Digest::of(&data).as_str()}))
        },
    )?;
    b.add(
        t,
        "properties.inspect",
        "按十六进制 TGI 或 asset 分页读取 PROP 的语义、属性类型和数量。",
        "Page PROP semantics, field hashes, types and counts for a hex TGI or asset.",
        page([key()]),
        object([("semantic", string(100)), ("semanticZh", string(100)), ("fields", paged(object([("hash", word()), ("type", string(64)), ("count", size())])))]),
        |_, s, a| {
            let key = str_at(a, "resource");
            let file = props(&bytes(s, key)?)?;
            let semantic = properties::property_semantic(&file, if key == "asset" { 0 } else { tgi(key)?.group });
            Ok(json!({"semantic":semantic.label_en(),"semanticZh":semantic.label_zh(),
                "fields":paginate(a,file.values.len(),file.values.iter().map(|p|json!({"hash":p.hash,"type":p.prop_type.name(),"count":kind_count(&p.kind)})))}))
        },
    )?;
    b.add(
        t,
        "properties.value",
        "按 TGI 或 asset、属性哈希和数组索引读取单个原生值。",
        "Read one serialized PROP value by hex TGI or asset, property hash and zero-based index.",
        object([key(), ("hash", word()), ("index", word())]),
        object([
            ("type", string(64)),
            ("count", size()),
            ("valueJson", string(16384)),
        ]),
        |_, s, a| {
            let file = props(&bytes(s, str_at(a, "resource"))?)?;
            let p = file
                .get(uint(a, "hash"))
                .ok_or_else(|| fail("properties.missing"))?;
            let i = uint(a, "index") as usize;
            let value = match &p.kind {
                Kind::Scalar(v) if i == 0 => Some(v),
                Kind::Array(v) => v.get(i),
                _ => None,
            }
            .ok_or_else(|| fail("properties.index"))?;
            let text = serde_json::to_string(value).map_err(|_| fail("properties.encoding"))?;
            if text.len() > 16384 {
                return Err(ToolError::LimitExceeded);
            }
            Ok(json!({"type":p.prop_type.name(),"count":kind_count(&p.kind),"valueJson":text}))
        },
    )?;
    b.add(
        t,
        "properties.references",
        "分页读取 PROP 资源键，检查当前包中是否存在完整 TGI。",
        "Page PROP keys by hex TGI or asset and check exact TGI presence in the bound package.",
        page([key()]),
        paged(object([
            ("hash", word()),
            ("tgi", string(26)),
            ("inPackage", boolean()),
        ])),
        |_, s, a| {
            let file = props(&bytes(s, str_at(a, "resource"))?)?;
            let refs = file.values.iter().flat_map(|p| {
                p.keys().map(move |k| {
                    (
                        p.hash,
                        ResourceId {
                            type_id: k.type_id,
                            group: k.group,
                            instance: k.instance,
                        },
                    )
                })
            });
            let count = file.values.iter().map(|p| p.keys().count()).sum();
            Ok(paginate(
                a,
                count,
                refs.map(|(hash, id)| {
                    json!({"hash":hash,"tgi":hex(id),
                "inPackage":s.package.as_ref().is_some_and(|p|p.entry(id).is_some())})
                }),
            ))
        },
    )?;
    b.add(
        t,
        "properties.locale",
        "分页读取已绑定本地化表（TGI 或 asset），可选按文本筛选。",
        "Search a locale table by hex TGI or asset, optionally filtering by text.",
        optional(page([key(), ("contains", string(128))]), &["contains"]),
        paged(object([("id", word()), ("text", string(384)), ("truncated", boolean())])),
        |_, s, a| {
            let locale = properties::locale::parse_string_table(&bytes(s, str_at(a, "resource"))?).map_err(|_| fail("locale.invalid"))?;
            let query = a["contains"].as_str().unwrap_or("");
            let mut rows: Vec<_> = locale.iter().filter(|(_, v)| v.contains(query)).collect();
            rows.sort_by_key(|(k, _)| **k);
            Ok(paginate(a, rows.len(), rows.iter().map(|(id, v)| json!({"id":id,"text":limited(v,384),"truncated":v.chars().count()>384}))))
        },
    )?;
    b.add(
        t,
        "rw4.sections",
        "分页检查 RW4 文件类型、区段大小与网格材质绑定数。",
        "Inspect RW4 sections and mesh binding counts by hex TGI or asset.",
        page([key()]),
        object([
            ("fileType", string(48)),
            ("bindings", size()),
            ("sections", paged(object([("number", word()), ("code", word()), ("kind", string(128)), ("bytes", size())]))),
        ]),
        |_, s, a| {
            let data = bytes(s, str_at(a, "resource"))?;
            let file = model(&data)?;
            Ok(json!({"fileType":format!("{:?}",file.file_type()),"bindings":file.decode_mesh_material_bindings(&data).len(),
                "sections":paginate(a,file.sections().len(),file.sections().iter().map(|v|json!({"number":v.number,"code":v.type_code,"kind":v.type_name().unwrap_or("unknown"),"bytes":v.size})))}))
        },
    )?;
    b.add(
        t,
        "rw4.material",
        "按 RW4 静态模型材质区段编号查询纹理槽及实例号。",
        "List slots and instances for a static model's material section by hex TGI or asset.",
        page([key(), ("section", word())]),
        paged(object([
            ("slot", word()),
            ("rawSlot", word()),
            ("instance", word()),
        ])),
        |_, s, a| {
            let scene = static_model(s, str_at(a, "resource"))?;
            let mat = scene
                .manifest
                .iter()
                .find(|e| e.material == uint(a, "section"))
                .ok_or_else(|| fail("rw4.invalid_material"))?;
            let visual::Material::Known { slots, .. } = &mat.data else {
                return Err(fail("rw4.raw_material"));
            };
            Ok(paginate(
                a,
                slots.len(),
                slots
                    .iter()
                    .map(|v| json!({"slot":v.slot,"rawSlot":v.slot_raw,"instance":v.instance})),
            ))
        },
    )
}

fn add_package(t: &mut ToolRegistry, b: &Bound) -> Registry {
    if b.inputs.package.is_none() {
        return Ok(());
    }
    b.add(
        t,
        "resource.preview-property",
        "在副本试算 PROP 数值变化，返回前后值，不写包。",
        "Simulate a numeric PROP change on an in-memory copy. No package is written.",
        object([
            ("tgi", string(26)),
            ("hash", word()),
            ("operation", choice(&["set", "add", "multiply"])),
            ("operand", num()),
        ]),
        object([("before", num()), ("after", num())]),
        |_, s, a| {
            use crate::resource::{Edit, ResourceChange, ScalarEdit, compose_resource};
            use properties::Value as Scalar;
            let id = tgi(str_at(a, "tgi"))?;
            if id.type_id != building::PROPERTY_TYPE {
                return Err(fail("properties.invalid_type"));
            }
            let hash = uint(a, "hash");
            let base = crate::package::OverlayEntry::new(
                id,
                entry_bytes(s.package.as_ref().unwrap(), id)?,
            );
            let scalar = |bytes: &[u8]| {
                props(bytes)?
                    .get(hash)
                    .and_then(|p| p.scalar().cloned())
                    .ok_or_else(|| fail("properties.missing_scalar"))
            };
            let before = scalar(&base.data)?;
            let x = a["operand"].as_f64().unwrap();
            let operand = match before {
                Scalar::Int32(_)
                    if x.fract() == 0. && (i32::MIN as f64..=i32::MAX as f64).contains(&x) =>
                {
                    Scalar::Int32(x as i32)
                }
                Scalar::UInt32(_) if x.fract() == 0. && (0.0..=u32::MAX as f64).contains(&x) => {
                    Scalar::UInt32(x as u32)
                }
                Scalar::Float(_) => Scalar::Float(x as f32),
                _ => return Err(fail("properties.invalid_operand")),
            };
            let edit = match str_at(a, "operation") {
                "set" => ScalarEdit::Set(operand),
                "add" => ScalarEdit::Add(operand),
                _ => ScalarEdit::Multiply(operand),
            };
            let result = compose_resource(
                &base,
                &[ResourceChange {
                    owner: "sdk.preview".into(),
                    order: 0,
                    edit: Edit::Property { hash, edit },
                }],
            )
            .map_err(|_| fail("resource.composition_failed"))?;
            let number = |v: Scalar| match v {
                Scalar::Int32(n) => json!(n),
                Scalar::UInt32(n) => json!(n),
                Scalar::Float(n) => json!(n),
                _ => Value::Null,
            };
            Ok(json!({"before":number(before),"after":number(scalar(&result.entry.data)?)}))
        },
    )?;
    b.add(
        t,
        "package.summary",
        "统计绑定 DBPF 的资源总数、压缩数量和声明大小。",
        "Summarize bound DBPF entry counts and declared sizes.",
        object([]),
        object([("entries", size()), ("compressed", size()), ("storedBytes", size()), ("decodedBytes", size()), ("types", size())]),
        |_, s, _| {
            let entries = s.package.as_ref().unwrap().entries();
            let mut types = std::collections::BTreeSet::new();
            let (mut stored, mut decoded, mut compressed) = (0u64, 0u64, 0usize);
            for v in entries {
                stored += v.stored_len() as u64;
                decoded += u64::from(v.decompressed_size);
                compressed += usize::from(v.compressed);
                types.insert(v.id.type_id);
            }
            Ok(json!({"entries":entries.len(),"compressed":compressed,"storedBytes":stored,"decodedBytes":decoded,"types":types.len()}))
        },
    )?;
    b.add(
        t,
        "package.search",
        "按可选的类型、组或实例编号筛选 DBPF，每页最多 64 个资源。",
        "Search DBPF by optional numeric type, group or instance. Up to 64 entries per page.",
        optional(page([("type", word()), ("group", word()), ("instance", word())]), &["type", "group", "instance"]),
        paged(object([("tgi", string(26)), ("compressed", boolean()), ("storedBytes", size()), ("decodedBytes", size())])),
        |_, s, a| {
            let iter = s
                .package
                .as_ref()
                .unwrap()
                .entries()
                .iter()
                .filter(|e| [("type", e.id.type_id), ("group", e.id.group), ("instance", e.id.instance)].into_iter().all(|(k, v)| a[k].is_null() || a[k] == v));
            Ok(paginate(
                a,
                iter.clone().count(),
                iter.map(|e| json!({"tgi":hex(e.id),"compressed":e.compressed,"storedBytes":e.stored_len(),"decodedBytes":e.decompressed_size})),
            ))
        },
    )?;
    b.add(
        t,
        "building.core",
        "追踪建筑完整父链。可提供已确认的菜单 TGI 作为创建锚点。",
        "Trace a building parent chain by exact TGI. Optionally supply a confirmed menu TGI as creation evidence.",
        optional(object([("unit", string(26)), ("menu", string(26))]), &["menu"]),
        object([("status", string(48)), ("chain", list(string(26), 65)), ("target", string(26))]),
        |ctx, s, a| {
            let p = s.package.as_ref().unwrap();
            let mut anchors = Vec::new();
            if let Some(key) = a["menu"].as_str() {
                let menu = tgi(key)?;
                anchors.push(building::menu_anchor(menu, &props(&entry_bytes(p, menu)?)?).ok_or_else(|| fail("building.invalid_menu"))?);
            }
            let core = building::resolve_core(tgi(str_at(a, "unit"))?, &anchors, |id| -> Result<_, ToolError> {
                ctx.checkpoint()?;
                if p.entry(id).is_none() {
                    return Ok(None);
                }
                props(&entry_bytes(p, id)?).map(Some)
            })?;
            use building::CoreStatus::*;
            let (status, target) = match core.status {
                Resolved(anchor) => ("resolved", Some(anchor.unit)),
                Unanchored => ("unanchored", None),
                Missing(id) => ("missing", Some(id)),
                Cycle(id) => ("cycle", Some(id)),
                InvalidParent(id) => ("invalidParent", Some(id)),
                UnsupportedRoot => ("unsupportedRoot", None),
                DepthLimit => ("depthLimit", None),
            };
            Ok(json!({"status":status,"chain":core.chain.into_iter().map(hex).collect::<Vec<_>>(),"target":target.map(hex).unwrap_or_default()}))
        },
    )?;
    b.add(
        t,
        "building.menu-anchor",
        "从已确认的菜单资源读取创建目标，保留不完整或歧义状态。",
        "Resolve a confirmed menu TGI against host-supplied Unit TGIs, preserving ambiguity.",
        object([("menu", string(26)), ("units", list(string(26), 1024))]),
        object([("status", string(32)), ("units", list(string(26), 1024))]),
        |_, s, a| {
            let menu = tgi(str_at(a, "menu"))?;
            let file = props(&entry_bytes(s.package.as_ref().unwrap(), menu)?)?;
            let units = a["units"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| tgi(v.as_str().unwrap()))
                .collect::<Result<Vec<_>, _>>()?;
            use building::MenuResolution::*;
            let (status, ids) = match building::resolve_menu_anchor(menu, &file, &units) {
                Resolved(v) => ("resolved", vec![v.unit]),
                MissingTarget => ("missingTarget", vec![]),
                InvalidTarget => ("invalidTarget", vec![]),
                MissingUnit(v) => ("missingUnit", vec![v]),
                Ambiguous(v) => ("ambiguous", v),
            };
            Ok(json!({"status":status,"units":ids.into_iter().map(hex).collect::<Vec<_>>()}))
        },
    )?;
    b.add(
        t,
        "visual.scene",
        "检查绑定包中 RW4 模型的网格与纹理解析状态，不采纳歧义引用。",
        "Inspect RW4 mesh and texture resolution in the bound package without choosing ambiguous references.",
        page([("model", string(26))]),
        object([
            ("meshes", size()),
            ("rawMaterials", size()),
            ("slots", paged(object([("mesh", word()), ("material", word()), ("slot", word()), ("instance", word()), ("status", string(32))]))),
        ]),
        |_, s, a| {
            let p = s.package.as_ref().unwrap();
            let model = visual::Source {
                id: tgi(str_at(a, "model"))?,
                origin: "package".into(),
            };
            let scene = visual::scene(model, &Catalog(p)).map_err(|e| fail(e.code()))?;
            let mut slots = Vec::new();
            let mut raw = 0;
            for e in &scene.manifest {
                let visual::Material::Known { slots: bindings, .. } = &e.data else {
                    raw += 1;
                    continue;
                };
                for v in bindings {
                    use visual::Resolution::*;
                    let status = match &v.texture {
                        Unbound => "unbound",
                        Missing => "missing",
                        Ambiguous(_) => "ambiguous",
                        Invalid(..) => "invalid",
                        Ready(_) => "ready",
                    };
                    slots.push(json!({"mesh":e.mesh,"material":e.material,"slot":v.slot,"instance":v.instance,"status":status}));
                }
            }
            Ok(json!({"meshes":scene.meshes.len(),"rawMaterials":raw,"slots":paginate(a,slots.len(),slots.into_iter())}))
        },
    )
}

struct Catalog<'a>(&'a Package);
impl visual::Catalog for Catalog<'_> {
    fn candidates(&self, _: ResourceId, _: u32, _: u8, instance: u32) -> Vec<visual::Source> {
        self.0
            .entries()
            .iter()
            .filter(|e| {
                e.id.instance == instance && matches!(e.id.type_id, visual::RW4 | visual::RASTER)
            })
            .map(|e| visual::Source {
                id: e.id,
                origin: "package".into(),
            })
            .collect()
    }
    fn read(&self, source: &visual::Source) -> std::io::Result<Vec<u8>> {
        entry_bytes(self.0, source.id).map_err(std::io::Error::other)
    }
}
