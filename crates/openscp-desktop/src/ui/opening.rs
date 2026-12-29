//! Direct-file startup. Keep CPU decoding and initial DX12 work off the
//! window thread and overlap both with the GPUI platform and font setup.
use super::*;
use std::{
    path::Path,
    thread::{self, JoinHandle},
    time::Instant,
};

type Worker<T> = JoinHandle<anyhow::Result<T>>;

fn spawn<T: Send + 'static>(
    name: &'static str,
    f: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> Option<Worker<T>> {
    thread::Builder::new()
        .name(name.to_string())
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .ok()
}
fn collect<T>(worker: Worker<T>) -> anyhow::Result<T> {
    worker
        .join()
        .map_err(|_| anyhow::anyhow!("startup.worker"))?
}

pub(crate) struct Opening {
    path: PathBuf,
    gpu: Option<Worker<Gpu>>,
    document: Option<Worker<Loaded>>,
    started: Instant,
}
impl Opening {
    pub fn begin(path: PathBuf) -> Self {
        let started = Instant::now();
        let scene = is_scene(&path);
        let models = shell::needs_model_pipelines(&path);
        let gpu = spawn("openscp-dx12", move || {
            pollster::block_on(super::warm_graphics(models))
        });
        // Scenes require settings and the host package scope. Defer them to
        // Studio::load. Ordinary paths require no access to the user's DB.
        let document = if scene {
            None
        } else {
            let path = path.clone();
            spawn("openscp-open", move || document::open(&path, Open::Auto))
        };
        Self {
            path,
            gpu,
            document,
            started,
        }
    }
}
pub(super) fn is_scene(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("asset.lot.json"))
}
impl Studio {
    pub(crate) fn open_initial(&mut self, opening: Opening, cx: &mut Context<Self>) {
        let Opening {
            path,
            gpu,
            document,
            started,
        } = opening;
        if let Some(worker) = gpu {
            self.graphics_task = Some(
                cx.background_executor()
                    .spawn(async move { collect(worker) }),
            );
        }
        self.navigate(Page::Editor, cx);
        if let Some(worker) = document {
            self.request(false, move || collect(worker), cx)
        } else {
            self.load(path, Open::Auto, cx)
        }
        if self.smoke {
            self.opening_since = Some(started)
        }
    }
}
