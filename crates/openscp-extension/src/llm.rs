//! Provider-independent messages. These values never carry host authority.
mod model;
mod schema;
pub use model::*;
pub use schema::ToolSchema;

use crate::{Text, manifest::identity, unique::Unique};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

/// Independent of the tool's semantic major and any transport version.
pub const LLM_VERSION: u32 = 1;
/// Language-independent wire contracts. Tool input and output schemas travel with each descriptor.
pub const LLM_SCHEMA: &str = include_str!("../schema/llm-v1.schema.json");
pub const MAX_TOOL_BYTES: usize = 256 * 1024;

/// Explicit, non-hierarchical effects. A build grant never implies deployment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolEffect {
    Read,
    Draft,
    Write,
    Build,
    Deploy,
}

/// Machine-readable failures. Only expose safe domain codes to the model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "code", rename_all = "snake_case", deny_unknown_fields)]
#[error("{self:?}")]
pub enum ToolError {
    InvalidMessage,
    LimitExceeded,
    UnsupportedVersion,
    InvalidSpec,
    DuplicateTool,
    UnknownTool,
    Unauthorized,
    StaleRevision,
    InvalidInput { path: String },
    InvalidOutput { path: String },
    Cancelled,
    TimedOut,
    HandlerPanicked,
    UnsupportedCapability,
    Failed { reason: String },
}

/// Parse an outer tool transport message before extracting arguments. Retain the
/// same byte bound and recursive duplicate-key rejection as the typed envelopes.
pub fn parse_tool_message(bytes: &[u8]) -> Result<Value, ToolError> {
    if bytes.len() > MAX_TOOL_BYTES {
        return Err(ToolError::LimitExceeded);
    }
    let Unique(value) = serde_json::from_slice(bytes).map_err(|_| ToolError::InvalidMessage)?;
    Ok(value)
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, ToolError> {
    serde_json::from_value(parse_tool_message(bytes)?).map_err(|_| ToolError::InvalidMessage)
}

pub(crate) fn bounded(value: &impl Serialize) -> Result<(), ToolError> {
    if serde_json::to_vec(value)
        .map_err(|_| ToolError::InvalidMessage)?
        .len()
        > MAX_TOOL_BYTES
    {
        return Err(ToolError::LimitExceeded);
    }
    Ok(())
}

fn valid_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
}

/// Transport-neutral tool descriptor. Both schemas describe closed JSON objects.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolSpec {
    pub id: String,
    pub major: u32,
    pub description: Text,
    pub effect: ToolEffect,
    pub input_schema: ToolSchema,
    pub output_schema: ToolSchema,
}

impl ToolSpec {
    pub fn parse(bytes: &[u8]) -> Result<Self, ToolError> {
        let spec: Self = parse(bytes)?;
        spec.validate()?;
        Ok(spec)
    }

    pub fn validate(&self) -> Result<(), ToolError> {
        bounded(self)?;
        if !identity(&self.id)
            || self.major == 0
            || self.wire_name().len() > 64
            || self.description.resolve("en-US").trim().is_empty()
            || self.description.resolve("zh-CN").trim().is_empty()
        {
            return Err(ToolError::InvalidSpec);
        }
        self.input_schema.validate()?;
        self.output_schema.validate()
    }

    /// IDs contain no underscores, so this mapping is injective across tool majors.
    pub fn wire_name(&self) -> String {
        format!("{}_v{}", self.id.replace('.', "_"), self.major)
    }

    /// Resolve presentation text at discovery time, never at registration time.
    pub fn descriptor(&self, locale: &str) -> Value {
        serde_json::json!({
            "name": self.wire_name(), "description": self.description.resolve(locale),
            "inputSchema": self.input_schema, "outputSchema": self.output_schema
        })
    }
}

/// Untrusted invocation. The host supplies the actual scope and revision separately.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolCall {
    pub version: u32,
    pub call_id: String,
    pub id: String,
    pub major: u32,
    pub scope: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    pub arguments: Value,
}

