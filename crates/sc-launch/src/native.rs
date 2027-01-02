//! Strict, per-child native profiles. Only a verified V2 adapter may receive
//! these plans, including the explicit empty plan. V1 sessions are unchanged.
use crate::{
    Architecture, CapabilityOffer, Decision, Error, LaunchIntent, LaunchedSession, Route,
    RuntimeEvidence, RuntimeFacts, SESSION_KEY, SessionPlan,
};
use openscp_extension::{
    CapabilityMode, CapabilityProvider, CapabilityRequest, NativeProfile, resolve_capabilities,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const NATIVE_SESSION_KEY: &str = "OPENSCP_NATIVE_SESSION_V2";
pub const NATIVE_INTERFACE: &str = "openscp.native.session";
pub const NATIVE_BUILD: &str = "ea-69ebfe4d-c6e000";
pub const NATIVE_ADAPTER: &str = "openscp.native.ea.1";
pub const CLOUDS: &str = "weather.clouds";
pub const WATER: &str = "render.water";
pub const FACADE: &str = "render.facade";
const DEFAULT_TIER: u8 = 2;
pub const GLASS: &str = "render.glass";
const DEFAULT_SWELL: u8 = 100;
const MAX_SWELL: u8 = 150;
pub const PATHFINDING: &str = "traffic.pathfinding";
pub const SUN_MOTION: &str = "render.sun-motion";

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeCapability {
    pub id: &'static str,
    pub major: u32,
    pub impact: &'static str,
    #[serde(serialize_with = "labels")]
    pub label: [(&'static str, &'static str); 2],
    pub apply: &'static str,
    pub requires: &'static [&'static str],
    pub conflicts: &'static [&'static str],
}

fn labels<S: serde::Serializer>(
    labels: &[(&str, &str); 2],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_map(labels.iter().copied())
}

const CATALOG: [NativeCapability; 6] = [
    NativeCapability {
        id: SUN_MOTION,
        major: 1,
        impact: "visual",
        label: [
            ("zh-CN", "连续日照与投影"),
            ("en-US", "Continuous sunlight and shadows"),
        ],
        apply: "nextLaunch",
        requires: &[],
        conflicts: &[],
    },
    NativeCapability {
        id: WATER,
        major: 1,
        impact: "visual",
        label: [
            ("zh-CN", "水面波浪与反射"),
            ("en-US", "Water waves and reflections"),
        ],
        apply: "nextLaunch",
        requires: &[],
        conflicts: &[],
    },
    NativeCapability {
        id: GLASS,
        major: 1,
        impact: "visual",
        label: [("zh-CN", "玻璃反射"), ("en-US", "Glass reflections")],
        apply: "nextLaunch",
        requires: &[],
        conflicts: &[],
    },
    NativeCapability {
        id: FACADE,
        major: 1,
        impact: "visual",
        label: [
            ("zh-CN", "建筑立面画质"),
            ("en-US", "Building facade quality"),
        ],
        apply: "nextLaunch",
        requires: &[],
        conflicts: &[],
    },
    NativeCapability {
        id: CLOUDS,
        major: 1,
        impact: "visual",
        label: [("zh-CN", "连片云层"), ("en-US", "Layered clouds")],
        apply: "nextLaunch",
        requires: &[],
        conflicts: &[],
    },
    NativeCapability {
        id: PATHFINDING,
        major: 1,
        impact: "simulation",
        label: [("zh-CN", "寻路加速"), ("en-US", "Pathfinding acceleration")],
        apply: "nextLaunch",
        requires: &[],
        conflicts: &[],
    },
];

#[derive(Debug, Serialize)]
pub struct NativeIssue {
    pub source: String,
    pub id: String,
    pub code: &'static str,
    pub required: bool,
}

#[derive(Debug, Serialize)]
pub struct NativePreview<'a> {
    format: &'static str,
    ready: bool,
    selected: BTreeMap<String, serde_json::Value>,
    issues: Vec<NativeIssue>,
    apply: &'static str,
    #[serde(skip)]
    planner: &'a NativePlanner,
    #[serde(skip)]
    swell: Option<u8>,
    #[serde(skip)]
    tier: Option<u8>,
    #[serde(skip)]
    required: BTreeSet<String>,
}
impl NativePreview<'_> {
    pub fn ready(&self) -> bool {
        self.ready
    }
    pub fn selected(&self) -> impl Iterator<Item = &str> {
        self.selected.keys().map(String::as_str)
    }
    pub fn issues(&self) -> &[NativeIssue] {
        &self.issues
    }
}

