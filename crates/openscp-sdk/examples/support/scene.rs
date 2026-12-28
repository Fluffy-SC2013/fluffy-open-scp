use openscp_sdk::{
    native_render::{CityPass, RoadLayer, wgpu::Queue},
    package::Package,
    restoration,
    save::{Limits, Save},
};
use std::{ffi::OsString, fs::File, io::Read};
// Vertices + triangles across distinct RW4 models. A single detailed
// player landmark can exhaust the old two-million city-wide allowance.
pub(crate) const BUILDING_GEOMETRY_BUDGET: u32 = 8_000_000;

/// Complete snapshot inventory, including bootstrap and non-drawing units.
/// Keep the bounded JSON sample in city_present bindings backwards compatible.
pub(crate) fn trace_bindings(city: &restoration::City, view: &restoration::Overview) {
    if std::env::var_os("OPENSCP_SCENE_BINDINGS").as_deref() != Some("1".as_ref()) {
        return;
    }
    let mut entries = std::collections::HashMap::new();
    for batch in &view.batches {
        for i in &batch.instances {
            entries.insert(i.key, Ok((&i.binding, batch.indices.len() / 3)));
        }
    }
    for (key, reason) in &view.unresolved {
        entries.insert(*key, Err(reason));
    }
    for unit in &city.units {
        let key = unit.key();
        let s = &unit.state;
        let result = match entries.get(&key) {
            Some(Ok((b, triangles))) => format!(
                "root={:08x}:{:08x} graphics={:08x}:{:08x} lod={} source={:08x}:{:08x} {}={:08x}:{:08x} triangles={triangles} preview={}",
                b.root.group,
                b.root.instance,
                b.graphics.group,
                b.graphics.instance,
                b.lod,
                b.lod_source.group,
                b.lod_source.instance,
                if b.model.type_id == 0xb1b104 {
                    "builtin_box_owner"
                } else {
                    "rw4"
                },
                b.model.group,
                b.model.instance,
                b.normal_preview
            ),
            Some(Err(reason)) => format!("unresolved={reason:x?}"),
            None => "absent".to_owned(),
        };
        eprintln!(
            "binding={key:016x} unit={:08x} group={:08x} state={:08x} pos={:?} {result}",
            s.id, s.graphics_group, s.graphics_state, s.position
        );
    }
}

/// Explicit fallback packages only. Never discover archives beside the game.
pub fn extra_packages(args: &mut Vec<OsString>) -> Result<Vec<OsString>, &'static str> {
    let mut extras = Vec::new();
    while args.first().is_some_and(|a| a == "--extra-package") {
        let path = args
            .get(1)
            .filter(|p| !p.is_empty() && *p != "--extra-package")
            .ok_or("--extra-package requires a file")?;
        extras.push(path.clone());
        args.drain(..2);
    }
    Ok(extras)
}
pub fn packages(
    data: &OsString,
    extras: &[OsString],
) -> Result<Vec<Package>, Box<dyn std::error::Error>> {
    let mut packs = restoration::package_paths(data.as_ref())?
        .iter()
        .map(Package::open)
        .collect::<Result<Vec<_>, _>>()?;
    for path in extras {
        let package = Package::open(path).map_err(|e| format!("--extra-package {path:?}: {e}"))?;
        eprintln!("extra_package={path:?}");
        packs.push(package);
    }
    Ok(packs)
}

pub(crate) fn add_saved_scripts(data: &std::path::Path, save: &Save, packs: &mut Vec<Package>) {
    match restoration::SnapshotScripts::for_install(save, data, packs) {
        Ok(None) => eprintln!("snapshot_scripts=0 source=unavailable"),
        Ok(Some(found)) => {
            eprintln!(
                "snapshot_scripts={} missing_scripts={:X?} ambiguous_scripts={:X?}",
                found.packages.len(),
                found.missing,
                found.ambiguous
            );
            packs.extend(found.packages);
        }
        Err(e) => eprintln!("snapshot_scripts=0 error={e}"),
    }
}
#[allow(dead_code)]
pub fn load(
    egb: &OsString,
    map: &OsString,
    data: &OsString,
    extras: &[OsString],
) -> Result<(restoration::Overview, u32, u64), Box<dyn std::error::Error>> {
    let (view, env, tick, _) = load_layers(egb, map, data, extras, false)?;
    Ok((view, env, tick))
}

