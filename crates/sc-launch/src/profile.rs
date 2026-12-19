//! Host-verified target profiles. Offline comparison cannot enable a launch.
use crate::{CapabilityOffer, RuntimeEvidence, RuntimeFacts};

/// Reserved library keys scope each provider revision to a single capability.
const ADAPTER: &str = "openscp.adapter:";

impl RuntimeEvidence {
    /// Record an independently verified provider revision for this capability.
    /// Omit unknown revisions. Never take this value from a mod manifest.
    pub fn set_adapter_revision(&mut self, capability: &str, revision: &str) {
        self.libraries
            .insert(format!("{ADAPTER}{capability}"), revision.into());
    }
}

/// First reason a trusted capability profile did not match the observed process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProfileMismatch {
    NoProfile,
    Installation,
    EntryStamp,
    EntryArchitecture,
    Host,
    ExecutionOs,
    ProcessArchitecture,
    UnknownBuild,
    GameBuild,
    AdapterRevision,
    Graphics,
    Libraries,
    Interfaces,
}

fn known(value: Option<&str>) -> bool {
    value.is_some_and(|v| !v.trim().is_empty() && !v.trim().eq_ignore_ascii_case("unknown"))
}

impl CapabilityOffer {
    /// Compare against host evidence without spawning or authorizing a session.
    /// A match says nothing about route isolation, dependencies or actual usage.
    pub fn check_profile(&self, observed: &RuntimeFacts) -> Result<(), ProfileMismatch> {
        use ProfileMismatch::*;
        let expected = self.verified_for.as_ref().ok_or(NoProfile)?;
        let a = &expected.evidence;
        let b = &observed.evidence;
        if expected.entry != observed.entry || expected.directory != observed.directory {
            return Err(Installation);
        }
        if expected.stamp != observed.stamp || observed.stamp.is_none() {
            return Err(EntryStamp);
        }
        if expected.image_arch != observed.image_arch {
            return Err(EntryArchitecture);
        }
        if expected.host_os != observed.host_os || expected.host_arch != observed.host_arch {
            return Err(Host);
        }
        if !known(b.build.as_deref()) || !known(a.build.as_deref()) {
            return Err(UnknownBuild);
        }
        if a.build != b.build {
            return Err(GameBuild);
        }
        if a.execution_os != b.execution_os {
            return Err(ExecutionOs);
        }
        if a.process_arch != b.process_arch {
            return Err(ProcessArchitecture);
        }
        if a.graphics != b.graphics {
            return Err(Graphics);
        }
        let key = format!("{ADAPTER}{}", self.id);
        let revision = b.libraries.get(&key);
        if a.libraries.get(&key) != revision || !known(revision.map(String::as_str)) {
            return Err(AdapterRevision);
        }
        // Updating a different provider must not disable independent offers.
        let shared = |(k, _): &(&String, &String)| !k.starts_with(ADAPTER);
        if !a
            .libraries
            .iter()
            .filter(shared)
            .eq(b.libraries.iter().filter(shared))
        {
            return Err(Libraries);
        }
        if a.interfaces != b.interfaces {
            return Err(Interfaces);
        }
        Ok(())
    }
}
