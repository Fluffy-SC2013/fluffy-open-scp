//! Local, explicit dispatch. No global catalog, executable discovery or network access.
use openscp_extension::{
    LLM_VERSION, ToolCall, ToolEffect, ToolError, ToolOutput, ToolResult, ToolSpec,
};
use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

/// A trusted in-process implementation. Check cancellation before irreversible work.
/// Recheck the live revision in the host's write transaction.
pub trait ToolExecutor: Send + Sync {
    /// Return only data suitable for the caller. Keep raw diagnostics in host logs.
    fn execute(&self, context: &ToolContext<'_>, call: &ToolCall) -> Result<ToolOutput, ToolError>;
}

impl<F> ToolExecutor for F
where
    F: Fn(&ToolContext<'_>, &ToolCall) -> Result<ToolOutput, ToolError> + Send + Sync,
{
    fn execute(&self, context: &ToolContext<'_>, call: &ToolCall) -> Result<ToolOutput, ToolError> {
        self(context, call)
    }
}

struct Binding {
    spec: ToolSpec,
    handler: Box<dyn ToolExecutor>,
}

/// Host-owned registrations. Immutable while any authorized context borrows them.
#[derive(Default)]
pub struct ToolRegistry {
    entries: BTreeMap<(String, u32), Binding>,
}

impl ToolRegistry {
    /// Install one implementation for exactly one major. Never replace a handler implicitly.
    pub fn register(
        &mut self,
        spec: ToolSpec,
        handler: impl ToolExecutor + 'static,
    ) -> Result<(), ToolError> {
        spec.validate()?;
        match self.entries.entry((spec.id.clone(), spec.major)) {
            Entry::Occupied(_) => Err(ToolError::DuplicateTool),
            Entry::Vacant(entry) => {
                entry.insert(Binding {
                    spec,
                    handler: Box::new(handler),
                });
                Ok(())
            }
        }
    }

    /// Unfiltered host inventory. Use ToolContext::list for a model.
    pub fn inventory(&self) -> impl Iterator<Item = &ToolSpec> {
        self.entries.values().map(|entry| &entry.spec)
    }

    /// Begin a deny-all scope. Neither the registry nor its grants are deserializable.
    pub fn context<'a>(
        &'a self,
        scope: &'a str,
        revision: Option<&'a str>,
        deadline: Instant,
    ) -> ToolContext<'a> {
        ToolContext {
            registry: self,
            scope,
            revision,
            deadline,
            grants: BTreeSet::new(),
            cancelled: AtomicBool::new(false),
        }
    }
}

/// One host-authorized execution scope. Grant independently for every project and revision.
pub struct ToolContext<'a> {
    registry: &'a ToolRegistry,
    scope: &'a str,
    revision: Option<&'a str>,
    grants: BTreeSet<(String, u32)>,
    deadline: Instant,
    cancelled: AtomicBool,
}

impl ToolContext<'_> {
    /// Approve an exact binding after host policy checks. Effects never imply each other.
    pub fn grant(&mut self, id: &str, major: u32, expected: ToolEffect) -> Result<(), ToolError> {
        self.checkpoint()?;
        if !ToolCall::valid_context(self.scope, self.revision) {
            return Err(ToolError::InvalidMessage);
        }
        let key = (id.to_owned(), major);
        let entry = self
            .registry
            .entries
            .get(&key)
            .ok_or(ToolError::UnknownTool)?;
        if entry.spec.effect != expected {
            return Err(ToolError::Unauthorized);
        }
        if matches!(
            expected,
            ToolEffect::Write | ToolEffect::Build | ToolEffect::Deploy
        ) && self.revision.is_none()
        {
            return Err(ToolError::StaleRevision);
        }
        self.grants.insert(key);
        Ok(())
    }

    /// Withdraw access immediately between calls.
    pub fn revoke(&mut self, id: &str, major: u32) -> bool {
        self.grants.remove(&(id.to_owned(), major))
    }

    /// Sorted by (ID, major). Closed scopes advertise nothing.
    pub fn list(&self) -> impl Iterator<Item = &ToolSpec> {
        self.grants.iter().filter_map(|key| {
            self.checkpoint().ok()?;
            Some(&self.registry.entries.get(key)?.spec)
        })
    }

    /// Adapt a provider tool name using the authorized list. Never infer an ID by splitting a string.
    pub fn bind(&self, name: &str, call_id: &str, arguments: &[u8]) -> Result<ToolCall, ToolError> {
        self.checkpoint()?;
        let spec = self
            .list()
            .find(|spec| spec.wire_name() == name)
            .ok_or(ToolError::Unauthorized)?;
        ToolCall::from_arguments(spec, call_id, self.scope, self.revision, arguments)
    }

    /// Trusted scope for resource resolution.
    pub fn scope(&self) -> &str {
        self.scope
    }

    /// Apply this revision inside the host's compare-and-save operation.
    pub fn revision(&self) -> Option<&str> {
        self.revision
    }

    /// Request cooperative cancellation. Cannot be reset by a caller.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    /// Check before starting and periodically during expensive work.
    pub fn checkpoint(&self) -> Result<(), ToolError> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(ToolError::Cancelled);
        }
        if Instant::now() >= self.deadline {
            return Err(ToolError::TimedOut);
        }
        Ok(())
    }

    /// Reject malformed envelopes before reflecting any call ID. Never retry a failed handler.
    pub fn execute_json(&self, bytes: &[u8]) -> Result<ToolResult, ToolError> {
        Ok(self.execute(&ToolCall::parse(bytes)?))
    }

    /// Check permissions again on every call, including calls from a previous discovery.
    pub fn execute(&self, call: &ToolCall) -> ToolResult {
        let outcome = self.dispatch(call);
        let mut result = ToolResult {
            version: LLM_VERSION,
            call_id: call.call_id.chars().take(128).collect(),
            outcome,
        };
        if let Err(error) = result.validate() {
            result.outcome = Err(error);
        }
        result
    }

    fn dispatch(&self, call: &ToolCall) -> Result<ToolOutput, ToolError> {
        self.checkpoint()?;
        let key = (call.id.clone(), call.major);
        if call.scope != self.scope || !self.grants.contains(&key) {
            return Err(ToolError::Unauthorized);
        }
        if call.revision.as_deref() != self.revision {
            return Err(ToolError::StaleRevision);
        }
        let entry = self
            .registry
            .entries
            .get(&key)
            .ok_or(ToolError::UnknownTool)?;
        call.check_input(&entry.spec)?;
        self.checkpoint()?;
        let result = catch_unwind(AssertUnwindSafe(|| entry.handler.execute(self, call)))
            .map_err(|_| ToolError::HandlerPanicked)?;
        self.checkpoint()?;
        let output = result?;
        output.validate(&entry.spec)?;
        Ok(output)
    }
}
