use super::{Context, Error, Result, paths};
use scmod_install::archive_install::{self, ArchivePlan, SaveUpdateTarget, Targets};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub struct InstallPlan {
    context: Context,
    plan: ArchivePlan,
    staging: PathBuf,
}
impl Context {
    /// Save imports and updates share the exact same resolved group as scan/preview/launch.
    pub fn prepare_install(
        &self,
        archive: &Path,
        staging: &Path,
        updates: BTreeMap<String, SaveUpdateTarget>,
        limits: &scmod::Limits,
        operation: &scmod::OperationContext,
    ) -> Result<InstallPlan> {
        self.validate()?;
        for update in updates.values() {
            let path = paths::checked(&update.directory)?;
            if path == self.directory || !path.starts_with(&self.directory) {
                return Err(Error::OutsideContext);
            }
        }
        let targets = Targets {
            game_data: self.instance.game_data.clone(),
            saves: self.directory.clone(),
            updates,
        };
        let plan = archive_install::prepare_archive(archive, &targets, staging, limits, operation)
            .map_err(Error::Install)?;
        Ok(InstallPlan {
            context: self.clone(),
            plan,
            staging: staging.to_owned(),
        })
    }
}
impl InstallPlan {
    pub fn manifest(&self) -> &scmod::Manifest {
        &self.plan.manifest
    }
    pub fn archive_sha256(&self) -> &str {
        &self.plan.archive_sha256
    }
    pub fn files(&self) -> &[archive_install::InstalledFile] {
        &self.plan.files
    }
    pub fn install(
        self,
        commit_inventory: impl FnOnce(
            &[archive_install::InstalledFile],
        ) -> std::result::Result<serde_json::Value, String>,
    ) -> Result<serde_json::Value> {
        self.context.validate()?;
        archive_install::install_archive(&self.plan, &self.staging, commit_inventory)
            .map_err(Error::Install)
    }
    pub fn install_with_event(
        self,
        commit_inventory: impl FnOnce(
            &scmod::update::ModInstallEvent,
            &[archive_install::InstalledFile],
        ) -> std::result::Result<serde_json::Value, String>,
    ) -> Result<serde_json::Value> {
        self.context.validate()?;
        archive_install::install_archive_with_event(&self.plan, &self.staging, commit_inventory)
            .map_err(Error::Install)
    }
}
