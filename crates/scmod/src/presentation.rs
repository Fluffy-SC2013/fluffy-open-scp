use crate::{
    Error, Manifest, Result,
    manifest::{FileKind, Target},
};
use std::collections::{BTreeMap, BTreeSet};

fn localized(value: &BTreeMap<String, String>) -> Result<()> {
    if value
        .iter()
        .any(|(locale, text)| locale.trim().is_empty() || text.trim().is_empty())
    {
        return Err(Error::new(
            "invalid_manifest",
            "manifest",
            "empty presentation locale or text",
        ));
    }
    Ok(())
}

impl Manifest {
    pub(crate) fn validate_presentation(&self) -> Result<()> {
        localized(&self.description)?;
        let image = |path: &str| -> Result<()> {
            crate::validate_path(path)?;
            if !self.files.iter().any(|file| {
                file.path == path && file.kind == FileKind::Image && file.target == Target::None
            }) {
                return Err(Error::new(
                    "invalid_manifest",
                    "manifest",
                    "presentation image must reference a declared image with target none",
                )
                .at(path));
            }
            Ok(())
        };
        if let Some(avatar) = &self.avatar {
            image(avatar)?;
        }
        let mut paths = BTreeSet::new();
        for entry in &self.gallery {
            image(&entry.path)?;
            localized(&entry.caption)?;
            if !paths.insert(&entry.path) {
                return Err(
                    Error::new("invalid_manifest", "manifest", "duplicate gallery image")
                        .at(&entry.path),
                );
            }
        }
        Ok(())
    }
}
