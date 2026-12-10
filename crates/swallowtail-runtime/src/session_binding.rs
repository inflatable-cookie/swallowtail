#![deny(missing_docs)]

use crate::WorkingResourceRef;
use persistence::fingerprint::attachment_fingerprint;
use swallowtail_core::{
    ConfiguredInstanceId, ExecutionHostId, ModelId, ModelRouteId, PreflightPlan,
    ProviderSessionBindingOrigin, SessionAccessPolicy, SessionRef,
};

mod persistence;

pub use persistence::{
    PersistedSessionResumeBinding, SessionResumeBindingPersistenceFailure,
    SessionResumeBindingPersistenceFailureKind,
};

/// Durable provider-session identity plus the route that is allowed to resume it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionResumeBinding {
    provider_session_ref: SessionRef,
    configured_instance_id: ConfiguredInstanceId,
    execution_host_id: ExecutionHostId,
    model_route_id: Option<ModelRouteId>,
    model_id: Option<ModelId>,
    working_resource: Option<WorkingResourceRef>,
    access_policy: SessionAccessPolicy,
    origin: ProviderSessionBindingOrigin,
    issued: IssuedFingerprint,
}

/// Attachment fingerprint frozen when a binding is issued or accepted.
#[derive(Clone, Copy, Eq, PartialEq)]
struct IssuedFingerprint([u8; 32]);

impl std::fmt::Debug for IssuedFingerprint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("IssuedFingerprint(<opaque>)")
    }
}

impl SessionResumeBinding {
    /// Issues a resource-bound binding under the plan which opened or accepted
    /// the session.
    ///
    /// Instance, host and model posture come from `plan`, including an exact
    /// absence of a selectable model. Its attachment fingerprint is frozen
    /// here, so only a plan with the same dimensions can export the binding.
    #[must_use]
    pub fn new(
        plan: &PreflightPlan,
        provider_session_ref: SessionRef,
        working_resource: WorkingResourceRef,
        access_policy: SessionAccessPolicy,
    ) -> Self {
        Self::issue(
            plan,
            provider_session_ref,
            Some(working_resource),
            access_policy,
        )
    }

    /// Issues a binding for an exact resource-free route under its plan.
    #[must_use]
    pub fn resource_free(
        plan: &PreflightPlan,
        provider_session_ref: SessionRef,
        access_policy: SessionAccessPolicy,
    ) -> Self {
        Self::issue(plan, provider_session_ref, None, access_policy)
    }

    /// Reissues this binding under a plan which accepted it for load or resume,
    /// keeping its origin.
    ///
    /// Drivers call this once their attachment checks pass, so the binding
    /// then exports under the accepting plan. A consumer on a route which
    /// cannot attach calls it to persist an imported binding under its
    /// prepared session plan. Returns `None` when `plan` selects a different
    /// instance, host or model.
    #[must_use]
    pub fn accepted_by(self, plan: &PreflightPlan) -> Option<Self> {
        if !self.matches_plan(plan) {
            return None;
        }
        let origin = self.origin;
        Some(
            Self::issue(
                plan,
                self.provider_session_ref,
                self.working_resource,
                self.access_policy,
            )
            .with_origin(origin),
        )
    }

    fn issue(
        plan: &PreflightPlan,
        provider_session_ref: SessionRef,
        working_resource: Option<WorkingResourceRef>,
        access_policy: SessionAccessPolicy,
    ) -> Self {
        let issued = IssuedFingerprint(attachment_fingerprint(
            plan,
            working_resource.as_ref(),
            &access_policy,
        ));
        Self {
            provider_session_ref,
            configured_instance_id: plan.instance_id().clone(),
            execution_host_id: plan.execution_host_id().clone(),
            model_route_id: plan.model_route_id().cloned(),
            model_id: plan.model_id().cloned(),
            working_resource,
            access_policy,
            origin: ProviderSessionBindingOrigin::Created,
            issued,
        }
    }

    pub(crate) const fn with_origin(mut self, origin: ProviderSessionBindingOrigin) -> Self {
        self.origin = origin;
        self
    }

    #[must_use]
    /// Returns the opaque provider-session reference.
    pub const fn provider_session_ref(&self) -> &SessionRef {
        &self.provider_session_ref
    }

    #[must_use]
    /// Returns the configured instance that issued or accepted the binding.
    pub const fn configured_instance_id(&self) -> &ConfiguredInstanceId {
        &self.configured_instance_id
    }

    #[must_use]
    /// Returns the execution host on which the session may be resumed.
    pub const fn execution_host_id(&self) -> &ExecutionHostId {
        &self.execution_host_id
    }

    #[must_use]
    /// Returns the selected model route, when the prepared route has one.
    pub const fn model_route_id(&self) -> Option<&ModelRouteId> {
        self.model_route_id.as_ref()
    }

    #[must_use]
    /// Returns the selected model, when the prepared route has one.
    pub const fn model_id(&self) -> Option<&ModelId> {
        self.model_id.as_ref()
    }

    #[must_use]
    /// Returns the exact working resource bound to the session, when any.
    pub const fn working_resource(&self) -> Option<&WorkingResourceRef> {
        self.working_resource.as_ref()
    }

    #[must_use]
    /// Reports whether the session is bound to a resource-free route.
    pub const fn is_resource_free(&self) -> bool {
        self.working_resource.is_none()
    }

    #[must_use]
    /// Returns the resource-access policy fixed by the binding.
    pub const fn access_policy(&self) -> &SessionAccessPolicy {
        &self.access_policy
    }

    #[must_use]
    /// Returns how the provider session entered Swallowtail's authority.
    pub const fn origin(&self) -> ProviderSessionBindingOrigin {
        self.origin
    }

    #[must_use]
    /// Reports whether the binding's route identity matches a preflight plan.
    pub fn matches_plan(&self, plan: &PreflightPlan) -> bool {
        &self.configured_instance_id == plan.instance_id()
            && &self.execution_host_id == plan.execution_host_id()
            && plan.model_route_id() == self.model_route_id.as_ref()
            && plan.model_id() == self.model_id.as_ref()
    }

    #[must_use]
    /// Reports whether the binding matches an exact resource-bound attachment.
    pub fn matches_attachment(
        &self,
        plan: &PreflightPlan,
        working_resource: &WorkingResourceRef,
        access_policy: &SessionAccessPolicy,
    ) -> bool {
        self.matches_plan(plan)
            && self.working_resource.as_ref() == Some(working_resource)
            && &self.access_policy == access_policy
    }

    #[must_use]
    /// Reports whether the binding matches an exact resource-free attachment.
    pub fn matches_resource_free_attachment(
        &self,
        plan: &PreflightPlan,
        access_policy: &SessionAccessPolicy,
    ) -> bool {
        self.matches_plan(plan)
            && self.working_resource.is_none()
            && &self.access_policy == access_policy
    }
}
