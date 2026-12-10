use super::launch::{
    ArtifactPin, ControlEndpoint, DurableHome, LaunchInput, OwnedServer, verify_config,
};
use super::{ManagedSession, StartupControls};
use crate::access::AccessLeases;
use crate::driver::{OnInterrupt, race_with_wait};
use crate::failure::failure;
use crate::http_v2::{
    V2SessionConfig, V2SessionHandle, interrupted, models::ModelRef, operation_scope,
};
use crate::{OpenCodePreparationInput, OpenCodePreparationProbe, OpenCodeSessionProfileInput};
use sha2::{Digest, Sha256};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use swallowtail_core::{
    AccessProfile, AccessRequirement, Capability, CapabilityConstraint, CapabilityProfile,
    CapabilityRequirement, ConfiguredInstanceBuilder, CredentialMechanism, CredentialState,
    Diagnostic, DriverRole, EndpointAuthorization, EntitlementState, ExecutionLayer,
    ExtensionNamespace, HarnessConfigurationPosture, HarnessIsolation, HostServiceKind,
    InstanceOwnership, InstancePolicyId, ModelRoute, NamedCapabilityConstraint,
    OperationRequirements, OperationShape, PreflightContext, PreflightPlan, ProtocolFacadeId,
    ResourceAccess, RuntimeReadiness, SessionAccessPolicy, SessionProviderStatePolicy, preflight,
};
use swallowtail_host_local::LocalProcessHost;
use swallowtail_runtime::{
    CredentialLease, DurableStoreIdentity, EndpointRef, ExecutableRef, HostServices,
    InteractiveSessionHandle, OpenSessionRequest, PreparationFailure, PreparationStage,
    PreparedOperationEvidence, ProviderRecoveryPolicy, RuntimeFailure, RuntimeSessionId, ScopeId,
};
use swallowtail_transport_http::SecretHeader;

/// Host-registered local artifact and private storage location for the owned HTTP route.
///
/// The host controls the selected binary and storage root. Client input can select an
/// approved reference but cannot supply a process invocation or configuration overlay.
pub struct OpenCodeOwnedTarget {
    artifact: PathBuf,
    artifact_pin: &'static ArtifactPin,
    scratch_root: PathBuf,
    durable: Option<DurableHome>,
}

impl OpenCodeOwnedTarget {
    #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
    pub(crate) fn fake_artifact(scratch_root: PathBuf) -> std::io::Result<Self> {
        let artifact = scratch_root.join("fixture-opencode");
        Ok(Self {
            artifact_pin: ArtifactPin::fake_artifact(&artifact)?,
            artifact,
            scratch_root,
            durable: None,
        })
    }

    /// Uses an executable already approved by the local host and a host-owned scratch root.
    ///
    /// Registration hashes the full executable to bind its exact version. Launch
    /// hashes the private copy again before starting the process.
    pub fn from_local_host(
        host: &LocalProcessHost,
        executable: &ExecutableRef,
        scratch_root: PathBuf,
    ) -> Result<Self, PreparationFailure> {
        let artifact = host
            .approved_executable_path(executable)
            .ok_or_else(|| preparation(refused()))?;
        if !scratch_root.is_absolute() {
            return Err(preparation(refused()));
        }
        Ok(Self {
            artifact: artifact.to_owned(),
            artifact_pin: ArtifactPin::identify(artifact).map_err(preparation)?,
            scratch_root,
            durable: None,
        })
    }

    /// Selects a host-provisioned store generation for the durable owned profile.
    ///
    /// The host supplies the private root used to provision the identity. The
    /// generation must belong to the configured instance passed at preparation.
    /// The host rechecks the identity and acquires custody when it starts OpenCode.
    pub fn with_durable_store(
        mut self,
        root: PathBuf,
        identity: DurableStoreIdentity,
    ) -> Result<Self, PreparationFailure> {
        if !root.is_absolute() {
            return Err(preparation(refused()));
        }
        let root = root.canonicalize().map_err(|_| preparation(refused()))?;
        self.durable = Some(DurableHome { root, identity });
        Ok(self)
    }
}

/// One prepared, single-use launch with a caller-visible recovery agreement.
pub struct OpenCodeOwnedPreparedSession {
    target: OpenCodeOwnedTarget,
    evidence: PreparedOperationEvidence,
    request: OpenSessionRequest,
    probe: OpenCodePreparationProbe,
    maximum_requests: NonZeroU32,
    image: bool,
    callbacks: bool,
    durable_route: Option<DurableRoute>,
}

struct DurableRoute {
    instance: ConfiguredInstanceBuilder,
    access_profile: AccessProfile,
}

