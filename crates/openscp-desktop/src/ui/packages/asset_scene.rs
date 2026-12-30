//! Source package counterpart of PropertyViewer and usePropertyEditorSession.
//! Hold editor-owned aliases only for the selected property. The native reader
//! shares DBPF handles and never writes an asset.lot.json or rebases its origin.
pub(super) use super::effect::Effects;
use super::{CommandError, Services, Tgi, package};
use crate::document::{self, Content, Document, Open, Unit};
use anyhow::{Context as _, Result, ensure};
use openscp_app::editor_packages::{acquire_editor_packages, release_editor_packages};
use sc_properties::LotUnit;
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

struct Aliases {
    app: Arc<Services>,
    ids: Vec<u64>,
}
impl Aliases {
    fn acquire(app: Arc<Services>, selected: u64) -> Self {
        let acquire = || -> Option<Vec<u64>> {
            let file = app.package(selected).ok()?;
            let root = file.path().parent()?;
            let request =
                serde_json::from_value(json!({"directory":root, "kind":"assets"})).ok()?;
            let loaded = app
                .block_on(acquire_editor_packages(&app.state, request))
                .ok()?;
            let raw = serde_json::to_value(loaded).ok()?;
            Some(
                raw["packages"]
                    .as_array()?
                    .iter()
                    .filter_map(|p| p["packageId"].as_u64())
                    .collect(),
            )
        };
        let ids = acquire().unwrap_or_default();
        Self { app, ids }
    }
}
impl Drop for Aliases {
    fn drop(&mut self) {
        // release_editor_packages is a synchronous handle-table operation.
        if !self.ids.is_empty() {
            let _ = pollster::block_on(release_editor_packages(
                &self.app.state,
                std::mem::take(&mut self.ids),
            ));
        }
    }
}

pub(super) struct Prepared {
    pub session: Arc<package::LotEditorSession>,
    _aliases: Aliases,
}

pub(super) fn first_lod(s: &package::LotEditorSession) -> usize {
    s.model_lods.iter().position(Option::is_some).unwrap_or(0)
}

/// Resolve the active package before any siblings. The service may also have
/// opened an identically named package from another installation for a tab.
fn sibling_model(
    app: &Services,
    selected: u64,
    aliases: &Aliases,
    requested: &Tgi,
) -> Option<package::LodModelRef> {
    let key: dbpf::ResourceId = requested.clone().into();
    std::iter::once(selected)
        .chain(aliases.ids.iter().copied())
        .find_map(|package_id| {
            let file = app.package(package_id).ok()?;
            let row = file
                .entry(key)
                .filter(|r| r.id.type_id == super::rows::RW4)
                .or_else(|| {
                    file.entries()
                        .iter()
                        .find(|r| r.id.type_id == super::rows::RW4 && r.id.instance == key.instance)
                })?;
            Some(package::LodModelRef {
                package_id,
                tgi: row.id.into(),
            })
        })
}

/// A card can be opened before its full Asset Viewer session has resolved.
/// Lazily acquire sibling handles once, only for a missing model. The active
/// card and any export/probe workers share the same lease.
#[derive(Default)]
pub(super) struct Siblings(std::sync::OnceLock<Aliases>);
impl Siblings {
    pub(super) fn resolve(
        &self,
        app: Arc<Services>,
        selected: u64,
        requested: package::LodModelRef,
    ) -> package::LodModelRef {
        if app
            .package(requested.package_id)
            .is_ok_and(|p| p.entry(requested.tgi.clone().into()).is_some())
        {
            return requested;
        }
        let aliases = self
            .0
            .get_or_init(|| Aliases::acquire(app.clone(), selected));
        sibling_model(&app, selected, aliases, &requested.tgi).unwrap_or(requested)
    }
}