pub struct Layers(
    pub RoadLayer,
    pub openscp_sdk::native_render::EmbeddedColors,
);
pub fn load_layers(
    egb: &OsString,
    map: &OsString,
    data: &OsString,
    extras: &[OsString],
    roads: bool,
) -> Result<(restoration::Overview, u32, u64, Option<Layers>), Box<dyn std::error::Error>> {
    load_scene(egb, Some(map), data, extras, roads, None)
}
pub struct Daylight {
    pub refined: bool,
    pub atlas: restoration::facade::Atlas,
    pub sea: f32,
    pub terrain: Option<openscp_sdk::native_render::TerrainMaterial>,
    pub saved: openscp_sdk::native_render::SavedBuildings,
    pub lots: openscp_sdk::native_render::LotLayer,
}
pub fn load_scene(
    egb: &OsString,
    map: Option<&OsString>,
    data: &OsString,
    extras: &[OsString],
    roads: bool,
    daylight: Option<&mut Daylight>,
) -> Result<(restoration::Overview, u32, u64, Option<Layers>), Box<dyn std::error::Error>> {
    load_profile(egb, map, data, extras, roads, daylight, false)
}

// Retail region packs contain many city F0s and region descriptors. Follow
// this environment's explicit region link instead of taking the first one.
fn stock_region(map: &Package, environment: u32) -> Option<(u32, [i32; 2])> {
    use openscp_sdk::properties::{PropertyFile, Value};
    let mut links = map.entries().iter().filter(|e| {
        e.id.type_id == 0x00b1_b104 && e.id.group == environment && e.id.instance == 0x494f_8678
    });
    let link = links.next()?;
    if links.next().is_some() || link.decompressed_size > 4096 {
        return None;
    }
    let props = PropertyFile::parse(&map.read(link).ok()?).ok()?;
    let Value::Key(region) = props.get(0xc194_9c4d)?.scalar()? else {
        return None;
    };
    if region.type_id != 0x00b1_b104 || region.instance != 0x51e7_a18d {
        return None;
    }
    let count = map
        .entries()
        .iter()
        .filter(|e| {
            e.id.type_id == region.type_id
                && e.id.group == region.group
                && e.id.instance == region.instance
        })
        .count();
    if count != 1 {
        return None;
    }
    let (_, positions, ids) = openscp_sdk::properties::region_3d::plot_table(map, region.group)?;
    let mut matches = ids.iter().enumerate().filter(|(_, id)| **id == environment);
    let (index, _) = matches.next()?;
    if matches.next().is_some() || positions.len() != ids.len() {
        return None;
    }
    let (x, y) = positions[index];
    let center = [x, y];
    center
        .iter()
        .all(|v| v.is_finite() && v % 8. == 0. && v.abs() <= 13296.)
        .then_some((region.group, center.map(|v| v as i32)))
}

// Audit the selected graphics document, including inherited columns. Keep
// the original unresolved rows: absence of a mesh is not a successful draw.
fn inherited_columns(
    packs: &[Package],
    mut id: openscp_sdk::ResourceId,
    columns: &[u32],
) -> Option<std::collections::BTreeMap<u32, openscp_sdk::properties::Kind>> {
    use openscp_sdk::properties::{PARENT_HASH, PropertyFile, Value};
    let mut seen = std::collections::HashSet::new();
    let mut keys = std::collections::BTreeMap::new();
    while seen.len() < 64 && seen.insert(id) {
        let (p, e) = packs.iter().find_map(|p| Some((p, p.entry(id)?)))?;
        if e.decompressed_size > 4 << 20 {
            return None;
        }
        let f = PropertyFile::parse(&p.read(e).ok()?).ok()?;
        for &hash in columns {
            if let Some(v) = f.get(hash) {
                keys.entry(hash).or_insert_with(|| v.kind.clone());
            }
        }
        let Some(parent) = f.get(PARENT_HASH) else {
            return Some(keys);
        };
        let Value::Key(k) = parent.scalar().or_else(|| match parent.array()? {
            [key] => Some(key),
            _ => None,
        })?
        else {
            return None;
        };
        if k.instance == 0 {
            return Some(keys);
        }
        if !matches!(k.type_id, 0 | 0xb1b104) {
            return None;
        }
        if k.group != 0 {
            id.group = k.group;
        }
        id.instance = k.instance;
    }
    None
}

