use crate::{
    AttachmentDescriptor, Deadline, InteractiveSessionHandle, OperationContent, PreparationFailure,
    RequestId, RuntimeTurnId, SessionAccessPolicy, SessionOptions, SessionPlanAgreement,
    SessionReplayItem, SessionResumeBinding, StructuredOutputDescriptor, WorkingResourceRef,
};
use swallowtail_core::{
    HarnessConfigurationPosture, PreflightPlan, SessionProviderStatePolicy, SessionRef,
};

/// Request to open a fresh interactive provider session.
///
/// The embedded plan agreement carries the preflight decisions that the
/// runtime must preserve while preparing the session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OpenSessionRequest {
    state: OpenSessionRequestState,
}

impl OpenSessionRequest {
    /// Creates a request bound to one working resource.
    pub fn new(
        request_id: RequestId,
        working_resource: WorkingResourceRef,
        deadline: Option<Deadline>,
        plan_agreement: SessionPlanAgreement,
    ) -> Self {
        Self::new_inner(request_id, working_resource, deadline, plan_agreement)
    }

    /// Creates a request for a route that does not require a working resource.
    pub fn resource_free(
        request_id: RequestId,
        deadline: Option<Deadline>,
        plan_agreement: SessionPlanAgreement,
    ) -> Self {
        Self::resource_free_inner(request_id, deadline, plan_agreement)
    }

    /// Creates a resource-bound request from an admitted preflight plan.
    pub fn from_plan(
        plan: &PreflightPlan,
        request_id: RequestId,
        working_resource: WorkingResourceRef,
        deadline: Option<Deadline>,
    ) -> Result<Self, PreparationFailure> {
        Self::from_plan_inner(plan, request_id, working_resource, deadline)
    }

    /// Creates a resource-free request from an admitted preflight plan.
    pub fn resource_free_from_plan(
        plan: &PreflightPlan,
        request_id: RequestId,
        deadline: Option<Deadline>,
    ) -> Result<Self, PreparationFailure> {
        Self::resource_free_from_plan_inner(plan, request_id, deadline)
    }

    /// Replaces the provider-facing session options.
    pub fn with_options(self, options: SessionOptions) -> Self {
        self.with_options_inner(options)
    }

    /// Returns the caller-assigned request identity.
    pub const fn request_id(&self) -> &RequestId {
        self.request_id_inner()
    }

    /// Returns the working resource when the route requires one.
    pub const fn working_resource(&self) -> Option<&WorkingResourceRef> {
        self.working_resource_inner()
    }

    /// Returns the absolute session-open deadline when present.
    pub const fn deadline(&self) -> Option<Deadline> {
        self.deadline_inner()
    }

    /// Returns the requested session options.
    pub const fn options(&self) -> &SessionOptions {
        self.options_inner()
    }

    /// Returns the access policy retained from preflight.
    pub const fn access_policy(&self) -> &SessionAccessPolicy {
        self.access_policy_inner()
    }

    /// Returns the provider-state policy retained from preflight when applicable.
    pub const fn provider_state_policy(&self) -> Option<SessionProviderStatePolicy> {
        self.provider_state_policy_inner()
    }

    /// Returns the harness-configuration posture retained from preflight.
    pub const fn harness_configuration_posture(&self) -> Option<HarnessConfigurationPosture> {
        self.harness_configuration_posture_inner()
    }

    /// Returns the complete immutable preflight agreement.
    pub const fn plan_agreement(&self) -> &SessionPlanAgreement {
        self.plan_agreement_inner()
    }
}

/// Request to resume an admitted provider session without loading replay.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResumeSessionRequest {
    state: ResumeSessionRequestState,
}

/// Request to load bounded replay and attach to an admitted provider session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadSessionRequest {
    state: LoadSessionRequestState,
}

impl LoadSessionRequest {
    /// Creates a load request bound to one working resource.
    pub fn new(
        request_id: RequestId,
        binding: SessionResumeBinding,
        working_resource: WorkingResourceRef,
        deadline: Option<Deadline>,
        plan_agreement: SessionPlanAgreement,
    ) -> Self {
        Self::new_inner(
            request_id,
            binding,
            working_resource,
            deadline,
            plan_agreement,
        )
    }

