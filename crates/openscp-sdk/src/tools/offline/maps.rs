use super::*;
use crate::{
    map::{native, transport},
    properties::{
        camera_bounds::CameraConstraintProfile, map_expansion, play_area::PlayArea,
        region_authoring as coastal, region_map,
    },
};

pub(super) fn register(t: &mut ToolRegistry) -> Registry {
    add(
        t,
        "map.coastal-preview",
        "按种子生成 8192 米海岸地形，返回水域比例与由南至北的 16×16 采样高度（米）。",
        "Generate an 8192 m coastal terrain by seed. Return wet cell fraction and 16x16 heights in metres, south first.",
        object([("seed", word())]),
        object([
            ("sideMeters", word()),
            ("wetFraction", num()),
            ("heightMeters", array(array(num(), 16, 16), 16, 16)),
            ("highwayEntry", word()),
        ]),
        |ctx, a| {
            let region = coastal::generate_coastal_region(coastal::CoastalRegionSpec {
                seed: uint(a, "seed"),
            });
            ctx.checkpoint()?;
            let step = coastal::HEIGHT_SIDE / 16;
            let field = (0..16)
                .map(|y| {
                    (0..16)
                        .map(|x| {
                            let i =
                                (y * step + step / 2) * coastal::HEIGHT_SIDE + x * step + step / 2;
                            f64::from(region.heights[i]) / 32. - 1024.
                        })
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            let wet = region.water_depth.iter().filter(|d| **d > 0).count();
            Ok(
                json!({"sideMeters":coastal::SIDE_METERS,"wetFraction":wet as f64/region.water_depth.len() as f64,
                "heightMeters":field,"highwayEntry":region.highway.entry_id}),
            )
        },
    )?;
    add(
        t,
        "map.plan-expansion",
        "校验城市扩展计划，返回网格间距、分块和每层内存增量。",
        "Check city expansion geometry, sampling and extra bytes per layer.",
        object([
            ("origin", array(num(), 2, 2)),
            ("sideMeters", int(2048, 32768)),
            ("ecoSize", int(128, 65536)),
            ("terrainTexSize", int(256, 512)),
            ("verticalBounds", array(num(), 2, 2)),
        ]),
        object([
            ("cellMeters", num()),
            ("sampleSpacingMeters", num()),
            ("tileCount", size()),
            ("extraBytes", int(i64::MIN, i64::MAX)),
            ("runtimeVerified", boolean()),
            ("requirements", list(string(512), 64)),
        ]),
        |_, a| {
            let plan = map_expansion::plan(&map_expansion::ExpansionRequest {
                city_origin: point(&a["origin"]),
                side_meters: uint(a, "sideMeters") as f32,
                eco_size: uint(a, "ecoSize"),
                terrain_tex_size: uint(a, "terrainTexSize"),
                vertical_bounds: point(&a["verticalBounds"]),
            })
            .map_err(fail)?;
            Ok(
                json!({"cellMeters":plan.eco_cell_meters,"sampleSpacingMeters":plan.terrain_sample_spacing_meters,
                "tileCount":plan.height_tiles.len(),"extraBytes":plan.extra_cell_bytes_per_layer,
                "runtimeVerified":plan.runtime_verified,"requirements":plan.required_contracts}),
            )
        },
    )?;
    add(
        t,
        "map.camera",
        "按原版城市边界计算镜头目标和限制层。",
        "Evaluate the retail city camera target and clamping layers.",
        object([
            ("center", array(num(), 2, 2)),
            ("target", array(num(), 3, 3)),
            ("relative", boolean()),
        ]),
        object([
            ("target", array(num(), 3, 3)),
            ("layers", list(string(32), 16)),
        ]),
        |_, a| {
            let profile =
                CameraConstraintProfile::retail_city(PlayArea::retail_city(point(&a["center"])));
            let trace = profile.evaluate(point(&a["target"]), a["relative"] == true);
            Ok(
                json!({"target":trace.final_target,"layers":trace.layers.iter().map(|v|format!("{v:?}")).collect::<Vec<_>>()}),
            )
        },
    )?;
    add(
        t,
        "map.city-zoom-key",
        "计算城市缩放图资源 TGI。",
        "Compute the city zoom artwork TGI.",
        object([("template", string(128)), ("uid", string(64))]),
        object([("tgi", string(26))]),
        |_, a| {
            Ok(
                json!({"tgi":hex(crate::map::city_zoom::resource(str_at(a,"template"),str_at(a,"uid")))}),
            )
        },
    )?;
    add(
        t,
        "map.transport-entry",
        "识别交通入口的高速、铁路和地面标志。",
        "Classify a transport entry using SDK highway, rail and ground predicates.",
        object([("entryId", word())]),
        object([
            ("highway", boolean()),
            ("rail", boolean()),
            ("ground", boolean()),
        ]),
        |_, a| {
            let id = uint(a, "entryId");
            Ok(
                json!({"highway":transport::is_highway_entry(id),"rail":transport::is_rail_entry(id),"ground":transport::is_ground_entry(id)}),
            )
        },
    )
}

pub(super) fn bind(t: &mut ToolRegistry, b: &Bound) -> Registry {
    if b.inputs.asset.is_some() {
        b.add(
            t,
            "map.decode-routes",
            "分页读取绑定的独立 EcoPathSet 路段摘要。",
            "Page through a bound standalone EcoPathSet, reporting entry types and endpoints.",
            page([]),
            paged(object([
                ("entryId", word()),
                ("vertices", size()),
                ("start", array(num(), 3, 3)),
                ("end", array(num(), 3, 3)),
            ])),
            |_, src, a| {
                let paths = transport::decode_paths(src.asset.as_deref().unwrap())
                    .map_err(|_| fail("map.invalid_paths"))?;
                Ok(paginate(
                    a,
                    paths.len(),
                    paths.iter().map(|p| {
                        json!({"entryId":p.entry_id,"vertices":p.vertices.len(),
                    "start":p.vertices.first(),"end":p.vertices.last()})
                    }),
                ))
            },
        )?;
    }
    if b.inputs.package.is_none() {
        return Ok(());
    }
    let group = || object([("group", word())]);
    b.add(
        t,
        "map.water",
        "查询原生地区水面参数，缺失字段省略。",
        "Read the region water parameters, omitting absent fields.",
        group(),
        optional(
            object([
                ("timeStepFactor", num()),
                ("specularPower", num()),
                ("specularScale", num()),
            ]),
            &["timeStepFactor", "specularPower", "specularScale"],
        ),
        |_, s, a| {
            let params = crate::properties::region_3d::region_water_params(
                s.package.as_ref().unwrap(),
                uint(a, "group"),
            )
            .ok_or_else(|| fail("map.missing_water"))?;
            let mut data = json!({});
            for (k, v) in [
                ("timeStepFactor", params.time_step_factor),
                ("specularPower", params.specular_power),
                ("specularScale", params.specular_scale),
            ] {
                if let Some(value) = v {
                    data[k] = json!(value);
                }
            }
            Ok(data)
        },
    )?;
    b.add(
        t,
        "map.region",
        "读取地图包中指定地区的可见宽度与海平面，缺失字段省略。",
        "Read visible width and sea level for a terrain group, omitting absent metadata.",
        group(),
        optional(
            object([
                ("group", word()),
                ("visibleMeters", word()),
                ("seaLevel", num()),
            ]),
            &["visibleMeters", "seaLevel"],
        ),
        |_, s, a| {
            let p = s.package.as_ref().unwrap();
            let g = uint(a, "group");
            let mut out = json!({"group":g});
            if let Some(v) = native::region_visible_size(p, g) {
                out["visibleMeters"] = json!(v);
            }
            if let Some(v) = native::sea_level(p, g) {
                out["seaLevel"] = json!(v);
            }
            if out.as_object().unwrap().len() == 1 {
                return Err(fail("map.missing_descriptor"));
            }
            Ok(out)
        },
    )?;
    b.add(
        t,
        "map.city-plots",
        "按地区数字 ID 分页查询城市位置与原版默认范围。",
        "List city plots by numeric region ID using stock extents, without a PlayArea override.",
        page([("numericId", string(64))]),
        paged(object([
            ("uid", string(96)),
            ("group", word()),
            ("x", num()),
            ("y", num()),
            ("extent", array(num(), 2, 2)),
        ])),
        |_, s, a| {
            let rows =
                native::city_plots(s.package.as_ref().unwrap(), str_at(a, "numericId"), None)
                    .ok_or_else(|| fail("map.missing_plots"))?;
            Ok(paginate(
                a,
                rows.len(),
                rows.iter().map(
                    |p| json!({"uid":p.uid,"group":p.group,"x":p.x,"y":p.y,"extent":p.extent}),
                ),
            ))
        },
    )?;
    b.add(
        t,
        "map.height-summary",
        "统计完整原生高程场的原始值与采样点。",
        "Summarize raw samples across the full native height field and sample a grid coordinate.",
        object([("group", word()), ("x", int(0, 4095)), ("y", int(0, 4095))]),
        object([("side", size()), ("sample", word()), ("min", word()), ("max", word())]),
        |ctx, s, a| {
            let h = native::height_field(s.package.as_ref().unwrap(), uint(a, "group")).ok_or_else(|| fail("map.missing_height"))?;
            ctx.checkpoint()?;
            let index = uint(a, "y") as usize * h.side + uint(a, "x") as usize;
            Ok(json!({"side":h.side,"sample":h.samples.get(index),"min":h.samples.iter().min(),"max":h.samples.iter().max()}))
        },
    )?;
    let layer = || object([("max", word()), ("sum", size()), ("nonzero", size())]);
    b.add(
        t,
        "map.resources",
        "统计原生地下水、森林和土壤图层。",
        "Summarize the native groundwater, forest and soil grids.",
        group(),
        object([("groundwater", layer()), ("forest", layer()), ("soil", layer())]),
        |ctx, s, a| {
            let layers = native::ed_layers(s.package.as_ref().unwrap(), uint(a, "group")).ok_or_else(|| fail("map.missing_layers"))?;
            let stats = |data: &[u8]| {
                json!({"max":data.iter().max(),"sum":data.iter().map(|x|u64::from(*x)).sum::<u64>(),
                "nonzero":data.iter().filter(|v|**v!=0).count()})
            };
            ctx.checkpoint()?;
            Ok(json!({"groundwater":stats(&layers.groundwater),"forest":stats(&layers.forest),"soil":stats(&layers.soil)}))
        },
    )?;
    b.add(
        t,
        "map.resource-brushes",
        "按地区组号查询资源笔刷及点数。",
        "List resource brush names and point counts by region group.",
        page([("group", word())]),
        paged(object([("brush", string(128)), ("points", size())])),
        |_, s, a| {
            let rows = region_map::resource_brushes(s.package.as_ref().unwrap(), uint(a, "group"));
            Ok(paginate(
                a,
                rows.len(),
                rows.iter()
                    .map(|(name, points)| json!({"brush":limited(name,128),"points":points.len()})),
            ))
        },
    )
}
