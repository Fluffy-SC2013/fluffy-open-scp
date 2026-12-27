use openscp_sdk::{
    package::Package,
    restoration::{
        self,
        feed::{SavedCityFeed, Update},
    },
};
use std::{
    ffi::OsString,
    sync::mpsc::{self, Receiver},
    time::Duration,
};

pub struct Updates {
    pub frames: Receiver<Update>,
    // Dropping the consumer disconnects the worker even if no new save arrives.
    _stop: mpsc::Sender<()>,
}
/// A single pending update bounds memory when presentation is suspended.
pub fn start(
    slot: &OsString,
    map: &OsString,
    data: &OsString,
    extras: &[OsString],
) -> Result<(Update, Updates), Box<dyn std::error::Error>> {
    let mut feed = SavedCityFeed::new(slot)?;
    let map = Package::open(map)?;
    let mut packs = crate::scene::packages(data, extras)?;
    let fixed = packs.len();
    let data = data.clone();
    let mut poll = move || {
        feed.poll_with_save(|city, save| {
            // Only explicit packs survive a change of script revision.
            packs.truncate(fixed);
            crate::scene::add_saved_scripts(data.as_ref(), save, &mut packs);
            let view = restoration::inspection(
                city,
                &map,
                &packs,
                crate::scene::BUILDING_GEOMETRY_BUDGET,
            )?;
            crate::scene::trace_bindings(city, &view);
            Ok(view)
        })
    };
    let initial = poll()?.ok_or("no current snapshot in slot")?;
    if initial.scene.batches.is_empty() {
        return Err("no model batches".into());
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let (stop, stopped) = mpsc::channel();
    std::thread::Builder::new()
        .name("saved-city".into())
        .spawn(move || {
            let mut last_error = None;
            while let Err(mpsc::RecvTimeoutError::Timeout) =
                stopped.recv_timeout(Duration::from_secs(1))
            {
                match poll() {
                    Ok(update) => {
                        last_error = None;
                        if let Some(update) = update {
                            if tx.send(update).is_err() {
                                break;
                            }
                        }
                    }
                    Err(error) => {
                        let message = error.to_string();
                        if last_error.as_ref() != Some(&message) {
                            eprintln!("snapshot rejected: {message}");
                            last_error = Some(message);
                        }
                    }
                }
            }
        })?;
    Ok((
        initial,
        Updates {
            frames: rx,
            _stop: stop,
        },
    ))
}

/// Real save regression. Do not turn these fixture IDs into loader rules.
#[cfg(test)]
#[test]
#[ignore = "requires F3EE9272 tick 41787 as the newest snapshot in its slot"]
fn tower_assembly_survives_static_load_and_slot_follow() {
    use std::{collections::BTreeMap, env, path::Path};
    let egb = env::var_os("OPENSCP_CITY_EGB").unwrap();
    let map = env::var_os("OPENSCP_CITY_MAP").unwrap();
    let data = env::var_os("OPENSCP_MAP_SOURCE_DIR").unwrap();
    let slot = Path::new(&egb).parent().unwrap().as_os_str().to_owned();
    let (plain, region, tick) = crate::scene::load(&egb, &map, &data, &[]).unwrap();
    assert_eq!((region, tick), (0xf3ee9272, 41787));
    let (follow, worker) = start(&slot, &map, &data, &[]).unwrap();
    drop(worker);
    assert_eq!(
        (follow.header.environment, u64::from(follow.header.ticks)),
        (region, tick)
    );
    let inventory = |view: &restoration::Overview| {
        let mut rows = BTreeMap::new();
        for batch in &view.batches {
            for unit in &batch.instances {
                let b = unit.binding;
                assert!(!batch.indices.is_empty());
                assert_eq!(b.model, batch.model);
                assert!(
                    rows.insert(
                        unit.key,
                        (
                            b.root,
                            b.graphics,
                            b.model,
                            b.lod,
                            b.normal_preview,
                            unit.matrix
                        )
                    )
                    .is_none()
                );
            }
        }
        assert_eq!(rows.len() + view.unresolved.len(), 2299);
        assert!(rows.len() >= 2250);
        rows
    };
    let bytes = std::fs::read(&egb).unwrap();
    let save = openscp_sdk::save::Save::parse(&bytes, Default::default()).unwrap();
    let mut packs = crate::scene::packages(&data, &[]).unwrap();
    crate::scene::add_saved_scripts(data.as_ref(), &save, &mut packs);
    let city = restoration::City::read(&save, 100000, 200000).unwrap();
    let ids = city.units.iter().map(|u| (u.key(), u.state.id)).collect();
    let saved = openscp_sdk::native_render::SavedBuildings::read_with_units(
        save.decoded_bytes(),
        &plain,
        &packs,
        &ids,
    )
    .unwrap();
    let lots = openscp_sdk::native_render::LotLayer::read_saved(&plain, &packs, 512 << 20, &saved)
        .unwrap();
    assert!(
        lots.missing_prop_resources.is_empty(),
        "{:x?}",
        lots.missing_prop_resources
    );
    assert!(
        lots.missing_prop_meshes.is_empty(),
        "{:x?}",
        lots.missing_prop_meshes
    );
    assert_eq!(lots.invalid_prop_transforms, 0);
    assert!(
        lots.prop_count >= 34648,
        "placed props: {}",
        lots.prop_count
    );
    let rows = inventory(&plain);
    assert_eq!(rows, inventory(&follow.scene));
    assert_eq!(plain.unresolved, follow.scene.unresolved);
    // Same footprint, independent identities. Loading the upper floors does
    // not establish that the root redirected by the EP1 script was loaded.
    let z = rows[&0x28a800000514].5[14];
    for (key, root, model, height) in [
        (0x28a800000514, 0xc36aec9f, 0xd381a8c6, 0.0),
        (0x28a90000062b, 0x93e3db12, 0x93e3db12, 64.0),
        (0x28ac00000610, 0x4ccdb1ec, 0x4ccdb1ec, 128.0),
    ] {
        let (entry, selected, rw4, lod, preview, transform) = rows[&key];
        assert_eq!((entry.group, entry.instance), (0x61f0c000, root));
        assert_eq!((selected.group, selected.instance), (entry.group, model));
        assert_eq!(
            (rw4.group, rw4.instance, lod, preview),
            (0, model, 1, false)
        );
        assert!((transform[14] - z - height).abs() < 0.01);
    }
}
