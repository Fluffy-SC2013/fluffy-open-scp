//! Fixed, installation-relative bindings for the verified single-city runtime.
//! The archive never chooses a filesystem path or supplies arbitrary DLL code.
use crate::{digest, runtime_contract::City};
use scmod::manifest::{FileKind, Manifest, Target};
use serde_json::{Value, json};

pub const EXTENSION: &str = "org.openscp.native-8k";
pub const VERSION: &str = "1.0.0";
pub const DLL: &str = "payload/runtime/d3d9.dll";
pub const CONFIG: &str = "payload/runtime/OpenSCP-map-runtime.ini";
pub const DLL_SHA256: &str = "d86c17de31f0c8db54900eb7721e0e34b52ba7d42ec7e8817182515db6a390af";
pub(crate) const SINGLE_MAP_SHA256: &str = "efbb0bd22e2fc1eec9a5d55648b078ba52fd398d40a2f9b43a84310eb763e8c0";
pub(crate) const MEMBERS: [(&str, &str); 2] = [
    (DLL, "SimCity/d3d9.dll"),
    (CONFIG, "SimCity/OpenSCP-map-runtime.ini"),
];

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
    let Some(ext) = m.extensions.get(EXTENSION) else {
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
    let hash = match ext["contract"].as_str() {
        Some("openscp.native-8k/2026-12-10-r6") => DLL_SHA256,
        Some("openscp.native-8k/2026-12-10-r5") => SINGLE_MAP_SHA256,
        _ => return Err("Unsupported native 8K contract".into()),
    };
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
    Ok(())
}

// Preserve a developer's optional local log destination when switching maps.
// Never overwrite unrelated INI content, including unknown sections.
pub(crate) fn switch_config(old: &[u8], new: &[u8]) -> Result<Vec<u8>, String> {
    let conflict = "Existing OpenSCP-map-runtime.ini has unknown settings";
    let text = std::str::from_utf8(old).map_err(|_| conflict)?;
    let normalized = text.replace("\r\n", "\n");
    let (prefix, map) = normalized.split_once("[map]\n").ok_or(conflict)?;
    if !prefix.is_empty()
        && !prefix
            .strip_prefix("[runtime]\nlog=")
            .and_then(|s| s.strip_suffix('\n'))
            .is_some_and(|s| !s.contains(['\n', '\r', '\0']))
    {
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
    fn switching_keeps_local_logging_and_rejects_unknown_ini() {
        let log = "[runtime]\r\nlog=D:\\logs\\map.log\r\n";
        let old = format!("{log}{}", ini(0xd818b3a4));
        let new = ini(0xe11f2425);
        assert_eq!(
            switch_config(old.as_bytes(), new.as_bytes()).unwrap(),
            format!("{log}{new}").as_bytes()
        );
        for other in [
            "[mod]\ncustom=true",
            "[map]\nenvironment=0x12345678\nwidth=8192\nextra=true",
            "[runtime]\nlog=x\n[other]\n[map]\nenvironment=0x12345678\nwidth=8192",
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
        assert_eq!(crate::capability_version(EXTENSION), Some("1.0.0"));
    }
}
