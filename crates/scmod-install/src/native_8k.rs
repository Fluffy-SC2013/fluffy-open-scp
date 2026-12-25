//! Fixed, installation-relative bindings for the verified single-city runtime.
//! The archive never chooses a filesystem path or supplies arbitrary DLL code.
use crate::{digest, runtime_contract::City};
use scmod::manifest::{FileKind, Manifest, Target};
use serde_json::{Value, json};

pub const EXTENSION: &str = "org.openscp.native-8k";
pub const VERSION: &str = "1.1.0";
pub const DLL: &str = "payload/runtime/d3d9.dll";
pub const CONFIG: &str = "payload/runtime/OpenSCP-map-runtime.ini";
pub const R9_DLL_SHA256: &str = "8dca26382af0464756856a870f719d545830143a95cb2e2c5ba49d477d429ead";
pub const R11_DLL_SHA256: &str = "266b7278565a0f46116baecd7647e2b163034d37b8863e86c056aa0b25d46880";
pub const R12_DLL_SHA256: &str = "5b4d509a5a6cabda138db1ae47ae83453c3b6b84c1f9326825d6a7c2409ef0ae";
pub const R10_DLL_SHA256: &str = "ea090f31941a04239deb98ce36c38e0233de0082a0107ad361d375e8676508d5";
pub const R8_DLL_SHA256: &str = "2702b0ff88bbb8ea88f93a1404cf71a459ecbb6d1d4692686291c31c818fc0a8";
pub const R7_DLL_SHA256: &str = "7a2ae9ba8bf00904e1f0827b915114887aba535afd55cf75be02ee067e3bdc9a";
pub const DLL_SHA256: &str = "d86c17de31f0c8db54900eb7721e0e34b52ba7d42ec7e8817182515db6a390af";
pub const BACKEND_DLL: &str = "SimCity/OpenSCP-d3d9-backend.dll";
pub(crate) const SINGLE_MAP_SHA256: &str =
    "efbb0bd22e2fc1eec9a5d55648b078ba52fd398d40a2f9b43a84310eb763e8c0";
pub(crate) const MEMBERS: [(&str, &str); 2] = [
    (DLL, "SimCity/d3d9.dll"),
    (CONFIG, "SimCity/OpenSCP-map-runtime.ini"),
];

/// Ordered releases of the same backwards-compatible native ABI. Only the
/// host may extend this catalog. An SCMOD cannot authorize its own DLL.
#[derive(Clone, Debug)]
pub struct RuntimeCatalog {
    releases: Vec<(u32, String, String)>,
    pending: std::sync::OnceLock<ReleaseRequest>,
    preserve: Option<String>,
    replace: Option<String>,
    unknown_installed: std::sync::OnceLock<String>,
}

/// Captured only from a verified archive. This is a request, never an authorization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseRequest {
    pub mod_id: String,
    pub contract: String,
    pub sha256: String,
}

impl Default for RuntimeCatalog {
    fn default() -> Self {
        Self {
            releases: vec![
                (12, "openscp.native-8k/2026-12-14-r12".into(), R12_DLL_SHA256.into()),
                (11, "openscp.native-8k/2026-12-13-r11".into(), R11_DLL_SHA256.into()),
                (
                    10,
                    "openscp.native-8k/2026-12-13-r10".into(),
                    R10_DLL_SHA256.into(),
                ),
                (
                    9,
                    "openscp.native-8k/2026-12-13-r9".into(),
                    R9_DLL_SHA256.into(),
                ),
                (
                    8,
                    "openscp.native-8k/2026-12-11-r8".into(),
                    R8_DLL_SHA256.into(),
                ),
                (
                    7,
                    "openscp.native-8k/2026-12-11-r7".into(),
                    R7_DLL_SHA256.into(),
                ),
                (
                    5,
                    "openscp.native-8k/2026-12-10-r5".into(),
                    SINGLE_MAP_SHA256.into(),
                ),
                (
                    6,
                    "openscp.native-8k/2026-12-10-r6".into(),
                    DLL_SHA256.into(),
                ),
            ],
            pending: Default::default(),
            preserve: None,
            replace: None,
            unknown_installed: Default::default(),
        }
    }
}

