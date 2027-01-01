use super::*;
use crate::{save, save_editor, visual::city::City};
use base64::{Engine, engine::general_purpose::STANDARD};

pub(super) fn register(t: &mut ToolRegistry) -> Registry {
    add(
        t,
        "save.metadata",
        "解析地区元数据，统计城市状态，不返回账号或存档内容。",
        "Summarize region metadata and city statuses without disclosing account IDs or raw metadata.",
        object([("metadata", string(65536))]),
        object([
            ("cities", size()),
            ("claimed", size()),
            ("abandoned", size()),
            ("simulated", size()),
        ]),
        |_, a| {
            let r = save::metadata::RegionSummary::parse(
                str_at(a, "metadata").as_bytes(),
                262144,
                4096,
            )
            .map_err(|e| fail(e.code()))?;
            Ok(
                json!({"cities":r.cities.len(),"claimed":r.cities.iter().filter(|c|c.claimed==Some(true)).count(),
                "abandoned":r.cities.iter().filter(|c|c.abandoned==Some(true)).count(),
                "simulated":r.cities.iter().filter(|c|c.has_simulated==Some(true)).count()}),
            )
        },
    )?;
    add(
        t,
        "save.population",
        "由代理人数计算游戏显示人口。",
        "Convert agent count to the in-game displayed population.",
        object([("agents", word())]),
        object([("population", size())]),
        |_, a| {
            Ok(json!({"population":save::metadata::display_population(uint(a,"agents").into())}))
        },
    )?;
    add(
        t,
        "save.clock",
        "按指定周期与偏移计算模拟时钟。",
        "Convert ticks to a game clock using the supplied inverse day length and phase.",
        object([
            ("ticks", word()),
            ("inverseLength", num()),
            ("phase", num()),
        ]),
        object([("hour", word()), ("minute", word()), ("second", word())]),
        |_, a| {
            let clock = save::inspection::DayClock {
                inverse_length: a["inverseLength"].as_f64().unwrap(),
                phase: a["phase"].as_f64().unwrap(),
            };
            let value = clock
                .at_tick(uint(a, "ticks"))
                .map_err(|e| fail(e.code()))?;
            Ok(json!({"hour":value.hour,"minute":value.minute,"second":value.second}))
        },
    )?;
    add(
        t,
        "save.snapshot-name",
        "解析存档文件名中的时刻，不打开文件。",
        "Parse ticks and timestamp in a snapshot name without opening it.",
        object([("name", string(128))]),
        object([("ticks", string(20)), ("savedUnixMs", string(20))]),
        |_, a| {
            let snap = save::metadata::SnapshotName::parse(str_at(a, "name"))
                .map_err(|e| fail(e.code()))?;
            Ok(json!({"ticks":snap.ticks.to_string(),"savedUnixMs":snap.saved_unix_ms.to_string()}))
        },
    )?;
    add(
        t,
        "save-context.group",
        "校验并规范化存档组标识，不搜索用户目录。",
        "Validate and normalize a save group ID without scanning user folders.",
        object([("group", string(64))]),
        object([("group", string(16))]),
        |_, a| {
            let group = crate::save_context::GroupId::parse(str_at(a, "group"))
                .map_err(|e| fail(e.code()))?;
            Ok(json!({"group":group.as_str()}))
        },
    )?;
    add(
        t,
        "save-editor.brush",
        "预估圆形笔刷会覆盖的单元格数，不修改存档。",
        "Count cells covered by a circular brush in world metres without modifying a save.",
        object([
            ("side", int(1, 2048)),
            ("bounds", array(num(), 4, 4)),
            ("center", array(num(), 2, 2)),
            ("radius", num()),
        ]),
        object([("cells", size())]),
        |_, a| {
            let cells = save_editor::round_stamp(
                uint(a, "side") as usize,
                std::array::from_fn(|i| a["bounds"][i].as_f64().unwrap()),
                std::array::from_fn(|i| a["center"][i].as_f64().unwrap()),
                a["radius"].as_f64().unwrap(),
                1,
            )
            .map_err(|_| fail("save.invalid_brush"))?;
            Ok(json!({"cells":cells.len()}))
        },
    )
}
fn snapshot(s: &OfflineInputs) -> Result<save::Snapshot<'_>, ToolError> {
    s.save
        .as_ref()
        .unwrap()
        .inspect()
        .map_err(|e| fail(e.code()))
}
fn city(s: &OfflineInputs) -> Result<City, ToolError> {
    City::read(s.save.as_ref().unwrap(), 100000, 200000).map_err(|e| fail(e.code()))
}
pub(super) fn cells_input() -> ToolSchema {
    object([
        ("mapId", word()),
        (
            "edits",
            array(
                object([
                    ("x", word()),
                    ("y", word()),
                    ("value", int(i32::MIN.into(), i32::MAX.into())),
                ]),
                1,
                1024,
            ),
        ),
    ])
}
pub(super) fn cell_edits(a: &Value) -> Vec<save_editor::CellEdit> {
    a["edits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| save_editor::CellEdit {
            x: uint(e, "x") as usize,
            y: uint(e, "y") as usize,
            value: e["value"].as_i64().unwrap() as i32,
        })
        .collect()
}