#[derive(Debug, thiserror::Error)]
pub enum NativeLaunchError {
    #[error("native.blocked")]
    Blocked,
    #[error("native.unverified_target")]
    UnverifiedTarget,
    #[error("native.not_isolated")]
    NotIsolated,
    #[error("native.existing_session")]
    ExistingSession,
    #[error("native.plan_changed")]
    PlanChanged,
    #[error("native.player_denied")]
    Denied,
    #[error("native.preparation_failed")]
    Preparation,
    #[error(transparent)]
    Launch(#[from] Error),
}

/// Construct from an independently verified adapter profile, never facts
/// supplied by the request. Grants are scoped to this planner and installation.
#[derive(Debug)]
pub struct NativePlanner {
    verified: RuntimeFacts,
    grants: BTreeMap<String, BTreeSet<String>>,
    denied: BTreeSet<String>,
}
impl NativePlanner {
    pub fn new(verified: RuntimeFacts) -> Result<Self, NativeLaunchError> {
        let e = &verified.evidence;
        if e.build.as_deref() != Some(NATIVE_BUILD)
            || e.execution_os.as_deref() != Some("windows")
            || e.process_arch != Some(Architecture::X86)
            || e.interfaces.get(NATIVE_INTERFACE) != Some(&2)
            || e.libraries.get(NATIVE_INTERFACE).map(String::as_str) != Some(NATIVE_ADAPTER)
            || verified.stamp.is_none()
        {
            return Err(NativeLaunchError::UnverifiedTarget);
        }
        Ok(Self {
            verified,
            grants: BTreeMap::new(),
            denied: BTreeSet::new(),
        })
    }
    pub fn grant(&mut self, source: &str, id: &str) {
        self.grants
            .entry(source.into())
            .or_default()
            .insert(id.into());
    }
    pub fn deny(&mut self, id: &str) {
        self.denied.insert(id.into());
    }

    pub fn catalog(&self) -> impl Iterator<Item = &'static NativeCapability> + '_ {
        CATALOG.iter().filter(|item| {
            self.verified
                .evidence
                .libraries
                .get(&format!("openscp.adapter:{}", item.id))
                .map(String::as_str)
                == Some(NATIVE_ADAPTER)
        })
    }

    /// Bilingual, data-only catalog for settings and non-Rust clients.
    pub fn catalog_json(&self) -> serde_json::Value {
        let entries = self
            .catalog()
            .map(|item| {
                let mut entry = serde_json::json!(item);
                entry["optionsSchema"] =
                    serde_json::json!({"type":"object","additionalProperties":false});
                if item.id == WATER {
                    entry["optionsSchema"]["properties"] = serde_json::json!({
                        "swellPercent": {
                            "type":"integer","minimum":0,"maximum":MAX_SWELL,"default":DEFAULT_SWELL,
                            "title":"Swell amplitude (%)",
                            "x-label":{"zh-CN":"宽波振幅（%）","en-US":"Swell amplitude (%)"}
                        }
                    });
                } else if item.id == FACADE {
                    entry["optionsSchema"]["properties"] = serde_json::json!({
                        "tier": {
                            "type":"integer","minimum":1,"maximum":3,"default":DEFAULT_TIER,
                            "title":"Facade quality",
                            "x-label":{"zh-CN":"画质档位（1 轻量、2 均衡、3 最高）","en-US":"Quality (1 Light, 2 Balanced, 3 Ultra)"}
                        }
                    });
                }
                entry
            })
            .collect::<Vec<_>>();
        serde_json::json!({"format":"openscp.native.catalog/1","entries":entries})
    }

