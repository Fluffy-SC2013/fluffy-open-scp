//! Cooperative adapter protocol. No loader, game writes, or global environment changes.
use crate::{Decision, LaunchedSession, Route, process::GameProcess};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const SESSION_KEY: &str = "OPENSCP_DAWN_SESSION_V1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Direct,
    ApplicationBundle,
    CompatibilityLayer,
    Client,
}

/// Host routing evidence. A client can reuse an unrelated process, even on direct launch.
#[derive(Clone, Copy, Debug)]
pub struct LaunchContext {
    pub entry: EntryKind,
    pub fresh: Option<bool>,
    pub isolated_environment: bool,
}

impl LaunchContext {
    pub fn route(self, enhance: bool) -> Route {
        if !enhance {
            return Route::Ordinary;
        }
        match (self.entry, self.fresh, self.isolated_environment) {
            (_, Some(false), _) => Route::Reused,
            (EntryKind::Client | EntryKind::ApplicationBundle, _, _) => Route::Delegated,
            (EntryKind::Direct | EntryKind::CompatibilityLayer, Some(true), true) => {
                Route::IsolatedChild
            }
            _ => Route::Unknown,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    session: String,
    pub(super) capabilities: BTreeSet<String>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Usage {
    pub hits: u64,
    pub invalidations: u64,
    pub failures: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterReceipt {
    pub session: String,
    pub process: GameProcess,
    pub usage: BTreeMap<String, Usage>,
}

/// One instance per cooperating process. Unknown requests always use the original path.
pub struct RuntimeAdapter {
    session: String,
    connected: bool,
    usage: BTreeMap<String, Usage>,
}

impl Request {
    pub(super) fn parse(raw: &str) -> Option<Self> {
        if raw.len() > 16384 {
            return None;
        }
        let request: Request = serde_json::from_str(raw).ok()?;
        if request.session.is_empty() {
            return None;
        }
        Some(request)
    }
}

impl RuntimeAdapter {
    /// Intersect the request with locally authorized capabilities. Never load code from the request.
    pub fn from_request(raw: &str, allowed: &BTreeSet<String>) -> Option<Self> {
        Some(Self::accept(Request::parse(raw)?, allowed))
    }

    pub(super) fn accept(request: Request, allowed: &BTreeSet<String>) -> Self {
        let usage = request
            .capabilities
            .intersection(allowed)
            .map(|id| (id.clone(), Usage::default()))
            .collect();
        Self {
            session: request.session,
            connected: true,
            usage,
        }
    }

    /// Call at a safe boundary when the host channel closes or a lease expires.
    /// Keep counters for diagnostics while permanently falling back in this process.
    pub fn disconnect(&mut self) {
        self.connected = false;
    }

    /// Candidate must be side-effect free until success. A failure disables this
    /// optimization for the remainder of the session. A miss can be retried.
    pub fn evaluate<T, E>(
        &mut self,
        id: &str,
        candidate: impl FnOnce() -> Result<Option<T>, E>,
        original: impl FnOnce() -> T,
    ) -> T {
        if self.connected
            && let Some(stats) = self.usage.get_mut(id)
            && stats.failures == 0
        {
            match candidate() {
                Ok(Some(result)) => {
                    stats.hits = stats.hits.saturating_add(1);
                    return result;
                }
                Ok(None) => stats.invalidations = stats.invalidations.saturating_add(1),
                Err(_) => stats.failures = 1,
            }
        }
        original()
    }

    pub fn receipt(&self, process: GameProcess) -> AdapterReceipt {
        AdapterReceipt {
            session: self.session.clone(),
            process,
            usage: self.usage.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchState {
    Running,
    Exited(Option<i32>),
}

impl LaunchedSession {
    /// A clean early exit may be a client handoff. Never automatically relaunch.
    pub fn state(&mut self) -> std::io::Result<LaunchState> {
        Ok(match self.child().try_wait()? {
            Some(status) => LaunchState::Exited(status.code()),
            None => LaunchState::Running,
        })
    }

    /// Only accept receipts via a host-trusted channel with an independent process observation.
    pub fn verified_usage<'a>(
        &mut self,
        receipt: &'a AdapterReceipt,
        observed: &GameProcess,
    ) -> Option<&'a BTreeMap<String, Usage>> {
        if !self.matches(&receipt.session, &receipt.process, observed)
            || receipt
                .usage
                .keys()
                .any(|id| self.decisions().get(id) != Some(&Decision::Selected))
        {
            return None;
        }
        Some(&receipt.usage)
    }
}
