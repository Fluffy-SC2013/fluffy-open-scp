//! Read-only, save-driven city updates. The host polls on a worker thread.
//! No process access, forced saves or extrapolation between snapshots.
use super::{City, Overview};
use crate::save::{Header, Limits, Save, metadata::SnapshotName};
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Save(#[from] crate::save::Error),
    #[error(transparent)]
    Scene(#[from] crate::visual::city::Error),
    #[error("city feed: {0}")]
    Invalid(&'static str),
}

#[derive(Debug, Clone, Copy)]
struct Revision {
    file: SnapshotName,
    header: Header,
}
impl Revision {
    fn check(self, previous: Option<Self>) -> Result<(), Error> {
        if self.file.ticks != u64::from(self.header.ticks) {
            return Err(Error::Invalid("filename/header tick mismatch"));
        }
        if let Some(old) = previous {
            if (self.header.environment, self.header.game_id)
                != (old.header.environment, old.header.game_id)
            {
                return Err(Error::Invalid("environment or game changed"));
            }
            if self.header.ticks < old.header.ticks {
                return Err(Error::Invalid("tick rollback"));
            }
        }
        Ok(())
    }
}
/// A complete, coherent replacement for the previous scene.
pub struct Update {
    pub header: Header,
    pub file: SnapshotName,
    pub scene: Overview,
}
/// Bound to one slot directory. Start a new feed after reloading an older city.
pub struct SavedCityFeed {
    directory: PathBuf,
    last: Option<Revision>,
}
impl SavedCityFeed {
    pub fn new(directory: impl AsRef<Path>) -> Result<Self, Error> {
        Ok(Self {
            directory: directory.as_ref().canonicalize()?,
            last: None,
        })
    }
    fn latest(&self) -> Result<Option<(PathBuf, SnapshotName)>, Error> {
        let mut names = Vec::new();
        for (i, item) in fs::read_dir(&self.directory)?.enumerate() {
            if i >= 1024 {
                return Err(Error::Invalid("too many slot entries"));
            }
            let item = item?;
            if !item.file_type()?.is_file() {
                continue;
            }
            if let Ok(name) = item.file_name().into_string() {
                if name.starts_with("state_file_") && name.ends_with(".egb") {
                    names.push(name)
                }
            }
        }
        let Some(name) = SnapshotName::latest(names.iter().map(String::as_str), 1024)? else {
            return Ok(None);
        };
        let file = SnapshotName::parse(name)?;
        Ok(Some((self.directory.join(name), file)))
    }
    /// Only commit after validation and successful reconstruction. If a file
    /// rotates during decoding the next poll retries from the newest snapshot.
    pub fn poll(
        &mut self,
        restore: impl FnOnce(&City) -> Result<Overview, crate::visual::city::Error>,
    ) -> Result<Option<Update>, Error> {
        self.poll_with_save(|city, _| restore(city))
    }
    /// Resolve revision-specific input packages from the very same bytes as
    /// the restored city. The caller must not reopen a rotating slot.
    pub fn poll_with_save(
        &mut self,
        restore: impl FnOnce(&City, &Save) -> Result<Overview, crate::visual::city::Error>,
    ) -> Result<Option<Update>, Error> {
        let Some((path, file)) = self.latest()? else {
            return Ok(None);
        };
        if let Some(old) = self.last {
            if (file.saved_unix_ms, file.ticks) <= (old.file.saved_unix_ms, old.file.ticks) {
                return Ok(None);
            }
        }
        let limits = Limits::default();
        let handle = File::open(&path)?;
        let before = handle.metadata()?;
        if before.len() > limits.max_input_bytes as u64 {
            return Err(Error::Invalid("save too large"));
        }
        let input = sc_save::read_save_bytes(&handle, limits.max_input_bytes)?;
        let after = handle.metadata()?;
        drop(handle);
        if before.len() != input.len() as u64
            || before.len() != after.len()
            || before.modified()? != after.modified()?
        {
            return Err(Error::Invalid("snapshot changed during read"));
        }
        let save = Save::parse_owned(input, limits)?;
        let city = City::read(&save, 100_000, 200_000)?;
        let header = city.header;
        let revision = Revision { file, header };
        revision.check(self.last)?;
        let scene = restore(&city, &save)?;
        if self.latest()?.as_ref().map(|(_, f)| *f) != Some(file) {
            return Ok(None);
        }
        self.last = Some(revision);
        Ok(Some(Update {
            header,
            file,
            scene,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unrelated_or_regressing_revisions() {
        let rev = Revision {
            file: SnapshotName {
                ticks: 12,
                saved_unix_ms: 42,
            },
            header: Header {
                version: 1,
                game_id: 1,
                scripts_version: 0,
                environment: 2,
                ticks: 12,
                next_uid: 0,
                addon_count: 0,
                skill_count: 0,
                map_version: 0,
            },
        };
        let mut next = rev;
        next.file.saved_unix_ms += 1;
        next.file.ticks += 1;
        assert!(next.check(Some(rev)).is_err());
        next.header.ticks += 1;
        assert!(next.check(Some(rev)).is_ok());
        assert!(rev.check(Some(next)).is_err());
        next.header.environment += 1;
        assert!(next.check(Some(rev)).is_err());
        next.header.environment -= 1;
        next.header.game_id += 1;
        assert!(next.check(Some(rev)).is_err());
    }
}
