//! Offline events owned by an editor or launcher. No game observation or I/O.
use crate::{
    Callback, CapabilityMode, CapabilityPlan, CapabilityProvider, CapabilityRequest, DispatchError,
    DispatchResult, ModDispatcher,
};
use std::{cell::Cell, time::Instant};

/// Only sources implemented by the consuming application may be offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectEvent {
    Opened,
    MaterialsVerified,
    PlanTransform,
    PlanExclusive,
    PlanGenerated,
    Closed,
}

impl ProjectEvent {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Opened => "project.opened",
            Self::MaterialsVerified => "project.materials.verified",
            Self::PlanTransform => "project.plan.transform",
            Self::PlanExclusive => "project.plan.exclusive",
            Self::PlanGenerated => "project.plan.generated",
            Self::Closed => "project.closed",
        }
    }
    pub const fn mode(self) -> CapabilityMode {
        match self {
            Self::PlanTransform => CapabilityMode::Transform,
            Self::PlanExclusive => CapabilityMode::Exclusive,
            _ => CapabilityMode::Event,
        }
    }
    fn supports(provider: &CapabilityProvider) -> bool {
        use ProjectEvent::*;
        [
            Opened,
            MaterialsVerified,
            PlanTransform,
            PlanExclusive,
            PlanGenerated,
            Closed,
        ]
        .into_iter()
        .any(|e| e.id() == provider.id && e.mode() == provider.mode)
    }
}

/// Host-assigned identities. Use a fresh operation number for each project run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectScope {
    pub project: String,
    pub operation: u64,
}

/// The consumer can log these fields and result.invoked without storing the payload.
/// Digests use the host's canonical representation and digest algorithm.
#[derive(Debug, PartialEq, Eq)]
pub struct ProjectDelivery<T, D> {
    pub scope: ProjectScope,
    pub sequence: u64,
    pub event: ProjectEvent,
    pub input_digest: D,
    pub output_digest: D,
    pub result: DispatchResult<T>,
}

/// One authorized operation. The host authenticates requests and registrations;
/// callbacks must defer side effects until the application accepts a complete plan.
pub struct ProjectEvents<T> {
    scope: ProjectScope,
    next: Cell<u64>,
    dispatcher: ModDispatcher<T>,
}

impl<T> ProjectEvents<T> {
    /// Requests use the project ID for exact scope. An unsupported required source
    /// rejects admission even if listed in a broader catalog.
    pub fn open(
        scope: ProjectScope,
        requests: &[CapabilityRequest],
        providers: &[CapabilityProvider],
        deadline: Instant,
    ) -> (CapabilityPlan, Option<Self>) {
        let catalog: Vec<_> = providers
            .iter()
            .filter(|p| ProjectEvent::supports(p))
            .cloned()
            .collect();
        let (plan, dispatcher) = ModDispatcher::open(&scope.project, requests, &catalog, deadline);
        (
            plan,
            dispatcher
                .filter(|_| !scope.project.is_empty())
                .map(|dispatcher| Self {
                    scope,
                    next: Cell::new(1),
                    dispatcher,
                }),
        )
    }

    pub fn register(
        &self,
        event: ProjectEvent,
        owner: &str,
        callback: Callback<T>,
    ) -> Result<(), DispatchError> {
        self.dispatcher.register(event.id(), owner, callback)
    }
    pub fn unload(&self, owner: &str) -> Result<usize, DispatchError> {
        self.dispatcher.unload(owner)
    }
    pub fn disconnect(&self) {
        self.dispatcher.disconnect()
    }
    pub fn is_active(&self) -> bool {
        self.dispatcher.is_active()
    }

    /// Retire callbacks before resolving the new project, even if admission fails.
    pub fn switch(
        &self,
        scope: ProjectScope,
        requests: &[CapabilityRequest],
        providers: &[CapabilityProvider],
        deadline: Instant,
    ) -> (CapabilityPlan, Option<Self>) {
        self.disconnect();
        Self::open(scope, requests, providers, deadline)
    }

    /// Dispatch only a host-confirmed event. A failed transform leaves the input
    /// unchanged and closes this operation to prevent retrying a shorter chain.
    /// Closed always retires the matching operation, even without a listener.
    pub fn deliver<D>(
        &self,
        scope: &ProjectScope,
        event: ProjectEvent,
        input: &T,
        digest: fn(&T) -> D,
    ) -> Result<ProjectDelivery<T, D>, DispatchError> {
        if &self.scope != scope {
            return Err(DispatchError::WrongScope);
        }
        let ready = self.dispatcher.check_registered(event.id());
        if let Err(err) = ready {
            if event == ProjectEvent::Closed && err != DispatchError::Reentrant {
                self.disconnect();
            }
            return Err(err);
        }
        let sequence = self.next.get();
        let Some(next) = sequence.checked_add(1) else {
            self.disconnect();
            return Err(DispatchError::Closed);
        };
        self.next.set(next);
        let input_digest = digest(input);
        let result = self
            .dispatcher
            .dispatch(&scope.project, event.id(), input, |_| true)?;
        if event == ProjectEvent::Closed
            || (event.mode() != CapabilityMode::Event && !result.faults.is_empty())
        {
            self.disconnect();
        }
        let output_digest = digest(result.replacement.as_ref().unwrap_or(input));
        Ok(ProjectDelivery {
            scope: scope.clone(),
            sequence,
            event,
            input_digest,
            output_digest,
            result,
        })
    }
}
