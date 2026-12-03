use crate::{Error, Result};
use semver::{Comparator, Version, VersionReq};

/// SCMOD range grammar: explicit comparators, whitespace AND, `||` OR.
#[derive(Debug, Clone)]
pub struct VersionRange(Vec<VersionReq>);
impl VersionRange {
    pub fn parse(text: &str) -> Result<Self> {
        let invalid = || Error::new("invalid_version_range", "manifest", text);
        let mut branches = Vec::new();
        for branch in text.split("||") {
            let mut terms = Vec::new();
            for term in branch.split_whitespace() {
                let version = [">=", "<=", ">", "<", "="]
                    .iter()
                    .find_map(|prefix| term.strip_prefix(prefix))
                    .ok_or_else(invalid)?;
                let parsed = Version::parse(version).map_err(|_| invalid())?;
                if !parsed.build.is_empty() {
                    return Err(invalid());
                }
                terms.push(Comparator::parse(term).map_err(|_| invalid())?);
            }
            if terms.is_empty() {
                return Err(invalid());
            }
            branches.push(VersionReq { comparators: terms });
        }
        Ok(Self(branches))
    }
    pub fn matches(&self, version: &Version) -> bool {
        self.0.iter().any(|branch| branch.matches(version))
    }
}
