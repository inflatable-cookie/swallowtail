use crate::endpoint::validate_transport_base;
use crate::{
    EndpointAuthentication, EndpointDescriptor, ModelListing, ROUTE_ID, catalogue, failure, run,
    wire,
};
use std::collections::BTreeSet;
use swallowtail_core::{
    AccessProfile, AdapterId, AdapterIdentity, AdapterVersion, Capability, CapabilityProfile,
    CapabilityRequirement, ConfiguredInstance, ConfiguredInstanceId, CredentialState, Diagnostic,
    DriverDescriptor, DriverRole, ExecutionLayer, HostServiceKind, InstanceOwnership,
    InstancePolicyId, InstanceRevision, InstanceTargetRef, IntegrationFamilyId, ModelCatalogEntry,
    ModelRoute, OperationShape, ProtocolFacadeId, TransportFamilyId,
};
use swallowtail_runtime::{
    HostServices, ModelCatalogRequest, OperationPolicy, PreparationFailure, PreparationStage,
    PreparedAccessEvidence, PreparedOperationEvidence, RunHandle, RuntimeFailure,
    StructuredRunRequest, base_requirements, build_plan,
};
use url::Url;

const RUN_CAPABILITIES: [Capability; 3] = [
    Capability::StructuredRun,
    Capability::StreamingEvents,
    Capability::OutputTokenLimit,
];

/// Configured identity, opaque endpoint reference, and access established by the caller.
#[derive(Clone, Debug)]
pub struct PreparationInput {
    /// Identity of the configured external instance.
    pub instance_id: ConfiguredInstanceId,
    /// Revision of this endpoint and access binding.
    pub revision: InstanceRevision,
    /// Host-owned reference that resolves to the selected API base.
    pub target: InstanceTargetRef,
    /// Access profile whose credential and audience match the selected descriptor.
    pub access: AccessProfile,
    /// Evidence for the access profile.
    pub evidence: PreparedAccessEvidence,
}

/// Returns the one driver descriptor for compatible Chat Completions.
///
/// The descriptor advertises available roles. Each prepared instance narrows
/// those roles to the operations available on its selected endpoint.
#[must_use]
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn driver_descriptor() -> DriverDescriptor {
    DriverDescriptor::new(
        AdapterIdentity::new(
            AdapterId::new("swallowtail.openai-compatible.chat").expect("static adapter id"),
            AdapterVersion::new(env!("CARGO_PKG_VERSION")).expect("valid package version"),
        ),
        IntegrationFamilyId::new("openai-compatible").expect("static family id"),
        TransportFamilyId::new("http-sse").expect("static transport id"),
    )
    .with_roles([DriverRole::ModelCatalog, DriverRole::StructuredRun])
    .with_execution_layers([ExecutionLayer::DirectModelInference])
    .with_operation_shapes([OperationShape::StructuredRun])
    .with_required_host_services(
        DriverRole::ModelCatalog,
        host_requirements(DriverRole::ModelCatalog),
    )
    .with_required_host_services(
        DriverRole::StructuredRun,
        host_requirements(DriverRole::StructuredRun),
    )
}

fn host_requirements(role: DriverRole) -> Vec<HostServiceKind> {
    let mut services = vec![
        HostServiceKind::Network,
        HostServiceKind::BlockingWork,
        HostServiceKind::Time,
    ];
    if role == DriverRole::StructuredRun {
        services.push(HostServiceKind::Task);
    }
    services
}

/// A consumer-selected endpoint bound to a configured instance and execution host.
#[derive(Clone, Debug)]
pub struct PreparedChat {
    endpoint: EndpointDescriptor,
    transport_base: Option<Url>,
    instance: ConfiguredInstance,
    access: AccessProfile,
    evidence: PreparedAccessEvidence,
    services: BTreeSet<HostServiceKind>,
}

