//! Private to the x64 graphics owner. Cache the driver's opaque compute
//! pipeline data, never shared handles, frame bytes or command buffers.
use ash::vk;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    os::windows::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
    sync::OnceLock,
};

const MAX: usize = 1024 * 1024;
const REPARSE_POINT: u32 = 0x400;
const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const BACKUP_SEMANTICS: u32 = 0x0200_0000;
const MAGIC: &[u8; 8] = b"OSCPVK01";
const HEADER: usize = MAGIC.len() + 32;
const CHECKSUM: usize = 32;
static LOCAL: OnceLock<PathBuf> = OnceLock::new();

// The owner passes only the verified LocalAppData path, before opening
// Vulkan. No in-process renderer or other bridge consumer opts in.
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_vk_worker_cache(path: *const u16, len: u32) {
    if path.is_null() || !(4..260).contains(&len) {
        return;
    }
    let units = unsafe { std::slice::from_raw_parts(path, len as usize) };
    if !units.contains(&0) {
        let _ = LOCAL.set(PathBuf::from(OsString::from_wide(units)));
    }
}

struct Disk {
    path: PathBuf,
    existing: Option<File>,
    // Hold directory handles without DELETE sharing across each operation.
    _parents: Vec<File>,
}

// MetadataExt::number_of_links is unstable. Query FILE_STANDARD_INFO on
// the opened file and reject links before reading opaque driver data.
fn single_link(file: &File) -> bool {
    #[repr(C)]
    #[derive(Default)]
    struct Standard {
        allocation_size: i64,
        end_of_file: i64,
        links: u32,
        deleting: u8,
        directory: u8,
    }
    unsafe extern "system" {
        fn GetFileInformationByHandleEx(
            file: *mut std::ffi::c_void,
            class: u32,
            out: *mut Standard,
            size: u32,
        ) -> i32;
    }
    let mut info = Standard::default();
    unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            1,
            &mut info,
            size_of::<Standard>() as u32,
        ) != 0
            && info.links == 1
            && info.deleting == 0
            && info.directory == 0
    }
}

impl Disk {
    fn open(local: &Path, hdr: bool) -> Option<Self> {
        let mut parts = local.components();
        if !matches!(parts.next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
            || parts.next() != Some(Component::RootDir)
            || !parts.all(|p| matches!(p, Component::Normal(_)))
        {
            return None;
        }
        let mut parents = Vec::new();
        let pin = |p: &Path| -> Option<File> {
            let file = OpenOptions::new()
                .access_mode(0x80) // FILE_READ_ATTRIBUTES
                .share_mode(3) // read/write, no delete
                .custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT)
                .open(p)
                .ok()?;
            let meta = file.metadata().ok()?;
            (meta.is_dir() && meta.file_attributes() & REPARSE_POINT == 0).then_some(file)
        };
        for parent in local.ancestors().collect::<Vec<_>>().into_iter().rev() {
            parents.push(pin(parent)?);
        }
        let mut path = local.to_owned();
        for name in ["OpenSCP", "Vulkan"] {
            path.push(name);
            if let Err(e) = fs::create_dir(&path) {
                if e.kind() != ErrorKind::AlreadyExists {
                    return None;
                }
            }
            parents.push(pin(&path)?);
        }
        path.push(if hdr { "hdr.cache" } else { "city.cache" });
        let existing = match OpenOptions::new()
            .read(true)
            .share_mode(1)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(&path)
        {
            Ok(f)
                if single_link(&f) && f.metadata().ok()?.file_attributes() & REPARSE_POINT == 0 =>
            {
                Some(f)
            }
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            _ => return None,
        };
        Some(Self {
            path,
            existing,
            _parents: parents,
        })
    }

    fn read(&mut self, id: &Identity) -> Option<Vec<u8>> {
        let mut file = self.existing.take()?;
        let size = usize::try_from(file.metadata().ok()?.len()).ok()?;
        if !(HEADER + 33 + CHECKSUM..=HEADER + MAX + CHECKSUM).contains(&size) {
            return None;
        }
        let mut record = vec![0; size];
        file.read_exact(&mut record).ok()?;
        let end = record.len() - CHECKSUM;
        if !record.starts_with(MAGIC)
            || record[MAGIC.len()..HEADER] != id.key
            || Sha256::digest(&record[..end])[..] != record[end..]
            || !id.accepts(&record[HEADER..end])
        {
            return None;
        }
        record.truncate(end);
        record.drain(..HEADER);
        Some(record)
    }

