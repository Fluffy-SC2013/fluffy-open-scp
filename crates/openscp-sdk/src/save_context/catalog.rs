use super::{Context, Error, Result, paths};
use sc_save::metadata::{RegionSummary, SnapshotName};
use std::{fs, path::PathBuf};

#[derive(Clone, Copy, Debug)]
pub struct ScanLimits {
    pub max_regions: usize,
    pub max_cities: usize,
    pub max_metadata_bytes: usize,
    pub max_snapshots: usize,
}
impl Default for ScanLimits {
    fn default() -> Self {
        Self {
            max_regions: 4096,
            max_cities: 1024,
            max_metadata_bytes: 2 << 20,
            max_snapshots: 4096,
        }
    }
}
#[derive(Debug)]
pub struct Catalog {
    pub regions: Vec<Region>,
    pub issues: Vec<CatalogIssue>,
}
#[derive(Debug)]
pub struct CatalogIssue {
    pub directory: PathBuf,
    pub code: &'static str,
    pub detail: String,
}
#[derive(Debug)]
pub struct Region {
    context: Context,
    directory: PathBuf,
    pub summary: RegionSummary,
    pub cities: Vec<City>,
}
#[derive(Clone, Debug)]
pub struct City {
    context: Context,
    pub(super) region: PathBuf,
    pub(super) region_id: Option<u64>,
    pub(super) region_box_id: Option<u64>,
    pub summary: sc_save::metadata::CitySummary,
}

impl Context {
    /// Enumerate only the resolved identity's immediate region directories. Corrupt
    /// metadata remains visible as an issue; no other identity is searched as fallback.
    pub fn scan(&self, limits: ScanLimits) -> Result<Catalog> {
        self.validate()?;
        let mut result = Catalog {
            regions: Vec::new(),
            issues: Vec::new(),
        };
        let mut entries = Vec::new();
        for (index, entry) in fs::read_dir(&self.directory)?.enumerate() {
            if index >= limits.max_regions {
                return Err(Error::Limit("regions"));
            }
            entries.push(entry?.path());
        }
        entries.sort();
        for entry in entries {
            let load = || -> Result<Option<Region>> {
                let directory = paths::checked(&entry)?;
                if !directory.is_dir() {
                    return Ok(None);
                }
                let bytes =
                    paths::read(&directory.join("misc/MetaData"), limits.max_metadata_bytes)?;
                let summary =
                    RegionSummary::parse(&bytes, limits.max_metadata_bytes, limits.max_cities)?;
                let region_id = summary.region_id;
                let region_box_id = summary.region_box_id;
                let cities = summary
                    .cities
                    .iter()
                    .cloned()
                    .map(|summary| City {
                        context: self.clone(),
                        region: directory.clone(),
                        region_id,
                        region_box_id,
                        summary,
                    })
                    .collect();
                Ok(Some(Region {
                    context: self.clone(),
                    directory,
                    summary,
                    cities,
                }))
            };
            match load() {
                Ok(Some(region)) => result.regions.push(region),
                Ok(None) => {}
                Err(error) => result.issues.push(CatalogIssue {
                    directory: entry,
                    code: error.code(),
                    detail: error.to_string(),
                }),
            }
        }
        Ok(result)
    }
    fn validate_city(&self, city: &City, limits: ScanLimits) -> Result<RegionSummary> {
        self.validate()?;
        if !self.same(&city.context)
            || paths::checked(&city.region)?.parent() != Some(&self.directory)
        {
            return Err(Error::OutsideContext);
        }
        let bytes = paths::read(
            &city.region.join("misc/MetaData"),
            limits.max_metadata_bytes,
        )?;
        let summary = RegionSummary::parse(&bytes, limits.max_metadata_bytes, limits.max_cities)?;
        if summary.region_id != city.region_id
            || summary.region_box_id != city.region_box_id
            || !summary
                .cities
                .iter()
                .any(|c| c.slot_uid == city.summary.slot_uid && c.box_id == city.summary.box_id)
        {
            return Err(Error::SelectionChanged);
        }
        Ok(summary)
    }
    pub fn preview_city(
        &self,
        city: &City,
        scan_limits: ScanLimits,
        save_limits: sc_save::Limits,
    ) -> Result<sc_save::Save> {
        let summary = self.validate_city(city, scan_limits)?;
        let directory = paths::checked(&city.region.join(city.summary.slot_uid.to_string()))?;
        if directory.parent() != Some(&city.region) {
            return Err(Error::OutsideContext);
        }
        let mut names = Vec::new();
        for (index, entry) in fs::read_dir(&directory)?.enumerate() {
            if index >= scan_limits.max_snapshots {
                return Err(Error::Limit("snapshots"));
            }
            let entry = entry?;
            if let Some(name) = entry
                .file_name()
                .to_str()
                .filter(|n| n.starts_with("state_file_") && n.ends_with(".egb"))
            {
                names.push(name.to_owned());
            }
        }
        let name =
            SnapshotName::latest(names.iter().map(String::as_str), scan_limits.max_snapshots)?
                .ok_or(Error::SelectionChanged)?;
        let save = sc_save::Save::parse_owned(
            paths::read(&directory.join(name), save_limits.max_input_bytes)?,
            save_limits,
        )?;
        summary.bind_snapshot(city.summary.slot_uid, name, &save)?;
        Ok(save)
    }
    /// Constructs a plan only; the SDK never starts the game during scanning or selection.
    pub fn launch_city(&self, city: &City, limits: ScanLimits) -> Result<sc_launch::LaunchPlan> {
        self.validate_city(city, limits)?;
        if !self.sources.iter().any(|source| {
            matches!(
                source,
                super::EvidenceSource::VerifiedUserConfiguration { .. }
                    | super::EvidenceSource::ObservedGameAccess { .. }
            )
        }) {
            return Err(Error::IdentityUnverified);
        }
        let id = sc_launch::BoxId::try_from(city.summary.box_id)?;
        Ok(sc_launch::LaunchPlan::direct(
            &self.instance.executable,
            sc_launch::Target::LoadBox(id),
            self.instance.options,
        )?)
    }
}
impl Region {
    /// Capture this region only, after rechecking installation and selection.
    #[cfg(feature = "save-share")]
    pub fn share(&self) -> Result<sc_save::share::RegionArchive> {
        self.context.validate()?;
        if paths::checked(&self.directory)?.parent() != Some(&self.context.directory) {
            return Err(Error::OutsideContext);
        }
        let archive = sc_save::share::RegionArchive::read(&self.directory)
            .map_err(|e| Error::Install(e.to_string()))?;
        if archive.summary().original != self.summary.original {
            return Err(Error::SelectionChanged);
        }
        Ok(archive)
    }
    pub fn directory(&self) -> &std::path::Path {
        &self.directory
    }
    pub fn group(&self) -> &super::GroupId {
        self.context.group()
    }
}