    /// The host supplies authenticated source IDs. Identical authorized
    /// preferences collapse into one exclusive host binding.
    pub fn preview(&self, sources: &[(&str, &NativeProfile)]) -> NativePreview<'_> {
        let mut issues = vec![];
        let mut water = Vec::new();
        let mut facade = Vec::new();
        let mut requests = BTreeMap::<String, CapabilityRequest>::new();
        for &(source, profile) in sources {
            for (id, r) in profile.capabilities() {
                let reason = if !CATALOG.iter().any(|c| c.id == id) {
                    Some("unknown_capability")
                } else if self.denied.contains(id) {
                    Some("player_denied")
                } else if source.trim().is_empty()
                    || !self.grants.get(source).is_some_and(|set| set.contains(id))
                {
                    Some("unauthorized")
                } else if !self.catalog().any(|c| c.id == id) {
                    Some("unverified_target")
                } else if r.major != 1 {
                    Some("unsupported_major")
                } else if id == WATER || id == FACADE {
                    let (option, range) = if id == WATER {
                        ("swellPercent", 0..=u64::from(MAX_SWELL))
                    } else {
                        ("tier", 1..=3)
                    };
                    match r.options.get(option) {
                        None if r.options.is_empty() => None,
                        Some(v)
                            if r.options.len() == 1
                                && v.as_u64().is_some_and(|p| range.contains(&p)) =>
                        {
                            None
                        }
                        _ => Some("invalid_option"),
                    }
                } else if !r.options.is_empty() {
                    Some("invalid_option")
                } else {
                    None
                };
                if let Some(code) = reason {
                    issues.push(NativeIssue {
                        source: source.into(),
                        id: id.clone(),
                        code,
                        required: r.required,
                    });
                    continue;
                }
                if id == WATER {
                    let gain = r
                        .options
                        .get("swellPercent")
                        .and_then(serde_json::Value::as_u64)
                        .map_or(DEFAULT_SWELL, |p| p as u8);
                    water.push((source, r.required, gain));
                } else if id == FACADE {
                    let tier = r
                        .options
                        .get("tier")
                        .and_then(serde_json::Value::as_u64)
                        .map_or(DEFAULT_TIER, |v| v as u8);
                    facade.push((source, r.required, tier));
                }
                requests
                    .entry(id.clone())
                    .and_modify(|req| req.required |= r.required)
                    .or_insert_with(|| CapabilityRequest {
                        owner: "openscp.host".into(),
                        id: id.clone(),
                        min_major: r.major,
                        max_major: r.major,
                        required: r.required,
                        mode: CapabilityMode::Exclusive,
                        scope: String::new(),
                        order: 0,
                    });
            }
        }
        // Authenticated player choices outrank suggestions. Among peers a
        // required request wins; equal-priority disagreements have no winner.
        let rank = |source: &str, required: bool| (source == "player", required);
        let mut resolve_option = |id: &str, choices: Vec<(&str, bool, u8)>| {
            let best = choices
                .iter()
                .map(|&(source, req, _)| rank(source, req))
                .max();
            let values: BTreeSet<_> = choices
                .iter()
                .filter(|&&(source, req, _)| Some(rank(source, req)) == best)
                .map(|&(_, _, choice)| choice)
                .collect();
            let value = if values.len() == 1 {
                values.first().copied()
            } else {
                None
            };
            if value.is_none() {
                requests.remove(id);
            }
            for (source, required, choice) in choices {
                if Some(choice) != value {
                    issues.push(NativeIssue {
                        source: source.into(),
                        id: id.into(),
                        code: "conflict",
                        required,
                    });
                }
            }
            value
        };
        let swell = resolve_option(WATER, water);
        let tier = resolve_option(FACADE, facade);
        let providers = self
            .catalog()
            .map(|c| CapabilityProvider {
                id: c.id.into(),
                major: c.major,
                mode: CapabilityMode::Exclusive,
                authorized: true,
                provider: NATIVE_ADAPTER.into(),
                requires: c.requires.iter().map(|s| s.to_string()).collect(),
                conflicts: c.conflicts.iter().map(|s| s.to_string()).collect(),
            })
            .collect::<Vec<_>>();
        let required = requests
            .values()
            .filter(|r| r.required)
            .map(|r| r.id.clone())
            .collect();
        let resolved =
            resolve_capabilities("", &requests.into_values().collect::<Vec<_>>(), &providers);
        for issue in resolved.issues {
            issues.push(NativeIssue {
                source: issue.request.owner,
                id: issue.request.id,
                code: match issue.reason {
                    openscp_extension::CapabilityFailure::Dependency => "dependency_missing",
                    _ => "conflict",
                },
                required: issue.request.required,
            });
        }
        issues.sort_by(|a, b| (&a.id, &a.source, a.code).cmp(&(&b.id, &b.source, b.code)));
        let ready = !issues.iter().any(|i| i.required);
        let selected = if ready {
            resolved
                .selected
                .into_iter()
                .map(|(id, b)| {
                    let opts = if id == WATER {
                        serde_json::json!({"swellPercent":swell})
                    } else if id == FACADE {
                        serde_json::json!({"tier":tier})
                    } else {
                        serde_json::json!({})
                    };
                    (id, serde_json::json!({"major":b.major,"options":opts}))
                })
                .collect()
        } else {
            BTreeMap::new()
        };
        NativePreview {
            format: "openscp.native.preview/1",
            ready,
            selected,
            issues,
            required,
            apply: "nextLaunch",
            planner: self,
            swell,
            tier,
        }
    }

