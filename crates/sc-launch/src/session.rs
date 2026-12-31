use crate::{Error, LaunchIntent, RuntimeEvidence, RuntimeFacts, process::GameProcess};
use std::{
    collections::{BTreeMap, BTreeSet},
    process::Child,
    sync::atomic::{AtomicU64, Ordering},
};

/// Only the host can attest that the target won't reuse or forward to another instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Ordinary,
    IsolatedChild,
    Delegated,
    Reused,
    Unknown,
}

/// Offers are supplied by the host's trusted registry, never by a game package.
/// A verified profile belongs to this offer and its current adapter revision.
#[derive(Clone, Debug, Default)]
pub struct CapabilityOffer {
    pub id: String,
    pub authorized: bool,
    pub verified_for: Option<RuntimeFacts>,
    pub interfaces: BTreeMap<String, std::ops::RangeInclusive<u32>>,
    pub requires: BTreeSet<String>,
    pub conflicts: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Selected,
    Ordinary,
    NotIsolated,
    ExistingSetting,
    InvalidId,
    PreparationFailed,
    Duplicate,
    Unauthorized,
    InterfaceMismatch,
    Unverified,
    Dependency,
    Conflict,
}

use crate::{ProfileMismatch, SESSION_KEY as KEY};
/// Consumed by spawn. Selection is not evidence of an optimization taking effect.
pub struct SessionPlan {
    pub(crate) intent: LaunchIntent,
    pub(crate) evidence: Option<RuntimeEvidence>,
    pub(crate) stamp: Option<(u64, std::time::SystemTime)>,
    pub(crate) decisions: BTreeMap<String, Decision>,
    mismatches: BTreeMap<String, ProfileMismatch>,
}

impl LaunchIntent {
    pub fn negotiate(
        self,
        route: Route,
        evidence: RuntimeEvidence,
        offers: &[CapabilityOffer],
    ) -> SessionPlan {
        use Decision::*;
        let skip = match route {
            Route::Ordinary => Some(Ordinary),
            Route::IsolatedChild
                if std::env::var_os(KEY).is_some()
                    || self.environment.keys().any(|k| k.eq_ignore_ascii_case(KEY)) =>
            {
                Some(ExistingSetting)
            }
            Route::IsolatedChild => None,
            _ => Some(NotIsolated),
        };
        let facts = skip.is_none().then(|| self.inspect(evidence));
        let (decisions, mismatches) = resolve_offers(facts.as_ref(), offers, skip);
        SessionPlan {
            intent: self,
            stamp: facts.as_ref().and_then(|f| f.stamp),
            evidence: facts.map(|f| f.evidence),
            decisions,
            mismatches,
        }
    }
}