impl ToolCall {
    /// Convert a provider's argument string without losing duplicate keys.
    /// Scope and revision come from the host, never from model arguments.
    pub fn from_arguments(
        spec: &ToolSpec,
        call_id: &str,
        scope: &str,
        revision: Option<&str>,
        bytes: &[u8],
    ) -> Result<Self, ToolError> {
        let call = Self {
            version: LLM_VERSION,
            call_id: call_id.into(),
            id: spec.id.clone(),
            major: spec.major,
            scope: scope.into(),
            revision: revision.map(str::to_owned),
            arguments: parse(bytes)?,
        };
        call.check_input(spec)?;
        Ok(call)
    }

    /// Validate opaque context handles before granting access.
    pub fn valid_context(scope: &str, revision: Option<&str>) -> bool {
        valid_token(scope) && revision.is_none_or(valid_token)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, ToolError> {
        let call: Self = parse(bytes)?;
        call.validate()?;
        Ok(call)
    }

    pub fn validate(&self) -> Result<(), ToolError> {
        bounded(self)?;
        if self.version != LLM_VERSION || self.major == 0 {
            return Err(ToolError::UnsupportedVersion);
        }
        if !valid_token(&self.call_id)
            || !identity(&self.id)
            || !Self::valid_context(&self.scope, self.revision.as_deref())
            || !self.arguments.is_object()
        {
            return Err(ToolError::InvalidMessage);
        }
        Ok(())
    }

    pub fn check_input(&self, spec: &ToolSpec) -> Result<(), ToolError> {
        self.validate()?;
        if self.id != spec.id || self.major != spec.major {
            return Err(ToolError::UnknownTool);
        }
        spec.input_schema
            .check(&self.arguments)
            .map_err(|path| ToolError::InvalidInput { path })
    }
}

/// Only opaque host-managed artifact handles belong here. No filesystem paths.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolOutput {
    pub data: Value,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub artifacts: Vec<String>,
}

impl ToolOutput {
    pub fn new(data: Value) -> Self {
        Self {
            data,
            warnings: vec![],
            artifacts: vec![],
        }
    }

    fn validate_fields(&self) -> Result<(), ToolError> {
        if !self.data.is_object() {
            return Err(ToolError::InvalidOutput {
                path: "$.data".into(),
            });
        }
        if self
            .artifacts
            .iter()
            .chain(&self.warnings)
            .any(|s| !valid_token(s))
        {
            return Err(ToolError::InvalidOutput { path: "$".into() });
        }
        Ok(())
    }

    pub fn validate(&self, spec: &ToolSpec) -> Result<(), ToolError> {
        bounded(self)?;
        self.validate_fields()?;
        spec.output_schema
            .check(&self.data)
            .map_err(|path| ToolError::InvalidOutput { path })
    }
}

/// Serializable receipt, including failures, correlated with one request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolResult {
    pub version: u32,
    pub call_id: String,
    pub outcome: Result<ToolOutput, ToolError>,
}

impl ToolResult {
    /// Validate a remote receipt against the original call, including output and correlation.
    pub fn parse(bytes: &[u8], call: &ToolCall, spec: &ToolSpec) -> Result<Self, ToolError> {
        spec.validate()?;
        call.check_input(spec)?;
        let result: Self = parse(bytes)?;
        result.validate()?;
        if result.call_id != call.call_id {
            return Err(ToolError::InvalidMessage);
        }
        if let Ok(output) = &result.outcome {
            output.validate(spec)?;
        }
        Ok(result)
    }

    /// Reject oversize receipts and raw diagnostics accidentally used as error codes.
    pub fn validate(&self) -> Result<(), ToolError> {
        bounded(self)?;
        if self.version != LLM_VERSION || !valid_token(&self.call_id) {
            return Err(ToolError::InvalidMessage);
        }
        if let Ok(output) = &self.outcome {
            output.validate_fields()?;
        }
        if let Err(ToolError::Failed { reason }) = &self.outcome
            && !valid_token(reason)
        {
            return Err(ToolError::InvalidOutput {
                path: "$.reason".into(),
            });
        }
        Ok(())
    }
}
