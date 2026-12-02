use crate::{Error, Result};

#[derive(Debug, Clone)]
pub struct Limits {
    pub max_archive_bytes: u64,
    pub max_zip_metadata_bytes: u64,
    pub max_files: usize,
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub max_manifest_bytes: u64,
    pub max_index_bytes: u64,
    pub max_compression_ratio: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_archive_bytes: 40 << 30,
            max_zip_metadata_bytes: 64 << 20,
            max_files: 100_000,
            max_file_bytes: 8 << 30,
            max_total_bytes: 32 << 30,
            max_manifest_bytes: 1 << 20,
            max_index_bytes: 64 << 20,
            max_compression_ratio: 200,
        }
    }
}

impl Limits {
    pub(crate) fn check_size(&self, path: &str, size: u64) -> Result<()> {
        let cap = if path == "package.json" {
            self.max_manifest_bytes
        } else if path == "metadata/resources.json" {
            self.max_index_bytes
        } else {
            self.max_file_bytes
        };
        if size > cap.min(self.max_file_bytes) {
            return Err(Error::new("size_limit", "budget", size).at(path));
        }
        Ok(())
    }
    pub(crate) fn check_ratio(&self, path: &str, size: u64, compressed: u64) -> Result<()> {
        if size > 1 << 20 && size > compressed.saturating_mul(self.max_compression_ratio) {
            return Err(Error::new("compression_ratio_limit", "budget", size).at(path));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Progress<'a> {
    pub phase: &'static str,
    pub path: &'a str,
    pub bytes: u64,
}

/// Callbacks are synchronous. Cancellation is checked at each streaming chunk.
#[derive(Default)]
pub struct OperationContext<'a> {
    pub is_cancelled: Option<&'a dyn Fn() -> bool>,
    pub progress: Option<&'a dyn Fn(Progress<'_>)>,
}

impl OperationContext<'_> {
    pub(crate) fn tick(&self, phase: &'static str, path: &str, bytes: u64) -> Result<()> {
        if self.is_cancelled.is_some_and(|f| f()) {
            return Err(Error::new("cancelled", phase, "operation cancelled").at(path));
        }
        if let Some(f) = self.progress {
            f(Progress { phase, path, bytes });
        }
        Ok(())
    }
}