fn inherited_keys(
    packs: &[Package],
    id: openscp_sdk::ResourceId,
    columns: &[u32],
) -> Option<Vec<openscp_sdk::ResourceId>> {
    use openscp_sdk::properties::{Kind, Value};
    let fields = inherited_columns(packs, id, columns)?;
    let mut keys = Vec::new();
    for h in columns {
        let Some(v) = fields.get(h) else {
            continue;
        };
        let Kind::Scalar(Value::Key(k)) = v else {
            return None;
        };
        if k.instance != 0 {
            keys.push(openscp_sdk::ResourceId {
                group: k.group,
                instance: k.instance,
                type_id: k.type_id,
            });
        }
    }
    Some(keys)
}

// Independent snapshot diagnostics only. A controller, lane or signal key
// never counts as an extra model, and a missing parent stays unknown.
fn routes(packs: &[Package], id: openscp_sdk::ResourceId, columns: &[(u32, &str)]) -> String {
    use openscp_sdk::properties::{Kind, Value};
    let hashes = columns.iter().map(|x| x.0).collect::<Vec<_>>();
    let Some(fields) = inherited_columns(packs, id, &hashes) else {
        return "unknown".into();
    };
    let mut tags = vec![];
    for &(h, name) in columns {
        let Some(v) = fields.get(&h) else {
            continue;
        };
        let values = match v {
            Kind::Scalar(x) => std::slice::from_ref(x),
            Kind::Array(a) => a.as_slice(),
            _ => continue,
        };
        for value in values {
            match value {
                Value::Key(k) if k.instance != 0 => {
                    tags.push(format!("{name}={:08X}:{:08X}", k.group, k.instance))
                }
                Value::Bool(b) => tags.push(format!("{name}={b}")),
                _ => {}
            }
        }
    }
    if tags.is_empty() {
        "none".into()
    } else {
        tags.join(",")
    }
}
fn audit_graphics(
    packs: &[Package],
    view: &restoration::Overview,
    remaining: &std::collections::BTreeMap<u32, usize>,
) {
    let mut groups = std::collections::BTreeMap::new();
    for (_, why) in &view.unresolved {
        if let restoration::Missing::Lod(id) = why {
            *groups.entry((id.group, id.instance)).or_insert(0usize) += 1;
        }
    }
    let mut absent = 0;
    let mut evidence = std::collections::BTreeMap::new();
    for ((group, instance), count) in groups {
        let id = openscp_sdk::ResourceId {
            type_id: 0xb1b104,
            group,
            instance,
        };
        let links = inherited_keys(packs, id, &openscp_sdk::properties::LOD_MODEL_HASHES);
        if links.as_ref().is_some_and(Vec::is_empty) {
            absent += count;
        }
        let routes = routes(
            packs,
            id,
            &[
                (0xfb2db9a, "group"),
                (0xd7970ed, "attached_ui"),
                (0xcc8fe7a, "unit_path"),
                (0x2a907b5, "effect"),
                (0xce4b739, "connect"),
                (0xca5cf4a, "states"),
            ],
        );
        // Count each unit once by its complete set of route types. A
        // repeated path reference is not a second building or an extra mesh.
        if links.as_ref().is_some_and(Vec::is_empty) {
            let kinds = routes
                .split(',')
                .filter(|tag| !tag.ends_with("=false"))
                .map(|tag| tag.split('=').next().unwrap_or_default())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
                .join("+");
            *evidence.entry(kinds).or_insert(0usize) += count;
        }
        eprintln!(
            "graphics_source={group:08X}:{instance:08X} units={count} lod_keys={links:X?} routes={routes}"
        );
    }
    eprintln!("units_without_lod_by_route={evidence:?}");
    eprintln!(
        "units_without_lod_key={absent} unresolved_total={}",
        view.unresolved.len()
    );
    let mut absent = 0;
    for (&instance, &count) in remaining {
        // Stock base and EP1 non-simulation PathEntry groups. Ambiguous
        // matches must not be classified as paths without an appearance.
        let mut ids = [0x40e1c400, 0x61f0c400]
            .into_iter()
            .map(|group| openscp_sdk::ResourceId {
                type_id: 0xb1b104,
                group,
                instance,
            })
            .filter(|id| packs.iter().any(|p| p.entry(*id).is_some()));
        let path = ids.next().filter(|_| ids.next().is_none());
        let links = path.and_then(|id| inherited_keys(packs, id, &[0x09532375, 0x09532377]));
        let routes = path
            .map(|id| {
                routes(
                    packs,
                    id,
                    &[
                        (0x75152c4a, "invalid"),
                        (0xe250843, "flatten"),
                        (0xea241ea, "lanes"),
                        (0xdb60f09, "lights"),
                        (0xdb60f0d, "stop"),
                        (0xdb62aad, "sink"),
                    ],
                )
            })
            .unwrap_or_else(|| "unknown".into());
        if links.as_ref().is_some_and(Vec::is_empty) {
            absent += count;
        }
        eprintln!(
            "path_entry={instance:08X} curves={count} extrusion_keys={links:X?} routes={routes}"
        );
    }
    eprintln!(
        "curves_without_extrusion_key={absent} missing_geometry_total={}",
        remaining.values().sum::<usize>()
    );
}