    fn save(&self, id: &Identity, data: &[u8]) -> Option<()> {
        if !id.accepts(data) {
            return None;
        }
        let digest = Sha256::new()
            .chain_update(MAGIC)
            .chain_update(id.key)
            .chain_update(data)
            .finalize();
        let pending = self
            .path
            .with_extension(format!("{}.pending", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(&pending)
            .ok()?;
        let written = file
            .write_all(MAGIC)
            .and_then(|_| file.write_all(&id.key))
            .and_then(|_| file.write_all(data))
            .and_then(|_| file.write_all(&digest));
        drop(file);
        if written.is_err() || fs::rename(&pending, &self.path).is_err() {
            let _ = fs::remove_file(pending);
            return None;
        }
        Some(())
    }
}

struct Identity {
    key: [u8; 32],
    header: [u8; 32],
}
impl Identity {
    fn new(props: &vk::PhysicalDeviceProperties, uuid: [u8; 16], shader: &[u8], push: u32) -> Self {
        // Vulkan's version-one cache header is always little endian.
        let mut header = [0; 32];
        header[0..4].copy_from_slice(&32u32.to_le_bytes());
        header[4..8].copy_from_slice(&1u32.to_le_bytes());
        header[8..12].copy_from_slice(&props.vendor_id.to_le_bytes());
        header[12..16].copy_from_slice(&props.device_id.to_le_bytes());
        header[16..].copy_from_slice(&props.pipeline_cache_uuid);
        let key = Sha256::new()
            .chain_update(header)
            .chain_update(uuid)
            .chain_update(props.driver_version.to_le_bytes())
            .chain_update(push.to_le_bytes())
            .chain_update(shader)
            .finalize()
            .into();
        Self { key, header }
    }
    fn accepts(&self, data: &[u8]) -> bool {
        (33..=MAX).contains(&data.len()) && data.starts_with(&self.header)
    }
}

// Query first so that even a driver reporting an oversized cache cannot
// force a large allocation. INCOMPLETE or changed lengths are discarded.
unsafe fn export(device: &ash::Device, cache: vk::PipelineCache) -> Option<Vec<u8>> {
    let get = device.fp_v1_0().get_pipeline_cache_data;
    let mut size = 0;
    if unsafe { get(device.handle(), cache, &mut size, std::ptr::null_mut()) }
        != vk::Result::SUCCESS
        || !(33..=MAX).contains(&size)
    {
        return None;
    }
    let mut data = vec![0; size];
    if unsafe { get(device.handle(), cache, &mut size, data.as_mut_ptr().cast()) }
        != vk::Result::SUCCESS
        || size != data.len()
    {
        return None;
    }
    Some(data)
}

pub(super) unsafe fn build(
    inst: &ash::Instance,
    gpu: vk::PhysicalDevice,
    device: &ash::Device,
    shader: &[u8],
    push: u32,
    compile: impl FnOnce(vk::PipelineCache) -> Option<(vk::Pipeline, vk::PipelineCreationFeedbackFlags)>,
) -> Option<vk::Pipeline> {
    let mut disk = Disk::open(LOCAL.get()?, push == 20)?;
    let mut id = vk::PhysicalDeviceIDProperties::default();
    let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
    unsafe { inst.get_physical_device_properties2(gpu, &mut props) };
    let key = Identity::new(&props.properties, id.device_uuid, shader, push);
    let data = disk.read(&key).unwrap_or_default();
    let info = vk::PipelineCacheCreateInfo::default().initial_data(&data);
    let cache = unsafe { device.create_pipeline_cache(&info, None) }.ok()?;
    let result = compile(cache);
    if let Some((_, flags)) = result
        && needs_export(data.is_empty(), flags)
        && let Some(bytes) = unsafe { export(device, cache) }
        && bytes != data
    {
        let _ = disk.save(&key, &bytes);
    }
    unsafe { device.destroy_pipeline_cache(cache, None) };
    result.map(|v| v.0)
}

fn needs_export(empty: bool, flags: vk::PipelineCreationFeedbackFlags) -> bool {
    use vk::PipelineCreationFeedbackFlags as F;
    empty || (flags.contains(F::VALID) && !flags.contains(F::APPLICATION_PIPELINE_CACHE_HIT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_only_on_cold_start_or_a_reported_cache_miss() {
        use vk::PipelineCreationFeedbackFlags as F;
        assert!(needs_export(true, F::empty()));
        assert!(!needs_export(false, F::empty()));
        assert!(needs_export(false, F::VALID));
        assert!(!needs_export(
            false,
            F::VALID | F::APPLICATION_PIPELINE_CACHE_HIT
        ));
    }

    #[test]
    fn identity_checks_shader_layout_driver_and_both_uuids() {
        let mut gpu = vk::PhysicalDeviceProperties::default();
        let id = Identity::new(&gpu, [1; 16], b"program", 16);
        assert_ne!(id.key, Identity::new(&gpu, [1; 16], b"changed", 16).key);
        assert_ne!(id.key, Identity::new(&gpu, [1; 16], b"program", 20).key);
        assert_ne!(id.key, Identity::new(&gpu, [2; 16], b"program", 16).key);
        gpu.driver_version = 1;
        assert_ne!(id.key, Identity::new(&gpu, [1; 16], b"program", 16).key);
        let mut bytes = id.header.to_vec();
        assert!(!id.accepts(&bytes));
        bytes.push(7);
        assert!(id.accepts(&bytes));
        gpu.pipeline_cache_uuid[2] = 1;
        assert!(!Identity::new(&gpu, [1; 16], b"program", 16).accepts(&bytes));
        for offset in [0, 4, 8, 12, 16] {
            bytes[offset] ^= 1;
            assert!(!id.accepts(&bytes));
            bytes[offset] ^= 1;
        }
    }

    #[test]
    fn never_opens_relative_network_or_traversal_paths() {
        for path in [
            r"relative",
            r"\\server\share",
            r"C:\somewhere\..\directory",
            r"\\?\D:\local",
        ] {
            assert!(Disk::open(Path::new(path), false).is_none());
        }
    }

    #[test]
    #[ignore = "requires an empty isolated OPENSCP_VK_CACHE_TEST_ROOT"]
    fn isolated_restart_rejects_links_corruption_and_oversize() {
        let root = PathBuf::from(std::env::var_os("OPENSCP_VK_CACHE_TEST_ROOT").unwrap());
        fs::create_dir(&root).unwrap();
        let id = Identity::new(
            &vk::PhysicalDeviceProperties::default(),
            [8; 16],
            b"shader",
            16,
        );
        let mut bytes = id.header.to_vec();
        bytes.extend_from_slice(b"payload");
        let disk = Disk::open(&root, false).unwrap();
        let path = disk.path.clone();
        disk.save(&id, &bytes).unwrap();
        drop(disk);
        let reopen = || Disk::open(&root, false).unwrap().read(&id);
        assert_eq!(reopen().unwrap(), bytes);
        assert!(Disk::open(&root, true).unwrap().read(&id).is_none());
        let mut record = fs::read(&path).unwrap();
        for offset in [0, 8, HEADER + 32, record.len() - 1] {
            record[offset] ^= 1;
            fs::write(&path, &record).unwrap();
            assert!(reopen().is_none());
            record[offset] ^= 1;
        }
        fs::write(&path, &record[..HEADER]).unwrap();
        assert!(reopen().is_none());
        File::create(&path)
            .unwrap()
            .set_len((MAX + HEADER + CHECKSUM + 1) as u64)
            .unwrap();
        assert!(reopen().is_none());
        fs::write(&path, &record).unwrap();
        fs::hard_link(&path, root.join("alias")).unwrap();
        assert!(Disk::open(&root, false).is_none());
    }
}
