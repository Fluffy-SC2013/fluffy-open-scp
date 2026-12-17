//! Extra detail levels share the primary scene, placement and behavior.
//! The material cache owns only the original LOD1 result. Replace the
//! duplicate payloads after cache lookup, before property linking.
use super::{
    filesystem::project_file, lotm, material_gate, materials, package, stages::BuildContext,
};
use serde_json::{json, Value};

pub(super) fn paths(document: &Value) -> Result<Vec<String>, String> {
    let Some(value) = document.pointer("/editor/workbench/lodModels") else {
        return Ok(Vec::new());
    };
    let list = value
        .as_array()
        .ok_or("workbench.lodModels must be an array")?;
    if list.len() > 3 {
        return Err("workbench.lodModels exceeds LOD4".into());
    }
    list.iter()
        .enumerate()
        .map(|(i, value)| {
            value
                .as_str()
                .filter(|path| !path.trim().is_empty())
                .map(str::to_owned)
                .ok_or_else(|| format!("LOD{} requires a model path", i + 2))
        })
        .collect()
}

pub(super) fn compile(ctx: &mut BuildContext, rotation: u32) -> Result<Vec<Value>, String> {
    let mut reports = Vec::new();
    let Some(scene) = &ctx.scene_document else {
        return Ok(reports);
    };
    if scene.lod_models.is_empty() {
        return Ok(reports);
    }
    let ids = ctx.model_ids.ok_or("LOD1 is required before LOD2")?;
    if !ctx.author_building40 || ids.iter().collect::<std::collections::HashSet<_>>().len() != 4 {
        return Err(
            "multi-LOD requires a Building40 LOTM primary model and four distinct keys".into(),
        );
    }
    for (i, path) in scene.lod_models.iter().enumerate() {
        let level = i + 2;
        let mut lower = || -> Result<Value, String> {
            let bytes = std::fs::read(project_file(&ctx.root, path)?).map_err(|e| e.to_string())?;
            let doc = lotm::parse(&bytes)?;
            let previous_count = ctx.resources.len();
            let (rw4, slots) = package::compile_building_lod(
                &doc,
                rotation,
                scene.model_transform,
                ctx.plan.intermediate.scene.night_emission_policy.as_deref(),
                &mut ctx.resources,
                true,
            )?;
            materials::validate_model_resource_closure(&rw4, &ctx.resources)?;
            let slot_hashes = slots.map(|id| package::digest(&ctx.resources[&id]));
            let fingerprint = material_gate::MaterialFingerprint {
                model_sha256: package::digest(&bytes),
                model_shape: Some("building40".into()),
                material_groups: doc.materials.len(),
                parameter_columns: doc.materials.iter().map(|m| m.param_cols).collect(),
                mesh_count: doc.meshes.len(),
                texture_slot_instances: slots.map(|id| id.instance),
                slot_payload_sha256: package::digest(slot_hashes.concat().as_bytes()),
                material_resources: 6,
            };
            let verdict = material_gate::enforce(
                &ctx.root,
                &format!("LOD{level}/{path}"),
                &fingerprint,
                ctx.material_change_declared,
            )?;
            ctx.material_resource_count += ctx.resources.len() - previous_count;
            ctx.resources.insert(ids[i + 1], rw4);
            Ok(json!({"level":level,"path":path,"gate":verdict.label(),"fingerprint":fingerprint}))
        };
        reports.push(lower().map_err(|e| format!("LOD{level} ({path}): {e}"))?);
    }
    let last = scene.lod_models.len();
    for id in &ids[last + 1..] {
        let bytes = ctx
            .resources
            .get(&ids[last])
            .ok_or("missing compiled LOD")?
            .clone();
        ctx.resources.insert(*id, bytes);
    }
    Ok(reports)
}