    /// Creates a resource-bound load request from an admitted preflight plan.
    pub fn from_plan(
        plan: &PreflightPlan,
        request_id: RequestId,
        binding: SessionResumeBinding,
        working_resource: WorkingResourceRef,
        deadline: Option<Deadline>,
    ) -> Result<Self, PreparationFailure> {
        Self::from_plan_inner(plan, request_id, binding, working_resource, deadline)
    }

    /// Creates a load request for a route without a working resource.
    #[must_use]
    pub fn resource_free(
        request_id: RequestId,
        binding: SessionResumeBinding,
        deadline: Option<Deadline>,
        plan_agreement: SessionPlanAgreement,
    ) -> Self {
        Self::resource_free_inner(request_id, binding, deadline, plan_agreement)
    }

    /// Creates a resource-free load request from an admitted preflight plan.
    pub fn resource_free_from_plan(
        plan: &PreflightPlan,
        request_id: RequestId,
        binding: SessionResumeBinding,
        deadline: Option<Deadline>,
    ) -> Result<Self, PreparationFailure> {
        Self::resource_free_from_plan_inner(plan, request_id, binding, deadline)
    }

    /// Replaces the provider-facing session options.
    pub fn with_options(self, options: SessionOptions) -> Self {
        self.with_options_inner(options)
    }

    /// Returns the caller-assigned request identity.
    pub const fn request_id(&self) -> &RequestId {
        self.request_id_inner()
    }

    /// Returns the provider-session reference carried by the resume binding.
    pub const fn provider_session_ref(&self) -> &SessionRef {
        self.provider_session_ref_inner()
    }

    /// Returns the exact resume authority supplied by the consumer.
    pub const fn resume_binding(&self) -> &SessionResumeBinding {
        self.resume_binding_inner()
    }

    /// Returns the working resource when the route requires one.
    pub const fn working_resource(&self) -> Option<&WorkingResourceRef> {
        self.working_resource_inner()
    }

    /// Returns the absolute load deadline when present.
    pub const fn deadline(&self) -> Option<Deadline> {
        self.deadline_inner()
    }

    /// Returns the requested session options.
    pub const fn options(&self) -> &SessionOptions {
        self.options_inner()
    }

    /// Returns the access policy retained from preflight.
    pub const fn access_policy(&self) -> &SessionAccessPolicy {
        self.access_policy_inner()
    }

    /// Returns the provider-state policy retained from preflight when applicable.
    pub const fn provider_state_policy(&self) -> Option<SessionProviderStatePolicy> {
        self.provider_state_policy_inner()
    }

    /// Returns the harness-configuration posture retained from preflight.
    pub const fn harness_configuration_posture(&self) -> Option<HarnessConfigurationPosture> {
        self.harness_configuration_posture_inner()
    }

    /// Returns the complete immutable preflight agreement.
    pub const fn plan_agreement(&self) -> &SessionPlanAgreement {
        self.plan_agreement_inner()
    }
}

/// Result of loading bounded replay before returning a live session handle.
pub struct LoadedSession {
    state: LoadedSessionState,
}

impl LoadedSession {
    /// Combines ordered replay evidence with the attached live session.
    pub fn new(replay: Vec<SessionReplayItem>, session: Box<dyn InteractiveSessionHandle>) -> Self {
        Self::new_inner(replay, session)
    }

    /// Iterates over replay items in provider order.
    pub fn replay(&self) -> impl ExactSizeIterator<Item = &SessionReplayItem> {
        self.replay_inner()
    }

    /// Separates replay evidence from the live session handle.
    pub fn into_parts(self) -> (Vec<SessionReplayItem>, Box<dyn InteractiveSessionHandle>) {
        self.into_parts_inner()
    }
}

