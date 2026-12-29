/// Deterministic registry derived from schema revisions, never from UI state.
fn registry(schemas: &[Schema]) -> (Value, Value) {
    let mut ordered: Vec<_> = schemas.iter().collect();
    ordered.sort_by(|a, b| a.id.cmp(&b.id));
    let mut generation = Vec::new();
    let mut entries = Vec::new();
    let mut assets = Vec::new();
    let mut dependencies = Vec::new();
    for s in ordered {
        match s.kind.as_str() {
            "map-recipe" => {
                generation.push(json!({"node":s.id,"config":s.config}));
                entries.push(json!({"node":s.id,"labels":s.config["labels"]}));
                assets.push(json!({"node":s.id,"generated":s.config["artwork"]}));
                if let Some(sources)=s.config["shared_sources"].as_object() {
                    for (field,path) in sources {dependencies.push(json!({"node":s.id,"kind":format!("recipe-source-shared-{field}"),"path":path}));}
                }
                if let Some(sources)=s.config["sources"].as_object() {
                    for (field,path) in sources {dependencies.push(json!({"node":s.id,"kind":format!("recipe-source-{field}"),"path":path}));}
                }
            }
            "map-source" => dependencies.push(json!({"node":s.id,"kind":"source-package","path":s.config["package"],"group":s.config["group"]})),
            "noise-height" => {
                generation.push(json!({"node":s.id,"config":s.config}));
                if s.config["input_mode"] == "grayscale" {
                    dependencies.push(json!({"node":s.id,"kind":"grayscale","path":s.config["grayscale_asset"]}));
                }
            }
            "map-metadata" => {
                entries.push(json!({"node":s.id,"config":s.config}));
                for field in ["selection_image", "loading_image", "thumbnail_image"] {
                    if let Some(path) = s.config[field].as_str().filter(|p| !p.is_empty()) {
                        dependencies.push(json!({"node":s.id,"kind":field,"path":path}));
                    }
                }
            }
            "static-resource" => {
                assets.push(json!({"node":s.id,"path":s.config["asset"],"tgi":s.config["tgi"]}));
                dependencies.push(json!({"node":s.id,"kind":"static-resource","path":s.config["asset"]}));
            }
            "resources" => {
                if let Some(path) = s.config["brush_asset"].as_str().filter(|p| !p.is_empty()) {
                    dependencies.push(json!({"node":s.id,"kind":"ecology-brush","path":path}));
                }
            }
            _ => {}
        }
    }
    (
        json!({"version":1,"generation":generation,"entries":entries,"assets":assets}),
        json!(dependencies),
    )
}

fn project_registry(manifest: &Value, schemas: &[Schema]) -> (Value, Value) {
    let (mut map, mut deps) = registry(schemas);
    if let Some(editor) = manifest.get("map_editor") {
        map["editor"] = editor.clone();
        if let Some(path) = editor["grayscale"].as_str() {
            deps.as_array_mut()
                .unwrap()
                .push(json!({"node":"map-editor","kind":"grayscale","path":path}));
        }
    }
    (map, deps)
}

pub(super) fn register(manifest: &mut Value, schemas: &[Schema]) {
    if manifest["mod_type"] != "map" {
        return;
    }
    let (map, dependencies) = project_registry(manifest, schemas);
    manifest["map"] = map;
    manifest["dependencies"] = dependencies;
    manifest["outer_dependencies"] = json!(schemas.iter().filter_map(|s| {
        if s.kind == "map-source" {Some(json!({"node":s.id,"source_package":s.config["package"],"group":s.config["group"],"type":"03E421F0"}))}
        else if s.kind == "static-resource" {Some(json!({"node":s.id,"source_package":s.config["source_package"],"tgi":s.config["tgi"]}))} else {None}
    }).collect::<Vec<_>>());
}