// Both host approvals and untrusted archive requests use the exact same grammar.
fn release_revision(contract: &str) -> Result<u32, String> {
    let invalid = "Invalid native 8K release";
    let (date, suffix) = contract
        .strip_prefix("openscp.native-8k/")
        .and_then(|s| s.split_once("-r"))
        .ok_or(invalid)?;
    let day = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| invalid)?;
    let rev = suffix.parse::<u32>().map_err(|_| invalid)?;
    if date.len() != 10 || date != day.to_string() || rev == 0 || suffix != rev.to_string() {
        return Err(invalid.into());
    }
    Ok(rev)
}

impl RuntimeCatalog {
    pub fn pending(&self) -> Option<&ReleaseRequest> {
        self.pending.get()
    }

    /// A one-transaction decision about a file already on disk. It never
    /// authorizes the same bytes as an incoming archive member.
    pub fn preserve_existing(&mut self, sha256: &str) {
        self.replace = None;
        self.preserve = Some(sha256.to_owned());
    }

    /// The host has backed up this specific local file after user confirmation.
    /// Incoming executable trust is still checked independently.
    pub fn replace_existing(&mut self, sha256: &str) {
        self.preserve = None;
        self.replace = Some(sha256.to_owned());
    }

    pub fn unknown_installed(&self) -> Option<&str> {
        self.unknown_installed.get().map(String::as_str)
    }

    pub fn trust_release(&mut self, contract: &str, sha256: &str) -> Result<(), String> {
        let rev = release_revision(contract)?;
        scmod::Sha256Digest::try_from(sha256.to_owned())?;
        if self
            .releases
            .iter()
            .any(|(_, c, h)| c == contract && h == sha256)
        {
            return Ok(());
        }
        if rev <= 12
            || self
                .releases
                .iter()
                .any(|(r, _, h)| *r == rev || h == sha256)
        {
            return Err("Conflicting native 8K release".into());
        }
        self.releases.push((rev, contract.into(), sha256.into()));
        Ok(())
    }

    fn pin(&self, contract: &str) -> Result<&str, String> {
        self.releases
            .iter()
            .find(|(_, c, _)| c == contract)
            .map(|(_, _, h)| h.as_str())
            .ok_or_else(|| format!("Untrusted native 8K release: {contract}"))
    }

    pub(crate) fn chain_backend(&self, installed: &str, incoming: &str) -> bool {
        self.preserve.is_none()
            && self.replace.as_deref().is_none_or(|hash| hash == installed)
            && self.releases.iter().all(|(_, _, hash)| hash != installed)
            && self.releases.iter().any(|(rev, _, hash)| *rev >= 12 && hash == incoming)
    }

    pub(crate) fn keep_installed(&self, installed: &str, incoming: &str) -> Result<bool, String> {
        let revision = |hash: &str| {
            self.releases
                .iter()
                .find(|(_, _, h)| h == hash)
                .map(|(r, _, _)| *r)
                .ok_or_else(|| {
                    format!("Unrecognized SimCity/d3d9.dll (SHA-256 {hash}). File preserved.")
                })
        };
        let required = revision(incoming)?;
        if let Some(expected) = self.replace.as_ref().or(self.preserve.as_ref())
            && expected != installed
            && self.releases.iter().all(|(_, _, hash)| hash != installed)
        {
            return Err("graphics_file_changed".into());
        }
        match revision(installed) {
            Ok(current) => Ok(current >= required),
            Err(_) if self.preserve.as_deref() == Some(installed) => Ok(true),
            Err(_) if self.replace.as_deref() == Some(installed) => Ok(false),
            Err(error) => {
                let _ = self.unknown_installed.set(installed.to_owned());
                Err(error)
            }
        }
    }
}

pub fn declaration(contract: &str, environment: u32) -> Value {
    json!({"contract":contract,"environment":environment,"dll":DLL,"config":CONFIG,
        "directory":"SimCity","destinations":{"dll":MEMBERS[0].1,"config":MEMBERS[1].1}})
}

fn ini(env: u32) -> String {
    format!("[map]\r\nenvironment=0x{env:08x}\r\nwidth=8192\r\n")
}

/// Used by both the publisher and the consumer. Legacy R5 archives specified
/// the directory and member names but omitted the explicit destination pair.
pub fn validate(m: &Manifest, cities: &[City]) -> Result<(), String> {
    validate_with(m, cities, &RuntimeCatalog::default())
}

