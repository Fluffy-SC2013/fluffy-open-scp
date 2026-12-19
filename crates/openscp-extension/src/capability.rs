//! Resolve one active scope using only host-approved capability implementations.
use crate::manifest::identity;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// How consumers share a capability provided by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CapabilityMode {
    /// Independent observers in stable owner order.
    Event,
    /// Chain operations in ascending order, then owner order.
    Transform,
    /// One owner only. Never silently pick a winner.
    Exclusive,
}

/// Data-only mod declaration. Versions are inclusive capability majors.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CapabilityRequest {
    /// Mod identity, checked by the caller against the enclosing manifest.
    pub owner: String,
    /// Namespaced capability name without a version suffix.
    pub id: String,
    /// Lowest supported major.
    pub min_major: u32,
    /// Highest supported major.
    pub max_major: u32,
    /// Failure invalidates the whole active plan.
    pub required: bool,
    /// Empty for global, otherwise exact active scope.
    #[serde(default)]
    pub scope: String,
    /// Required composition semantics.
    pub mode: CapabilityMode,
    /// Only transforms use this priority.
    #[serde(default)]
    pub order: i32,
}

/// Trusted host catalog entry. Never deserialize authorization from a mod.
#[derive(Clone, Debug)]
pub struct CapabilityProvider {
    /// Host implementation identity.
    pub provider: String,
    /// Capability supplied.
    pub id: String,
    /// One concrete interface major.
    pub major: u32,
    /// Composition supported by this implementation.
    pub mode: CapabilityMode,
    /// Host-local authorization for this scope.
    pub authorized: bool,
    /// Other capability IDs that must be independently requested.
    pub requires: BTreeSet<String>,
    /// Incompatible capability IDs, checked in both directions.
    pub conflicts: BTreeSet<String>,
}

/// Stable reason for rejection of a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapabilityFailure {
    /// Malformed name, version range or empty owner.
    Invalid,
    /// No matching capability name.
    Missing,
    /// No common version among compatible implementations.
    Version,
    /// Requested composition is unsupported.
    Mode,
    /// All compatible providers lack host approval.
    Unauthorized,
    /// Multiple authorized implementations or duplicate registrations.
    Ambiguous,
    /// Multiple exclusive consumers, duplicate ownership or conflicting capabilities.
    Conflict,
    /// Missing, rejected or cyclic prerequisite.
    Dependency,
}

/// A rejected declaration, including its owner and required flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityIssue {
    /// Original declaration.
    pub request: CapabilityRequest,
    /// Why it cannot be used.
    pub reason: CapabilityFailure,
}

/// Selection key for looking up the corresponding trusted launch offer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityBinding {
    /// Host implementation identity.
    pub provider: String,
    /// Resolved interface major.
    pub major: u32,
    /// How to dispatch to the ordered owners.
    pub mode: CapabilityMode,
    /// Consumers in dispatch order.
    pub owners: Vec<String>,
}

/// One atomic scope plan. Launch must still validate runtime evidence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapabilityPlan {
    /// One entry per capability. Empty when a required request failed.
    pub selected: BTreeMap<String, CapabilityBinding>,
    /// Skipped optional and rejected required declarations.
    pub issues: Vec<CapabilityIssue>,
}

impl CapabilityPlan {
    /// No required declaration was rejected.
    pub fn is_ready(&self) -> bool {
        !self.issues.iter().any(|i| i.request.required)
    }
    fn reject(&mut self, request: &CapabilityRequest, reason: CapabilityFailure) {
        self.issues.push(CapabilityIssue {
            request: request.clone(),
            reason,
        });
    }
}

fn select<'a>(
    requests: &[&CapabilityRequest],
    providers: &[&'a CapabilityProvider],
) -> Result<&'a CapabilityProvider, CapabilityFailure> {
    use CapabilityFailure::*;
    let required = requests.iter().any(|r| r.required);
    let mut candidates = providers.to_vec();
    if candidates.is_empty() {
        return Err(Missing);
    }
    let matches = |p: &CapabilityProvider, r: &CapabilityRequest| {
        (r.min_major..=r.max_major).contains(&p.major)
    };
    candidates.retain(|p| {
        if required {
            requests
                .iter()
                .filter(|r| r.required)
                .all(|r| matches(p, r))
        } else {
            requests.iter().any(|r| matches(p, r))
        }
    });
    if candidates.is_empty() {
        return Err(Version);
    }
    candidates.retain(|p| {
        if required {
            requests
                .iter()
                .filter(|r| r.required)
                .all(|r| p.mode == r.mode)
        } else {
            requests.iter().any(|r| matches(p, r) && p.mode == r.mode)
        }
    });
    if candidates.is_empty() {
        return Err(Mode);
    }
    candidates.retain(|p| p.authorized && !p.provider.trim().is_empty());
    // Multiple versions from one provider use the highest supported major.
    let Some(winner) = candidates.iter().copied().max_by_key(|p| p.major) else {
        return Err(Unauthorized);
    };
    if candidates.iter().any(|p| p.provider != winner.provider)
        || candidates
            .iter()
            .filter(|p| p.major == winner.major)
            .count()
            != 1
    {
        return Err(Ambiguous);
    }
    Ok(winner)
}