    pub fn prepare<'a>(
        &'a self,
        intent: LaunchIntent,
        route: Route,
        observed: RuntimeEvidence,
        preview: &NativePreview<'_>,
    ) -> Result<PreparedLaunch<'a>, NativeLaunchError> {
        if !std::ptr::eq(self, preview.planner) || !preview.ready {
            return Err(NativeLaunchError::Blocked);
        }
        if route != Route::IsolatedChild {
            return Err(NativeLaunchError::NotIsolated);
        }
        if intent.inspect(observed.clone()) != self.verified {
            return Err(NativeLaunchError::PlanChanged);
        }
        let offers = preview
            .selected()
            .map(|id| CapabilityOffer {
                id: id.into(),
                authorized: true,
                verified_for: Some(self.verified.clone()),
                interfaces: [(NATIVE_INTERFACE.into(), 2..=2)].into(),
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let plan = intent.negotiate(route, observed, &offers);
        if plan
            .decisions()
            .values()
            .any(|d| *d == Decision::ExistingSetting)
        {
            return Err(NativeLaunchError::ExistingSession);
        }
        if plan.decisions().values().any(|d| *d != Decision::Selected) {
            return Err(NativeLaunchError::PlanChanged);
        }
        let result = PreparedLaunch {
            _authority: self,
            plan,
            required: preview.required.clone(),
            swell: preview.swell,
            tier: preview.tier,
        };
        result.check()?;
        Ok(result)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    session: String,
    build: String,
    adapter: String,
    selected: BTreeMap<String, u32>,
    required: BTreeSet<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "swellPercent"
    )]
    swell: Option<u8>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "facadeTier"
    )]
    tier: Option<u8>,
}

/// The V2 adapter accepts only the canonical wire representation produced by
/// this SDK. Reject duplicate fields, unexpected versions and stale V1 input.
#[derive(Debug, PartialEq, Eq)]
pub struct NativeSelection {
    pub pathfinding: bool,
    pub sun_motion: bool,
    pub require_pathfinding: bool,
    pub require_sun: bool,
    /// None means stock water. Zero retains the other water enhancements.
    pub swell_percent: Option<u8>,
    pub facade_tier: Option<u8>,
    pub require_facade: bool,
    pub glass: bool,
    pub clouds: bool,
    pub require_clouds: bool,
    pub require_water: bool,
    pub require_glass: bool,
}
impl NativeSelection {
    pub fn decode(raw: &str) -> Option<Self> {
        if raw.len() > 16384 {
            return None;
        }
        let w: Wire = serde_json::from_str(raw).ok()?;
        if w.build != NATIVE_BUILD
            || w.adapter != NATIVE_ADAPTER
            || w.session.is_empty()
            || w.selected.contains_key(FACADE) != w.tier.is_some()
            || w.tier.is_some_and(|v| !(1..=3).contains(&v))
            || w.selected.contains_key(WATER) != w.swell.is_some()
            || w.swell.is_some_and(|p| p > MAX_SWELL)
            || w.selected
                .iter()
                .any(|(id, v)| !CATALOG.iter().any(|c| c.id == id && c.major == *v))
            || w.required.iter().any(|id| !w.selected.contains_key(id))
            || serde_json::to_string(&w).ok()? != raw
        {
            return None;
        }
        Some(Self {
            pathfinding: w.selected.contains_key(PATHFINDING),
            sun_motion: w.selected.contains_key(SUN_MOTION),
            require_pathfinding: w.required.contains(PATHFINDING),
            require_sun: w.required.contains(SUN_MOTION),
            swell_percent: w.swell,
            facade_tier: w.tier,
            require_facade: w.required.contains(FACADE),
            glass: w.selected.contains_key(GLASS),
            clouds: w.selected.contains_key(CLOUDS),
            require_clouds: w.required.contains(CLOUDS),
            require_water: w.required.contains(WATER),
            require_glass: w.required.contains(GLASS),
        })
    }
}