pub fn load_profile(
    egb: &OsString,
    map: Option<&OsString>,
    data: &OsString,
    extras: &[OsString],
    roads: bool,
    mut daylight: Option<&mut Daylight>,
    stock: bool,
) -> Result<(restoration::Overview, u32, u64, Option<Layers>), Box<dyn std::error::Error>> {
    let limits = Limits::default();
    let mut input = Vec::new();
    File::open(egb)?
        .take(limits.max_input_bytes as u64 + 1)
        .read_to_end(&mut input)?;
    let save = Save::parse(&input, limits)?;
    let city = restoration::City::read(&save, 100000, 200000)?;
    let mut packs = crate::scene::packages(data, extras)?;
    // Unit identity is independent of lighting, presentation and LOD.
    add_saved_scripts(data.as_ref(), &save, &mut packs);
    // Resolve against the same parsed snapshot used to reconstruct the scene.
    let explicit;
    let map = if let Some(path) = map {
        explicit = Package::open(path)?;
        &explicit
    } else {
        let id = openscp_sdk::ResourceId {
            type_id: 0x03e421f0,
            group: city.header.environment,
            instance: 0x8238c400,
        };
        let mut matches = packs
            .iter()
            .filter(|p| p.entries().iter().any(|e| e.id == id));
        let package = matches
            .next()
            .ok_or_else(|| format!("missing terrain for {:08X}", id.group))?;
        if let Some(other) = matches.next() {
            return Err(format!(
                "ambiguous terrain {:08X}: {:?}, {:?}",
                id.group,
                package.path(),
                other.path()
            )
            .into());
        }
        eprintln!("terrain_package={:?}", package.path());
        package
    };
    let mut regional = None;
    let mut view = if let Some(day) = daylight.as_deref_mut() {
        use openscp_sdk::properties::region_map;
        let (region, center_m) = if stock {
            let snapshot = save.inspect()?;
            if snapshot.maps.is_empty() || snapshot.maps.iter().any(|m| m.side != 128) {
                return Err("expected a stock 128 x 128 simulation grid".into());
            }
            stock_region(map, city.header.environment)
                .ok_or("missing or ambiguous stock region link")?
        } else {
            (city.header.environment, [0; 2])
        };
        if stock {
            regional = Some((region, center_m));
        }
        day.sea = openscp_sdk::native_render::terrain_sea_level(map, region).unwrap_or_else(|| {
            eprintln!("no unambiguous regional water level, using default");
            region_map::WATER_LEVEL_WORLD_Z
        });
        let (mut v, atlas) = if day.refined {
            let scene = if stock {
                restoration::facade::inspection_stock(
                    &city,
                    map,
                    region,
                    center_m,
                    &packs,
                    BUILDING_GEOMETRY_BUDGET,
                    [384 << 20, 256 << 20, 256 << 20],
                )?
            } else {
                restoration::facade::inspection_with_interiors(
                    &city,
                    map,
                    &packs,
                    BUILDING_GEOMETRY_BUDGET,
                    384 << 20,
                    256 << 20,
                    256 << 20,
                )?
            };
            let surfaces = || scene.1.models.values().flat_map(|m| &m.surfaces);
            println!(
                "normal_surfaces={} room_surfaces={}",
                surfaces().filter(|s| s.normal_map.is_some()).count(),
                surfaces().filter(|s| s.interiors.is_some()).count()
            );
            scene
        } else {
            restoration::facade::inspection(
                &city,
                map,
                &packs,
                BUILDING_GEOMETRY_BUDGET,
                384 << 20,
            )?
        };
        use openscp_sdk::native_render::TerrainMaterial;
        day.terrain = if stock {
            let t = TerrainMaterial::read_stock(map, region, &packs, center_m)
                .ok_or("missing stock terrain material or regional ED tile")?;
            eprintln!(
                "stock_origin_m={center_m:?} sea={} eco_side={} eco_bytes={}",
                day.sea,
                t.eco_side(),
                4 * t.eco_side().pow(2)
            );
            Some(t)
        } else {
            TerrainMaterial::read(map, region, &packs)
        };
        if let Some(t) = &mut day.terrain {
            if day.refined {
                let snapshot = save.inspect()?;
                eprintln!("saved_forest_cells={:?}", t.apply_forest(&snapshot, &packs));
                eprintln!(
                    "ground_pollution_cells={:?}",
                    t.apply_ground_pollution(&snapshot, &packs)
                );
            }
            println!(
                "region={:08x} cubemap={:08x} eco={}",
                t.region,
                t.cubemap,
                t.has_eco()
            );
        } else {
            eprintln!("terrain textures unavailable");
        }
        use openscp_sdk::native_render::LotLayer;
        day.lots = if day.refined {
            if !stock {
                v.full_ground(&city.terrain_8k(map)?)?;
            }
            let unit_ids = city.units.iter().map(|u| (u.key(), u.state.id)).collect();
            day.saved = openscp_sdk::native_render::SavedBuildings::read_with_units(
                save.decoded_bytes(),
                &v,
                &packs,
                &unit_ids,
            )?;
            day.saved.air_pollution =
                openscp_sdk::native_render::air_pollution(&save.inspect()?, &packs)
                    .unwrap_or_default();
            let b = &day.saved;
            eprintln!("reflection_cube={:?}", b.reflection_cube());
            eprintln!("air_pollution={}", b.air_pollution);
            eprintln!(
                "occupancy={} active={} unresolved_capacity={} suppressed={} vacant={} damaged={}",
                b.occupancy, b.active_driven, b.unresolved, b.suppressed, b.vacant, b.damaged
            );
            LotLayer::read_in_region(&v, &packs, 512 << 20, b, day.terrain.as_ref())?
        } else {
            LotLayer::read(&v, &packs, 384 << 20)?
        };
        println!(
            "lot_normals={:?} decals={} missing_decals={} empty_projections={}",
            day.lots.normal_atlas_size(),
            day.lots.decal_count,
            day.lots.missing_decals,
            day.lots.empty_projections
        );
        println!(
            "missing_prop_resources={:08X?} missing_prop_meshes={:08X?} invalid_prop_transforms={}",
            day.lots.missing_prop_resources,
            day.lots.missing_prop_meshes,
            day.lots.invalid_prop_transforms
        );
        println!(
            "props={} lots={} missing_masks={} missing_atlases={}",
            day.lots.prop_count, day.lots.placed, day.lots.missing_masks, day.lots.missing_atlases
        );
        eprintln!(
            "wind={:?} smoke_sources={} particle_sources={} animated_decal_batches={}",
            day.saved.wind,
            day.lots.smoke_sources(),
            day.lots.particle_sources(),
            day.lots.animated_decals()
        );
        day.atlas = atlas;
        v
    } else {
        restoration::inspection(&city, map, &packs, BUILDING_GEOMETRY_BUDGET)?
    };
    eprintln!(
        "building_packages={} unresolved_units={}",
        packs.len(),
        view.unresolved.len()
    );
    trace_bindings(&city, &view);
    for (key, reason) in &view.unresolved {
        eprintln!("unresolved_unit={key:016x} reason={reason:x?}");
    }
    if view.batches.is_empty() {
        return Err("no model batches".into());
    }
    let layer = if roads {
        let find = |name: &str| {
            packs.iter().find(|p| {
                p.path()
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
        };
        let game = find("SimCity_Game.package").ok_or("missing SimCity_Game.package")?;
        let textures: Vec<_> = [
            "SimCity_Graphics.package",
            "SimCity_App.package",
            "SimCityDataEP1.package",
        ]
        .into_iter()
        .filter_map(find)
        .collect();
        let ids = city
            .curves
            .iter()
            .map(|c| c.entry_id)
            .collect::<std::collections::BTreeSet<_>>();
        let mut assets = openscp_sdk::properties::map_assets::road_assets(
            game,
            &textures,
            &ids.iter().copied().collect::<Vec<_>>(),
        );
        RoadLayer::supplement(&mut assets, &packs, &ids);
        let cache = std::env::var_os("OPENSCP_ROAD_CACHE_DIR")
            .filter(|v| !v.is_empty())
            .map(openscp_sdk::native_render::RoadCache::new);
        let layer = if let Some((region, center)) = regional {
            let (layer, outcome) = RoadLayer::stock_with_packages(
                &city.curves,
                &assets,
                &view.terrain,
                game,
                2_000_000,
                map,
                region,
                center,
                cache.as_ref().map(|c| (c, save.decoded_bytes())),
                &packs,
            )?;
            eprintln!("road_cache={outcome:?}");
            layer
        } else if let Some(cache) = cache {
            let (layer, outcome) = cache.load(
                &city.curves,
                &assets,
                &view.terrain,
                game,
                save.decoded_bytes(),
                2_000_000,
            )?;
            eprintln!("road_cache={outcome:?}");
            layer
        } else {
            RoadLayer::with_junctions(&city.curves, &assets, &view.terrain, game, 2_000_000)?
        };
        eprintln!(
            "junctions={} unmatched_nodes={}",
            layer.junctions, layer.unmatched_nodes
        );
        eprintln!(
            "road_model_copies={} missing_models={:X?}",
            layer.model_copies, layer.missing_models
        );
        let missing = layer
            .missing
            .iter()
            .map(|(key, count)| format!("{key:08X}={count}"))
            .collect::<Vec<_>>()
            .join(",");
        eprintln!(
            "road_curves={}/{} textures={} triangles={} curves_with_sweeps={}",
            layer.covered,
            city.curves.len(),
            layer.texture_count(),
            layer.triangles(),
            layer.with_sweeps,
        );
        eprintln!(
            "missing_ribbons=[{missing}] unsupported_components={:?}",
            assets.unsupported_components
        );
        let models = layer.model_only.values().sum::<usize>();
        let remaining = layer
            .missing
            .iter()
            .filter_map(|(id, n)| {
                let count = n - layer.model_only.get(id).copied().unwrap_or(0);
                (count != 0).then_some((*id, count))
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        eprintln!(
            "road_geometry={}/{} model_only={} roadside_trees={} no_geometry={remaining:08X?}",
            layer.covered + models,
            city.curves.len(),
            models,
            layer.roadside_trees(),
        );
        if stock && std::env::var_os("OPENSCP_SCENE_BINDINGS").as_deref() == Some("1".as_ref()) {
            audit_graphics(&packs, &view, &remaining);
        }
        let colors = openscp_sdk::native_render::EmbeddedColors::read(&view, &packs, 128 << 20);
        let mut ids = colors.models().map(|id| id.instance).collect::<Vec<_>>();
        ids.sort();
        eprintln!("embedded_colors={} models={ids:X?}", ids.len());
        if let Some(day) = daylight.filter(|d| d.refined) {
            let (road, neighbor) = day.lots.clip_ground(&layer)?;
            let cuts = day.lots.mask_terrain(&mut view.terrain, Some(&layer))?;
            if let Some(mat) = &day.terrain {
                let count =
                    day.lots
                        .add_forest(&packs, mat, &view.terrain, day.sea, Some(&layer))?;
                eprintln!("forest_instances={count} species={:X?}", mat.tree_models);
            }
            eprintln!("terrain_vertices_cut_roads={} lots={}", cuts[0], cuts[1]);
            eprintln!(
                "lots_cut_by_road={road} lots_cut_by_neighbor={neighbor} frontages={}",
                day.lots.frontages
            );
        }
        Some(Layers(layer, colors))
    } else {
        if let Some(day) = daylight.filter(|d| d.refined) {
            day.lots.mask_terrain(&mut view.terrain, None)?;
            if let Some(mat) = &day.terrain {
                day.lots
                    .add_forest(&packs, mat, &view.terrain, day.sea, None)?;
            }
        }
        None
    };
    Ok((
        view,
        city.header.environment,
        city.header.ticks as u64,
        layer,
    ))
}
#[allow(dead_code)] // Used by the offscreen example.
pub fn fit(view: &restoration::Overview, renderer: &CityPass, queue: &Queue, [w, h]: [u32; 2]) {
    if w > 0 && h > 0 {
        renderer.set_camera(queue, &fit_matrix(view, [w, h]));
    }
}
pub fn fit_matrix(view: &restoration::Overview, [w, h]: [u32; 2]) -> [f32; 16] {
    let aspect = w as f32 / h as f32;
    let (s, c) = 0.72f32.sin_cos();
    let datum = view.terrain.iter().map(|p| p[2]).sum::<f32>() / view.terrain.len() as f32;
    // Fit the projected terrain and all instance bounds, including tall plops.
    let mut radius = 0f32;
    let mut include = |[px, py, pz]: [f32; 3], [ex, ey, ez]: [f32; 3]| {
        let vertical = (py * c + (pz - datum) * s).abs() + ey * c + ez * s;
        radius = radius.max(px.abs() + ex).max(vertical * aspect);
    };
    for &p in &view.terrain {
        include(p, [0.; 3]);
    }
    for i in view.batches.iter().flat_map(|b| &b.instances) {
        include(i.bounds.center, i.bounds.extent);
    }
    let x = 0.96 / radius;
    let y = x * aspect;
    [
        x,
        0.,
        0.,
        0.,
        0.,
        c * y,
        s / 20000.,
        0.,
        0.,
        s * y,
        -c / 20000.,
        0.,
        0.,
        -datum * s * y,
        0.5 + datum * c / 20000.,
        1.,
    ]
}

/// Z-up inspection view, with a 6 m vertical span around the tracked actor.
#[allow(dead_code)]
pub fn actor_camera([px, py, pz]: [f32; 3], [w, h]: [u32; 2]) -> [f32; 16] {
    let (s, c) = 0.96f32.sin_cos();
    let y = 1. / 3.;
    let x = y * h as f32 / w as f32;
    [
        x,
        0.,
        0.,
        0.,
        0.,
        c * y,
        s / 40.,
        0.,
        0.,
        s * y,
        -c / 40.,
        0.,
        -px * x,
        -(py * c + pz * s) * y,
        0.5 + (pz * c - py * s) / 40.,
        1.,
    ]
}

#[cfg(test)]
#[test]
fn tracked_point_is_at_screen_center() {
    let [x, y, z] = [2019.08, 156.11, -804.47];
    let m = actor_camera([x, y, z], [960, 540]);
    for (i, expected) in [0., 0., 0.5, 1.].into_iter().enumerate() {
        let projected = x * m[i] + y * m[i + 4] + z * m[i + 8] + m[i + 12];
        assert!((projected - expected).abs() < 0.0001);
    }
}

pub fn road_option(args: &mut Vec<OsString>) -> bool {
    if args.first().is_some_and(|s| s == "--roads") {
        args.remove(0);
        true
    } else {
        false
    }
}