/// Validates the endpoint and access binding without network or credential work.
///
/// # Errors
///
/// Rejects credentials, audience, or access evidence that disagree with the selected endpoint.
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
pub fn prepare(
    endpoint: EndpointDescriptor,
    input: PreparationInput,
    services: &HostServices,
) -> Result<PreparedChat, PreparationFailure> {
    let status = input.evidence.status();
    let authenticated = endpoint.authentication() == EndpointAuthentication::BearerApiKey;
    if input.access.endpoint_audience() != endpoint.audience()
        || input.access.credential_mechanism() != &endpoint.authentication().mechanism()
        || input.access.credential_reference().is_some() != authenticated
        || status.profile_id() != input.access.id()
        || status.support_authority() != input.access.support_authority()
    {
        return Err(preparation_failure(
            PreparationStage::AccessEvidence,
            failure(
                "swallowtail.openai_compatible.access_rejected",
                "Access evidence did not match the selected endpoint",
            ),
        ));
    }
    let capabilities = RUN_CAPABILITIES.into_iter().chain(
        (endpoint.model_listing() == ModelListing::Compatible).then_some(Capability::ModelCatalog),
    );
    let instance = swallowtail_core::ConfiguredInstanceBuilder {
        id: input.instance_id,
        revision: input.revision,
        driver_id: driver_descriptor().identity().id().clone(),
        execution_host_id: services.execution_host_id().clone(),
        target_reference: input.target,
        ownership: InstanceOwnership::ExternalAttached,
        access_profile_id: input.access.id().clone(),
        support_authority: input.access.support_authority(),
        protocol_facade_id: ProtocolFacadeId::new(ROUTE_ID).expect("static facade id"),
        policy_id: InstancePolicyId::new("attached-text-chat").expect("static policy id"),
        capabilities: CapabilityProfile::new(capability_requirements(capabilities)),
    }
    .build();
    Ok(PreparedChat {
        endpoint,
        transport_base: None,
        instance,
        access: input.access,
        evidence: input.evidence,
        services: services.available_kinds(),
    })
}

impl PreparedChat {
    /// Returns the configured instance for constructing a caller-owned model route.
    #[must_use]
    pub const fn instance(&self) -> &ConfiguredInstance {
        &self.instance
    }

    /// Returns the selected descriptor.
    #[must_use]
    pub const fn endpoint(&self) -> &EndpointDescriptor {
        &self.endpoint
    }

    /// Overrides the HTTP transport base URL while keeping the endpoint's
    /// logical identity, audience, and host network-grant validation unchanged.
    ///
    /// # Errors
    ///
    /// Rejects malformed URLs or cleartext URLs outside loopback.
    pub fn with_transport_base(mut self, base_url: &str) -> Result<Self, RuntimeFailure> {
        self.transport_base = Some(validate_transport_base(base_url)?);
        Ok(self)
    }

    fn transport_base_url(&self) -> String {
        self.transport_base.as_ref().map_or_else(
            || self.endpoint.base_url().to_owned(),
            |url| url.as_str().to_owned(),
        )
    }

    /// Prepares a read-only model listing on the selected endpoint.
    ///
    /// # Errors
    ///
    /// Rejects profiles without compatible model listing or the required access and host services.
    pub fn prepare_catalogue(
        &self,
        request: ModelCatalogRequest,
    ) -> Result<PreparedCatalogue, PreparationFailure> {
        let evidence =
            self.prepare_operation(DriverRole::ModelCatalog, None, [Capability::ModelCatalog])?;
        Ok(PreparedCatalogue {
            evidence,
            request,
            endpoint: self.endpoint.clone(),
            transport_base: self.transport_base_url(),
        })
    }

    /// Prepares one streamed turn using the exact caller-selected model.
    ///
    /// # Errors
    ///
    /// Rejects unsupported request policy or content, an unbound model route, or
    /// missing preflight evidence and services.
    pub fn prepare_run(
        &self,
        model: &ModelRoute,
        request: &StructuredRunRequest,
    ) -> Result<PreparedRun, PreparationFailure> {
        let evidence =
            self.prepare_operation(DriverRole::StructuredRun, Some(model), RUN_CAPABILITIES)?;
        let maximum = request
            .maximum_output_tokens()
            .filter(|_| {
                request.policy() == &OperationPolicy::offline()
                    && request.working_resource().is_none()
                    && request.attachments().len() == 0
                    && request.tools().len() == 0
                    && request.structured_output().is_none()
            })
            .ok_or_else(|| {
                preparation_failure(
                    PreparationStage::Preflight,
                    failure(
                        "swallowtail.openai_compatible.request_rejected",
                        "Chat requires bounded text with attached, tool-free policy",
                    ),
                )
            })?;
        let body = wire::encode_chat(&self.endpoint, model.model_id(), request.content(), maximum)
            .map_err(|error| preparation_failure(PreparationStage::Preflight, error))?;
        Ok(PreparedRun {
            evidence,
            request: request.clone(),
            endpoint: self.endpoint.clone(),
            transport_base: self.transport_base_url(),
            body,
        })
    }