/// Admits an exact managed OpenCode session plan before any discovery or access.
///
/// The approved executable must match a qualified Darwin arm64 artifact.
/// The native provider configuration is replaced with a single admitted
/// Chat Completions gateway target. An omitted maximum means three requests.
pub fn prepare_opencode_owned(
    input: OpenCodePreparationInput,
    target: OpenCodeOwnedTarget,
    probe: OpenCodePreparationProbe,
    session: OpenCodeSessionProfileInput,
    recovery: ProviderRecoveryPolicy,
    maximum_requests: Option<NonZeroU32>,
    services: &HostServices,
) -> Result<OpenCodeOwnedPreparedSession, PreparationFailure> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Err(preparation(refused()));
    }
    admit_owned(
        input,
        target,
        probe,
        session,
        recovery,
        maximum_requests,
        services,
    )
}

/// The platform-independent part of admission.
#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn admit_owned(
    input: OpenCodePreparationInput,
    target: OpenCodeOwnedTarget,
    probe: OpenCodePreparationProbe,
    session: OpenCodeSessionProfileInput,
    recovery: ProviderRecoveryPolicy,
    maximum_requests: Option<NonZeroU32>,
    services: &HostServices,
) -> Result<OpenCodeOwnedPreparedSession, PreparationFailure> {
    if recovery != ProviderRecoveryPolicy::ManagedAllowed {
        return Err(preparation(refused()));
    }
    services
        .require_execution_host(&input.execution_host_id)
        .map_err(preparation)?;
    if input.access_profile.credential_mechanism() != &CredentialMechanism::ApiKey
        || input.access_profile.credential_reference().is_none()
    {
        return Err(preparation(refused()));
    }
    let maximum_requests = maximum_requests.unwrap_or(NonZeroU32::new(3).expect("positive budget"));
    let (request_id, model, resource, deadline, image, callbacks, detach) = session.into_parts();
    if detach {
        return Err(preparation(refused()));
    }
    let (id, revision, provider, model, _catalogue) = model.into_parts();
    if [provider.as_str(), model.as_str()]
        .iter()
        .any(|id| id.contains(['/', '#']))
    {
        return Err(preparation(refused()));
    }
    let version = crate::opencode_server_binding(target.artifact_pin.version)
        .expect("qualified artifact version");
    let (ownership, state_policy, policy_id) = match &target.durable {
        Some(store) => {
            if store.identity.instance() != &input.instance_id {
                return Err(preparation(refused()));
            }
            let policy = serde_json::to_vec(&(
                store.identity.id().as_host_value(),
                store.identity.generation().as_host_value(),
                input
                    .access_profile
                    .credential_reference()
                    .map(|reference| reference.as_host_value()),
                maximum_requests.get(),
                image,
            ))
            .map_err(|_| preparation(refused()))?;
            (
                InstanceOwnership::HostOwnedPersistent,
                SessionProviderStatePolicy::DurableProviderSessionPreserved,
                format!(
                    "opencode-durable-host-gateway.{}",
                    hex::encode(Sha256::digest(policy))
                ),
            )
        }
        None => (
            InstanceOwnership::HostOwnedEphemeral,
            SessionProviderStatePolicy::Prohibited,
            "opencode-owned-host-gateway".to_owned(),
        ),
    };
    let descriptor = owned_descriptor(target.durable.is_some());
    let scope_namespace =
        ExtensionNamespace::new("opencode/host-gateway").expect("fixed namespace");
    let gateway_budget = NamedCapabilityConstraint::new(
        scope_namespace,
        format!("total-requests-per-prompt={maximum_requests}"),
    )
    .expect("positive named bound");
    let namespaces = callbacks
        .then(|| {
            [
                crate::driver::callback::permission_namespace(),
                crate::driver::callback::question_namespace(),
            ]
        })
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    let access = if callbacks {
        ResourceAccess::ReadWrite
    } else {
        ResourceAccess::Read
    };
    let session_policy = if callbacks {
        SessionAccessPolicy::ambient_harness_with_consumer_mediated_requests(
            access,
            namespaces.clone(),
        )
    } else {
        SessionAccessPolicy::ambient_harness(access)
    };
    let mut capabilities = vec![
        CapabilityRequirement::new(Capability::InteractiveSession, []),
        CapabilityRequirement::new(Capability::StreamingEvents, []),
        CapabilityRequirement::new(Capability::UsageReporting, []),
        CapabilityRequirement::new(
            Capability::Interruption,
            [CapabilityConstraint::CancellationScope(
                swallowtail_core::CancellationScope::ActiveTurn,
            )],
        ),
        CapabilityRequirement::new(
            Capability::ProviderManagedRecovery,
            [CapabilityConstraint::Named(gateway_budget)],
        ),
        crate::prepared::working_resource_capability(access),
    ];
    if image {
        capabilities.push(crate::prepared::image_attachment_capability());
    }
    if target.durable.is_some() {
        capabilities.extend([
            CapabilityRequirement::new(Capability::ProviderDurableRetention, []),
            CapabilityRequirement::new(Capability::LoadSession, []),
        ]);
    }
    let instance = ConfiguredInstanceBuilder {
        id: input.instance_id,
        revision: input.instance_revision,
        driver_id: descriptor.identity().id().clone(),
        execution_host_id: input.execution_host_id,
        target_reference: input.endpoint_target,
        ownership,
        access_profile_id: input.access_profile.id().clone(),
        support_authority: input.access_profile.support_authority(),
        protocol_facade_id: ProtocolFacadeId::new(crate::selection::HTTP_FACADE_ID)
            .expect("fixed facade"),
        policy_id: InstancePolicyId::new(policy_id).expect("valid policy"),
        capabilities: CapabilityProfile::new(capabilities.clone()),
    };
    let durable_route = target.durable.as_ref().map(|_| DurableRoute {
        instance: instance.clone(),
        access_profile: input.access_profile.clone(),
    });
    let instance = configured_instance(instance, version.clone());
    let route = ModelRoute::new(
        id,
        revision,
        instance.id().clone(),
        model,
        CapabilityProfile::new(capabilities.clone()),
    )
    .with_provider_id(provider);
    let mut host_services: Vec<_> = descriptor
        .required_host_services(DriverRole::InteractiveSession)
        .collect();
    if image {
        host_services.push(HostServiceKind::Attachment);
    }
    let requirements = OperationRequirements::new(
        ExecutionLayer::HarnessInteraction,
        OperationShape::InteractiveSession,
        DriverRole::InteractiveSession,
        instance.execution_host_id().clone(),
        AccessRequirement::new(input.access_profile.id().clone())
            .with_credential_states([CredentialState::Ready])
            .with_entitlement_states([EntitlementState::Available])
            .with_endpoint_authorizations([EndpointAuthorization::Allowed])
            .with_runtime_readiness([RuntimeReadiness::Ready])
            .with_support_authorities([input.access_profile.support_authority()]),
    )
    .with_ownership_modes([ownership])
    .with_host_services(host_services)
    .with_capabilities(capabilities)
    .with_extension_namespaces(namespaces)
    .with_harness_isolation(HarnessIsolation::AmbientHost)
    .with_session_access_policy(session_policy)
    .with_session_provider_state_policy(state_policy)
    .with_interface_versions([version])
    .with_harness_configuration_posture(HarnessConfigurationPosture::ProviderSuppressed)
    .require_model_route();
    let context = PreflightContext::new(
        &descriptor,
        &instance,
        &input.access_profile,
        input.access_evidence.status(),
        services.available_kinds(),
    )
    .with_model_route(&route);
    let plan = preflight(&context, &requirements).map_err(|error| {
        PreparationFailure::new(
            PreparationStage::Preflight,
            Diagnostic::new(error.diagnostic().clone()),
        )
    })?;
    let request = OpenSessionRequest::from_plan(&plan, request_id, resource, deadline)?;
    let evidence = PreparedOperationEvidence::from_plan(plan, input.access_evidence)?;
    Ok(OpenCodeOwnedPreparedSession {
        target,
        evidence,
        request,
        probe,
        maximum_requests,
        image,
        callbacks,
        durable_route,
    })
}

