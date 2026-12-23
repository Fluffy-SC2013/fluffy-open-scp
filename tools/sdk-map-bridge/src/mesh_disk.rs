// Only content digests, vertex bytes and u16 indices reach disk. No engine
// bindings, object addresses or file paths are serialized.
use openscp_sdk::save::metadata::SnapshotName;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

const MAX: usize = 64 * 1024;
static CITY: Mutex<Option<Disk>> = Mutex::new(None);
struct Disk {
    root: PathBuf,
    identity: [u8; 32],
    writes: usize,
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_mesh_source(name: *const u16, len: u32, info: *const u32) {
    let incoming = unsafe { source(name, len, info) };
    // Never change a save while a cache lookup/write is in flight.
    let Ok(mut scope) = super::load::SOURCE.write() else {
        return;
    };
    let Ok(mut current) = CITY.lock() else { return };
    if let (Some(old), Some(new)) = (&*current, &incoming) {
        if old.identity == new.identity && old.root == new.root {
            return;
        }
    }
    *current = incoming;
    *scope = scope.wrapping_add(1);
    super::load::forget_source();
}

unsafe fn source(name: *const u16, len: u32, info: *const u32) -> Option<Disk> {
    if name.is_null() || info.is_null() || !(1..260).contains(&len) {
        return None;
    }
    let Ok(path) = String::from_utf16(unsafe { std::slice::from_raw_parts(name, len as usize) })
    else {
        return None;
    };
    let path = Path::new(&path);
    let Some(file) = path.file_name().and_then(|s| s.to_str()) else {
        return None;
    };
    if SnapshotName::parse(file).is_err()
        || !path
            .parent()
            .and_then(Path::file_name)
            .and_then(|v| v.to_str())
            .is_some_and(|v| matches!(v.parse::<u32>(), Ok(1..)))
    {
        return None;
    }
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return None;
    };
    if !local.is_absolute() {
        return None;
    }
    let root = local.join("OpenSCP-Roads-v1");
    if fs::create_dir_all(&root).is_err() || !super::regular(&root, true) {
        return None;
    }
    let meta = unsafe { std::slice::from_raw_parts(info, 6) };
    let mut hash = Sha256::new().chain_update(path.as_os_str().as_encoded_bytes());
    for value in meta {
        hash.update(value.to_le_bytes());
    }
    Some(Disk {
        root,
        identity: hash.finalize().into(),
        writes: 0,
    })
}

fn valid(v: &[u8], i: &[u8]) -> bool {
    !v.is_empty()
        && !i.is_empty()
        && v.len() % 56 == 0
        && i.len() % 2 == 0
        && i.chunks_exact(2)
            .all(|p| usize::from(u16::from_le_bytes([p[0], p[1]])) < v.len() / 56)
}
impl Disk {
    fn slot(&self, key: &[u8]) -> (PathBuf, [u8; 32]) {
        let digest: [u8; 32] = Sha256::new()
            .chain_update(self.identity)
            .chain_update(key)
            .finalize()
            .into();
        let slot = u16::from_le_bytes([digest[0], digest[1]]) % 512;
        (self.root.join(format!("{slot:03}.mesh")), digest)
    }
    fn save(&mut self, key: &[u8], v: &[u8], i: &[u8]) -> Option<()> {
        let size = 68 + v.len() + i.len();
        if size > MAX || self.writes + size > 8 << 20 || !valid(v, i) {
            return None;
        }
        let (path, digest) = self.slot(key);
        let mut buf = Vec::with_capacity(size);
        buf.extend(digest);
        buf.extend((v.len() as u32).to_le_bytes());
        buf.extend(v);
        buf.extend(i);
        buf.extend(Sha256::digest(&buf));
        let tmp = path.with_extension("pending");
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .ok()?;
        let written = file.write_all(&buf);
        drop(file);
        if written.is_err() || fs::rename(&tmp, path).is_err() {
            let _ = fs::remove_file(tmp);
            return None;
        }
        self.writes += size;
        Some(())
    }
    fn read(&self, key: &[u8]) -> Option<(Vec<u8>, usize)> {
        let (path, digest) = self.slot(key);
        if !super::regular(&path, false) {
            return None;
        }
        let mut buf = Vec::new();
        fs::File::open(path)
            .ok()?
            .take(MAX as u64 + 1)
            .read_to_end(&mut buf)
            .ok()?;
        if !(68..=MAX).contains(&buf.len()) || buf[..32] != digest {
            return None;
        }
        let end = buf.len() - 32;
        if Sha256::digest(&buf[..end])[..] != buf[end..] {
            return None;
        }
        let len = u32::from_le_bytes(buf[32..36].try_into().ok()?) as usize;
        let split = 36usize.checked_add(len)?;
        if split > end || !valid(&buf[36..split], &buf[split..end]) {
            return None;
        }
        buf.truncate(end);
        Some((buf, split))
    }
}
pub fn store(key: &[u8], v: &[u8], i: &[u8]) {
    if let Ok(mut disk) = CITY.try_lock() {
        if let Some(d) = disk.as_mut() {
            let _ = d.save(key, v, i);
        }
    }
}
pub fn load(key: &[u8]) -> Option<(Vec<u8>, usize)> {
    CITY.try_lock().ok()?.as_ref()?.read(key)
}

#[test]
#[ignore = "requires an isolated OPENSCP_MESH_TEST_ROOT"]
fn restart() {
    let root = PathBuf::from(std::env::var_os("OPENSCP_MESH_TEST_ROOT").unwrap());
    fs::create_dir_all(&root).unwrap();
    let fresh = || Disk {
        root: root.clone(),
        identity: [7; 32],
        writes: 0,
    };
    let mut disk = fresh();
    assert!(disk.save(b"road", &[5; 56], &[1, 0]).is_none());
    disk.save(b"road", &[5; 56], &[0, 0]).unwrap();
    drop(disk);
    let mut disk = fresh();
    let (buf, split) = disk.read(b"road").unwrap();
    assert_eq!(&buf[36..split], &[5; 56]);
    assert_eq!(&buf[split..], &[0, 0]);
    assert!(disk.read(b"edit").is_none());
    disk.identity = [8; 32];
    assert!(disk.read(b"road").is_none());
    disk.identity = [7; 32];
    let path = disk.slot(b"road").0;
    let mut bad = fs::read(&path).unwrap();
    bad[36] ^= 1;
    fs::write(&path, bad).unwrap();
    assert!(disk.read(b"road").is_none());
    disk.save(b"road", &[6; 56], &[0, 0]).unwrap();
    assert!(disk.read(b"road").is_some());
}
