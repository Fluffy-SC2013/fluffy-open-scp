use crate::{Error, Result};
use std::collections::BTreeSet;
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::UnicodeNormalization;

/// Validates portable archive paths without accessing a filesystem.
pub fn validate_path(path: &str) -> Result<()> {
    let invalid = || Error::new("unsafe_path", "path", "non-portable relative path").at(path);
    if path.is_empty()
        || path.len() > 240
        || path
            .chars()
            .any(|c| c.is_control() || "\\:<>\"|?*".contains(c))
    {
        return Err(invalid());
    }
    if path.nfc().collect::<String>() != path {
        return Err(invalid());
    }
    for part in path.split('/') {
        if part.is_empty()
            || part.len() > 120
            || part == "."
            || part == ".."
            || part.ends_with(['.', ' '])
        {
            return Err(invalid());
        }
        let stem = part.split('.').next().unwrap_or("").to_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|p| {
            stem.strip_prefix(p).is_some_and(|s| {
                matches!(
                    s,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        }) {
            return Err(invalid());
        }
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Paths(BTreeSet<String>);
impl Paths {
    pub(crate) fn insert(&mut self, path: &str) -> Result<()> {
        validate_path(path)?;
        let key = path.case_fold().nfc().collect::<String>();
        if self.0.contains(&key) {
            return Err(
                Error::new("path_collision", "path", "duplicate/case-folded path").at(path),
            );
        }
        for (i, _) in key.match_indices('/') {
            if self.0.contains(&key[..i]) {
                return Err(Error::new("path_collision", "path", "parent is a file").at(path));
            }
        }
        if self
            .0
            .range(format!("{key}/")..)
            .next()
            .is_some_and(|s| s.starts_with(&format!("{key}/")))
        {
            return Err(Error::new("path_collision", "path", "file is a parent").at(path));
        }
        self.0.insert(key);
        Ok(())
    }
}
