//! Read-only identity probe. Packages are supplied in explicit low-to-high priority.
//! This example recognizes Menu2 via the existing semantic classifier; it does not
//! claim to discover non-menu building registration or the game's load order.
#[cfg(all(feature = "package", feature = "properties"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use openscp_sdk::{
        building::{self, CoreStatus, MenuResolution},
        package::Package,
        properties::{PropertyFile, PropertySemantic, property_semantic},
    };
    use std::collections::{HashMap, HashSet};
    let paths: Vec<_> = std::env::args_os().skip(1).collect();
    if paths.is_empty() {
        return Err(
            "usage: building_identity <UI packages...> --units <simulation packages...> (each list low-to-high priority)".into(),
        );
    }
    let mut files = HashMap::new();
    let mut unit_catalog = HashSet::new();
    let mut simulation = false;
    for path in paths {
        if path == "--units" {
            simulation = true;
            continue;
        }
        let package = Package::open(std::path::Path::new(&path))?;
        for entry in package
            .entries()
            .iter()
            .filter(|e| e.id.type_id == building::PROPERTY_TYPE)
        {
            let file = PropertyFile::parse(&package.read(entry)?)?;
            if simulation && property_semantic(&file, entry.id.group) == PropertySemantic::Unit {
                unit_catalog.insert(entry.id);
            }
            files.insert(entry.id, file);
        }
    }
    if !simulation {
        return Err("--units must explicitly identify the simulation catalog packages".into());
    }
    let units: Vec<_> = unit_catalog.into_iter().collect();
    let anchors: Vec<_> = files
        .iter()
        .filter_map(|(id, file)| {
            if !matches!(
                property_semantic(file, id.group),
                PropertySemantic::Menu2 | PropertySemantic::Menu
            ) {
                return None;
            }
            match building::resolve_menu_anchor(*id, file, &units) {
                MenuResolution::Resolved(anchor) => Some(anchor),
                _ => None,
            }
        })
        .collect();
    let (mut direct, mut derived, mut unanchored, mut incomplete) = (0, 0, 0, 0);
    let mut sample = None;
    let mut ids: Vec<_> = files.keys().copied().collect();
    ids.sort_by_key(|id| (id.type_id, id.group, id.instance));
    for id in ids {
        if property_semantic(&files[&id], id.group) != PropertySemantic::Unit {
            continue;
        }
        let resolution = building::resolve_core(id, &anchors, |id| {
            Ok::<_, std::convert::Infallible>(files.get(&id).cloned())
        })?;
        match resolution.status {
            CoreStatus::Resolved(anchor) if resolution.chain.len() > 1 => {
                derived += 1;
                if sample.is_none() {
                    sample = Some((id, anchor, resolution.chain));
                }
            }
            CoreStatus::Resolved(_) => direct += 1,
            CoreStatus::Unanchored => unanchored += 1,
            _ => incomplete += 1,
        }
    }
    println!(
        "anchors={} direct={} derived={} unanchored={} incomplete={}",
        anchors.len(),
        direct,
        derived,
        unanchored,
        incomplete
    );
    if let Some((leaf, anchor, chain)) = sample {
        println!(
            "leaf={leaf} core={} evidence={} chain={chain:?}",
            anchor.unit, anchor.source
        );
    }
    if direct + derived == 0 {
        return Err("no menu-anchored Unit resolved from the supplied packages".into());
    }
    Ok(())
}

#[cfg(not(all(feature = "package", feature = "properties")))]
fn main() {
    eprintln!("building_identity requires package,properties features");
    std::process::exit(1);
}
