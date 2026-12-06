//! Explicit local deployment convention, not game authorization or account verification.
use super::{
    Candidate, CatalogIssue, Error, EvidenceSource, Instance, Resolution, Result, ScanLimits, paths,
};

/// Hosts may label Other as the retail installation under the user's local convention.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalEdition {
    Razor1911,
    Other,
}

pub fn edition_for_creator(name: &str) -> Option<LocalEdition> {
    let name = name.trim();
    if name.is_empty() {
        None
    } else if name.eq_ignore_ascii_case("Razor1911") || name == "1911" {
        Some(LocalEdition::Razor1911)
    } else {
        Some(LocalEdition::Other)
    }
}
#[derive(Debug)]
pub struct EditionGroup {
    pub candidate: Candidate,
    /// None includes missing names, contradictory edition markers and unreadable metadata.
    pub edition: Option<LocalEdition>,
    pub issues: Vec<CatalogIssue>,
}
#[derive(Debug)]
pub struct EditionResolution {
    pub resolution: Resolution,
    pub groups: Vec<EditionGroup>,
}

impl Instance {
    /// Opt-in user policy: region creator Razor1911/1911 versus other named creators.
    /// It selects one group, never combines same-edition groups. A browsing-policy
    /// selection remains insufficient evidence for launch_city.
    pub fn resolve_local_edition(
        &self,
        desired: LocalEdition,
        limits: ScanLimits,
    ) -> Result<EditionResolution> {
        let candidates = match self.resolve(&[])? {
            Resolution::Unknown { candidates, .. } | Resolution::Ambiguous { candidates } => {
                candidates
            }
            resolution => {
                return Ok(EditionResolution {
                    resolution,
                    groups: vec![],
                });
            }
        };
        let mut groups = Vec::new();
        for candidate in candidates {
            let mut regions = Vec::new();
            let mut issues = Vec::new();
            for (index, entry) in std::fs::read_dir(&candidate.directory)?.enumerate() {
                if index >= limits.max_regions {
                    return Err(Error::Limit("edition regions"));
                }
                let path = entry?.path();
                let read = || -> Result<Option<serde_json::Value>> {
                    let path = paths::checked(&path)?;
                    if !path.is_dir() {
                        return Ok(None);
                    }
                    let metadata = path.join("misc/MetaData");
                    // Empty/staging directories are not saved regions.
                    match std::fs::symlink_metadata(&metadata) {
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                        Err(e) => return Err(e.into()),
                        Ok(_) => {}
                    }
                    let bytes = paths::read(&metadata, limits.max_metadata_bytes)?;
                    let value = serde_json::from_slice(&bytes)
                        .map_err(|_| Error::Save(sc_save::Error::Invalid("metadata JSON")))?;
                    Ok(Some(value))
                };
                match read() {
                    Ok(Some(value)) => regions.push(value),
                    Ok(None) => {}
                    Err(error) => issues.push(CatalogIssue {
                        directory: path,
                        code: error.code(),
                        detail: error.to_string(),
                    }),
                }
            }
            let mut classification = None;
            let mut incomplete = !issues.is_empty() || regions.is_empty();
            for raw in &regions {
                // Regional creators express this local profile convention. Visiting a city
                // authored by another player must not reclassify the enclosing group.
                let names = [
                    raw.pointer("/creator/screenName").and_then(|v| v.as_str()),
                    raw["creatorName"].as_str(),
                ];
                let mut found = false;
                for edition in names.into_iter().flatten().filter_map(edition_for_creator) {
                    found = true;
                    if classification.is_some_and(|previous| previous != edition) {
                        incomplete = true;
                    }
                    classification = Some(edition);
                }
                if !found {
                    incomplete = true;
                }
            }
            groups.push(EditionGroup {
                candidate,
                edition: if incomplete { None } else { classification },
                issues,
            });
        }
        let matches: Vec<_> = groups
            .iter()
            .filter(|g| g.edition == Some(desired))
            .map(|g| g.candidate.clone())
            .collect();
        let resolution = match matches.as_slice() {
            [selected] => self.resolve(&[self.evidence(
                selected.group.clone(),
                EvidenceSource::ExplicitInstanceBinding,
            )])?,
            [] => Resolution::Unknown {
                candidates: groups.iter().map(|g| g.candidate.clone()).collect(),
                reason: "local_edition_group_unknown",
            },
            _ => Resolution::Ambiguous {
                candidates: matches,
            },
        };
        Ok(EditionResolution { resolution, groups })
    }
}
