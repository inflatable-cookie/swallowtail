use crate::{
    AttachmentDescriptor, Deadline, OperationContent, OperationPolicy, RequestId,
    StructuredOutputDescriptor, ToolDeclaration, WorkingResourceRef,
};
use std::num::NonZeroU64;
use swallowtail_core::ExecutionHostId;

/// Request to discover provider instances visible on one execution host.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiscoveryRequest {
    execution_host_id: ExecutionHostId,
}

impl DiscoveryRequest {
    /// Creates discovery input bound to the supplied execution host.
    pub const fn new(execution_host_id: ExecutionHostId) -> Self {
        Self::new_inner(execution_host_id)
    }

    /// Returns the execution host within which discovery may run.
    pub const fn execution_host_id(&self) -> &ExecutionHostId {
        self.execution_host_id_inner()
    }
}

/// Request to list models from one already selected driver instance.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelCatalogRequest {
    request_id: RequestId,
    deadline: Option<Deadline>,
}

impl ModelCatalogRequest {
    /// Creates catalogue input with no deadline.
    pub const fn new(request_id: RequestId) -> Self {
        Self::new_inner(request_id)
    }

    /// Adds the absolute deadline for the catalogue operation.
    pub const fn with_deadline(self, deadline: Deadline) -> Self {
        self.with_deadline_inner(deadline)
    }

    /// Returns the caller-assigned request identity.
    pub const fn request_id(&self) -> &RequestId {
        self.request_id_inner()
    }

    /// Returns the absolute deadline when one was supplied.
    pub const fn deadline(&self) -> Option<Deadline> {
        self.deadline_inner()
    }
}

/// Complete input for one bounded structured provider run.
///
/// Optional working resources, attachments, tools, schemas, and output bounds
/// carry only authority explicitly supplied by the consumer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StructuredRunRequest {
    state: StructuredRunRequestState,
}

impl StructuredRunRequest {
    /// Creates a run request from content and an admitted operation policy.
    pub fn new(request_id: RequestId, content: OperationContent, policy: OperationPolicy) -> Self {
        Self::new_inner(request_id, content, policy)
    }

    /// Binds one opaque working resource to the run.
    pub fn with_working_resource(self, working_resource: WorkingResourceRef) -> Self {
        self.with_working_resource_inner(working_resource)
    }

    /// Adds the absolute run deadline.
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

    /// Replaces the portable tool set exposed to the provider.
    pub fn with_tools(self, tools: impl IntoIterator<Item = ToolDeclaration>) -> Self {
        self.with_tools_inner(tools)
    }

    /// Requests output conforming to the supplied structured descriptor.
    pub fn with_structured_output(self, output: StructuredOutputDescriptor) -> Self {
        self.with_structured_output_inner(output)
    }

    /// Adds a maximum generated-token bound.
    pub const fn with_maximum_output_tokens(self, maximum: NonZeroU64) -> Self {
        self.with_maximum_output_tokens_inner(maximum)
    }

    /// Returns the caller-assigned request identity.
    pub const fn request_id(&self) -> &RequestId {
        self.request_id_inner()
    }

    /// Returns the user content sent to the run.
    pub const fn content(&self) -> &OperationContent {
        self.content_inner()
    }

    /// Returns the bound working resource when present.
    pub const fn working_resource(&self) -> Option<&WorkingResourceRef> {
        self.working_resource_inner()
    }

    /// Returns the admitted operation policy.
    pub const fn policy(&self) -> &OperationPolicy {
        self.policy_inner()
    }

    /// Returns the absolute deadline when present.
    pub const fn deadline(&self) -> Option<Deadline> {
        self.deadline_inner()
    }

    /// Iterates over the requested attachments in caller order.
    pub fn attachments(&self) -> impl ExactSizeIterator<Item = &AttachmentDescriptor> {
        self.attachments_inner()
    }

    /// Iterates over the requested portable tools in caller order.
    pub fn tools(&self) -> impl ExactSizeIterator<Item = &ToolDeclaration> {
        self.tools_inner()
    }