    fn prepare_operation(
        &self,
        role: DriverRole,
        model: Option<&ModelRoute>,
        capabilities: impl IntoIterator<Item = Capability>,
    ) -> Result<PreparedOperationEvidence, PreparationFailure> {
        let mut services = host_requirements(role);
        let credential = match self.endpoint.authentication() {
            EndpointAuthentication::Unauthenticated => CredentialState::NotRequired,
            EndpointAuthentication::BearerApiKey => {
                services.push(HostServiceKind::Credential);
                CredentialState::Ready
            }
        };
        let mut requirements = base_requirements(
            ExecutionLayer::DirectModelInference,
            OperationShape::StructuredRun,
            role,
            &self.instance,
            &self.access,
            [credential],
            capability_requirements(capabilities),
        )
        .with_host_services(services);
        if model.is_some() {
            requirements = requirements.require_model_route();
        }
        let plan = build_plan(
            &driver_descriptor(),
            &self.instance,
            model,
            &requirements,
            &self.access,
            self.evidence.status(),
            self.services.iter().copied(),
        )?;
        PreparedOperationEvidence::from_plan(plan, self.evidence.clone())
    }
}

fn capability_requirements(
    capabilities: impl IntoIterator<Item = Capability>,
) -> impl Iterator<Item = CapabilityRequirement> {
    capabilities
        .into_iter()
        .map(|capability| CapabilityRequirement::new(capability, []))
}

fn preparation_failure(stage: PreparationStage, error: RuntimeFailure) -> PreparationFailure {
    PreparationFailure::new(stage, Diagnostic::new(error.diagnostic().clone()))
}

/// Preflight evidence and request for one model listing.
#[derive(Clone, Debug)]
pub struct PreparedCatalogue {
    evidence: PreparedOperationEvidence,
    request: ModelCatalogRequest,
    endpoint: EndpointDescriptor,
    transport_base: String,
}

impl PreparedCatalogue {
    /// Returns the immutable operation binding.
    #[must_use]
    pub const fn evidence(&self) -> &PreparedOperationEvidence {
        &self.evidence
    }

    /// Lists model ids observed on the selected endpoint without selecting a model.
    ///
    /// # Errors
    ///
    /// Returns a safe failure on access rejection, deadline, malformed listing, or cleanup failure.
    pub async fn list_models(
        &self,
        services: HostServices,
    ) -> Result<Vec<ModelCatalogEntry>, RuntimeFailure> {
        catalogue::list(
            &self.endpoint,
            &self.transport_base,
            self.evidence.plan(),
            &self.request,
            &services,
        )
        .await
    }
}

/// Preflight evidence and request for one structured turn.
#[derive(Clone)]
pub struct PreparedRun {
    evidence: PreparedOperationEvidence,
    request: StructuredRunRequest,
    endpoint: EndpointDescriptor,
    transport_base: String,
    body: Vec<u8>,
}

impl std::fmt::Debug for PreparedRun {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PreparedRun")
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

impl PreparedRun {
    /// Returns the immutable operation binding.
    #[must_use]
    pub const fn evidence(&self) -> &PreparedOperationEvidence {
        &self.evidence
    }

    /// Starts one bounded inference attempt on the bound host.
    ///
    /// # Errors
    ///
    /// Returns a safe failure when the operation cannot start. Stream and
    /// teardown outcomes are delivered by the run handle.
    #[expect(
        clippy::unused_async,
        reason = "public entry point; callers await it and run::start is synchronous today"
    )]
    pub async fn start_run(
        &self,
        services: HostServices,
    ) -> Result<Box<dyn RunHandle>, RuntimeFailure> {
        run::start(
            &self.endpoint,
            self.transport_base.clone(),
            self.evidence.plan(),
            &self.request,
            self.body.clone(),
            services,
        )
    }
}
