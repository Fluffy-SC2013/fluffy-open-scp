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
) -> Result<(Update, Updates), Box<dyn std::error::Error>> {
    let mut feed = SavedCityFeed::new(slot)?;
    let map = Package::open(map)?;
    let packs = restoration::package_paths(data.as_ref())?
        .iter()
        .map(Package::open)
        .collect::<Result<Vec<_>, _>>()?;
    let mut poll = move || feed.poll(|city| restoration::inspection(city, &map, &packs, 2_000_000));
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
