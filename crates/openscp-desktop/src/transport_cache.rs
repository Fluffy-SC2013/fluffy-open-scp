//! Keep one in-flight compilation per document. Repeated brush drags are
//! coalesced at stroke boundaries, independent of camera and material updates.
use super::{Change, Content, Editor, Stroke};
use openscp_project::{MapTransport, TransportInput};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

#[derive(Default)]
pub(super) struct Cache {
    pending: Option<u64>,
    dirty: bool,
    revision: u64,
    value: Option<Arc<MapTransport>>,
    last_warning: Option<String>,
}

impl Cache {
    pub(super) fn invalidate(&mut self, stroke: &Stroke) {
        self.dirty |= stroke.changes.iter().any(|c| {
            matches!(
                c,
                Change::Routes(..)
                    | Change::Transport(..)
                    | Change::MapSettings(..)
                    | Change::Patch(..)
            )
        });
    }
}

impl Editor {
    pub fn map_transport(&self) -> Option<&MapTransport> {
        self.transport_cache.value.as_deref()
    }

    pub fn map_transport_shared(&self) -> Option<Arc<MapTransport>> {
        self.transport_cache.value.clone()
    }

    pub fn transport_revision(&self) -> u64 {
        self.transport_cache.revision
    }

    pub fn begin_transport(&mut self) -> Option<(u64, TransportInput)> {
        let cache = &mut self.transport_cache;
        if cache.pending.is_some()
            || !self.pending.changes.is_empty()
            || (!cache.dirty && cache.revision != 0)
        {
            return None;
        }
        let Content::Height {
            project: Some(map),
            data,
            ..
        } = &self.doc.content
        else {
            return None;
        };
        // Unique across editors, including switching projects and back while
        // an old result is still in the GPUI completion queue.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let token = NEXT.fetch_add(1, Ordering::Relaxed);
        cache.pending = Some(token);
        cache.dirty = false;
        Some((token, map.transport_input(data)))
    }

    pub fn finish_transport(
        &mut self,
        token: u64,
        result: Result<MapTransport, String>,
    ) -> Option<String> {
        let cache = &mut self.transport_cache;
        if cache.pending != Some(token) {
            return None;
        }
        cache.pending = None;
        if cache.dirty {
            return None;
        }
        let current = result.unwrap_or_else(|error| MapTransport {
            warning: Some(error),
            ..Default::default()
        });
        cache.revision = token;
        self.geometry_dirty = true;
        let warning = current.warning.clone();
        cache.value = Some(Arc::new(current));
        if warning == cache.last_warning {
            return None;
        }
        cache.last_warning.clone_from(&warning);
        warning
    }
}
