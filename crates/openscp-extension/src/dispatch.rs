//! A single-threaded host routes one native entry per capability through this
//! scope. The host owns the actual native entry and must unregister it safely.
use crate::{
    CapabilityMode, CapabilityPlan, CapabilityProvider, CapabilityRequest, resolve_capabilities,
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
    time::Instant,
};

type Observer<T> = Box<dyn FnMut(&T) -> Result<(), String>>;
type Operation<T> = Box<dyn FnMut(&T) -> Result<T, String>>;

/// Transforms and overrides must defer side effects until the host accepts
/// the result. Observers cannot replace a value.
pub enum Callback<T> {
    Event(Observer<T>),
    Transform(Operation<T>),
    Exclusive(Operation<T>),
}
impl<T> Callback<T> {
    fn mode(&self) -> CapabilityMode {
        match self {
            Self::Event(_) => CapabilityMode::Event,
            Self::Transform(_) => CapabilityMode::Transform,
            Self::Exclusive(_) => CapabilityMode::Exclusive,
        }
    }
    fn call(&mut self, input: &T) -> Result<Option<T>, String> {
        match self {
            Self::Event(f) => f(input).map(|()| None),
            Self::Transform(f) | Self::Exclusive(f) => f(input).map(Some),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchError {
    Closed,
    Reentrant,
    WrongScope,
    Inactive,
    WrongOwner,
    WrongMode,
    Duplicate,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CallbackFault {
    Returned(String),
    Unwound,
}

/// None leaves the original path intact, including on a failed transform chain.
#[derive(Debug, PartialEq, Eq)]
pub struct DispatchResult<T> {
    pub replacement: Option<T>,
    pub invoked: Vec<String>,
    pub faults: Vec<(String, CallbackFault)>,
}

struct Slot<T> {
    owner: String,
    callback: Option<Callback<T>>,
}
struct Route<T> {
    mode: CapabilityMode,
    slots: Vec<Slot<T>>,
}

/// One logical session and scope for a family of callbacks sharing a payload
/// type. Use weak references from callbacks back to the dispatcher.
pub struct ModDispatcher<T> {
    scope: String,
    deadline: Instant,
    closed: Cell<bool>,
    routes: RefCell<BTreeMap<String, Route<T>>>,
}

impl<T> ModDispatcher<T> {
    /// Resolve as a single plan before registering any callbacks. The returned
    /// plan retains optional rejection details even when admission succeeds.
    pub fn open(
        scope: &str,
        requests: &[CapabilityRequest],
        providers: &[CapabilityProvider],
        deadline: Instant,
    ) -> (CapabilityPlan, Option<Self>) {
        let plan = resolve_capabilities(scope, requests, providers);
        if !plan.is_ready() || Instant::now() >= deadline {
            return (plan, None);
        }
        let routes = plan
            .selected
            .iter()
            .map(|(id, b)| {
                let slots = b
                    .owners
                    .iter()
                    .map(|owner| Slot {
                        owner: owner.clone(),
                        callback: None,
                    })
                    .collect();
                (
                    id.clone(),
                    Route {
                        mode: b.mode,
                        slots,
                    },
                )
            })
            .collect();
        (
            plan,
            Some(Self {
                scope: scope.into(),
                deadline,
                closed: Cell::new(false),
                routes: RefCell::new(routes),
            }),
        )
    }

    /// Disconnect is terminal. A callback may request closure during dispatch.
    /// The current invocation finishes before its owned closures are dropped.
    pub fn disconnect(&self) {
        self.closed.set(true);
        if let Ok(mut routes) = self.routes.try_borrow_mut() {
            routes.clear();
        }
    }

    /// Call at host safe points, including idle ticks with no events.
    pub fn is_active(&self) -> bool {
        if Instant::now() >= self.deadline {
            self.disconnect()
        }
        !self.closed.get()
    }

    fn access(&self) -> Result<std::cell::RefMut<'_, BTreeMap<String, Route<T>>>, DispatchError> {
        if !self.is_active() {
            return Err(DispatchError::Closed);
        }
        self.routes
            .try_borrow_mut()
            .map_err(|_| DispatchError::Reentrant)
    }

    // Project plans must never silently run a partially registered chain.
    pub(crate) fn check_registered(&self, id: &str) -> Result<(), DispatchError> {
        let routes = self.access()?;
        let route = routes.get(id).ok_or(DispatchError::Inactive)?;
        if route.slots.iter().any(|slot| slot.callback.is_none()) {
            return Err(DispatchError::Inactive);
        }
        Ok(())
    }

    /// Owner must be authenticated by the host, never chosen by the mod.
    pub fn register(
        &self,
        id: &str,
        owner: &str,
        callback: Callback<T>,
    ) -> Result<(), DispatchError> {
        let mut routes = self.access()?;
        let route = routes.get_mut(id).ok_or(DispatchError::Inactive)?;
        if route.mode != callback.mode() {
            return Err(DispatchError::WrongMode);
        }
        let slot = route
            .slots
            .iter_mut()
            .find(|s| s.owner == owner)
            .ok_or(DispatchError::WrongOwner)?;
        if slot.callback.is_some() {
            return Err(DispatchError::Duplicate);
        }
        slot.callback = Some(callback);
        Ok(())
    }

    /// Revoke a mod across all entries. Re-admission requires a new scope plan.
    pub fn unload(&self, owner: &str) -> Result<usize, DispatchError> {
        let mut routes = self.access()?;
        let mut removed = 0;
        for route in routes.values_mut() {
            route.slots.retain(|s| {
                if s.owner != owner {
                    return true;
                }
                removed += usize::from(s.callback.is_some());
                false
            });
        }
        Ok(removed)
    }

    /// Close the old scope even if the new scope cannot be admitted.
    pub fn switch_scope(
        &self,
        scope: &str,
        requests: &[CapabilityRequest],
        providers: &[CapabilityProvider],
    ) -> Result<(CapabilityPlan, Option<Self>), DispatchError> {
        self.access()?.clear();
        self.disconnect();
        Ok(Self::open(scope, requests, providers, self.deadline))
    }

    /// Check runtime authorization at the native boundary. A revoked entry
    /// cannot be silently re-enabled. Reentrant calls never touch callbacks.
    pub fn dispatch(
        &self,
        scope: &str,
        id: &str,
        input: &T,
        active: impl FnOnce(&str) -> bool,
    ) -> Result<DispatchResult<T>, DispatchError> {
        let mut routes = self.access()?;
        if self.scope != scope {
            return Err(DispatchError::WrongScope);
        }
        if !routes.contains_key(id) {
            return Err(DispatchError::Inactive);
        }
        if !active(id) {
            routes.remove(id);
            return Err(DispatchError::Inactive);
        }
        let route = routes.get_mut(id).expect("entry checked");
        let mut result = DispatchResult {
            replacement: None,
            invoked: Vec::new(),
            faults: Vec::new(),
        };
        let mut failed = Vec::new();
        for slot in &mut route.slots {
            if !self.is_active() {
                break;
            }
            let Some(callback) = slot.callback.as_mut() else {
                continue;
            };
            result.invoked.push(slot.owner.clone());
            let value = result.replacement.as_ref().unwrap_or(input);
            let fault = match catch_unwind(AssertUnwindSafe(|| callback.call(value))) {
                Ok(Ok(output)) => {
                    result.replacement = output;
                    continue;
                }
                Ok(Err(message)) => CallbackFault::Returned(message),
                Err(_) => CallbackFault::Unwound,
            };
            failed.push(slot.owner.clone());
            result.faults.push((slot.owner.clone(), fault));
            result.replacement = None;
            if route.mode != CapabilityMode::Event {
                break;
            }
        }
        if !self.is_active() {
            routes.clear();
            return Err(DispatchError::Closed);
        }
        route.slots.retain(|slot| !failed.contains(&slot.owner));
        Ok(result)
    }
}
