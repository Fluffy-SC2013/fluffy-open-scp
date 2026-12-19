//! One host-owned offline catalog. Input is an immutable ordered snapshot,
//! not a list of filenames. Even hits hash the supplied bytes. This avoids
//! stale indexes, but does not reduce file reads or guarantee faster startup.
use super::Sha256Digest;
use crate::{
    ResourceId,
    package::{MemoryPackage, MemoryParseError, MemoryParseLimits},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// Use explicit values even for the default configuration. An empty field
/// bypasses the cache. No identity comes from a running game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision<'a> {
    pub build: &'a str,
    pub parser: &'a str,
    pub config: &'a str,
    pub arguments: &'a str,
    pub project: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Cold,
    Hit,
    ContextChanged,
    ContentOrOrderChanged,
    MissingIdentity,
    Disconnected,
    OutsideBudget,
}

/// Package order, index order, duplicates and empty packages are preserved.
/// Only directory data is parsed. The digest covers the ordered TGI lists,
/// not payloads. It is not a substitute for content or save validation.
#[derive(Debug, PartialEq, Eq)]
pub struct Directory {
    pub packages: Vec<Vec<ResourceId>>,
    pub digest: Sha256Digest,
}

#[derive(Debug)]
pub struct Attempt {
    pub route: Route,
    pub elapsed: Duration,
    /// Number of actual DBPF parse attempts, including a failed parse.
    pub parsed: usize,
    pub result: Result<Arc<Directory>, MemoryParseError>,
}

#[derive(Default)]
pub struct CatalogCache {
    entry: Option<(Sha256Digest, Vec<Sha256Digest>, Arc<Directory>)>,
    disconnected: bool,
}

impl CatalogCache {
    /// Revoke permanently. Reads still go through the original parser.
    pub fn disconnect(&mut self) {
        self.entry = None;
        self.disconnected = true;
    }

    /// Limits apply across the entire snapshot. Changes in limits never
    /// reuse a previous result. On a parse error no old entry survives.
    pub fn read(
        &mut self,
        packages: &[&[u8]],
        revision: Revision<'_>,
        limits: MemoryParseLimits,
    ) -> Attempt {
        let start = Instant::now();
        let fields = [
            revision.build,
            revision.parser,
            revision.config,
            revision.arguments,
            revision.project,
        ];
        let mut key = None;
        let route = if self.disconnected {
            Route::Disconnected
        } else if fields.iter().any(|s| s.trim().is_empty()) {
            Route::MissingIdentity
        } else if packages.iter().any(|p| p.is_empty())
            || packages
                .iter()
                .try_fold(limits.max_input_bytes, |left, bytes| {
                    left.checked_sub(bytes.len())
                })
                .is_none()
        {
            Route::OutsideBudget
        } else {
            let mut identity = Vec::new();
            for field in fields {
                identity.extend((field.len() as u64).to_be_bytes());
                identity.extend(field.as_bytes());
            }
            identity.extend(limits.max_input_bytes.to_be_bytes());
            identity.extend(limits.max_entries.to_be_bytes());
            let context = Sha256Digest::of(&identity);
            let content: Vec<_> = packages
                .iter()
                .map(|bytes| Sha256Digest::of(bytes))
                .collect();
            let route = match &self.entry {
                None => Route::Cold,
                Some((old, _, _)) if old != &context => Route::ContextChanged,
                Some((_, prior, _)) if prior != &content => Route::ContentOrOrderChanged,
                Some((_, _, value)) => {
                    return Attempt {
                        route: Route::Hit,
                        elapsed: start.elapsed(),
                        parsed: 0,
                        result: Ok(value.clone()),
                    };
                }
            };
            key = Some((context, content));
            route
        };
        self.entry = None;
        let mut parsed = 0;
        let result = parse(packages, limits, &mut parsed).map(Arc::new);
        if let (Some((context, content)), Ok(value)) = (key, &result) {
            self.entry = Some((context, content, value.clone()));
        }
        Attempt {
            route,
            elapsed: start.elapsed(),
            parsed,
            result,
        }
    }
}

fn parse(
    packages: &[&[u8]],
    mut limits: MemoryParseLimits,
    parsed: &mut usize,
) -> Result<Directory, MemoryParseError> {
    let mut directory = Vec::new();
    let mut output = Vec::new();
    for bytes in packages {
        *parsed += 1;
        let package = MemoryPackage::parse_with_limits(bytes, limits)?;
        limits.max_input_bytes -= bytes.len();
        limits.max_entries -= package.header().index_count;
        output.extend(package.header().index_count.to_be_bytes());
        let mut ids = Vec::new();
        for entry in package.entries() {
            let id = entry.id;
            for part in [id.type_id, id.group, id.instance] {
                output.extend(part.to_be_bytes());
            }
            ids.push(id);
        }
        directory.push(ids);
    }
    Ok(Directory {
        packages: directory,
        digest: Sha256Digest::of(&output),
    })
}