/// Immutable, single-use plan. In particular an empty selection still sends
/// an explicit envelope so an EA legacy default cannot leak into this launch.
pub struct PreparedLaunch<'a> {
    // Keep grants and vetoes immutable until the single-use plan is consumed.
    _authority: &'a NativePlanner,
    plan: SessionPlan,
    swell: Option<u8>,
    tier: Option<u8>,
    required: BTreeSet<String>,
}
impl PreparedLaunch<'_> {
    fn check(&self) -> Result<(), NativeLaunchError> {
        let intent = &self.plan.intent;
        for name in [SESSION_KEY, NATIVE_SESSION_KEY] {
            if std::env::var_os(name).is_some()
                || intent
                    .environment
                    .keys()
                    .any(|k| k.eq_ignore_ascii_case(name))
            {
                return Err(NativeLaunchError::ExistingSession);
            }
        }
        if self.plan.stamp != intent.image_stamp() {
            return Err(NativeLaunchError::PlanChanged);
        }
        if self.plan.decisions.contains_key(PATHFINDING) {
            let bypass = |v: &std::ffi::OsStr| {
                !matches!(
                    v.to_string_lossy().to_ascii_lowercase().as_str(),
                    "0" | "off" | "no" | "false" | ""
                )
            };
            const KEY: &str = "OPENSCP_TRAFFIC_BYPASS";
            if std::env::var_os(KEY).as_deref().is_some_and(bypass)
                || intent
                    .environment
                    .iter()
                    .any(|(k, v)| k.eq_ignore_ascii_case(KEY) && bypass(v))
            {
                return Err(NativeLaunchError::Denied);
            }
        }
        Ok(())
    }
    pub fn spawn(self) -> Result<LaunchedSession, NativeLaunchError> {
        self.check()?;
        let _guard = crate::ea::prepare(&self.plan.intent.executable).map_err(Error::Io)?;
        let id = crate::session::next_session_id();
        let msg = Wire {
            session: id.clone(),
            build: NATIVE_BUILD.into(),
            adapter: NATIVE_ADAPTER.into(),
            selected: self.plan.decisions.keys().map(|k| (k.clone(), 1)).collect(),
            required: self.required.clone(),
            swell: self.swell,
            tier: self.tier,
        };
        let value = serde_json::to_string(&msg).map_err(|_| NativeLaunchError::Preparation)?;
        if NativeSelection::decode(&value).is_none() {
            return Err(NativeLaunchError::Preparation);
        }
        self.check()?;
        let mut cmd = self.plan.intent.command();
        for key in [
            "OPENSCP_TRAFFIC_OPTIMIZATIONS",
            "OPENSCP_LANE_BALANCE",
            "OPENSCP_X86_PRELOAD",
        ] {
            cmd.env_remove(key);
        }
        let child = cmd
            .env(NATIVE_SESSION_KEY, value)
            .spawn()
            .map_err(Error::Io)?;
        Ok(LaunchedSession {
            child,
            session: Some(id),
            plan: self.plan,
        })
    }
}

/// Evidence from an existing adapter receipt, never inferred from configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NativeStatus {
    Unknown,
    Accepted,
    Observed,
    Fallback,
}

impl LaunchedSession {
    /// Only independently verified usage can confirm that an adapter ran.
    /// A missing, stale or foreign receipt leaves selected items unknown.
    pub fn native_report(
        &mut self,
        evidence: Option<(&crate::AdapterReceipt, &crate::process::GameProcess)>,
    ) -> BTreeMap<String, NativeStatus> {
        let usage = evidence.and_then(|(receipt, observed)| self.verified_usage(receipt, observed));
        self.decisions()
            .iter()
            .filter(|(id, d)| {
                **d == Decision::Selected && CATALOG.iter().any(|c| c.id == id.as_str())
            })
            .map(|(id, _)| {
                let state = match usage.and_then(|entries| entries.get(id)) {
                    None => NativeStatus::Unknown,
                    Some(v) if v.failures > 0 || v.invalidations > 0 => NativeStatus::Fallback,
                    Some(v) if v.hits > 0 => NativeStatus::Observed,
                    Some(_) => NativeStatus::Accepted,
                };
                (id.clone(), state)
            })
            .collect()
    }
}
