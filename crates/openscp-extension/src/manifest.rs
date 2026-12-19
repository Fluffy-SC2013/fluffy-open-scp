//! Pure manifest parsing and independently evaluated command availability.
use crate::{Error, MAX_MANIFEST_BYTES, unique::Unique};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Display text, with optional locale-specific translations.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Text {
    /// A language-neutral label.
    Plain(String),
    /// Locale to translated label.
    Localized(BTreeMap<String, String>),
}
impl Text {
    /// Exact locale, language prefix, English, then deterministic first translation.
    pub fn resolve(&self, locale: &str) -> &str {
        match self {
            Self::Plain(s) => s,
            Self::Localized(values) => {
                let language = locale.split('-').next().unwrap_or(locale);
                values
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(locale))
                    .or_else(|| {
                        values
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case(language))
                    })
                    .or_else(|| values.iter().find(|(k, _)| k.eq_ignore_ascii_case("en-US")))
                    .or_else(|| values.iter().next())
                    .map(|(_, s)| s.as_str())
                    .unwrap_or("")
            }
        }
    }
    fn valid(&self) -> bool {
        match self {
            Self::Plain(s) => !s.trim().is_empty(),
            Self::Localized(v) => {
                !v.is_empty() && v.iter().all(|(k, s)| !k.is_empty() && !s.trim().is_empty())
            }
        }
    }
}

/// An existing command-line tool. Unknown execution fields disable the command.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Exec {
    /// Literal executable name or path, never a shell expression.
    pub program: String,
    /// Each item is one argv argument, including paths containing spaces.
    #[serde(default)]
    pub args: Vec<String>,
    /// Only a supported whole-item directory placeholder is accepted.
    pub cwd: Option<String>,
    /// Bounded process execution deadline, default 300 seconds.
    pub timeout_seconds: Option<u64>,
    /// Preserved so old hosts never silently ignore new execution semantics.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A parsed execution entry; transports other than CLI remain declarations only.
#[derive(Debug, Clone)]
pub enum Entry {
    /// Existing CLI declaration.
    Exec(Exec),
    /// Known future transport whose payload is preserved without execution.
    External {
        /// Transport name.
        kind: String,
        /// Original declaration.
        declaration: Value,
    },
    /// No v1 entry: preserve the command but leave it disabled.
    Unsupported,
}

/// A command contributed by an extension.
#[derive(Debug, Clone)]
pub struct Command {
    /// Extension-local identity.
    pub id: String,
    /// Display title.
    pub title: Text,
    /// Required capability major versions.
    pub requires: Vec<String>,
    /// Optional result path relative to a fresh task directory.
    pub result_file: Option<String>,
    /// Parsed execution declaration.
    pub entry: Entry,
    /// Original fields, including unknown optional metadata.
    pub raw: Value,
}

/// Immutable identity and preserved extension declarations.
#[derive(Debug, Clone)]
pub struct Manifest {
    /// Stable namespaced extension identity.
    pub id: String,
    /// Display name.
    pub name: Text,
    /// Plugin version, independent from manifest/transport/capability versions.
    pub version: semver::Version,
    /// Extension-wide required capability versions.
    pub requires: Vec<String>,
    /// Independently enabled or disabled commands, in author order.
    pub commands: Vec<Command>,
    /// Entire input tree, preserving unknown optional fields.
    pub raw: Value,
}

/// Availability is a host-specific observation, not an execution authorization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    /// The CLI contract can be planned with the supplied features.
    Available,
    /// A stable reason and optional detail for host-localized presentation.
    Disabled {
        /// Reason key.
        code: &'static str,
        /// Unsupported feature or entry.
        detail: String,
    },
}