fn owned_descriptor(durable: bool) -> swallowtail_core::DriverDescriptor {
    crate::opencode_http_descriptor().with_interface_compatibility(if durable {
        crate::selection::opencode_durable_owned_http_claim()
    } else {
        crate::selection::opencode_owned_http_claim()
    })
}

fn configured_instance(
    builder: ConfiguredInstanceBuilder,
    version: swallowtail_core::InterfaceVersionBinding,
) -> swallowtail_core::ConfiguredInstance {
    builder
        .build()
        .with_interface_versions([version])
        .with_harness_configuration_posture(HarnessConfigurationPosture::ProviderSuppressed)
}

impl OpenCodeOwnedPreparedSession {
    /// Returns the enforced maximum number of provider requests per prompt.
    #[must_use]
    pub const fn maximum_requests(&self) -> NonZeroU32 {
        self.maximum_requests
    }

    /// Returns the immutable preflight, including the exact recovery capability.
    #[must_use]
    pub const fn plan(&self) -> &PreflightPlan {
        self.evidence.plan()
    }

    /// Launches one isolated server and opens the prompting session.
    ///
    /// The earlier of the preparation probe's deadline and the session
    /// deadline bounds the whole open, including endpoint authorization,
    /// credential acquisition and working-resource resolution. The probe's
    /// cancellation control stops the same steps.
    ///
    /// # Errors
    ///
    /// Returns a [`RuntimeFailure`] when a host request is refused, startup is
    /// cancelled or timed out, or the owned server cannot be verified.
    pub async fn open_session(
        self,
        services: HostServices,
    ) -> Result<Box<dyn InteractiveSessionHandle>, RuntimeFailure> {
        let startup = startup_controls(&self.probe, self.request.deadline(), &services)?;
        let connection = self
            .connect(&services, &startup, &self.probe.scope_id)
            .await?;
        let (config, open_scope) = match self.session_config(&connection, startup.deadline, None) {
            Ok(parts) => parts,
            Err(error) => return Err(connection.close_after_failure(&services, error).await),
        };
        V2SessionHandle::open_bound(
            config,
            services,
            connection.access,
            connection.endpoint,
            open_scope,
            Some(connection.managed),
            Some(&startup.cancellation),
        )
        .await
        .map(|handle| Box::new(handle) as Box<dyn InteractiveSessionHandle>)
    }