pub(super) fn read(
    app: Arc<Services>,
    package_id: u64,
    tgi: Tgi,
    linked: &[(String, package::LodModelRef)],
) -> Result<Prepared, CommandError> {
    #[cfg(test)]
    let started = std::time::Instant::now();
    let aliases = Aliases::acquire(app.clone(), package_id);
    #[cfg(test)]
    let handles = started.elapsed();
    let mut scene = app.block_on(package::read_asset_viewer_session(
        &app.state,
        package::LotEditorSessionRequest { package_id, tgi },
    ))?;
    #[cfg(test)]
    if let Some(t) = scene.backend_ms {
        eprintln!(
            "Asset handles={handles:?} parse+LOD+decals={:.1}ms bake={:.1}ms subsequent work={:.1}ms",
            t.parse_ms,
            t.bake_ms,
            (started.elapsed() - handles).as_secs_f64() * 1000. - t.total_ms
        );
    }
    let root = app.package(package_id)?;
    for (slot, key) in scene.model_lods.iter_mut().zip(&scene.document.model_lods) {
        let Some(key) = key else { continue };
        if slot.as_ref().is_some_and(|m| m.package_id == package_id) {
            continue;
        }
        let target = Tgi {
            type_id: key.type_id,
            group: key.group,
            instance: key.instance,
        };
        if let Some(model) = sibling_model(&app, package_id, &aliases, &target) {
            *slot = Some(model);
        } else if !aliases.ids.is_empty()
            && slot.as_ref().is_some_and(|m| {
                app.package(m.package_id)
                    .is_ok_and(|p| p.path().parent() != root.path().parent())
            })
        {
            *slot = None;
        }
    }
    // Agent and vehicle cards can point directly at RW4s without an LOD list.
    if scene.model_lods.iter().all(Option::is_none) {
        for (slot, model) in scene.model_lods.iter_mut().zip(
            linked
                .iter()
                .filter_map(|(_, m)| sibling_model(&app, package_id, &aliases, &m.tgi)),
        ) {
            *slot = Some(model);
        }
    }
    scene.model_key = scene
        .model_lods
        .iter()
        .flatten()
        .next()
        .map(|m| m.tgi.clone());
    scene.model_available = scene.model_key.is_some();
    Ok(Prepared {
        session: Arc::new(scene),
        _aliases: aliases,
    })
}

// render/plan/path.ts: group by inclusive point-array indexes (not pointIndex).
// Resolve sparse inputs by range lookup; never iterate an unchecked i32 range.
fn segments(source: &[LotUnit], pairs: &[i32], units: &[Unit]) -> Result<Vec<[usize; 2]>> {
    let mut by_index = BTreeMap::new();
    let mut ordered = Vec::new();
    for (slot, u) in units.iter().enumerate() {
        if let Some(LotUnit::PathPoint {
            index,
            point: Some(_),
            point_index,
            ..
        }) = source.get(u.index)
        {
            by_index.insert(*index as i64, slot);
            ordered.push((point_index.map(i64::from).unwrap_or(*index as i64), slot));
        }
    }
    let mut edges = Vec::new();
    let mut declared = false;
    for pair in pairs.chunks_exact(2).filter(|p| p[0] <= p[1]) {
        declared = true;
        let mut previous = None;
        for (_, &slot) in by_index.range(i64::from(pair[0])..=i64::from(pair[1])) {
            if let Some(first) = previous {
                ensure!(edges.len() < 1_000_000, "input.size");
                edges.push([first, slot]);
            }
            previous = Some(slot);
        }
    }
    if !declared {
        ordered.sort_by_key(|v| v.0);
        edges.extend(ordered.windows(2).map(|p| [p[0].1, p[1].1]));
    }
    Ok(edges)
}

// Keep the scene data consumed by the GPU. Property dictionaries and verbose
// per-unit field tables remain in the shared original session.
fn row(u: &LotUnit) -> Value {
    match u {
        LotUnit::Prop {
            index,
            bin,
            resource_id,
            transform,
            slot,
            scale,
            ..
        } => {
            json!({"kind":"prop","index":index,"bin":bin,"resourceId":resource_id,"transform":transform,"slot":slot,"scale":scale})
        }
        LotUnit::Decal {
            index,
            category,
            transform,
            depth,
            scale,
            material_data,
            ..
        } => {
            json!({"kind":"decal","index":index,"category":category,"transform":transform,"depth":depth,"scale":scale,"materialData":material_data})
        }
        LotUnit::PathPoint {
            index,
            point,
            point_index,
            tangent,
            ..
        } => {
            json!({"kind":"pathPoint","index":index,"point":point,"pointIndex":point_index,"tangent":tangent})
        }
        LotUnit::Light {
            index,
            transform,
            light_type,
            color,
            outer_radius,
            inner_radius,
            diffuse,
            length,
            is_volumetric,
            volumetric_strength,
            ..
        } => {
            json!({"kind":"light","index":index,"transform":transform,"lightType":light_type,"color":color,
              "outerRadius":outer_radius,"innerRadius":inner_radius,"diffuse":diffuse,"length":length,
              "isVolumetric":is_volumetric,"volumetricStrength":volumetric_strength})
        }
        LotUnit::Effect {
            index,
            transform,
            effect_id,
            external_id,
            enabled,
            ..
        } => {
            json!({"kind":"effect","index":index,"transform":transform,"effectId":effect_id,"externalId":external_id,"enabled":enabled})
        }
        LotUnit::Spawner {
            index,
            transform,
            id,
            count,
            count_random,
            agent,
            ..
        } => {
            json!({"kind":"spawner","index":index,"transform":transform,"id":id,"count":count,"countRandom":count_random,"agent":agent})
        }
    }
}

