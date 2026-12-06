//! Caller-selected path checks and executable content identity.
use crate::Error;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek},
    path::{Component, Path, PathBuf},
};

pub(crate) fn check_path(path: &Path) -> Result<(), Error> {
    if !path.is_absolute() {
        return Err(Error::InvalidPath(path.to_owned()));
    }
    let mut current = PathBuf::new();
    for component in path.components() {
        if matches!(component, Component::ParentDir) {
            return Err(Error::InvalidPath(path.to_owned()));
        }
        current.push(component);
        if !matches!(component, Component::Normal(_)) {
            continue;
        }
        let metadata = fs::symlink_metadata(&current)?;
        #[cfg(windows)]
        let link = {
            use std::os::windows::fs::MetadataExt;
            metadata.file_attributes() & 0x400 != 0
        };
        #[cfg(not(windows))]
        let link = metadata.file_type().is_symlink();
        if link {
            return Err(Error::InvalidPath(current));
        }
    }
    Ok(())
}

pub(crate) fn directory(path: &Path) -> Result<PathBuf, Error> {
    check_path(path)?;
    if !path.is_dir() {
        return Err(Error::InvalidPath(path.to_owned()));
    }
    Ok(fs::canonicalize(path)?)
}

pub(crate) fn fresh_task(path: &Path) -> Result<PathBuf, Error> {
    if !path.is_absolute() {
        return Err(Error::InvalidPath(path.to_owned()));
    }
    let parent = directory(
        path.parent()
            .ok_or_else(|| Error::InvalidPath(path.to_owned()))?,
    )?;
    let name = path
        .file_name()
        .ok_or_else(|| Error::InvalidPath(path.to_owned()))?;
    let task = parent.join(name);
    match fs::symlink_metadata(&task) {
        Ok(_) => Err(Error::TaskExists(task)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(task),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn open_file(path: &Path) -> Result<File, Error> {
    check_path(path)?;
    let mut options = OpenOptions::new();
    options.read(true);
    // Hold a Windows read-sharing handle: writes and replacement are denied while reviewed/run.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(Error::InvalidPath(path.to_owned()));
    }
    Ok(file)
}

pub(crate) fn digest(file: &mut File, max: u64) -> Result<(String, u64), Error> {
    file.rewind()?;
    if file.metadata()?.len() > max {
        return Err(Error::ArtifactLimit);
    }
    let mut hasher = Sha256::new();
    let mut buffer = [0; 65536];
    let mut size = 0u64;
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        size = size
            .checked_add(count as u64)
            .filter(|s| *s <= max)
            .ok_or(Error::ArtifactLimit)?;
        hasher.update(&buffer[..count]);
    }
    Ok((format!("{:x}", hasher.finalize()), size))
}

pub(crate) fn executable(program: &std::ffi::OsStr) -> Result<PathBuf, Error> {
    let path = Path::new(program);
    let candidates = if path.is_absolute() {
        vec![path.to_owned()]
    } else if path.components().count() == 1 {
        std::env::var_os("PATH")
            .map(|paths| {
                std::env::split_paths(&paths)
                    .filter(|p| p.is_absolute())
                    .map(|p| {
                        #[cfg(windows)]
                        let name = if path.extension().is_none() {
                            path.with_extension("exe")
                        } else {
                            path.to_owned()
                        };
                        #[cfg(not(windows))]
                        let name = path.to_owned();
                        p.join(name)
                    })
                    .collect()
            })
            .unwrap_or_default()
    } else {
        return Err(Error::InvalidPath(path.to_owned()));
    };
    for candidate in candidates {
        if !candidate.is_file() {
            continue;
        }
        #[cfg(windows)]
        if !candidate
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            return Err(Error::InvalidPath(candidate));
        }
        check_path(&candidate)?;
        return Ok(fs::canonicalize(candidate)?);
    }
    Err(Error::ExecutableNotFound(program.to_owned()))
}