struct Group<'a> {
    provider: &'a CapabilityProvider,
    consumers: Vec<&'a CapabilityRequest>,
}

/// Resolve global and exact-scope requests before building launch offers.
/// No input order acts as a tie breaker. Conflicts involving two required
/// capabilities reject both. Optional consumers never displace required ones.
pub fn resolve_capabilities(
    scope: &str,
    requests: &[CapabilityRequest],
    providers: &[CapabilityProvider],
) -> CapabilityPlan {
    use CapabilityFailure::*;
    let mut plan = CapabilityPlan::default();
    let mut catalog = BTreeMap::<_, Vec<_>>::new();
    for p in providers {
        catalog.entry(p.id.as_str()).or_default().push(p);
    }
    let mut grouped = BTreeMap::<_, Vec<_>>::new();
    for r in requests
        .iter()
        .filter(|r| r.scope.is_empty() || r.scope == scope)
    {
        if !identity(&r.id)
            || r.owner.trim().is_empty()
            || r.min_major == 0
            || r.min_major > r.max_major
        {
            plan.reject(r, Invalid);
        } else {
            grouped.entry(r.id.as_str()).or_default().push(r);
        }
    }
    let mut groups = BTreeMap::new();
    for (id, requests) in grouped {
        let provider = match select(
            &requests,
            catalog.get(id).map(Vec::as_slice).unwrap_or_default(),
        ) {
            Ok(p) => p,
            Err(e) => {
                for r in requests {
                    plan.reject(r, e);
                }
                continue;
            }
        };
        let mut consumers = Vec::new();
        for r in requests {
            if r.mode != provider.mode {
                plan.reject(r, Mode);
            } else if !(r.min_major..=r.max_major).contains(&provider.major) {
                plan.reject(r, Version);
            } else {
                consumers.push(r);
            }
        }
        let exclusive = provider.mode == CapabilityMode::Exclusive;
        let mut counts = BTreeMap::new();
        for r in &consumers {
            let key = if exclusive { "" } else { &r.owner };
            let (all, required) = counts.entry(key).or_insert((0, 0));
            *all += 1;
            *required += usize::from(r.required);
        }
        consumers.retain(|r| {
            let (all, required) = counts[if exclusive { "" } else { &r.owner }];
            if all == 1 || (required == 1 && r.required) {
                return true;
            }
            plan.reject(r, Conflict);
            false
        });
        if !consumers.is_empty() {
            groups.insert(
                id,
                Group {
                    provider,
                    consumers,
                },
            );
        }
    }
    let mut required = BTreeSet::new();
    let mut pending: Vec<_> = groups
        .iter()
        .filter(|(_, g)| g.consumers.iter().any(|r| r.required))
        .map(|(&id, _)| id)
        .collect();
    while let Some(id) = pending.pop() {
        if required.insert(id)
            && let Some(g) = groups.get(id)
        {
            pending.extend(g.provider.requires.iter().map(String::as_str));
        }
    }
    let mut conflicts = BTreeSet::new();
    for (&id, g) in &groups {
        for other in g
            .provider
            .conflicts
            .iter()
            .map(String::as_str)
            .filter(|k| groups.contains_key(k))
        {
            if !required.contains(id) || required.contains(other) {
                conflicts.insert(id);
            }
            if !required.contains(other) || required.contains(id) {
                conflicts.insert(other);
            }
        }
    }
    for id in conflicts {
        if let Some(g) = groups.remove(id) {
            for r in g.consumers {
                plan.reject(r, Conflict);
            }
        }
    }
    // Only groups reachable from dependency-free roots can be selected.
    loop {
        let before = groups.len();
        groups.retain(|id, g| {
            if !g
                .provider
                .requires
                .iter()
                .all(|d| plan.selected.contains_key(d))
            {
                return true;
            }
            g.consumers.sort_by_key(|r| {
                (
                    if r.mode == CapabilityMode::Transform {
                        r.order
                    } else {
                        0
                    },
                    &r.owner,
                )
            });
            plan.selected.insert(
                (*id).to_owned(),
                CapabilityBinding {
                    provider: g.provider.provider.clone(),
                    major: g.provider.major,
                    mode: g.provider.mode,
                    owners: g.consumers.iter().map(|r| r.owner.clone()).collect(),
                },
            );
            false
        });
        if before == groups.len() {
            break;
        }
    }
    for g in groups.values() {
        for r in &g.consumers {
            plan.reject(r, Dependency);
        }
    }
    if !plan.is_ready() {
        plan.selected.clear();
    }
    plan.issues
        .sort_by(|a, b| (&a.request.id, &a.request.owner).cmp(&(&b.request.id, &b.request.owner)));
    plan
}
