//! SDK adapter for a standalone city snapshot. Local coordinates are explicit;
//! no terrain mesh or region ownership is fabricated from a lone EGB.
use super::*;
use openscp_sdk::save::{self, Save};

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(128 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 128 * 1024 * 1024 {
        return Err("EGB input exceeds size limit".into());
    }
    Ok(bytes)
}

pub(super) fn load(
    source: &Source,
) -> Result<(Vec<City>, String, Option<save_copy::Snapshot>), String> {
    if source.save_directory.is_some() {
        return Err("Choose either an EGB or a region directory".into());
    }
    let path = source
        .egb_file
        .as_ref()
        .ok_or("Missing EGB source")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("egb"))
    {
        return Err("Select an EGB snapshot".into());
    }
    let packed = read(&path)?;
    let save = Save::parse(&packed, Default::default()).map_err(|e| e.to_string())?;
    let view = save.inspect().map_err(|e| e.to_string())?;
    let maps = view
        .maps
        .iter()
        .filter(|m| editable_layer(m.id, true))
        .map(|m| {
            if m.side != 128 {
                return Err("Select a supported city EGB with a 128-cell grid".to_string());
            }
            Ok(StateMap {
                id: m.id,
                size: m.side,
                values: m.values().collect(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    if maps.is_empty() {
        return Err("EGB has no editable city resource maps".into());
    }
    let hash = digest(&packed);
    let fingerprint = digest(&serde_json::to_vec(&(&path, &hash)).map_err(|e| e.to_string())?);
    Ok((
        vec![City {
            site: "snapshot".into(),
            id: ResourceId {
                type_id: 0,
                group: 0,
                instance: 0,
            },
            environment: view.header.environment,
            bounds: [-1024., -1024., 1024., 1024.],
            bytes: save.decoded_bytes().to_vec(),
            maps,
            packed_hash: hash,
            save_file: Some(path),
        }],
        fingerprint,
        None,
    ))
}

pub(super) fn region(source: &Source, city: &City) -> Value {
    let path = source.egb_file.as_ref().unwrap();
    let metadata_name = (|| -> Option<String> {
        let slot = path.parent()?.file_name()?.to_str()?.parse::<u64>().ok()?;
        let root = path.parent()?.parent()?;
        let mut bytes = Vec::new();
        fs::File::open(root.join("misc/MetaData"))
            .ok()?
            .take(1_048_577)
            .read_to_end(&mut bytes)
            .ok()?;
        let meta = save::metadata::RegionSummary::parse(&bytes, 1 << 20, 1024).ok()?;
        let snapshot = Save::parse(&read(path).ok()?, Default::default()).ok()?;
        meta.bind_snapshot(slot, path.file_name()?.to_str()?, &snapshot)
            .ok()?;
        meta.cities
            .into_iter()
            .find(|c| c.slot_uid == slot)?
            .name
            .filter(|n| !n.is_empty())
    })();
    let name = metadata_name.or_else(|| path.file_name().map(|n| n.to_string_lossy().into_owned()));
    json!({"empty":true,"heightPngBase64":"","groundPngBase64":"","size":128,"metersPerPixel":16,
        "originWorld":[-1024,-1024],"waterZ":0,"heightDiv":1,"heightBias":0,"desert":false,
        "displayName":name,"displayNameEn":name,"plots":[{"uid":city.site,"kind":"city","x":0,"y":0,"z":0,"size":2048,"name":name,"nameEn":name}],"brushes":[]})
}

pub(super) fn export(
    root: &Path,
    schema: &Schema,
    city: &City,
    changes: &BTreeMap<String, BTreeMap<u32, Vec<CellEdit>>>,
    wind: &BTreeMap<String, i32>,
    verify: impl FnOnce(),
) -> Result<(PathBuf, String), String> {
    let mut amended = city.bytes.clone();
    if let Some(edits) = changes.get(&city.site) {
        let converted = edits
            .iter()
            .map(|(&id, list)| {
                (
                    id,
                    list.iter()
                        .map(|e| save::edit::CellEdit {
                            x: e.x,
                            y: e.y,
                            value: e.value,
                        })
                        .collect(),
                )
            })
            .collect();
        amended =
            save::edit::patch_maps(&amended, city.environment, &converted, Default::default())
                .map_err(|e| e.to_string())?;
    }
    if let Some(&angle) = wind.get(&city.site) {
        set_wind_direction(&mut amended, angle)?;
        if read_wind_direction(&amended)? != Some(angle) {
            return Err("WindDirection verification failed".into());
        }
    }
    if amended == city.bytes {
        return Err("No resource cells changed".into());
    }
    // Recheck identity immediately before exporting; original is never written.
    let (observed, fp, _) = load(&schema.source)?;
    if fp != schema.fingerprint || observed[0].bytes != city.bytes {
        return Err("EGB source changed on disk".into());
    }
    let fresh = read(city.save_file.as_ref().unwrap())?;
    if digest(&fresh) != city.packed_hash {
        return Err("EGB source changed on disk".into());
    }
    let input = Save::parse(&fresh, Default::default()).map_err(|e| e.to_string())?;
    let packed = if input.encoding() == save::Encoding::Gzip {
        let mut z = GzEncoder::new(Vec::new(), Compression::default());
        z.write_all(&amended).map_err(|e| e.to_string())?;
        z.finish().map_err(|e| e.to_string())?
    } else {
        amended.clone()
    };
    let hash = digest(&packed);
    let folder = safe_path(root, &format!(".build/{hash}"))?;
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let name = city
        .save_file
        .as_ref()
        .unwrap()
        .file_name()
        .ok_or("Missing EGB filename")?;
    let target = folder.join(name);
    if target == *city.save_file.as_ref().unwrap() {
        return Err("EGB output must differ from its source".into());
    }
    crate::atomic_fs::write_atomic(&target, &packed, true).map_err(|e| e.to_string())?;
    verify();
    let check = Save::parse(&read(&target)?, Default::default()).map_err(|e| e.to_string())?;
    if check.decoded_bytes() != amended || digest(check.original_bytes()) != hash {
        return Err("EGB export verification failed".into());
    }
    Ok((target, hash))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn root(name: &str) -> PathBuf {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("tmp/egb-import-20261203")
            .join(format!("{name}-{}", std::process::id()));
        fs::create_dir_all(root.join("schemas/map_resources")).unwrap();
        root
    }
    fn exercise(file: &Path, root: &Path) {
        let original = fs::read(file).unwrap();
        let source = json!({"packagePath":"","group":"","egbFile":file});
        let details = preview(&source).unwrap();
        assert_eq!(details["snapshotOnly"], true);
        assert!(
            details["cities"][0]["maps"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["id"] == LAND_POLLUTION)
        );
        let schema = json!({"$schema":FORMAT,"version":1,"source":source,"fingerprint":details["fingerprint"],"strokes":[
            {"site":"snapshot","layer":LAYERS[0],"center":[-1016,-1016],"radius":48,"value":32768,"profile":"feathered"},
            {"site":"snapshot","layer":LAND_POLLUTION,"center":[-1016,-1016],"radius":48,"value":0},
            {"site":"snapshot","layer":WIND_DIRECTION_ID,"center":[0,0],"radius":0,"value":217,"profile":"direction"}
        ]});
        crate::mod_flow::dispatch(
            root,
            "EGB",
            "map-resource-save",
            json!({"revision":null,"schema":schema}),
            None,
        )
        .unwrap();
        let raw = fs::read_to_string(root.join(SCHEMA_PATH)).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let result = build(root, &raw, tx).unwrap();
        fs::write(root.join("package.json"), br#"{"name":"EGB resource edit","version":"1.0.0","mod_type":"map-resources"}"#).unwrap();
        let release = crate::distribution::finalize(root, &result).unwrap().unwrap();
        let archive = scmod::verify(fs::File::open(root.join(release["path"].as_str().unwrap())).unwrap(), &Default::default(), &Default::default()).unwrap();
        assert_eq!(archive.manifest().files[0].kind, scmod::manifest::FileKind::Egb);
        assert_eq!(result.scope, "map_resources_egb");
        assert_eq!(result.path.extension().unwrap(), "egb");
        assert_ne!(result.path, file);
        let out = Save::parse(&fs::read(&result.path).unwrap(), Default::default()).unwrap();
        assert_eq!(read_wind_direction(out.decoded_bytes()).unwrap(), Some(217));
        let input = Save::parse(&original, Default::default()).unwrap();
        let before = input.inspect().unwrap();
        let after = out.inspect().unwrap();
        for map in before
            .maps
            .iter()
            .filter(|m| m.id != LAYERS[0] && m.id != LAND_POLLUTION)
        {
            assert_eq!(
                map.raw_cells(),
                after
                    .maps
                    .iter()
                    .find(|m| m.id == map.id)
                    .unwrap()
                    .raw_cells()
            );
        }
        assert_eq!(fs::read(file).unwrap(), original);
        assert_eq!(digest(out.original_bytes()), result.sha256);
        assert_eq!(
            rx.iter()
                .filter(|event| matches!(event.kind, events::StageEventKind::Finished))
                .count(),
            3
        );
    }
    #[test]
    fn egb_import_edit_save_build_readback_and_stale_source_gate() {
        let root = root("synthetic");
        let file = root.join("city.egb");
        let state = sc_properties::region_state::RegionState {
            version: 20,
            environment: 7,
            maps: LAYERS
                .into_iter()
                .chain([LAND_POLLUTION])
                .map(|id| StateMap {
                    id,
                    size: 128,
                    values: vec![1; 128 * 128],
                })
                .collect(),
            curves: vec![],
            units: vec![],
        };
        let mut bytes = sc_properties::region_state::write_state(&state).unwrap();
        for w in [0, 0, 3, 1, WIND_DIRECTION_ID, 90, 0, 0] {
            bytes.extend_from_slice(&w.to_be_bytes());
        }
        fs::write(&file, &bytes).unwrap();
        exercise(&file, &root);
        bytes.extend(b"changed");
        fs::write(&file, &bytes).unwrap();
        let raw = fs::read_to_string(root.join(SCHEMA_PATH)).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(
            build(&root, &raw, tx)
                .unwrap_err()
                .contains("source changed")
        );
        assert!(
            rx.iter()
                .any(|e| matches!(e.kind, events::StageEventKind::Failed))
        );
    }
    #[test]
    fn egb_existing_city_end_to_end_is_read_only() {
        let Some(file) = std::env::var_os("OPENSCP_EGB_EDITOR_FIXTURE") else {
            return;
        };
        exercise(Path::new(&file), &root("real"));
    }
}