pub(crate) fn validate_with(
    m: &Manifest,
    cities: &[City],
    releases: &RuntimeCatalog,
) -> Result<(), String> {
    let Some(ext) = m.extensions.get(EXTENSION) else {
        // A save consumes a capability. It cannot supply a runtime or deploy game files.
        if !m.save_families.is_empty()
            && m.content_kinds == [scmod::manifest::ContentKind::Save]
            && m.files.iter().all(|f| {
                f.target == Target::SaveFamily && f.path.starts_with("payload/saves/")
            })
            && m.runtime.requires.iter().any(|r| r.id == EXTENSION)
        {
            return Ok(());
        }
        if m.runtime.requires.iter().any(|r| r.id == EXTENSION)
            || m.files.iter().any(|f| f.path == DLL || f.path == CONFIG)
        {
            return Err("Missing native 8K declaration".into());
        }
        return Ok(());
    };
    let [city] = cities else {
        return Err("Expected one native 8K city".into());
    };
    let env = city.environment;
    let expected = declaration("", env);
    if env == 0
        || city.width != 8192
        || city.height != 8192
        || ext["environment"] != env
        || ext["directory"] != "SimCity"
        || ext["dll"] != DLL
        || ext["config"] != CONFIG
        || !m.extensions.contains_key(crate::bundled::EXTENSION)
        || !m.extensions[crate::bundled::EXTENSION]["runtime"].is_null()
        || ext
            .get("destinations")
            .is_some_and(|v| v != &expected["destinations"])
    {
        return Err("Invalid native 8K runtime binding".into());
    }
    if ext.get("destinations").is_some() && !m.runtime.requires.iter().any(|r| r.id == EXTENSION) {
        return Err("Missing native 8K installer capability".into());
    }
    let config_hash = digest(ini(env).as_bytes());
    let contract = ext["contract"]
        .as_str()
        .ok_or("Missing native 8K contract")?;
    let mut dlls = m.files.iter().filter(|f| f.path == DLL);
    let dll = dlls.next().ok_or("Missing native 8K DLL")?;
    if dlls.next().is_some() || m.files.iter().filter(|f| f.path == CONFIG).count() != 1 {
        return Err("Ambiguous native 8K runtime members".into());
    }
    let hash = dll.sha256.as_str();
    for (name, hash) in [(DLL, hash), (CONFIG, config_hash.as_str())] {
        if !m.files.iter().any(|f| {
            f.path == name
                && f.kind == FileKind::Opaque
                && f.target == Target::None
                && f.role == "bundled-runtime"
                && f.sha256.as_str() == hash
        }) {
            return Err(format!(
                "Missing or untrusted native runtime member: {name}"
            ));
        }
    }
    match releases.pin(contract) {
        Ok(expected) if expected == hash => Ok(()),
        Ok(_) => Err(format!("Missing or untrusted native runtime member: {DLL}")),
        Err(error) => {
            // Never offer to override a pin, a revision collision or an unknown ABI.
            if !m.runtime.requires.iter().any(|r| {
                r.id == EXTENSION
                    && scmod::VersionRange::parse(&r.version).is_ok_and(|v| {
                        v.matches(
                            &semver::Version::parse(VERSION)
                                .expect("native capability version"),
                        )
                    })
            })
                || ext["destinations"] != expected["destinations"]
            {
                return Err(error);
            }
            let mut probe = releases.clone();
            probe.trust_release(contract, hash)?;
            let _ = releases.pending.set(ReleaseRequest {
                mod_id: m.id.clone(),
                contract: contract.into(),
                sha256: hash.into(),
            });
            Err(error)
        }
    }
}

/// Accept only genuine 32-bit x86 D3D9 provider DLLs (such as dgVoodoo2, DXVK,
/// or ReShade) for automatic preservation to OpenSCP-d3d9-backend.dll.
pub(crate) fn is_external_x86_d3d9_dll(bytes: &[u8]) -> bool {
    if bytes.len() < 0x100 || !bytes.starts_with(b"MZ") {
        return false;
    }
    let Some(pe_offset) = bytes
        .get(0x3c..0x40)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    else {
        return false;
    };
    if pe_offset < 0x40 || pe_offset > bytes.len().saturating_sub(24) {
        return false;
    }
    if bytes.get(pe_offset..pe_offset + 4) != Some(b"PE\0\0") {
        return false;
    }
    let machine = u16::from_le_bytes([bytes[pe_offset + 4], bytes[pe_offset + 5]]);
    let characteristics = u16::from_le_bytes([bytes[pe_offset + 22], bytes[pe_offset + 23]]);
    if machine != 0x014c || (characteristics & 0x2000) == 0 {
        return false;
    }
    let marker_utf16: Vec<u8> = "OpenSCP-map-runtime.ini"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    if bytes.windows(marker_utf16.len()).any(|w| w == marker_utf16.as_slice()) {
        return false;
    }
    bytes.windows(15).any(|w| w == b"Direct3DCreate9")
}

