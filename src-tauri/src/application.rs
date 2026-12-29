//! OpenSCP services for Rust hosts. No web runtime, IPC transport or window
//! setup is required. Data and build semantics are shared with the old host.
include!("app_modules.rs");
pub use prop_models::native as scene_props;
mod native_host;
pub use mod_flow::native as workflow;
pub use picture_filter::native as filters;
pub use map_resources::native as resources;

use activity::AppState;
pub use native_host::{AppHandle, Event, Paths};
pub use sc_store::{
    Event as ActivityEvent, ModProjectGroup, Package, ResourceAnnotation, ResourceAnnotationInput,
};
use std::sync::Arc;
pub use tokio::sync::broadcast::{Receiver, error::TryRecvError};

pub struct Application {
    pub state: AppState,
    pub feedback: github_feedback::GithubFeedback,
    runtime: tokio::runtime::Runtime,
}

impl Application {
    pub fn open(paths: Paths) -> Result<Self, String> {
        let app = AppHandle::new(paths);
        let root = internal_dirs::persistent_root(&app).map_err(|e| e.to_string())?;
        let database = root.join("openscp.db");
        if !database.exists() {
            let legacy = app
                .path()
                .app_data_dir()
                .map_err(|e| e.to_string())?
                .join("openscp.db");
            internal_dirs::copy_legacy_database(&legacy, &database).map_err(|e| e.to_string())?;
        }
        let store = sc_store::Store::open(database).map_err(|e| e.to_string())?;
        internal_dirs::ensure_internal_roots(&app, &store).map_err(|e| e.to_string())?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let state = AppState::new(app, store);
        Ok(Self {
            state,
            feedback: github_feedback::GithubFeedback::new(),
            runtime,
        })
    }
    pub fn system() -> Result<Self, String> {
        Self::open(Paths::system().map_err(|e| e.to_string())?)
    }
    pub fn block_on<F: std::future::Future>(&self, task: F) -> F::Output {
        self.runtime.block_on(task)
    }
    pub fn handle(&self) -> AppHandle {
        self.state.app.clone()
    }
    pub fn events(&self) -> Receiver<Event> {
        self.state.app.subscribe()
    }
    /// Share the already open package with the native viewport. No duplicate
    /// mapping, full-file copy or base64 transport through a command channel.
    pub fn package(&self, id: u64) -> Result<Arc<dbpf::Package>, activity::CommandError> {
        self.state.packages.get(id).map_err(Into::into)
    }
    pub fn queue(&self) -> &Arc<build_queue::BuildQueueManager> {
        &self.state.build_queue
    }
    pub fn enqueue(
        &self,
        root: String,
        label: Option<String>,
    ) -> Result<serde_json::Value, activity::CommandError> {
        self.queue().start(self.handle());
        self.block_on(build_queue::build_queue_enqueue_project(
            self.queue(),
            &self.state,
            root,
            label,
        ))
    }
}

pub fn detect_media_tools() -> media_tools::MediaTools {
    use media_tools::{application_dir, resolve_tools};
    application_dir()
        .map(|directory| resolve_tools(&directory, std::env::var_os("PATH").as_deref()))
        .unwrap_or_else(|| resolve_tools(std::path::Path::new("."), None))
}