// Both sides use the same dependency, conflict and profile rules. The child
// already inherited SESSION_KEY, so only the launcher checks its absence.
pub(crate) fn resolve_offers(
    facts: Option<&RuntimeFacts>,
    offers: &[CapabilityOffer],
    skip: Option<Decision>,
) -> (
    BTreeMap<String, Decision>,
    BTreeMap<String, ProfileMismatch>,
) {
    use Decision::*;
    let mut decisions = BTreeMap::new();
    let mut mismatches = BTreeMap::new();
    for offer in offers {
        let id = &offer.id;
        let result = if let Some(reason) = skip {
            reason
        } else if decisions.contains_key(id) {
            mismatches.remove(id);
            Duplicate
        } else if id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            InvalidId
        } else if !offer.authorized {
            Unauthorized
        } else if offer.interfaces.iter().any(|(key, range)| {
            !facts
                .unwrap()
                .evidence
                .interfaces
                .get(key)
                .is_some_and(|v| range.contains(v))
        }) {
            InterfaceMismatch
        } else if let Err(reason) = offer.check_profile(facts.unwrap()) {
            mismatches.insert(id.clone(), reason);
            Unverified
        } else {
            Dependency
        };
        decisions.insert(id.clone(), result);
    }
    // Only reachable, acyclic dependencies can become candidates.
    loop {
        let mut changed = false;
        for o in offers {
            if decisions[&o.id] == Dependency
                && o.requires
                    .iter()
                    .all(|d| decisions.get(d) == Some(&Selected))
            {
                decisions.insert(o.id.clone(), Selected);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut conflicts = BTreeSet::new();
    for o in offers.iter().filter(|o| decisions[&o.id] == Selected) {
        for other in &o.conflicts {
            if decisions.get(other) == Some(&Selected) {
                conflicts.insert(o.id.clone());
                conflicts.insert(other.clone());
            }
        }
    }
    for id in conflicts {
        decisions.insert(id, Conflict);
    }
    loop {
        let mut changed = false;
        for o in offers {
            if decisions[&o.id] == Selected
                && o.requires
                    .iter()
                    .any(|d| decisions.get(d) != Some(&Selected))
            {
                decisions.insert(o.id.clone(), Dependency);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    (decisions, mismatches)
}

pub(crate) fn next_session_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{}-{time}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

impl SessionPlan {
    /// Detailed reasons for offers rejected as unverified during negotiation.
    pub fn profile_mismatches(&self) -> &BTreeMap<String, ProfileMismatch> {
        &self.mismatches
    }

    pub fn decisions(&self) -> &BTreeMap<String, Decision> {
        &self.decisions
    }

    /// Run optional preparation before creating any child. Retain the original
    /// entry on error and return the raw diagnostic alongside the plan.
    pub fn prepare<E>(
        mut self,
        prepare: impl FnOnce(&[&str]) -> Result<(), E>,
    ) -> (Self, Option<E>) {
        let enabled: Vec<_> = self
            .decisions
            .iter()
            .filter_map(|(id, d)| (*d == Decision::Selected).then_some(id.as_str()))
            .collect();
        if !enabled.is_empty()
            && let Err(e) = prepare(&enabled)
        {
            self.disable();
            return (self, Some(e));
        }
        (self, None)
    }

    fn disable(&mut self) {
        for d in self.decisions.values_mut() {
            if *d == Decision::Selected {
                *d = Decision::PreparationFailed;
            }
        }
    }

    /// No retry on launch error. The command inherits the caller's normal environment.
    pub fn spawn(mut self) -> Result<LaunchedSession, Error> {
        let _guard = crate::ea::prepare(&self.intent.executable)?;
        let mut cmd = self.intent.command();
        let mut session = None;
        let reason = if std::env::var_os(KEY).is_some() {
            Some(Decision::ExistingSetting)
        } else if self.stamp.is_some() && self.stamp != self.intent.image_stamp() {
            Some(Decision::Unverified)
        } else {
            None
        };
        if let Some(reason) = reason {
            for d in self.decisions.values_mut() {
                if *d == Decision::Selected {
                    *d = reason;
                }
            }
        }
        let enabled: Vec<_> = self
            .decisions
            .iter()
            .filter_map(|(id, d)| (*d == Decision::Selected).then_some(id))
            .collect();
        if !enabled.is_empty() {
            let id = next_session_id();
            let value = serde_json::json!({"session":id,"capabilities":enabled}).to_string();
            if value.len() > 16384 {
                self.disable();
            } else {
                cmd.env(KEY, value);
                session = Some(id);
            }
        }
        let child = cmd.spawn()?;
        Ok(LaunchedSession {
            child,
            session,
            plan: self,
        })
    }
}

pub struct LaunchedSession {
    pub(crate) child: Child,
    pub(crate) session: Option<String>,
    pub(crate) plan: SessionPlan,
}
impl LaunchedSession {
    pub fn child(&mut self) -> &mut Child {
        &mut self.child
    }
    pub fn id(&self) -> Option<&str> {
        self.session.as_deref()
    }
    pub fn decisions(&self) -> &BTreeMap<String, Decision> {
        self.plan.decisions()
    }
    /// Compare an adapter receipt with an independent live process observation.
    pub fn matches(&mut self, id: &str, reported: &GameProcess, observed: &GameProcess) -> bool {
        self.id() == Some(id)
            && reported == observed
            && observed.pid == self.child.id()
            && observed.started_unix_ms != 0
            && observed.executable == self.plan.intent.executable
            && matches!(self.child.try_wait(), Ok(None))
    }
}
