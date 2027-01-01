//! One model turn. Transport, credentials and the decision to run a tool stay with the host.
use super::{LLM_VERSION, ToolCall, ToolError, ToolResult, ToolSchema, ToolSpec, bounded, parse};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelCapabilities {
    pub tools: bool,
    pub structured_output: bool,
    pub streaming: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "camelCase", deny_unknown_fields)]
pub enum ModelMessage {
    System { text: String },
    User { text: String },
    Assistant { response: ModelResponse },
    Tool { result: ToolResult },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelRequest {
    pub version: u32,
    pub model: String,
    pub messages: Vec<ModelMessage>,
    #[serde(default)]
    pub tools: Vec<ToolSpec>,
    #[serde(default)]
    pub response_schema: Option<ToolSchema>,
    #[serde(default)]
    pub stream: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelResponse {
    pub text: String,
    #[serde(default)]
    pub calls: Vec<ToolCall>,
    #[serde(default)]
    pub structured: Option<Value>,
    #[serde(default)]
    pub usage: Option<ModelUsage>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

/// Adapters keep credentials private. Deltas are provisional text only, never executable calls.
pub trait ModelProvider {
    fn capabilities(&self, model: &str) -> ModelCapabilities;
    fn complete(
        &self,
        request: &ModelRequest,
        on_text: &mut dyn FnMut(&str) -> Result<(), ToolError>,
    ) -> Result<ModelResponse, ToolError>;
}

impl ModelRequest {
    /// Parse an untrusted JSON envelope. Capability checks run at invocation time.
    pub fn parse(bytes: &[u8]) -> Result<Self, ToolError> {
        let request: Self = parse(bytes)?;
        request.validate()?;
        Ok(request)
    }

    fn validate(&self) -> Result<(), ToolError> {
        bounded(self)?;
        if self.version != LLM_VERSION {
            return Err(ToolError::UnsupportedVersion);
        }
        if self.model.trim().is_empty() || self.messages.is_empty() {
            return Err(ToolError::InvalidMessage);
        }
        // Earlier turns can reference tools no longer granted. Check their wire shape
        // without granting access or replaying a past call.
        for message in &self.messages {
            match message {
                ModelMessage::Tool { result } => result.validate()?,
                ModelMessage::Assistant { response } => {
                    for call in &response.calls {
                        call.validate()?;
                    }
                }
                _ => {}
            }
        }
        let mut names = BTreeSet::new();
        for tool in &self.tools {
            tool.validate()?;
            if !names.insert(tool.wire_name()) {
                return Err(ToolError::DuplicateTool);
            }
        }
        if let Some(schema) = &self.response_schema {
            schema.validate()?;
        }
        Ok(())
    }

    /// Validate one complete exchange. Never execute calls or choose a subsequent turn.
    pub fn invoke(
        &self,
        provider: &dyn ModelProvider,
        mut on_text: impl FnMut(&str) -> Result<(), ToolError>,
    ) -> Result<ModelResponse, ToolError> {
        self.validate()?;
        let caps = provider.capabilities(&self.model);
        if (!self.tools.is_empty() && !caps.tools)
            || (self.response_schema.is_some() && !caps.structured_output)
            || (self.stream && !caps.streaming)
        {
            return Err(ToolError::UnsupportedCapability);
        }
        let mut remaining = super::MAX_TOOL_BYTES;
        let mut stream_status = Ok(());
        let response = provider.complete(self, &mut |text| {
            stream_status.clone()?;
            stream_status = if !self.stream {
                Err(ToolError::UnsupportedCapability)
            } else if let Some(left) = remaining.checked_sub(text.len()) {
                remaining = left;
                on_text(text)
            } else {
                Err(ToolError::LimitExceeded)
            };
            stream_status.clone()
        });
        stream_status?;
        let response = response?;
        response.validate(self)?;
        Ok(response)
    }
}

impl ModelResponse {
    pub fn parse(bytes: &[u8], request: &ModelRequest) -> Result<Self, ToolError> {
        request.validate()?;
        let response: Self = parse(bytes)?;
        response.validate(request)?;
        Ok(response)
    }

    fn validate(&self, request: &ModelRequest) -> Result<(), ToolError> {
        bounded(self)?;
        let mut seen = BTreeSet::new();
        for call in &self.calls {
            if !seen.insert(&call.call_id) {
                return Err(ToolError::InvalidMessage);
            }
            let spec = request
                .tools
                .iter()
                .find(|s| s.id == call.id && s.major == call.major)
                .ok_or(ToolError::UnknownTool)?;
            call.check_input(spec)?;
        }
        match (&request.response_schema, &self.structured) {
            (Some(schema), Some(data)) => schema
                .check(data)
                .map_err(|path| ToolError::InvalidOutput { path }),
            (None, None) => Ok(()),
            (Some(_), None) if !self.calls.is_empty() => Ok(()),
            _ => Err(ToolError::InvalidOutput { path: "$".into() }),
        }
    }
}