#[cfg(test)]
pub(super) fn load(
    a: &Services,
    package_id: u64,
    session: &package::LotEditorSession,
    lod: usize,
) -> Result<Document> {
    Ok(load_with_motion(a, package_id, session, lod)?.0)
}

pub(super) fn load_with_motion(
    a: &Services,
    package_id: u64,
    session: &package::LotEditorSession,
    lod: usize,
) -> Result<(
    Document,
    Option<openscp_app::building_animation_preview::native::Program>,
)> {
    let mut motion = None;
    let model = session.model_lods.get(lod).and_then(Option::as_ref);
    ensure!(session.units.len() <= 100_000, "input.size");
    let rows: Vec<_> = session.units.iter().map(row).collect();
    let mut scene = json!({
        "$schema":"openscp.lot-asset/1", "packagePreview":true,
        "lot":{"size":session.lot_size}, "pathPairs":session.path_pairs,
        "model":{"lods":model.into_iter().collect::<Vec<_>>()},
        "decalLight":session.decal_light,
    });
    scene["units"] = Value::Array(rows);
    let name = session
        .asset_name
        .clone()
        .unwrap_or_else(|| format!("{:08X}", session.tgi.instance));
    let mut doc = Document::scene(name, scene)?;
    if let Some([w, h]) = session
        .lot_size
        .filter(|size| size.iter().all(|v| v.is_finite() && *v > 0.))
    {
        doc.extent = doc.extent.max(w.max(h) * 1.45);
    }
    let Content::Scene {
        json,
        units,
        building,
        paths,
        props,
        ..
    } = &mut doc.content
    else {
        anyhow::bail!("scene.units")
    };
    *paths = segments(&session.units, &session.path_pairs, units)?;
    #[cfg(test)]
    let geometry = std::time::Instant::now();
    if let Some(reference) = model {
        let file = a
            .package(reference.package_id)
            .map_err(|e| anyhow::anyhow!(super::error_text(e)))?;
        let key: dbpf::ResourceId = reference.tgi.clone().into();
        let entry = file.entry(key).context("entry.index")?;
        ensure!(entry.decompressed_size <= 512 * 1024 * 1024, "input.size");
        let bytes = file.read(entry)?;
        let decoded = Document::decode_resource(
            key.to_string(),
            &bytes,
            Open::Auto,
            Some((&file, Some(&a.state))),
            Some(doc.extent),
        )?;
        let Content::Mesh(mesh) = decoded.content else {
            anyhow::bail!("mesh.missing")
        };
        motion = openscp_app::building_animation_preview::native::read(
            &a.state, package_id, session, lod, &bytes,
        );
        doc.extent = decoded.extent;
        *building = Some(Box::new(mesh));
    }
    #[cfg(test)]
    let model_time = geometry.elapsed();
    *props = document::scene_props::from_package(json, units, &a.state, package_id);
    #[cfg(test)]
    let prop_time = geometry.elapsed() - model_time;
    crate::asset_surface::load(a, session, &mut doc)?;
    #[cfg(test)]
    eprintln!(
        "Asset model={model_time:?} props={prop_time:?} ground+decals={:?}",
        geometry.elapsed() - prop_time - model_time
    );
    if let Content::Scene {
        building: None,
        floor: None,
        units,
        decals,
        ..
    } = &doc.content
    {
        ensure!(!units.is_empty() || !decals.is_empty(), "mesh.missing");
    }
    Ok((doc, motion))
}