impl ResumeSessionRequest {
    /// Creates a resume request bound to the original working resource.
    pub fn new(
        request_id: RequestId,
        binding: SessionResumeBinding,
        working_resource: WorkingResourceRef,
        deadline: Option<Deadline>,
        plan_agreement: SessionPlanAgreement,
    ) -> Self {
        Self::new_inner(
            request_id,
            binding,
            working_resource,
            deadline,
            plan_agreement,
        )
    }

    /// Creates a resume request from an admitted preflight plan.
    pub fn from_plan(
        plan: &PreflightPlan,
        request_id: RequestId,
        binding: SessionResumeBinding,
        working_resource: WorkingResourceRef,
        deadline: Option<Deadline>,
    ) -> Result<Self, PreparationFailure> {
        Self::from_plan_inner(plan, request_id, binding, working_resource, deadline)
    }

    /// Replaces the provider-facing session options.
    pub fn with_options(self, options: SessionOptions) -> Self {
        self.with_options_inner(options)
    }

    /// Returns the caller-assigned request identity.
    pub const fn request_id(&self) -> &RequestId {
        self.request_id_inner()
    }

    /// Returns the provider-session reference carried by the resume binding.
    pub const fn provider_session_ref(&self) -> &SessionRef {
        self.provider_session_ref_inner()
    }

    /// Returns the exact resume authority supplied by the consumer.
    pub const fn resume_binding(&self) -> &SessionResumeBinding {
        self.resume_binding_inner()
    }

    /// Returns the working resource retained for the resumed session.
    pub const fn working_resource(&self) -> &WorkingResourceRef {
        self.working_resource_inner()
    }

    /// Returns the absolute resume deadline when present.
    pub const fn deadline(&self) -> Option<Deadline> {
        self.deadline_inner()
    }

    /// Returns the requested session options.
    pub const fn options(&self) -> &SessionOptions {
        self.options_inner()
    }

    /// Returns the access policy retained from preflight.
    pub const fn access_policy(&self) -> &SessionAccessPolicy {
        self.access_policy_inner()
    }

    /// Returns the provider-state policy retained from preflight when applicable.
    pub const fn provider_state_policy(&self) -> Option<SessionProviderStatePolicy> {
        self.provider_state_policy_inner()
    }

    /// Returns the harness-configuration posture retained from preflight.
    pub const fn harness_configuration_posture(&self) -> Option<HarnessConfigurationPosture> {
        self.harness_configuration_posture_inner()
    }

    /// Returns the complete immutable preflight agreement.
    pub const fn plan_agreement(&self) -> &SessionPlanAgreement {
        self.plan_agreement_inner()
    }
}

/// Input for one turn on an already open interactive session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TurnRequest {
    state: TurnRequestState,
}

impl TurnRequest {
    /// Creates a turn request with no deadline, attachments, or output schema.
    pub fn new(turn_id: RuntimeTurnId, content: OperationContent) -> Self {
        Self::new_inner(turn_id, content)
    }

    /// Adds the absolute turn deadline.
    pub const fn with_deadline(self, deadline: Deadline) -> Self {
        self.with_deadline_inner(deadline)
    }

    /// Replaces the attachment set with the supplied descriptors.
    pub fn with_attachments(
        self,
        attachments: impl IntoIterator<Item = AttachmentDescriptor>,
    ) -> Self {
        self.with_attachments_inner(attachments)
    }

    /// Requests output conforming to the supplied structured descriptor.
    pub fn with_structured_output(self, output: StructuredOutputDescriptor) -> Self {
        self.with_structured_output_inner(output)
    }

    /// Returns the caller-assigned runtime turn identity.
    pub const fn turn_id(&self) -> &RuntimeTurnId {
        self.turn_id_inner()
    }

    /// Returns the user content sent on this turn.
    pub const fn content(&self) -> &OperationContent {
        self.content_inner()
    }

    /// Returns the absolute turn deadline when present.
    pub const fn deadline(&self) -> Option<Deadline> {
        self.deadline_inner()
    }

