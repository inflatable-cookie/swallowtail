pub(super) struct FixtureSelection {
    pub plan: PreflightPlan,
    pub resource: WorkingResourceRef,
    pub credential: Option<swallowtail_core::CredentialRef>,
}

impl FixtureSelection {
    pub(super) fn driver(
        &self,
        harness: &'static AcpHarness,
        environment: swallowtail_runtime::EnvironmentRef,
    ) -> AcpDriver {
        let driver = AcpDriver::new(harness, environment);
        match &self.credential {
            Some(credential) => driver.with_credential_reference(credential.clone()),
            None => driver,
        }
    }
}

pub(super) fn selection(harness: &AcpHarness, host: ExecutionHostId) -> FixtureSelection {
    selection_with_access(harness, host, ResourceAccess::Read)
}

pub(super) fn selection_with_access(
    harness: &AcpHarness,
    host: ExecutionHostId,
    resource_access: ResourceAccess,
) -> FixtureSelection {
    let descriptor = harness.driver_descriptor();
    let access_id = AccessProfileId::new("acp.fixture.local-config").expect("valid access id");
    let instance_id = ConfiguredInstanceId::new("acp.fixture.instance").expect("valid instance");
    let capabilities = CapabilityProfile::new([
        CapabilityRequirement::new(Capability::InteractiveSession, []),
        CapabilityRequirement::new(Capability::StreamingEvents, []),
        CapabilityRequirement::new(
            Capability::Interruption,
            [CapabilityConstraint::CancellationScope(
                swallowtail_core::CancellationScope::ActiveTurn,
            )],
        ),
        CapabilityRequirement::new(
            Capability::WorkingResource,
            [
                CapabilityConstraint::ResourceAccess(resource_access),
                CapabilityConstraint::ResourceRepresentation(ResourceRepresentation::Filesystem),
            ],
        ),
    ]);
    let version_binding = harness
        .release_binding(
            harness
                .latest_qualified_release()
                .expect("selection harness has a qualified release"),
        )
        .expect("fixture version is valid");
    let base_access = harness.access_profile(access_id.clone());
    let authority = base_access.support_authority();
    let (access, credential, credential_state) = if base_access.credential_mechanism()
        == &swallowtail_core::CredentialMechanism::ApiKey
    {
        let cred =
            swallowtail_core::CredentialRef::new("acp.fixture.api-key").expect("valid credential");
        (
            base_access.with_credential_reference(cred.clone()),
            Some(cred),
            CredentialState::Ready,
        )
    } else {
        (base_access, None, CredentialState::NotRequired)
    };
    let instance = swallowtail_core::ConfiguredInstanceBuilder {
id: instance_id.clone(),
revision: InstanceRevision::new("fixture-revision").expect("valid revision"),
driver_id: descriptor.identity().id().clone(),
execution_host_id: host.clone(),
target_reference: InstanceTargetRef::new("acp.fixture.executable").expect("valid target"),
ownership: InstanceOwnership::HostOwnedEphemeral,
access_profile_id: access_id.clone(),
support_authority: authority,
protocol_facade_id: ProtocolFacadeId::new("acp-v1").expect("valid facade"),
policy_id: InstancePolicyId::new("acp.fixture.isolated").expect("valid policy"),
capabilities: capabilities.clone(),
}.build()
    .with_interface_versions([version_binding.clone()])
    .with_harness_configuration_posture(HarnessConfigurationPosture::Ambient);
    let status = AccessStatus::new(
        access_id.clone(),
        credential_state,
        EntitlementState::Available,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        authority,
    );
    let mut host_services = vec![
        swallowtail_core::HostServiceKind::Task,
        swallowtail_core::HostServiceKind::Process,
        swallowtail_core::HostServiceKind::WorkingResource,
    ];
    if credential.is_some() {
        host_services.push(swallowtail_core::HostServiceKind::Credential);
    }
    let requirements = OperationRequirements::new(
        ExecutionLayer::HarnessInteraction,
        OperationShape::InteractiveSession,
        DriverRole::InteractiveSession,
        host,
        AccessRequirement::new(access_id)
            .with_credential_states([credential_state])
            .with_entitlement_states([EntitlementState::Available])
            .with_endpoint_authorizations([EndpointAuthorization::Allowed])
            .with_runtime_readiness([RuntimeReadiness::Ready])
            .with_support_authorities([authority]),
    )
    .with_ownership_modes([InstanceOwnership::HostOwnedEphemeral])
    .with_host_services(host_services.iter().copied())
    .with_capabilities(capabilities.iter().map(|(capability, constraints)| {
        CapabilityRequirement::new(capability, constraints.iter().cloned())
    }))
    .with_interface_versions([version_binding])
    .with_harness_isolation(HarnessIsolation::AmbientHost)
    .with_harness_configuration_posture(HarnessConfigurationPosture::Ambient)
    .with_session_access_policy(SessionAccessPolicy::ambient_harness(resource_access))
    .with_session_provider_state_policy(SessionProviderStatePolicy::Prohibited);
    let context = PreflightContext::new(&descriptor, &instance, &access, &status, host_services);
    let plan = preflight(&context, &requirements).expect("ACP fixture preflight succeeds");
    FixtureSelection {
        plan,
        resource: WorkingResourceRef::new("acp.fixture.workspace").expect("valid resource"),
        credential,
    }
}
