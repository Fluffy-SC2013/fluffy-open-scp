//! Host-owned receipts for the final effective load order, after resource composition.
//! Capture only from a known-good baseline. Never bootstrap a missing receipt from a
//! proposed installation. Keep the receipt outside the save and protect its integrity.
use super::{City, Context, ScanLimits};
use scmod::Sha256Digest;
use std::collections::{BTreeMap, BTreeSet};

/// A change in delivery mechanism also requires new compatibility evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingSource {
    Package,
    Memory,
}

/// One effective resource, with the SHA-256 of the decoded payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceBinding {
    /// Type, group and instance in DBPF order.
    pub tgi: (u32, u32, u32),
    pub digest: Sha256Digest,
    pub source: BindingSource,
}

/// Complete, resolved bindings supplied by the trusted host, including Unit rows.
/// The two maps contain stable identifiers and exact resolved versions, not ranges.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContentPlan {
    pub resources: Vec<ResourceBinding>,
    pub recipes: BTreeMap<String, String>,
    pub providers: BTreeMap<String, String>,
}

/// The local host can persist the exact record or its digest. Do not distribute
/// the record with the mod because it contains installation-specific paths.
#[derive(Debug)]
pub struct ContentLock {
    record: Vec<u8>,
}

impl ContentLock {
    pub fn record(&self) -> &[u8] {
        &self.record
    }

    pub fn digest(&self) -> Sha256Digest {
        Sha256Digest::of(&self.record)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BindingError {
    #[error(transparent)]
    Context(#[from] super::Error),
    #[error("missing trusted content lock for existing save")]
    UnknownSave,
    #[error("duplicate effective resource {0:?}")]
    DuplicateResource((u32, u32, u32)),
    #[error("missing binding identity or version")]
    Incomplete,
    #[error("proposed bindings differ from the recorded save")]
    Changed,
    #[error("live bindings are frozen for this session")]
    LiveChange,
}

/// A live check additionally requires the observed active session's digest.
#[derive(Clone, Copy, Debug)]
pub enum Activation<'a> {
    BeforeLaunch,
    Running(&'a Sha256Digest),
}

impl Context {
    /// Record a verified baseline. Does not write files or launch the game.
    pub fn capture_content_lock(
        &self,
        city: &City,
        limits: ScanLimits,
        plan: &ContentPlan,
    ) -> Result<ContentLock, BindingError> {
        self.launch_city(city, limits)?;
        self.content_lock(city, plan)
    }

    fn content_lock(&self, city: &City, plan: &ContentPlan) -> Result<ContentLock, BindingError> {
        let mut seen = BTreeSet::new();
        let mut rows = Vec::with_capacity(plan.resources.len());
        for row in &plan.resources {
            if !seen.insert(row.tgi) {
                return Err(BindingError::DuplicateResource(row.tgi));
            }
            let source = match row.source {
                BindingSource::Package => "package",
                BindingSource::Memory => "memory",
            };
            rows.push((row.tgi, row.digest.as_str(), source));
        }
        if plan
            .recipes
            .iter()
            .chain(&plan.providers)
            .any(|(id, version)| id.trim().is_empty() || version.trim().is_empty())
        {
            return Err(BindingError::Incomplete);
        }
        let instance = &self.instance;
        // A fixed tuple avoids dependence on JSON object insertion order. Never
        // serialize paths lossily: two different installations could collide.
        let record = serde_json::to_vec(&(
            "openscp.content-lock/v1",
            (
                &instance.executable,
                &instance.game_data,
                &instance.games_root,
                instance.options.user_id,
            ),
            self.group().as_str(),
            (&city.region, city.region_id, city.region_box_id),
            (city.summary.slot_uid, city.summary.box_id),
            rows,
            &plan.recipes,
            &plan.providers,
        ))
        .map_err(|_| BindingError::Incomplete)?;
        Ok(ContentLock { record })
    }

    /// Revalidate immediately before activation while the host holds the installation
    /// stable. Live changes to *any* binding are denied, including Unit changes.
    /// An unchanged live plan is a no-op and never authorizes a remount or relaunch.
    pub fn preflight_content(
        &self,
        city: &City,
        limits: ScanLimits,
        plan: &ContentPlan,
        saved: Option<&Sha256Digest>,
        phase: Activation<'_>,
    ) -> Result<Option<sc_launch::LaunchPlan>, BindingError> {
        let saved = saved.ok_or(BindingError::UnknownSave)?;
        let launch = self.launch_city(city, limits)?;
        let digest = self.content_lock(city, plan)?.digest();
        if let Activation::Running(active) = phase
            && active != &digest
        {
            return Err(BindingError::LiveChange);
        }
        if saved != &digest {
            return Err(BindingError::Changed);
        }
        Ok(match phase {
            Activation::BeforeLaunch => Some(launch),
            Activation::Running(_) => None,
        })
    }
}
