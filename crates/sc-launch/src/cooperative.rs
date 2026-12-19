//! A cooperative process owns the original implementation and a private cache.
//! No process injection, file modification or global callback registry.
use crate::{
    AdapterReceipt, CapabilityOffer, Decision, LaunchedSession, RuntimeAdapter, RuntimeEvidence,
    RuntimeFacts, adapter::Request, process::GameProcess, session::resolve_offers,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    panic::{AssertUnwindSafe, catch_unwind},
    time::Instant,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuntimeFault {
    Candidate,
    Panic,
    Dependency,
}

/// Sent on the existing trusted host channel. Hits count results actually
/// returned to the caller. A cold call runs the original without an invalidation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeReport {
    pub receipt: AdapterReceipt,
    pub evidence: RuntimeEvidence,
    pub originals: BTreeMap<String, u64>,
    pub faults: BTreeMap<String, RuntimeFault>,
    pub disconnected: bool,
}

/// One session, one last result per capability. K must include all mutable
/// inputs (ordered content digest, settings, region/city revision and arguments).
/// Only use with pure operations whose results may be reused.
pub struct CooperativeRuntime<K, V> {
    adapter: RuntimeAdapter,
    evidence: RuntimeEvidence,
    decisions: BTreeMap<String, Decision>,
    requires: BTreeMap<String, BTreeSet<String>>,
    originals: BTreeMap<String, u64>,
    faults: BTreeMap<String, RuntimeFault>,
    cache: BTreeMap<String, (K, V)>,
    deadline: Instant,
    disconnected: bool,
}

impl<K: Eq, V: Clone> CooperativeRuntime<K, V> {
    /// Bind once, at initialization. Facts and offers come from independent
    /// local verification. The launcher request supplies no code or authority.
    pub fn bind(
        raw: &str,
        facts: &RuntimeFacts,
        offers: &[CapabilityOffer],
        deadline: Instant,
    ) -> Option<Self> {
        if Instant::now() >= deadline {
            return None;
        }
        let request = Request::parse(raw)?;
        let local: Vec<_> = offers
            .iter()
            .filter(|o| request.capabilities.contains(&o.id))
            .cloned()
            .collect();
        let (mut decisions, _) = resolve_offers(Some(facts), &local, None);
        for id in &request.capabilities {
            decisions
                .entry(id.clone())
                .or_insert(Decision::Unauthorized);
        }
        let allowed: BTreeSet<_> = decisions
            .iter()
            .filter(|(_, d)| **d == Decision::Selected)
            .map(|(id, _)| id.clone())
            .collect();
        let adapter = RuntimeAdapter::accept(request, &allowed);
        Some(Self {
            adapter,
            evidence: facts.evidence.clone(),
            decisions,
            requires: local
                .into_iter()
                .filter(|o| allowed.contains(&o.id))
                .map(|o| (o.id, o.requires))
                .collect(),
            originals: allowed.into_iter().map(|id| (id, 0)).collect(),
            faults: BTreeMap::new(),
            cache: BTreeMap::new(),
            deadline,
            disconnected: false,
        })
    }

    pub fn decisions(&self) -> &BTreeMap<String, Decision> {
        &self.decisions
    }

    /// Release derived data at a safe boundary. Disconnection is permanent.
    pub fn disconnect(&mut self) {
        self.disconnected = true;
        self.adapter.disconnect();
        self.cache.clear();
    }

    pub fn active(&mut self, id: &str) -> bool {
        if Instant::now() >= self.deadline {
            self.disconnect()
        }
        !self.disconnected && self.originals.contains_key(id) && !self.faults.contains_key(id)
    }

    fn disable(&mut self, id: &str, reason: RuntimeFault) {
        self.faults.insert(id.into(), reason);
        loop {
            let before = self.faults.len();
            for (other, deps) in &self.requires {
                if deps.iter().any(|dep| self.faults.contains_key(dep)) {
                    self.faults
                        .entry(other.clone())
                        .or_insert(RuntimeFault::Dependency);
                }
            }
            if before == self.faults.len() {
                break;
            }
        }
        self.cache.retain(|key, _| !self.faults.contains_key(key));
    }

    /// On a matching key the host validates the cached result. Ok(false)
    /// refreshes it, Err or unwinding disables the provider and dependents.
    /// Original errors/panics are never intercepted or retried.
    pub fn call<E>(
        &mut self,
        id: &str,
        key: K,
        validate: impl FnOnce(&V) -> Result<bool, E>,
        original: impl FnOnce() -> V,
    ) -> V {
        let active = self.active(id);
        if active && let Some((prior, value)) = self.cache.get(id) {
            let mut fault = None;
            let hit = self.adapter.evaluate(
                id,
                || {
                    if prior != &key {
                        return Ok(None);
                    }
                    match catch_unwind(AssertUnwindSafe(|| validate(value))) {
                        Ok(Ok(true)) => return Ok(Some(Some(value.clone()))),
                        Ok(Ok(false)) => return Ok(None),
                        Ok(Err(_)) => fault = Some(RuntimeFault::Candidate),
                        Err(_) => fault = Some(RuntimeFault::Panic),
                    }
                    Err(())
                },
                || None,
            );
            if let Some(result) = hit {
                return result;
            }
            if let Some(reason) = fault {
                self.disable(id, reason)
            }
            self.cache.remove(id);
        }
        if let Some(n) = self.originals.get_mut(id) {
            *n = n.saturating_add(1);
        }
        let result = original();
        if active && self.active(id) {
            self.cache.insert(id.into(), (key, result.clone()));
        }
        result
    }

    pub fn report(&mut self, process: GameProcess) -> RuntimeReport {
        if Instant::now() >= self.deadline {
            self.disconnect()
        }
        RuntimeReport {
            receipt: self.adapter.receipt(process),
            evidence: self.evidence.clone(),
            originals: self.originals.clone(),
            faults: self.faults.clone(),
            disconnected: self.disconnected,
        }
    }
}

impl LaunchedSession {
    /// Check the live session and independently negotiated runtime identity
    /// before attributing any counters. Missing entries are not confirmed hits.
    pub fn verified_runtime<'a>(
        &mut self,
        report: &'a RuntimeReport,
        observed: &GameProcess,
    ) -> Option<&'a RuntimeReport> {
        let usage = self.verified_usage(&report.receipt, observed)?;
        if self.plan.evidence.as_ref() != Some(&report.evidence)
            || !report.originals.keys().eq(usage.keys())
            || report.faults.keys().any(|id| !usage.contains_key(id))
            || usage.iter().any(|(id, u)| {
                u.failures > 1
                    || (u.failures == 1)
                        != matches!(
                            report.faults.get(id),
                            Some(RuntimeFault::Candidate | RuntimeFault::Panic)
                        )
            })
        {
            return None;
        }
        Some(report)
    }
}