fn is_safe_backend_setting(value: &str) -> bool {
    if value.is_empty() || value.len() >= 96 {
        return false;
    }
    if value.eq_ignore_ascii_case("system") {
        return true;
    }
    !value.contains(['\\', '/', ':', '\n', '\r', '\0'])
        && !value.contains("..")
        && !value.eq_ignore_ascii_case("d3d9.dll")
}

fn valid_runtime_prefix(prefix: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    let Some(body) = prefix.strip_prefix("[runtime]\n").and_then(|s| s.strip_suffix('\n')) else {
        return false;
    };
    if body.is_empty() {
        return false;
    }
    let mut saw_log = false;
    let mut saw_backend = false;
    for line in body.split('\n') {
        if let Some(log) = line.strip_prefix("log=") {
            if saw_log || log.is_empty() || log.contains(['\n', '\r', '\0']) {
                return false;
            }
            saw_log = true;
        } else if let Some(backend) = line.strip_prefix("backend=") {
            if saw_backend || !is_safe_backend_setting(backend) {
                return false;
            }
            saw_backend = true;
        } else {
            return false;
        }
    }
    saw_log || saw_backend
}

// Preserve a developer's optional local log or backend setting when switching maps.
// Never overwrite unrelated INI content, including unknown sections.
pub(crate) fn switch_config(old: &[u8], new: &[u8]) -> Result<Vec<u8>, String> {
    let conflict = "Existing OpenSCP-map-runtime.ini has unknown settings";
    let text = std::str::from_utf8(old).map_err(|_| conflict)?;
    let normalized = text.replace("\r\n", "\n");
    let (prefix, map) = normalized.split_once("[map]\n").ok_or(conflict)?;
    if !valid_runtime_prefix(prefix) {
        return Err(conflict.into());
    }
    let mut lines = map.lines();
    let id = lines
        .next()
        .and_then(|s| s.strip_prefix("environment=0x"))
        .ok_or(conflict)?;
    if id.len() != 8
        || u32::from_str_radix(id, 16).unwrap_or(0) == 0
        || lines.next() != Some("width=8192")
        || lines.next().is_some()
    {
        return Err(conflict.into());
    }
    Ok([prefix.replace('\n', "\r\n").as_bytes(), new].concat())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approval_rejects_noncanonical_dates_and_revisions_before_mutating_trust() {
        let mut catalog = RuntimeCatalog::default();
        let hash = digest(b"approved separately by host");
        for tail in [
            "bad-r13", "2027-02-29-r13", "2027-1-01-r13", "2027-01-01-r013",
            "2027-01-01-r+13", "2027-01-01-r4294967296", "2027-01-01-r7-r13",
        ] {
            let id = format!("openscp.native-8k/{tail}");
            assert!(catalog.trust_release(&id, &hash).is_err(), "{tail}");
            assert!(catalog.pin(&id).is_err());
        }
        let id = "openscp.native-8k/2028-02-29-r13";
        assert!(catalog.trust_release(id, R11_DLL_SHA256).is_err());
        catalog.trust_release(id, &hash).unwrap();
        assert!(RuntimeCatalog::default().pin(id).is_err());
    }

    #[test]
    fn newer_trusted_releases_are_reused_without_pairwise_upgrade_rules() {
        let mut releases = RuntimeCatalog::default();
        let mut last = R8_DLL_SHA256.to_owned();
        for n in [20, 30, 100] {
            let contract = format!("openscp.native-8k/2027-01-01-r{n}");
            let hash = digest(contract.as_bytes());
            assert!(releases.keep_installed(&hash, &last).is_err());
            assert!(releases.pin(&contract).is_err());
            releases.trust_release(&contract, &hash).unwrap();
            assert_eq!(releases.pin(&contract).unwrap(), hash);
            assert!(releases.keep_installed(&hash, &last).unwrap());
            assert!(!releases.keep_installed(&last, &hash).unwrap());
            assert!(releases.keep_installed(&hash, SINGLE_MAP_SHA256).unwrap());
            assert!(
                releases
                    .trust_release(&contract, &digest(b"other"))
                    .is_err()
            );
            last = hash;
        }
    }
    #[test]
    fn preserving_one_existing_file_does_not_authorize_archives_or_other_bytes() {
        let local = digest(b"local contour build");
        let mut catalog = RuntimeCatalog::default();
        assert!(catalog.keep_installed(&local, R8_DLL_SHA256).is_err());
        assert_eq!(catalog.unknown_installed(), Some(local.as_str()));
        let mut switch = RuntimeCatalog::default();
        switch.replace_existing(&local);
        assert!(!switch.keep_installed(&local, R8_DLL_SHA256).unwrap());
        assert_eq!(
            switch
                .keep_installed(&digest(b"changed"), R8_DLL_SHA256)
                .unwrap_err(),
            "graphics_file_changed"
        );
        assert!(switch.keep_installed(R8_DLL_SHA256, &local).is_err());
        catalog.preserve_existing(&local);
        assert!(catalog.keep_installed(&local, R8_DLL_SHA256).unwrap());
        assert!(
            catalog
                .keep_installed(&digest(b"changed"), R8_DLL_SHA256)
                .is_err()
        );
        assert!(catalog.keep_installed(R8_DLL_SHA256, &local).is_err());
        assert!(
            !catalog
                .keep_installed(R7_DLL_SHA256, R8_DLL_SHA256)
                .unwrap()
        );
        assert!(
            RuntimeCatalog::default()
                .keep_installed(&local, R8_DLL_SHA256)
                .is_err()
        );
    }

    #[test]
    fn switching_keeps_local_logging_and_rejects_unknown_ini() {
        let log = "[runtime]\r\nlog=D:\\logs\\map.log\r\n";
        let old = format!("{log}{}", ini(0xd818b3a4));
        let new = ini(0xe11f2425);
        assert_eq!(
            switch_config(old.as_bytes(), new.as_bytes()).unwrap(),
            format!("{log}{new}").as_bytes()
        );
        let both = "[runtime]\r\nlog=D:\\logs\\map.log\r\nbackend=OpenSCP-d3d9-backend.dll\r\n";
        let old_both = format!("{both}{}", ini(0xd818b3a4));
        assert_eq!(
            switch_config(old_both.as_bytes(), new.as_bytes()).unwrap(),
            format!("{both}{new}").as_bytes()
        );
        let sys = "[runtime]\r\nbackend=system\r\n";
        assert_eq!(
            switch_config(format!("{sys}{}", ini(0xd818b3a4)).as_bytes(), new.as_bytes()).unwrap(),
            format!("{sys}{new}").as_bytes()
        );
        for other in [
            "[mod]\ncustom=true",
            "[map]\nenvironment=0x12345678\nwidth=8192\nextra=true",
            "[runtime]\nlog=x\n[other]\n[map]\nenvironment=0x12345678\nwidth=8192",
            "[runtime]\nbackend=../outside.dll\n[map]\nenvironment=0x12345678\nwidth=8192",
            "[runtime]\nbackend=d3d9.dll\n[map]\nenvironment=0x12345678\nwidth=8192",
            "[runtime]\nbackend=a.dll\nbackend=b.dll\n[map]\nenvironment=0x12345678\nwidth=8192",
        ] {
            assert!(switch_config(other.as_bytes(), new.as_bytes()).is_err());
        }
    }
    #[test]
    fn bindings_are_fixed_and_relative() {
        let ext = declaration("test", 1);
        assert_eq!(ext["destinations"]["dll"], "SimCity/d3d9.dll");
        assert_eq!(
            ext["destinations"]["config"],
            "SimCity/OpenSCP-map-runtime.ini"
        );
        assert_eq!(crate::capability_version(EXTENSION), Some("1.1.0"));
    }
}