    /// Iterates over attachments in caller order.
    pub fn attachments(&self) -> impl ExactSizeIterator<Item = &AttachmentDescriptor> {
        self.attachments_inner()
    }

    /// Returns the requested structured-output descriptor when present.
    pub const fn structured_output(&self) -> Option<&StructuredOutputDescriptor> {
        self.structured_output_inner()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct OpenSessionRequestState {
    request_id: RequestId,
    working_resource: Option<WorkingResourceRef>,
    deadline: Option<Deadline>,
    options: SessionOptions,
    plan_agreement: SessionPlanAgreement,
}

impl OpenSessionRequest {
    fn new_inner(
        request_id: RequestId,
        working_resource: WorkingResourceRef,
        deadline: Option<Deadline>,
        plan_agreement: SessionPlanAgreement,
    ) -> Self {
        Self {
            state: OpenSessionRequestState {
                request_id,
                working_resource: Some(working_resource),
                deadline,
                options: SessionOptions::default(),
                plan_agreement,
            },
        }
    }

    #[must_use]
    fn resource_free_inner(
        request_id: RequestId,
        deadline: Option<Deadline>,
        plan_agreement: SessionPlanAgreement,
    ) -> Self {
        Self {
            state: OpenSessionRequestState {
                request_id,
                working_resource: None,
                deadline,
                options: SessionOptions::default(),
                plan_agreement,
            },
        }
    }

    fn from_plan_inner(
        plan: &PreflightPlan,
        request_id: RequestId,
        working_resource: WorkingResourceRef,
        deadline: Option<Deadline>,
    ) -> Result<Self, PreparationFailure> {
        Ok(Self::new(
            request_id,
            working_resource,
            deadline,
            SessionPlanAgreement::from_plan(plan)?,
        ))
    }

    fn resource_free_from_plan_inner(
        plan: &PreflightPlan,
        request_id: RequestId,
        deadline: Option<Deadline>,
    ) -> Result<Self, PreparationFailure> {
        Ok(Self::resource_free(
            request_id,
            deadline,
            SessionPlanAgreement::from_plan(plan)?,
        ))
    }

    #[must_use]
    fn with_options_inner(mut self, options: SessionOptions) -> Self {
        self.state.options = options;
        self
    }

    #[must_use]
    const fn request_id_inner(&self) -> &RequestId {
        &self.state.request_id
    }

    #[must_use]
    const fn working_resource_inner(&self) -> Option<&WorkingResourceRef> {
        self.state.working_resource.as_ref()
    }

    #[must_use]
    const fn deadline_inner(&self) -> Option<Deadline> {
        self.state.deadline
    }

    #[must_use]
    const fn options_inner(&self) -> &SessionOptions {
        &self.state.options
    }

    #[must_use]
    const fn access_policy_inner(&self) -> &SessionAccessPolicy {
        self.state.plan_agreement.access_policy()
    }

    #[must_use]
    const fn provider_state_policy_inner(&self) -> Option<SessionProviderStatePolicy> {
        self.state.plan_agreement.provider_state_policy()
    }

    #[must_use]
    const fn harness_configuration_posture_inner(&self) -> Option<HarnessConfigurationPosture> {
        self.state.plan_agreement.harness_configuration_posture()
    }

    #[must_use]
    const fn plan_agreement_inner(&self) -> &SessionPlanAgreement {
        &self.state.plan_agreement
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct LoadSessionRequestState {
    request_id: RequestId,
    binding: SessionResumeBinding,
    working_resource: Option<WorkingResourceRef>,
    deadline: Option<Deadline>,
    options: SessionOptions,
    plan_agreement: SessionPlanAgreement,
}

impl LoadSessionRequest {
    fn new_inner(
        request_id: RequestId,
        binding: SessionResumeBinding,
        working_resource: WorkingResourceRef,
        deadline: Option<Deadline>,
        plan_agreement: SessionPlanAgreement,
    ) -> Self {
        Self {
            state: LoadSessionRequestState {
                request_id,
                binding,
                working_resource: Some(working_resource),
                deadline,
                options: SessionOptions::default(),
                plan_agreement,
            },
        }
    }

    #[must_use]
    fn resource_free_inner(
        request_id: RequestId,
        binding: SessionResumeBinding,
        deadline: Option<Deadline>,
        plan_agreement: SessionPlanAgreement,
    ) -> Self {
        Self {
            state: LoadSessionRequestState {
                request_id,
                binding,
                working_resource: None,
                deadline,
                options: SessionOptions::default(),
                plan_agreement,
            },
        }
    }

    fn from_plan_inner(
        plan: &PreflightPlan,
        request_id: RequestId,
        binding: SessionResumeBinding,
        working_resource: WorkingResourceRef,
        deadline: Option<Deadline>,
    ) -> Result<Self, PreparationFailure> {
        Ok(Self::new(
            request_id,
            binding,
            working_resource,
            deadline,
            SessionPlanAgreement::from_plan(plan)?,
        ))
    }

    fn resource_free_from_plan_inner(
        plan: &PreflightPlan,
        request_id: RequestId,
        binding: SessionResumeBinding,
        deadline: Option<Deadline>,
    ) -> Result<Self, PreparationFailure> {
        Ok(Self::resource_free(
            request_id,
            binding,
            deadline,
            SessionPlanAgreement::from_plan(plan)?,
        ))
    }

    #[must_use]
    fn with_options_inner(mut self, options: SessionOptions) -> Self {
        self.state.options = options;
        self
    }

    #[must_use]
    const fn request_id_inner(&self) -> &RequestId {
        &self.state.request_id
    }
    #[must_use]
    const fn provider_session_ref_inner(&self) -> &SessionRef {
        self.state.binding.provider_session_ref()
    }
    #[must_use]
    const fn resume_binding_inner(&self) -> &SessionResumeBinding {
        &self.state.binding
    }
    #[must_use]
    const fn working_resource_inner(&self) -> Option<&WorkingResourceRef> {
        self.state.working_resource.as_ref()
    }
    #[must_use]
    const fn deadline_inner(&self) -> Option<Deadline> {
        self.state.deadline
    }
    #[must_use]
    const fn options_inner(&self) -> &SessionOptions {
        &self.state.options
    }
    #[must_use]
    const fn access_policy_inner(&self) -> &SessionAccessPolicy {
        self.state.plan_agreement.access_policy()
    }
    #[must_use]
    const fn provider_state_policy_inner(&self) -> Option<SessionProviderStatePolicy> {
        self.state.plan_agreement.provider_state_policy()
    }
    #[must_use]
    const fn harness_configuration_posture_inner(&self) -> Option<HarnessConfigurationPosture> {
        self.state.plan_agreement.harness_configuration_posture()
    }
    #[must_use]
    const fn plan_agreement_inner(&self) -> &SessionPlanAgreement {
        &self.state.plan_agreement
    }
}

struct LoadedSessionState {
    replay: Vec<SessionReplayItem>,
    session: Box<dyn InteractiveSessionHandle>,
}

impl LoadedSession {
    fn new_inner(
        replay: Vec<SessionReplayItem>,
        session: Box<dyn InteractiveSessionHandle>,
    ) -> Self {
        Self {
            state: LoadedSessionState { replay, session },
        }
    }

    fn replay_inner(&self) -> impl ExactSizeIterator<Item = &SessionReplayItem> {
        self.state.replay.iter()
    }

    #[must_use]
    fn into_parts_inner(self) -> (Vec<SessionReplayItem>, Box<dyn InteractiveSessionHandle>) {
        (self.state.replay, self.state.session)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ResumeSessionRequestState {
    request_id: RequestId,
    binding: SessionResumeBinding,
    working_resource: WorkingResourceRef,
    deadline: Option<Deadline>,
    options: SessionOptions,
    plan_agreement: SessionPlanAgreement,
}

impl ResumeSessionRequest {
    fn new_inner(
        request_id: RequestId,
        binding: SessionResumeBinding,
        working_resource: WorkingResourceRef,
        deadline: Option<Deadline>,
        plan_agreement: SessionPlanAgreement,
    ) -> Self {
        Self {
            state: ResumeSessionRequestState {
                request_id,
                binding,
                working_resource,
                deadline,
                options: SessionOptions::default(),
                plan_agreement,
            },
        }
    }

    fn from_plan_inner(
        plan: &PreflightPlan,
        request_id: RequestId,
        binding: SessionResumeBinding,
        working_resource: WorkingResourceRef,
        deadline: Option<Deadline>,
    ) -> Result<Self, PreparationFailure> {
        Ok(Self::new(
            request_id,
            binding,
            working_resource,
            deadline,
            SessionPlanAgreement::from_plan(plan)?,
        ))
    }

    #[must_use]
    fn with_options_inner(mut self, options: SessionOptions) -> Self {
        self.state.options = options;
        self
    }

    #[must_use]
    const fn request_id_inner(&self) -> &RequestId {
        &self.state.request_id
    }

    #[must_use]
    const fn provider_session_ref_inner(&self) -> &SessionRef {
        self.state.binding.provider_session_ref()
    }

    #[must_use]
    const fn resume_binding_inner(&self) -> &SessionResumeBinding {
        &self.state.binding
    }

    #[must_use]
    const fn working_resource_inner(&self) -> &WorkingResourceRef {
        &self.state.working_resource
    }

    #[must_use]
    const fn deadline_inner(&self) -> Option<Deadline> {
        self.state.deadline
    }

    #[must_use]
    const fn options_inner(&self) -> &SessionOptions {
        &self.state.options
    }

    #[must_use]
    const fn access_policy_inner(&self) -> &SessionAccessPolicy {
        self.state.plan_agreement.access_policy()
    }
    #[must_use]
    const fn provider_state_policy_inner(&self) -> Option<SessionProviderStatePolicy> {
        self.state.plan_agreement.provider_state_policy()
    }
    #[must_use]
    const fn harness_configuration_posture_inner(&self) -> Option<HarnessConfigurationPosture> {
        self.state.plan_agreement.harness_configuration_posture()
    }
    #[must_use]
    const fn plan_agreement_inner(&self) -> &SessionPlanAgreement {
        &self.state.plan_agreement
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TurnRequestState {
    turn_id: RuntimeTurnId,
    content: OperationContent,
    deadline: Option<Deadline>,
    attachments: Vec<AttachmentDescriptor>,
    structured_output: Option<StructuredOutputDescriptor>,
}

impl TurnRequest {
    fn new_inner(turn_id: RuntimeTurnId, content: OperationContent) -> Self {
        Self {
            state: TurnRequestState {
                turn_id,
                content,
                deadline: None,
                attachments: Vec::new(),
                structured_output: None,
            },
        }
    }

    #[must_use]
    const fn with_deadline_inner(mut self, deadline: Deadline) -> Self {
        self.state.deadline = Some(deadline);
        self
    }

    #[must_use]
    fn with_attachments_inner(
        mut self,
        attachments: impl IntoIterator<Item = AttachmentDescriptor>,
    ) -> Self {
        self.state.attachments = attachments.into_iter().collect();
        self
    }

    #[must_use]
    fn with_structured_output_inner(mut self, output: StructuredOutputDescriptor) -> Self {
        self.state.structured_output = Some(output);
        self
    }

    #[must_use]
    const fn turn_id_inner(&self) -> &RuntimeTurnId {
        &self.state.turn_id
    }

    #[must_use]
    const fn content_inner(&self) -> &OperationContent {
        &self.state.content
    }

    #[must_use]
    const fn deadline_inner(&self) -> Option<Deadline> {
        self.state.deadline
    }

    fn attachments_inner(&self) -> impl ExactSizeIterator<Item = &AttachmentDescriptor> {
        self.state.attachments.iter()
    }

    #[must_use]
    const fn structured_output_inner(&self) -> Option<&StructuredOutputDescriptor> {
        self.state.structured_output.as_ref()
    }
}