fn invalid(s: impl Into<String>) -> Error {
    Error::InvalidManifest(s.into())
}
fn field<T: serde::de::DeserializeOwned>(v: &Value, key: &str) -> Result<T, Error> {
    serde_json::from_value(
        v.get(key)
            .cloned()
            .ok_or_else(|| invalid(format!("missing {key}")))?,
    )
    .map_err(|e| invalid(format!("{key}: {e}")))
}
fn requirements(v: &Value) -> Result<Vec<String>, Error> {
    let r: Vec<String> = match v.get("requires") {
        Some(_) => field(v, "requires")?,
        None => vec![],
    };
    if r.len() > 256 {
        return Err(Error::LimitExceeded);
    }
    for s in &r {
        let Some((name, major)) = s.rsplit_once('@') else {
            return Err(invalid("invalid feature"));
        };
        if !identity(name) || major.parse::<u32>().ok().filter(|n| *n > 0).is_none() {
            return Err(invalid(format!("invalid feature: {s}")));
        }
    }
    Ok(r)
}
fn segment(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
pub(crate) fn identity(s: &str) -> bool {
    s.len() <= 255 && s.contains('.') && s.split('.').all(segment)
}
fn command_id(s: &str) -> bool {
    s.len() <= 64
        && s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}
fn disabled(code: &'static str, detail: impl Into<String>) -> Availability {
    Availability::Disabled {
        code,
        detail: detail.into(),
    }
}

impl Manifest {
    /// Parse bounded JSON, rejecting duplicate keys recursively and invalid v1 shapes.
    /// Unknown optional metadata is retained in `raw`; no code or I/O is performed.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(Error::LimitExceeded);
        }
        let raw = serde_json::from_slice::<Unique>(bytes)
            .map_err(|e| invalid(e.to_string()))?
            .0;
        let major: u64 = field(&raw, "manifestVersion")?;
        if major != 1 {
            return Err(Error::UnsupportedManifest(major));
        }
        let id: String = field(&raw, "id")?;
        let name: Text = field(&raw, "name")?;
        let version: String = field(&raw, "version")?;
        if !identity(&id) || !name.valid() {
            return Err(invalid("invalid identity or name"));
        }
        let version = version.parse().map_err(|_| invalid("invalid SemVer"))?;
        let requires = requirements(&raw)?;
        let values: Vec<Value> = field(&raw, "commands")?;
        if values.is_empty() || values.len() > 256 {
            return Err(Error::LimitExceeded);
        }
        if raw.get("adapters").is_some_and(|v| !v.is_object()) {
            return Err(invalid("invalid adapters"));
        }
        let mut ids = BTreeSet::new();
        let mut commands = Vec::new();
        for value in values {
            let id: String = field(&value, "id")?;
            let title: Text = field(&value, "title")?;
            if !command_id(&id) || !ids.insert(id.clone()) || !title.valid() {
                return Err(invalid("invalid/duplicate command identity or title"));
            }
            let requires = requirements(&value)?;
            let result_file: Option<String> = value
                .get("resultFile")
                .map(|_| field(&value, "resultFile"))
                .transpose()?;
            let entries: Vec<_> = ["exec", "mcp", "rpc"]
                .into_iter()
                .filter(|k| value.get(k).is_some())
                .collect();
            if entries.len() > 1 {
                return Err(Error::InvalidCommand(id));
            }
            let entry = match entries.first().copied() {
                Some("exec") => {
                    let exec: Exec = field(&value, "exec")?;
                    if exec.program.is_empty()
                        || exec.program.contains('\0')
                        || exec.args.len() > 256
                        || exec.args.iter().any(|s| s.contains('\0'))
                        || !(1..=86400).contains(&exec.timeout_seconds.unwrap_or(300))
                    {
                        return Err(Error::InvalidCommand(id));
                    }
                    Entry::Exec(exec)
                }
                Some(kind) => {
                    let declaration = value[kind].clone();
                    if !declaration.is_object() {
                        return Err(Error::InvalidCommand(id));
                    }
                    Entry::External {
                        kind: kind.to_owned(),
                        declaration,
                    }
                }
                None => Entry::Unsupported,
            };
            commands.push(Command {
                id,
                title,
                requires,
                result_file,
                entry,
                raw: value,
            });
        }
        Ok(Self {
            id,
            name,
            version,
            requires,
            commands,
            raw,
        })
    }

    /// Evaluate one command without disabling unrelated commands.
    /// CLI is the only implemented handler, regardless of caller-advertised features.
    pub fn availability(&self, command: &Command, features: &[&str]) -> Availability {
        for feature in self.requires.iter().chain(&command.requires) {
            if !features.contains(&feature.as_str()) {
                return disabled("extension.missing_feature", feature);
            }
        }
        if !features.contains(&"core.command@1") {
            return disabled("extension.missing_feature", "core.command@1");
        }
        match &command.entry {
            Entry::Exec(exec) => {
                if let Some(key) = exec.extra.keys().next() {
                    return disabled("extension.unknown_execution_field", key);
                }
                if exec.program.contains("${") {
                    return disabled("extension.invalid_placeholder", &exec.program);
                }
                for arg in &exec.args {
                    if arg.contains("${")
                        && !matches!(
                            arg.as_str(),
                            "${projectDir}" | "${taskDir}" | "${extensionDir}"
                        )
                    {
                        return disabled("extension.invalid_placeholder", arg);
                    }
                }
                if let Some(cwd) = &exec.cwd
                    && !matches!(
                        cwd.as_str(),
                        "${projectDir}" | "${taskDir}" | "${extensionDir}"
                    )
                {
                    return disabled("extension.invalid_placeholder", cwd);
                }
                if let Some(file) = &command.result_file
                    && (!command.requires.iter().any(|s| s == "core.result-file@1")
                        || !safe_relative(file))
                {
                    return disabled("extension.invalid_result_file", file);
                }
                Availability::Available
            }
            Entry::External { kind, .. } => disabled("extension.unsupported_handler", kind),
            Entry::Unsupported => disabled("extension.unsupported_handler", "unknown"),
        }
    }
}

pub(crate) fn safe_relative(s: &str) -> bool {
    !s.is_empty()
        && !s.contains(['\\', ':', '\0'])
        && s.split('/').all(|p| !p.is_empty() && p != "." && p != "..")
}
