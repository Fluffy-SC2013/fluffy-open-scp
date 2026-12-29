use std::{io, path::PathBuf, sync::Arc};
use tokio::sync::broadcast;

#[derive(Clone)]
pub struct Paths {
    pub local: PathBuf,
    pub roaming: PathBuf,
    pub resources: PathBuf,
}
impl Paths {
    pub fn system() -> io::Result<Self> {
        const IDENTIFIER: &str = "com.fluffy.openscp";
        let local = dirs::data_local_dir()
            .ok_or_else(|| io::Error::other("missing local app data"))?
            .join(IDENTIFIER);
        let roaming = dirs::data_dir()
            .ok_or_else(|| io::Error::other("missing app data"))?
            .join(IDENTIFIER);
        let mut resources = std::env::current_exe()?
            .parent()
            .ok_or_else(|| io::Error::other("missing application directory"))?
            .to_path_buf();
        if cfg!(debug_assertions) && !resources.join("resources/database_main.s3db").is_file() {
            resources = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri");
        }
        Ok(Self {
            local,
            roaming,
            resources,
        })
    }
    pub fn app_data_dir(&self) -> io::Result<PathBuf> {
        Ok(self.roaming.clone())
    }
    pub fn app_local_data_dir(&self) -> io::Result<PathBuf> {
        Ok(self.local.clone())
    }
}

#[derive(Clone, Debug)]
pub struct Event {
    pub topic: Arc<str>,
    pub payload: Arc<serde_json::Value>,
}
#[derive(Clone)]
pub struct AppHandle {
    paths: Arc<Paths>,
    events: broadcast::Sender<Event>,
}
impl AppHandle {
    pub fn new(paths: Paths) -> Self {
        let (events, _) = broadcast::channel(256);
        Self {
            paths: Arc::new(paths),
            events,
        }
    }
    pub fn path(&self) -> &Paths {
        &self.paths
    }
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }
    pub fn emit(&self, topic: &str, body: impl serde::Serialize) -> Result<(), serde_json::Error> {
        if self.events.receiver_count() != 0 {
            let _ = self.events.send(Event {
                topic: topic.into(),
                payload: Arc::new(serde_json::to_value(body)?),
            });
        }
        Ok(())
    }
}
pub fn resource(app: &AppHandle, name: &str) -> Option<PathBuf> {
    Some(app.path().resources.join(name))
}