    async fn connect(
        &self,
        services: &HostServices,
        startup: &StartupControls,
        scope: &ScopeId,
    ) -> Result<OwnedConnection, RuntimeFailure> {
        let plan = self.plan();
        services.require_execution_host(plan.execution_host_id())?;
        let available = services.available_kinds();
        if !plan
            .requirements()
            .host_services()
            .all(|kind| available.contains(&kind))
        {
            return Err(refused());
        }
        startup.check()?;
        let target = EndpointRef::from_instance_target(plan.instance_target_ref());
        let credential = plan.credential_reference().cloned().ok_or_else(refused)?;
        let audience = plan.endpoint_audience().clone();
        let network = services.network().ok_or_else(refused)?;
        let grant = startup
            .bound(network.authorize(scope.clone(), target.clone(), audience.clone()))
            .await?;
        startup.check()?;
        if grant.endpoint() != &target || grant.audience() != &audience || grant.scope() != scope {
            return Err(refused());
        }
        let endpoint = grant.authorized().as_driver_value().to_owned();
        let url = url::Url::parse(&endpoint).map_err(|_| refused())?;
        if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
            return Err(refused());
        }
        let credentials = services.credential().ok_or_else(refused)?;
        let lease = startup
            .bound(credentials.acquire(scope.clone(), credential.clone(), audience.clone()))
            .await?;
        let mut access = AccessLeases {
            endpoint: String::new(),
            credential: Some(lease),
            resource: None,
            directory: None,
        };
        let result = async {
            startup.check()?;
            self.connect_bound(&mut access, &endpoint, services, startup, scope)
                .await
        }
        .await;
        match result {
            Ok(handle) => Ok(handle),
            Err(error) => Err(access.release_after_failed_open(services, error).await),
        }
    }

    async fn connect_bound(
        &self,
        access: &mut AccessLeases,
        upstream: &str,
        services: &HostServices,
        startup: &StartupControls,
        scope: &ScopeId,
    ) -> Result<OwnedConnection, RuntimeFailure> {
        let plan = self.plan();
        let Some(CredentialLease::Secret(key)) = access.credential.as_ref() else {
            return Err(refused());
        };
        if key.scope() != scope
            || Some(key.reference()) != plan.credential_reference()
            || key.audience() != plan.endpoint_audience()
        {
            return Err(refused());
        }
        let upstream_auth =
            SecretHeader::bearer(key.expose_secret().to_vec()).map_err(|_| refused())?;
        let resource = self
            .request
            .working_resource()
            .cloned()
            .ok_or_else(refused)?;
        let policy = plan
            .requirements()
            .session_access_policy()
            .ok_or_else(refused)?;
        startup
            .bound(access.attach_resource(scope.clone(), services, &resource, policy))
            .await?;
        startup.check()?;
        let directory = access.directory.as_deref().ok_or_else(refused)?;
        let canonical = std::path::Path::new(directory)
            .canonicalize()
            .map_err(|_| refused())?;
        if canonical.to_str() != Some(directory)
            || !canonical.is_dir()
            || self
                .target
                .scratch_root
                .canonicalize()
                .map_err(|_| refused())?
                .starts_with(&canonical)
            || self.target.durable.as_ref().is_some_and(|home| {
                canonical.starts_with(&home.root) || home.root.starts_with(&canonical)
            })
        {
            return Err(refused());
        }
        let provider = plan.provider_id().ok_or_else(refused)?.as_str();
        let model = plan.model_id().ok_or_else(refused)?.as_str();
        let (mut server, endpoint) = OwnedServer::launch(
            LaunchInput {
                artifact: &self.target.artifact,
                artifact_pin: self.target.artifact_pin,
                scratch_root: &self.target.scratch_root,
                durable: self.target.durable.as_ref(),
                directory,
                model_id: model,
                provider_id: provider,
                upstream_endpoint: upstream.to_owned(),
                upstream_auth,
                image: self.image,
                allow_write: self.callbacks,
                scope: scope.clone(),
                deadline: startup.deadline,
                cancellation: &startup.cancellation,
            },
            services,
        )
        .await?;
        let aborted = std::sync::Arc::new(AtomicBool::new(false));
        let check = race_with_wait(
            verify_config(
                &endpoint,
                directory,
                scope.clone(),
                services,
                aborted.clone(),
            ),
            Some(startup.cancellation.wait_requested()),
            Some(startup.clock.wait_until(startup.deadline)),
            &aborted,
            OnInterrupt::Drain,
        )
        .await;
        let config_result = match check.interrupt {
            Some(cause) => Err(interrupted(cause)),
            None => check.value.unwrap_or_else(|| Err(refused())),
        };
        if let Err(error) = config_result {
            return Err(server.close_after_failed_open(error).await);
        }
        Ok(OwnedConnection {
            access: std::mem::take(access),
            endpoint,
            managed: ManagedSession {
                server,
                maximum: self.maximum_requests,
                clock: std::sync::Arc::clone(&startup.clock),
            },
        })
    }

    fn session_config(
        &self,
        connection: &OwnedConnection,
        deadline: swallowtail_runtime::Deadline,
        resume_binding: Option<swallowtail_runtime::SessionResumeBinding>,
    ) -> Result<(V2SessionConfig, ScopeId), RuntimeFailure> {
        let plan = self.plan();
        let request_id = self.request.request_id();
        let config = V2SessionConfig {
            request_id: request_id.clone(),
            runtime_session_id: RuntimeSessionId::new(request_id.as_str())
                .map_err(|_| refused())?,
            plan: plan.clone(),
            deadline: Some(deadline),
            resource: self
                .request
                .working_resource()
                .cloned()
                .ok_or_else(refused)?,
            directory: connection.access.directory.clone().ok_or_else(refused)?,
            model: ModelRef::configured(
                plan.provider_id().ok_or_else(refused)?.as_str().to_owned(),
                plan.model_id().ok_or_else(refused)?.as_str().to_owned(),
            ),
            image_attachments: self.image,
            provider_callbacks: self.callbacks,
            active_turn_detachment: false,
            resume_binding,
            private_session_id: None,
        };
        Ok((config, operation_scope("session", request_id.as_str())?))
    }
}

