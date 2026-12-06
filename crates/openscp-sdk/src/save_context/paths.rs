use super::{Error, Result};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub(super) fn checked(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() {
        return Err(Error::OutsideContext);
    }
    for ancestor in path.ancestors() {
        let meta = fs::symlink_metadata(ancestor)?;
        if meta.file_type().is_symlink() {
            return Err(Error::OutsideContext);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err(Error::OutsideContext);
            }
        }
    }
    Ok(path.canonicalize()?)
}
pub(super) fn read(path: &Path, max: usize) -> Result<Vec<u8>> {
    let path = checked(path)?;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take((max as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(Error::Limit("file bytes"));
    }
    Ok(bytes)
}