pub(super) fn bind(t: &mut ToolRegistry, b: &Bound) -> Registry {
    if b.inputs.save.is_none() {
        return Ok(());
    }
    b.add(
        t,
        "save.inspect",
        "检查绑定 EGB 的头部、网格和未解析尾部长度。",
        "Inspect the bound EGB header, validated grids and opaque tail size.",
        object([]),
        object([
            ("version", word()),
            ("scriptsVersion", word()),
            ("mapVersion", word()),
            ("encoding", string(16)),
            ("ticks", word()),
            ("environment", word()),
            ("mapCount", size()),
            ("opaqueBytes", size()),
        ]),
        |_, s, _| {
            let view = snapshot(s)?;
            let h = view.header;
            Ok(json!({"version":h.version,"scriptsVersion":h.scripts_version,"mapVersion":h.map_version,
                "encoding":format!("{:?}",s.save.as_ref().unwrap().encoding()),"ticks":h.ticks,
                "environment":h.environment,"mapCount":view.maps.len(),"opaqueBytes":view.opaque_tail.len()}))
        },
    )?;
    b.add(
        t,
        "save.grids",
        "列出存档模拟网格的编号和边长。",
        "List save simulation grid IDs and side lengths.",
        page([]),
        paged(object([("id", word()), ("side", size())])),
        |_, s, a| {
            let view = snapshot(s)?;
            Ok(paginate(
                a,
                view.maps.len(),
                view.maps.iter().map(|m| json!({"id":m.id,"side":m.side})),
            ))
        },
    )?;
    b.add(
        t,
        "save.resources",
        "统计存档资源、污染和辐射图层。",
        "Summarize resource, pollution and radiation grids in the bound save.",
        page([]),
        paged(object([
            ("id", word()),
            ("kind", string(48)),
            ("min", int(i32::MIN.into(), i32::MAX.into())),
            ("max", int(i32::MIN.into(), i32::MAX.into())),
            ("positiveCells", size()),
            ("total", string(24)),
        ])),
        |_, s, a| {
            let grids = snapshot(s)?.resource_grids();
            Ok(paginate(
                a,
                grids.len(),
                grids.iter().map(|g| {
                    json!({"id":g.map_id,"kind":g.kind,"min":g.minimum,
                "max":g.maximum,"positiveCells":g.positive_cells,"total":g.signed_total.to_string()})
                }),
            ))
        },
    )?;
    b.add(
        t,
        "save.sample",
        "读取指定网格的单元格原始值，坐标从零开始。",
        "Read a raw save grid cell using zero-based coordinates.",
        object([("mapId", word()), ("x", word()), ("y", word())]),
        object([("value", int(i32::MIN.into(), i32::MAX.into()))]),
        |_, s, a| {
            let view = snapshot(s)?;
            let grid = view
                .maps
                .iter()
                .find(|g| g.id == uint(a, "mapId"))
                .ok_or_else(|| fail("save.missing_map"))?;
            let (x, y) = (uint(a, "x") as usize, uint(a, "y") as usize);
            if x >= grid.side || y >= grid.side {
                return Err(fail("save.out_of_grid"));
            }
            Ok(json!({"value":grid.values().nth(y*grid.side+x)}))
        },
    )?;
    b.add(
        t,
        "save.wind",
        "读取当前风向和风速。缺失项省略。",
        "Read wind direction and speed when present in the snapshot.",
        object([]),
        optional(
            object([
                ("degrees", word()),
                ("speed", int(i32::MIN.into(), i32::MAX.into())),
            ]),
            &["degrees", "speed"],
        ),
        |_, s, _| {
            let bytes = s.save.as_ref().unwrap().decoded_bytes();
            let mut data = json!({});
            if let Some(d) =
                save_editor::read_wind_direction(bytes).map_err(|_| fail("save.wind"))?
            {
                data["degrees"] = json!(d);
            }
            if let Some(v) = crate::properties::region_state::wind::read_wind_speed(bytes)
                .map_err(|_| fail("save.wind"))?
            {
                data["speed"] = json!(v);
            }
            Ok(data)
        },
    )?;
    b.add(
        t,
        "save-editor.preview-cells",
        "在内存副本试算修改并回读校验，不保存、不写盘。",
        "Simulate cell edits on a private copy, validate readback and discard the result.",
        cells_input(),
        object([("changedCells", size()), ("tailUnchanged", boolean())]),
        |ctx, s, a| {
            let view = snapshot(s)?;
            let id = uint(a, "mapId");
            let before = view.maps.iter().find(|g| g.id == id).ok_or_else(|| fail("save.missing_map"))?;
            let edits=cell_edits(a);
            ctx.checkpoint()?;
            let data = save_editor::patch_maps(s.save.as_ref().unwrap().decoded_bytes(), view.header.environment, &[(id, edits)].into(), Default::default()).map_err(|e| fail(e.code()))?;
            let after = save::Snapshot::parse(&data, Default::default()).map_err(|e| fail(e.code()))?;
            let grid = after.maps.iter().find(|g| g.id == id).ok_or_else(|| fail("save.missing_map"))?;
            Ok(json!({"changedCells":before.values().zip(grid.values()).filter(|(x,y)|x!=y).count(),"tailUnchanged":view.opaque_tail==after.opaque_tail}))
        },
    )?;
    b.add(
        t,
        "visual.city",
        "列出城市单位与坐标并汇总曲线数量。",
        "List saved city units and positions with the curve count.",
        page([]),
        object([
            ("curves", size()),
            ("units", paged(object([("key", string(20)), ("definition", word()), ("graphicsGroup", word()), ("position", array(num(), 3, 3))]))),
        ]),
        |_, s, a| {
            let city = city(s)?;
            Ok(json!({"curves":city.curves.len(),"units":paginate(a,city.units.len(),city.units.iter().map(|u|json!({
                "key":u.key().to_string(),"definition":u.state.id,"graphicsGroup":u.state.graphics_group,"position":u.state.position}))) }))
        },
    )?;
    if b.inputs.package.is_none() {
        return Ok(());
    }
    b.add(
        t,
        "restoration.overview",
        "按绑定的存档、地图和模型来源离线还原并统计场景。",
        "Summarize offline geometry reconstructed from a save, map and ordered model sources.",
        object([]),
        object([("batches", size()), ("unresolved", size()), ("terrainVertices", size()), ("lineVertices", size())]),
        |ctx, s, _| {
            let city = city(s)?;
            ctx.checkpoint()?;
            let view = snapshot(s)?;
            let side = view.maps.first().ok_or_else(|| fail("save_view.invalid_grid"))?.side;
            if view.maps.iter().any(|grid| grid.side != side) {
                return Err(fail("save_view.invalid_grid"));
            }
            let terrain = crate::visual::city::Terrain::for_grid(&city, s.package.as_ref().unwrap(), side).map_err(|e| fail(e.code()))?;
            let scene = crate::restoration::build_terrain(&city, &terrain, &s.sources, 500000, false, None).map_err(|e| fail(e.code()))?;
            Ok(json!({"batches":scene.batches.len(),"unresolved":scene.unresolved.len(),"terrainVertices":scene.terrain.len(),"lineVertices":scene.lines.len()}))
        },
    )?;
    b.add(
        t,
        "save-visualization.thumbnail",
        "使用存档和地图绘制静态城市缩略图，返回 PNG。",
        "Render a static city thumbnail from the bound save and map as a PNG.",
        object([("pixels", int(32, 96))]),
        object([("pixels", word()), ("pngBase64", string(65536))]),
        |ctx, s, a| {
            let scene = crate::save_visualization::Scene::read(
                s.save.as_ref().unwrap(),
                s.package.as_ref().unwrap(),
                &s.sources,
                500000,
                [0; 3],
            )
            .map_err(|_| fail("save_view.read"))?;
            let pixels = uint(a, "pixels");
            ctx.checkpoint()?;
            let png = scene
                .snapshot_png(pixels)
                .map_err(|_| fail("save_view.png"))?;
            Ok(json!({"pixels":pixels,"pngBase64":STANDARD.encode(png)}))
        },
    )
}
