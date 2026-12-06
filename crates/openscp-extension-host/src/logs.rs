//! Drain pipes concurrently while retaining only bounded byte tails.
use crate::Log;
use std::{
    collections::VecDeque,
    io::Read,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
};

#[derive(Default)]
struct Tail {
    bytes: VecDeque<u8>,
    total: u64,
    error: Option<String>,
}
pub(crate) struct Reader {
    state: Arc<Mutex<Tail>>,
    worker: JoinHandle<()>,
}
impl Reader {
    pub(crate) fn start(
        mut pipe: impl Read + Send + 'static,
        limit: usize,
    ) -> std::io::Result<Self> {
        let state = Arc::new(Mutex::new(Tail::default()));
        let thread_state = state.clone();
        let worker = thread::Builder::new()
            .name("extension-log".into())
            .spawn(move || {
                let mut chunk = [0u8; 8192];
                loop {
                    match pipe.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            let mut tail = thread_state.lock().unwrap_or_else(|e| e.into_inner());
                            tail.total = tail.total.saturating_add(n as u64);
                            let remove = (tail.bytes.len() + n)
                                .saturating_sub(limit)
                                .min(tail.bytes.len());
                            tail.bytes.drain(..remove);
                            let start = n.saturating_sub(limit);
                            tail.bytes.extend(&chunk[start..n]);
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(e) => {
                            thread_state.lock().unwrap_or_else(|e| e.into_inner()).error =
                                Some(e.to_string());
                            break;
                        }
                    }
                }
            })?;
        Ok(Self { state, worker })
    }
    pub(crate) fn finished(&self) -> bool {
        self.worker.is_finished()
    }
    pub(crate) fn snapshot(&self) -> Log {
        let tail = self.state.lock().unwrap_or_else(|e| e.into_inner());
        Log {
            bytes: tail.bytes.iter().copied().collect(),
            truncated: tail.total > tail.bytes.len() as u64,
            total_bytes: tail.total,
            complete: self.worker.is_finished() && tail.error.is_none(),
            error: tail.error.clone(),
        }
    }
}
