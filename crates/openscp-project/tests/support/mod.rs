use serde_json::json;
use std::{fs, path::Path};

pub fn fixture(root: &Path) {
    fs::create_dir_all(root.join("schemas/map")).unwrap();
    let schema = json!({"schema_version":1,"id":"recipe","kind":"map-recipe","config":{"seed":1}});
    let manifest = json!({"format":"openscp.mod","manifest_version":2,"origin":"openscp","engine":{"enabled":true,"version":1},"mod_type":"map","map_editor":{"version":1,"schema":"schemas/map/original.json"},"nodes":[{"id":"recipe","kind":"map-recipe","schema":"schemas/map/recipe.json","position":[0,0]}],"preserve":{"x":2}});
    let draft = json!({"version":1,"sideMeters":2048.,"seaLevel":-870.,"generation":{"mode":"noise","seed":1,"amplitude":24.,"frequency":4.,"asset":"","nativeHeights":true,"autoWaterDepth":false},"cities":[{"uid":"1026","x":0.,"y":0.,"size":2048.,"nameZh":"城","nameEn":"City"}],"strokes":[],"routes":[]});
    for (path, value) in [
        ("package.json", manifest),
        ("schemas/map/recipe.json", schema),
        ("schemas/map/original.json", draft),
    ] {
        fs::write(root.join(path), value.to_string()).unwrap();
    }
}