#[cfg(test)]
pub(crate) fn keep_existing_runtime(old: &str, incoming: &str) -> Result<bool, String> {
    RuntimeCatalog::default().keep_installed(old, incoming)
}
#[cfg(test)]
mod contract_tests {
    use super::*;

    #[test]
    fn runtime_upgrades_never_downgrade_and_unknown_dlls_fail() {
        let hashes = [SINGLE_MAP_SHA256, DLL_SHA256, R7_DLL_SHA256, R8_DLL_SHA256, R9_DLL_SHA256, R10_DLL_SHA256, R11_DLL_SHA256, R12_DLL_SHA256];
        for (old, a) in hashes.iter().enumerate() {
            for (new, b) in hashes.iter().enumerate() {
                assert_eq!(keep_existing_runtime(a, b).unwrap(), old >= new);
            }
            assert!(keep_existing_runtime("unknown", a).is_err());
            assert!(keep_existing_runtime(a, "unknown").is_err());
        }
        assert!(!RuntimeCatalog::default().chain_backend("external", R11_DLL_SHA256));
        assert!(RuntimeCatalog::default().chain_backend("external", R12_DLL_SHA256));
    }

    #[test]
    fn contracts_pin_each_runtime_and_reject_cross_version_or_unknown_dlls() {
        let city = City {
            environment: 1,
            width: 8192,
            height: 8192,
        };
        for (contract, hash) in [
            ("openscp.native-8k/2026-12-10-r5", SINGLE_MAP_SHA256),
            ("openscp.native-8k/2026-12-10-r6", DLL_SHA256),
            ("openscp.native-8k/2026-12-11-r7", R7_DLL_SHA256),
            ("openscp.native-8k/2026-12-11-r8", R8_DLL_SHA256),
            ("openscp.native-8k/2026-12-13-r9", R9_DLL_SHA256),
            ("openscp.native-8k/2026-12-13-r10", R10_DLL_SHA256),
            ("openscp.native-8k/2026-12-13-r11", R11_DLL_SHA256),
            ("openscp.native-8k/2026-12-14-r12", R12_DLL_SHA256),
        ] {
            let mut manifest: Manifest = serde_json::from_value(json!({
                "format":"openscp.distribution", "format_version":1,
                "id":"org.example.native", "version":"1.0.0", "name":{},
                "content_kinds":["map"],
                "runtime":{"game":{"id":"simcity-2013","platforms":["windows-x86"],"build_ids":[],"required_products":["base"]},
                    "requires":[{"id":EXTENSION,"version":">=1.0.0 <2.0.0"}]},
                "files":[
                    {"path":DLL,"sha256":hash,"size":1,"kind":"opaque","target":"none","role":"bundled-runtime"},
                    {"path":CONFIG,"sha256":digest(ini(1).as_bytes()),"size":1,"kind":"opaque","target":"none","role":"bundled-runtime"}
                ],
                "extensions":{EXTENSION:declaration(contract,1),crate::bundled::EXTENSION:{"runtime":null}}
            })).unwrap();
            assert!(
                validate(&manifest, std::slice::from_ref(&city)).is_ok(),
                "{contract}"
            );
            for index in [0, 1] {
                let mut duplicate = manifest.clone();
                duplicate.files.push(manifest.files[index].clone());
                assert!(validate(&duplicate, std::slice::from_ref(&city)).is_err());
            }
            for wrong in [
                DLL_SHA256,
                SINGLE_MAP_SHA256,
                R7_DLL_SHA256,
                R8_DLL_SHA256,
                R9_DLL_SHA256,
                R10_DLL_SHA256, R11_DLL_SHA256, R12_DLL_SHA256,
                &"0".repeat(64),
            ] {
                if wrong == hash {
                    continue;
                }
                manifest.files[0].sha256 = wrong.to_owned().try_into().unwrap();
                assert!(validate(&manifest, std::slice::from_ref(&city)).is_err());
            }
            manifest.files[0].sha256 = hash.to_owned().try_into().unwrap();
            manifest.extensions.get_mut(EXTENSION).unwrap()["contract"] = json!("unknown");
            assert!(validate(&manifest, std::slice::from_ref(&city)).is_err());
            if hash == R8_DLL_SHA256 {
                let mut catalog = RuntimeCatalog::default();
                for rev in [20, 30] {
                    let next = format!("openscp.native-8k/2027-01-01-r{rev}");
                    let fingerprint = digest(next.as_bytes());
                    manifest.extensions.get_mut(EXTENSION).unwrap()["contract"] = json!(next);
                    manifest.files[0].sha256 = fingerprint.clone().try_into().unwrap();
                    let cities = std::slice::from_ref(&city);
                    assert!(validate_with(&manifest, cities, &catalog).is_err());
                    let request = catalog.pending().unwrap().clone();
                    assert_eq!(request.contract, next);
                    assert_eq!(request.sha256, fingerprint);
                    assert!(catalog.pin(&next).is_err());
                    catalog.trust_release(&next, &fingerprint).unwrap();
                    catalog.pending.take();
                    validate_with(&manifest, cities, &catalog).unwrap();
                    manifest.files[0].sha256 = digest(b"tampered").try_into().unwrap();
                    assert!(validate_with(&manifest, cities, &catalog).is_err());
                    assert!(catalog.pending().is_none());
                }
            }
        }
    }
}