    /// Returns the requested structured-output descriptor when present.
    pub const fn structured_output(&self) -> Option<&StructuredOutputDescriptor> {
        self.structured_output_inner()
    }

    /// Returns the maximum generated-token bound when present.
    pub const fn maximum_output_tokens(&self) -> Option<NonZeroU64> {
        self.maximum_output_tokens_inner()
    }
}

impl DiscoveryRequest {
    const fn new_inner(execution_host_id: ExecutionHostId) -> Self {
        Self { execution_host_id }
    }

    #[must_use]
    const fn execution_host_id_inner(&self) -> &ExecutionHostId {
        &self.execution_host_id
    }
}

impl ModelCatalogRequest {
    const fn new_inner(request_id: RequestId) -> Self {
        Self {
            request_id,
            deadline: None,
        }
    }

    #[must_use]
    const fn with_deadline_inner(mut self, deadline: Deadline) -> Self {
        self.deadline = Some(deadline);
        self
    }

    #[must_use]
    const fn request_id_inner(&self) -> &RequestId {
        &self.request_id
    }

    #[must_use]
    const fn deadline_inner(&self) -> Option<Deadline> {
        self.deadline
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct StructuredRunRequestState {
    request_id: RequestId,
    content: OperationContent,
    working_resource: Option<WorkingResourceRef>,
    policy: OperationPolicy,
    deadline: Option<Deadline>,
    attachments: Vec<AttachmentDescriptor>,
    tools: Vec<ToolDeclaration>,
    structured_output: Option<StructuredOutputDescriptor>,
    maximum_output_tokens: Option<NonZeroU64>,
}

impl StructuredRunRequest {
    fn new_inner(
        request_id: RequestId,
        content: OperationContent,
        policy: OperationPolicy,
    ) -> Self {
        Self {
            state: StructuredRunRequestState {
                request_id,
                content,
                working_resource: None,
                policy,
                deadline: None,
                attachments: Vec::new(),
                tools: Vec::new(),
                structured_output: None,
                maximum_output_tokens: None,
            },
        }
    }

    #[must_use]
    fn with_working_resource_inner(mut self, working_resource: WorkingResourceRef) -> Self {
        self.state.working_resource = Some(working_resource);
        self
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
    fn with_tools_inner(mut self, tools: impl IntoIterator<Item = ToolDeclaration>) -> Self {
        self.state.tools = tools.into_iter().collect();
        self
    }

    #[must_use]
    fn with_structured_output_inner(mut self, output: StructuredOutputDescriptor) -> Self {
        self.state.structured_output = Some(output);
        self
    }

    #[must_use]
    const fn with_maximum_output_tokens_inner(mut self, maximum: NonZeroU64) -> Self {
        self.state.maximum_output_tokens = Some(maximum);
        self
    }

    #[must_use]
    const fn request_id_inner(&self) -> &RequestId {
        &self.state.request_id
    }

    #[must_use]
    const fn content_inner(&self) -> &OperationContent {
        &self.state.content
    }

    #[must_use]
    const fn working_resource_inner(&self) -> Option<&WorkingResourceRef> {
        self.state.working_resource.as_ref()
    }

    #[must_use]
    const fn policy_inner(&self) -> &OperationPolicy {
        &self.state.policy
    }

    #[must_use]
    const fn deadline_inner(&self) -> Option<Deadline> {
        self.state.deadline
    }

    fn attachments_inner(&self) -> impl ExactSizeIterator<Item = &AttachmentDescriptor> {
        self.state.attachments.iter()
    }

    fn tools_inner(&self) -> impl ExactSizeIterator<Item = &ToolDeclaration> {
        self.state.tools.iter()
    }

    #[must_use]
    const fn structured_output_inner(&self) -> Option<&StructuredOutputDescriptor> {
        self.state.structured_output.as_ref()
    }

    #[must_use]
    const fn maximum_output_tokens_inner(&self) -> Option<NonZeroU64> {
        self.state.maximum_output_tokens
    }
}