struct OwnedConnection {
    access: AccessLeases,
    endpoint: ControlEndpoint,
    managed: ManagedSession,
}

impl OwnedConnection {
    async fn close_after_failure(
        mut self,
        services: &HostServices,
        error: RuntimeFailure,
    ) -> RuntimeFailure {
        let error = self.managed.close_after_failed_open(error).await;
        self.access.release_after_failed_open(services, error).await
    }

    async fn close(mut self, services: &HostServices) -> Result<(), RuntimeFailure> {
        if let Err(error) = self.managed.close().await {
            return Err(self.access.release_after_failed_open(services, error).await);
        }
        crate::http_v2::finish(Ok(()), self.access.release(services).await)
    }
}

fn startup_controls(
    probe: &OpenCodePreparationProbe,
    deadline: Option<swallowtail_runtime::Deadline>,
    services: &HostServices,
) -> Result<StartupControls, RuntimeFailure> {
    Ok(StartupControls {
        cancellation: probe.cancellation.clone(),
        deadline: deadline
            .filter(|deadline| deadline.instant() < probe.deadline.instant())
            .unwrap_or(probe.deadline),
        clock: services.time().cloned().ok_or_else(refused)?,
    })
}

fn preparation(error: RuntimeFailure) -> PreparationFailure {
    PreparationFailure::new(
        PreparationStage::TargetSelection,
        Diagnostic::new(error.diagnostic().clone()),
    )
}

fn refused() -> RuntimeFailure {
    failure(
        "swallowtail.opencode.managed.admission_refused",
        "OpenCode managed recovery requires the exact owned, budgeted session agreement",
    )
}

#[cfg(test)]
mod startup_tests;

mod restoration;