#[cfg(test)]
mod tests {
    use super::{
        Content, Document, LotUnit, Services, Tgi, first_lod, load, package, read, row, segments,
    };
    use std::{path::PathBuf, sync::Arc, time::Instant};

    fn point(index: usize, order: i32, valid: bool) -> LotUnit {
        LotUnit::PathPoint {
            index,
            point: valid.then_some([index as f32, 2., 1.]),
            point_index: Some(order),
            tangent: None,
            fields: vec![],
        }
    }
    #[test]
    fn asset_scene_paths_are_inclusive_sparse_and_never_bridge_groups() {
        // One missing point and an intervening non-path row mean neither
        // the raw source offset nor the slot is the path-point array index.
        let rows = vec![
            point(3, 0, true),
            point(2, 4, false),
            point(0, 3, true),
            LotUnit::Effect {
                index: 0,
                transform: None,
                effect_id: None,
                external_id: None,
                enabled: None,
                fields: vec![],
            },
            point(1, 2, true),
            point(4, 1, true),
        ];
        let doc = Document::scene(
            "fixture".into(),
            serde_json::json!({"units":rows.iter().map(row).collect::<Vec<_>>()}),
        )
        .unwrap();
        let Content::Scene { units, .. } = doc.content else {
            panic!()
        };
        assert_eq!(
            units.iter().map(|u| u.index).collect::<Vec<_>>(),
            [0, 2, 4, 5]
        );
        assert_eq!(
            segments(&rows, &[0, 1, 2, 4, 7], &units).unwrap(),
            [[1, 2], [0, 3]]
        );
        assert_eq!(segments(&rows, &[0, 1, 2, 2], &units).unwrap(), [[1, 2]]);
        assert_eq!(
            segments(&rows, &[0, i32::MAX], &units).unwrap(),
            [[1, 2], [2, 0], [0, 3]]
        );
        assert_eq!(
            segments(&rows, &[2, 1], &units).unwrap(),
            [[0, 3], [3, 2], [2, 1]]
        );
    }

