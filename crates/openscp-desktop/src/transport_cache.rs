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
    // Editing state only. Never store a provisional endpoint in the map file.
    pub(super) drawing_highway: Option<String>,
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
        let Content::Height {
            project: Some(map),
            data,
            ..
        } = &self.doc.content
        else {
            return None;
        };
        let cache = &mut self.transport_cache;
        // Ending the tool changes the preview even though the saved vertices
        // did not change. Invalidate pending work before checking its token.
        if let Some(id) = &cache.drawing_highway
            && (self.tool != super::Tool::Route
                || self.map_sidebar.placing_exit
                || self.map_sidebar.great_work.is_some()
                || map
                    .lanes()
                    .get(self.route.lane)
                    .is_none_or(|lane| lane.id != *id)
                || map.exits().any(|(route, ..)| route == id))
        {
            cache.drawing_highway = None;
            cache.dirty = true;
        }
        if cache.pending.is_some()
            || !self.pending.changes.is_empty()
            || (!cache.dirty && cache.revision != 0)
        {
            return None;
        }
        // Unique across editors, including switching projects and back while
        // an old result is still in the GPUI completion queue.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let token = NEXT.fetch_add(1, Ordering::Relaxed);
        cache.pending = Some(token);
        cache.dirty = false;
        let input = map
            .transport_input(data)
            .drawing_highway(cache.drawing_highway.as_deref());
        Some((token, input))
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
