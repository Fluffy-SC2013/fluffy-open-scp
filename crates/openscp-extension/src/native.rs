//! Data-only, per-launch requests. A document cannot grant access to an adapter.
use crate::{Error, manifest::identity, unique::Unique};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeCapabilityRequest {
    pub major: u32,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub options: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct NativeProfile {
    format: String,
    capabilities: BTreeMap<String, NativeCapabilityRequest>,
}

impl NativeProfile {
    pub fn capabilities(&self) -> &BTreeMap<String, NativeCapabilityRequest> {
        &self.capabilities
    }
    /// Validate the envelope before catalog lookup. Unknown capabilities are
    /// retained for per-item diagnostics and round trips by newer hosts.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        fn bounded(v: &Value, depth: usize) -> bool {
            match v {
                Value::Object(m) => depth <= 8 && m.values().all(|v| bounded(v, depth + 1)),
                Value::Array(a) => depth <= 8 && a.iter().all(|v| bounded(v, depth + 1)),
                _ => true,
            }
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            format: String,
            capabilities: BTreeMap<String, NativeCapabilityRequest>,
        }
        let invalid = |e: serde_json::Error| Error::InvalidManifest(e.to_string());
        if bytes.len() > 65536 {
            return Err(Error::LimitExceeded);
        }
        let Unique(v) = serde_json::from_slice(bytes).map_err(invalid)?;
        if !bounded(&v, 1) {
            return Err(Error::LimitExceeded);
        }
        let doc: Wire = serde_json::from_value(v).map_err(invalid)?;
        if doc.format != "openscp.native/1" {
            return Err(Error::InvalidManifest("format".into()));
        }
        if doc.capabilities.len() > 256 {
            return Err(Error::LimitExceeded);
        }
        for (id, r) in &doc.capabilities {
            if !identity(id) || r.major == 0 {
                return Err(Error::InvalidManifest(format!("capabilities.{id}")));
            }
            if r.options.len() > 32 {
                return Err(Error::LimitExceeded);
            }
        }
        Ok(Self {
            format: doc.format,
            capabilities: doc.capabilities,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_native_envelope() {
        for body in [
            r#"{"a.b":{"major":0}}"#,
            r#"{"traffic.*":{"major":1}}"#,
            r#"{"a.b":{"major":1,"owner":"host"}}"#,
            r#"{"a.b":{"major":1,"options":{"v":1,"v":2}}}"#,
            r#"{"a.b":{"major":1},"a.b":{"major":2}}"#,
            r#"{"a.b":{"major":1,"options":{"n":[[[[[0]]]]]}}}"#,
        ] {
            let raw = format!(r#"{{"format":"openscp.native/1","capabilities":{body}}}"#);
            assert!(NativeProfile::parse(raw.as_bytes()).is_err(), "{raw}");
        }
        assert!(NativeProfile::parse(&[b' '; 65537]).is_err());
        assert!(
            NativeProfile::parse(br#"{"format":"openscp.native/2","capabilities":{}}"#).is_err()
        );
    }
}