    #[test]
    #[ignore = "requires OPENSCP_DESKTOP_GRAPHICS and adjacent original packages"]
    fn package_asset_scene_real_layers() {
        let path = PathBuf::from(std::env::var_os("OPENSCP_DESKTOP_GRAPHICS").unwrap());

        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp")
            .join(format!("asset-scene-{}", uuid::Uuid::new_v4()));
        let work = root.join("workspace");
        std::fs::create_dir_all(&work).unwrap();
        sc_store::Store::open(root.join("openscp.db"))
            .unwrap()
            .set_workspace_config(&work.to_string_lossy())
            .unwrap();
        let app = Arc::new(
            Services::open(openscp_app::Paths {
                local: root.clone(),
                roaming: root.clone(),
                resources: root,
            })
            .unwrap(),
        );
        // Exercise the Explorer case where only the property package is open.
        for (file, group, instance) in [
            ("SimCityDataEP1.package", 0x42E1C000, 0x2F0F5C2A),
            ("SimCity_Game.package", 0x40E1C000, 0x94C243EB),
            ("SimCity_Game.package", 0x40E1C000, 0x457EA9DB),
        ] {
            let game = path.with_file_name(file);
            let selected = app
                .block_on(package::open_package(
                    &app.state,
                    package::OpenPackageRequest {
                        path: game.display().to_string(),
                    },
                ))
                .unwrap()
                .package
                .package_id;

            let tgi = Tgi {
                type_id: sc_properties::PROPERTY_RESOURCE_TYPE,
                group,
                instance,
            };
            let start = Instant::now();
            let prepared = read(app.clone(), selected, tgi, &[]).unwrap();
            let session = &prepared.session;
            let lod = first_lod(session);
            assert!(session.audio_sources.is_none());
            assert_eq!(
                serde_json::to_value(&session.audio_bindings).unwrap(),
                serde_json::to_value(sc_audio::references::bindings(&session.document.properties))
                    .unwrap()
            );
            let elapsed = start.elapsed();
            let decode = Instant::now();
            let doc = load(&app, selected, session, lod).unwrap();
            let Content::Scene {
                building,
                units,
                props,
                paths,
                floor,
                decals,
                json,
                source,
            } = &doc.content
            else {
                panic!()
            };
            let mut counts = std::collections::BTreeMap::new();
            for unit in units {
                *counts
                    .entry(unit.family.split(':').next().unwrap())
                    .or_insert(0usize) += 1;
                assert!(unit.index < session.units.len());
                assert!(unit.position.is_finite());
            }
            eprintln!(
                "Property {instance:08X} LOD{}: session {elapsed:?} scene {:?} aliases={} triangles={} units={counts:?} path pairs={:?} segments={} prop models={} floor={} {:?} decals={} / {} decal textures; {} original units",
                lod + 1,
                decode.elapsed(),
                prepared._aliases.ids.len(),
                building.as_ref().map_or(0, |m| m.len() / 3),
                session.path_pairs,
                paths.len(),
                props.as_ref().map_or(0, |p| p.count()),
                floor.as_ref().map_or(0, |f| f.mask.len()),
                doc.size,
                decals.len(),
                session.decal_textures.len(),
                session.units.len()
            );
            assert_eq!(json["packagePreview"], true);
            assert!(source.is_none());
            assert!(paths.iter().flatten().all(|&i| units[i].family == "paths"));
            if counts.get("paths").copied().unwrap_or(0) > 1 {
                assert!(!paths.is_empty());
            }
            if instance == 0x2F0F5C2A {
                assert!(building.is_some());
                assert!(props.is_some());
                assert!(floor.is_some());
                assert_eq!(session.lot_size, Some([136., 136.]));
                assert_eq!(
                    session.model_lods[lod].as_ref().unwrap().tgi.instance,
                    0x2F0F5C25
                );
                assert_eq!(counts.get("props"), Some(&16));
                assert_eq!(counts.get("effects"), Some(&13));
                assert_eq!(counts.get("decals"), Some(&7));
                // Neither this property nor its six ancestors has path or
                // spawner columns. Those layers belong to the next two cases.
                assert!(paths.is_empty() && session.path_pairs.is_empty());
                assert!(!counts.contains_key("spawners"));
                assert!(!decals.is_empty());
            } else if instance == 0x94C243EB {
                assert_eq!(counts.get("paths"), Some(&19));
                assert_eq!(counts.get("spawners"), Some(&33));
                assert_eq!(paths.len(), 13); // Six disjoint paths across nineteen points.
                let model = building.as_ref().unwrap();
                assert_eq!(model.vertices.len(), 2848 * 3);
                assert!(
                    model
                        .parts
                        .iter()
                        .filter_map(|p| p.facade.as_ref())
                        .any(|f| f.maps.interior.is_some()
                            && f.maps.normal.is_some()
                            && f.maps.shader.is_some())
                );
                assert!(props.as_ref().is_some_and(|p| p.count() >= 5));
                assert_eq!(
                    floor.as_ref().unwrap().mask.len(),
                    doc.size[0] as usize * doc.size[1] as usize * 4
                );
                assert!(
                    doc.lot_atlas
                        .as_ref()
                        .is_some_and(|a| a.surface_size[0] > 0 && a.normal_width > 0)
                );
                assert_eq!(
                    session.model_lods[lod].as_ref().unwrap().package_id,
                    selected
                );
            } else {
                assert_eq!(counts.get("decals"), Some(&7));
                assert_eq!(counts.get("paths"), Some(&2));
                assert_eq!(counts.get("spawners"), Some(&38));
                assert_eq!(paths.len(), 1);
                let textures = session
                    .decal_textures
                    .iter()
                    .filter(|t| t.png.is_some())
                    .count();
                let projected = decals
                    .iter()
                    .map(|d| (d.category, d.index))
                    .collect::<std::collections::BTreeSet<_>>();
                let planes = decals.iter().filter(|d| d.plane).count();
                eprintln!("Casino textures={textures} instances={projected:?} planes={planes}");
                assert_eq!(lod, 0);
                assert_eq!(textures, 7);
                assert_eq!(projected.len(), 7);
                assert_eq!(planes, 2);
            }
            let aliases = prepared._aliases.ids.clone();
            drop(prepared);
            assert!(!aliases.is_empty());
            assert!(aliases.iter().all(|&id| app.package(id).is_err()));
            assert!(app.package(selected).is_ok());
            app.block_on(package::close_package(&app.state, selected))
                .unwrap();
        }
    }
}
