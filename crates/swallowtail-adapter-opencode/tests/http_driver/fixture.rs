struct Fixture {
    host_id: ExecutionHostId,
    target: InstanceTargetRef,
    audience: EndpointAudience,
    credential: CredentialRef,
    resource: WorkingResourceRef,
    server_version: String,
    host: LocalProcessHost,
    lease_counters: LeaseCounters,
    thread: ThreadServices,
}

/// Counts the cleanup calls a driver makes against the leases it acquired.
#[derive(Clone, Default)]
struct LeaseCounters {
    credential_releases: Arc<AtomicUsize>,
    resource_releases: Arc<AtomicUsize>,
}

/// Delegates to the local host service and counts every lease release.
#[derive(Clone)]
struct CountingHost {
    inner: LocalProcessHost,
    counters: LeaseCounters,
}

impl CredentialService for CountingHost {
    fn acquire(
        &self,
        scope: ScopeId,
        reference: CredentialRef,
        audience: EndpointAudience,
    ) -> BoxFuture<'static, Result<CredentialLease, RuntimeFailure>> {
        self.inner.acquire(scope, reference, audience)
    }

    fn release(&self, lease: CredentialLease) -> BoxFuture<'static, CleanupOutcome> {
        let counters = self.counters.clone();
        let released = CredentialService::release(&self.inner, lease);
        Box::pin(async move {
            let outcome = released.await;
            counters.credential_releases.fetch_add(1, Ordering::SeqCst);
            outcome
        })
    }
}

impl WorkingResourceService for CountingHost {
    fn resolve(
        &self,
        scope: ScopeId,
        reference: WorkingResourceRef,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        self.inner
            .resolve(scope, reference, access, representation)
    }

    fn create_temporary(
        &self,
        scope: ScopeId,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        self.inner.create_temporary(scope, access, representation)
    }

    fn release(&self, lease: ResourceLease) -> BoxFuture<'static, CleanupOutcome> {
        let counters = self.counters.clone();
        let released = WorkingResourceService::release(&self.inner, lease);
        Box::pin(async move {
            let outcome = released.await;
            counters.resource_releases.fetch_add(1, Ordering::SeqCst);
            outcome
        })
    }
}

impl Fixture {
    fn new(endpoint: &str, host_id: &str) -> Self {
        Self::new_with_version(endpoint, host_id, "1.14.48")
    }

    fn new_with_version(endpoint: &str, host_id: &str, server_version: &str) -> Self {
        let host_id = ExecutionHostId::new(host_id).expect("host id is valid");
        let target = InstanceTargetRef::new("opencode-fixture-endpoint").expect("target is valid");
        let audience = EndpointAudience::new("opencode-fixture").expect("audience is valid");
        let credential = CredentialRef::new("opencode-delegated").expect("credential is valid");
        let resource = WorkingResourceRef::new("fixture-workspace").expect("resource is valid");
        let host = LocalProcessHost::builder(LocalProcessLimits::default())
            .approve_endpoint(
                EndpointRef::from_instance_target(&target),
                audience.clone(),
                endpoint,
            )
            .approve_delegated_credential(credential.clone(), audience.clone())
            .approve_working_resource(resource.clone(), std::env::temp_dir())
            .build();
        Self {
            host_id,
            target,
            audience,
            credential,
            resource,
            server_version: server_version.to_owned(),
            host,
            lease_counters: LeaseCounters::default(),
            thread: ThreadServices::new(),
        }
    }

    fn credential_releases(&self) -> usize {
        self.lease_counters.credential_releases.load(Ordering::SeqCst)
    }

    fn resource_releases(&self) -> usize {
        self.lease_counters.resource_releases.load(Ordering::SeqCst)
    }

    /// Refuses every later task spawn on this fixture's host services.
    fn refuse_task_spawns(&self) {
        self.thread.refuse_spawns();
    }

    /// Blocking jobs completed on this fixture's host services so far.
    fn completed_blocking_jobs(&self) -> usize {
        self.thread.completed_blocking_jobs()
    }

    fn services(&self) -> HostServices {
        let thread = Arc::new(self.thread.clone());
        let counting = Arc::new(CountingHost {
            inner: self.host.clone(),
            counters: self.lease_counters.clone(),
        });
        HostServices::new(self.host_id.clone())
            .with_task(Arc::clone(&thread) as Arc<dyn ScopedTaskService>)
            .with_blocking_work(Arc::clone(&thread) as Arc<dyn BlockingWorkService>)
            .with_time(thread as Arc<dyn TimeService>)
            .with_network(Arc::new(self.host.clone()) as Arc<dyn NetworkPolicyService>)
            .with_credential(Arc::clone(&counting) as Arc<dyn CredentialService>)
            .with_working_resource(counting as Arc<dyn WorkingResourceService>)
    }

    fn plan(&self, role: DriverRole) -> PreflightPlan {
        self.plan_with_versions(role, &[self.server_version.as_str()])
    }

    fn plan_with_versions(&self, role: DriverRole, versions: &[&str]) -> PreflightPlan {
        self.plan_with_versions_and_route(role, versions, "opencode-anthropic-sonnet")
    }

    fn plan_with_route(&self, role: DriverRole, route_id: &str) -> PreflightPlan {
        self.plan_with_versions_and_route(role, &[self.server_version.as_str()], route_id)
    }

    fn detachable_session_plan(&self) -> PreflightPlan {
        self.plan_with_versions_route_and_detachment(
            DriverRole::InteractiveSession,
            &[self.server_version.as_str()],
            "opencode-anthropic-sonnet",
            true,
        )
    }

    fn plan_with_versions_and_route(
        &self,
        role: DriverRole,
        versions: &[&str],
        route_id: &str,
    ) -> PreflightPlan {
        self.plan_with_versions_route_and_detachment(role, versions, route_id, false)
    }

    fn plan_with_versions_route_and_detachment(
        &self,
        role: DriverRole,
        versions: &[&str],
        route_id: &str,
        active_turn_detachment: bool,
    ) -> PreflightPlan {
        let descriptor = opencode_http_descriptor();
        let access_id = AccessProfileId::new("access.opencode").expect("access id is valid");
        let capability = match role {
            DriverRole::ModelCatalog => Capability::ModelCatalog,
            DriverRole::StructuredRun => Capability::StructuredRun,
            DriverRole::ProviderSessionCatalogue => Capability::ProviderSessionCatalogue,
            DriverRole::ProviderSessionReconciliation => {
                Capability::ProviderSessionReconciliation
            }
            DriverRole::ProviderSessionHistory => Capability::ProviderSessionHistory,
            _ => Capability::InteractiveSession,
        };
        let mut capability_requirements = vec![CapabilityRequirement::new(capability, [])];
        if role == DriverRole::InteractiveSession {
            capability_requirements.extend([
                CapabilityRequirement::new(
                    Capability::LoadSession,
                    [
                        swallowtail_core::CapabilityConstraint::ReplayMaximumItems(4096),
                        swallowtail_core::CapabilityConstraint::ReplayMaximumBytes(4 * 1024 * 1024),
                    ],
                ),
                CapabilityRequirement::new(Capability::Resume, []),
            ]);
            if active_turn_detachment {
                capability_requirements.extend([
                    CapabilityRequirement::new(
                        Capability::ActiveOperationDetachment,
                        [swallowtail_core::CapabilityConstraint::OperationDetachmentScope(
                            swallowtail_core::OperationDetachmentScope::ActiveTurn,
                        )],
                    ),
                    CapabilityRequirement::new(Capability::ProviderDurableRetention, []),
                ]);
            }
        } else if role == DriverRole::ProviderSessionReconciliation {
            capability_requirements = vec![
                CapabilityRequirement::new(
                    Capability::ProviderSessionReconciliation,
                    [
                        swallowtail_core::CapabilityConstraint::ReplayMaximumItems(4),
                        swallowtail_core::CapabilityConstraint::ReplayMaximumBytes(1024),
                    ],
                ),
                CapabilityRequirement::new(Capability::ProviderDurableRetention, []),
                CapabilityRequirement::new(
                    Capability::WorkingResource,
                    [
                        swallowtail_core::CapabilityConstraint::ResourceAccess(
                            swallowtail_core::ResourceAccess::Read,
                        ),
                        swallowtail_core::CapabilityConstraint::ResourceRepresentation(
                            swallowtail_core::ResourceRepresentation::Filesystem,
                        ),
                    ],
                ),
            ];
        } else if role == DriverRole::ProviderSessionHistory {
            capability_requirements = vec![
                CapabilityRequirement::new(
                    Capability::ProviderSessionHistory,
                    [
                        swallowtail_core::CapabilityConstraint::ReplayMaximumItems(2),
                        swallowtail_core::CapabilityConstraint::ReplayMaximumBytes(4096),
                    ],
                ),
                CapabilityRequirement::new(Capability::ProviderDurableRetention, []),
                CapabilityRequirement::new(
                    Capability::WorkingResource,
                    [
                        swallowtail_core::CapabilityConstraint::ResourceAccess(
                            swallowtail_core::ResourceAccess::Read,
                        ),
                        swallowtail_core::CapabilityConstraint::ResourceRepresentation(
                            swallowtail_core::ResourceRepresentation::Filesystem,
                        ),
                    ],
                ),
            ];
        } else if role == DriverRole::ProviderSessionCatalogue {
            capability_requirements = vec![
                CapabilityRequirement::new(Capability::ProviderSessionCatalogue, []),
                CapabilityRequirement::new(
                    Capability::WorkingResource,
                    [
                        swallowtail_core::CapabilityConstraint::ResourceAccess(
                            swallowtail_core::ResourceAccess::Read,
                        ),
                        swallowtail_core::CapabilityConstraint::ResourceRepresentation(
                            swallowtail_core::ResourceRepresentation::Filesystem,
                        ),
                    ],
                ),
            ];
        }
        let capabilities = CapabilityProfile::new(capability_requirements.clone());
        let versions: Vec<_> = versions
            .iter()
            .map(|version| opencode_server_binding(version).expect("fixture version is safe"))
            .collect();
        let instance = ConfiguredInstance::new(
            ConfiguredInstanceId::new("opencode.attached").expect("instance id is valid"),
            InstanceRevision::new("1").expect("revision is valid"),
            descriptor.identity().id().clone(),
            self.host_id.clone(),
            self.target.clone(),
            InstanceOwnership::ExternalAttached,
            access_id.clone(),
            SupportAuthority::IntegrationMaintainerSupported,
            ProtocolFacadeId::new("opencode-http-sse-v1").expect("facade is valid"),
            InstancePolicyId::new("read-only-deny-first").expect("policy is valid"),
            capabilities.clone(),
        )
        .with_interface_versions(versions.clone())
        .with_harness_configuration_posture(swallowtail_core::HarnessConfigurationPosture::Ambient);
        let route = ModelRoute::new(
            ModelRouteId::new(route_id).expect("route id is valid"),
            ModelRouteRevision::new("1").expect("route revision is valid"),
            instance.id().clone(),
            ModelId::new("claude-sonnet").expect("model id is valid"),
            capabilities,
        )
        .with_provider_id(ProviderId::new("anthropic").expect("provider id is valid"));
        let access = AccessProfile::new(
            access_id.clone(),
            CredentialMechanism::ProviderSpecific(
                ExtensionNamespace::new("opencode/delegated-auth").expect("namespace is valid"),
            ),
            EntitlementMetering::Unknown,
            self.audience.clone(),
            SupportAuthority::IntegrationMaintainerSupported,
        )
        .with_credential_reference(self.credential.clone());
        let status = AccessStatus::new(
            access_id.clone(),
            CredentialState::Ready,
            EntitlementState::Available,
            EndpointAuthorization::Allowed,
            RuntimeReadiness::Ready,
            SupportAuthority::IntegrationMaintainerSupported,
        );
        let host_services: Vec<_> = descriptor.required_host_services(role).collect();
        let requirements = OperationRequirements::new(
            ExecutionLayer::HarnessInteraction,
            match role {
                DriverRole::StructuredRun => OperationShape::StructuredRun,
                DriverRole::ProviderSessionCatalogue => OperationShape::ProviderSessionCatalogue,
                DriverRole::ProviderSessionReconciliation => {
                    OperationShape::ProviderSessionReconciliation
                }
                DriverRole::ProviderSessionHistory => OperationShape::ProviderSessionHistory,
                _ => OperationShape::InteractiveSession,
            },
            role,
            self.host_id.clone(),
            AccessRequirement::new(access_id)
                .with_credential_states([CredentialState::Ready])
                .with_entitlement_states([EntitlementState::Available])
                .with_endpoint_authorizations([EndpointAuthorization::Allowed])
                .with_runtime_readiness([RuntimeReadiness::Ready])
                .with_support_authorities([SupportAuthority::IntegrationMaintainerSupported]),
        )
        .with_ownership_modes([InstanceOwnership::ExternalAttached])
        .with_host_services(host_services.clone())
        .with_capabilities(capability_requirements)
        .with_interface_versions(versions);
        let requirements = if role == DriverRole::ProviderSessionCatalogue {
            requirements
        } else if role == DriverRole::StructuredRun {
            requirements.with_harness_configuration_posture(
                swallowtail_core::HarnessConfigurationPosture::Ambient,
            )
        } else {
            requirements
                .with_session_access_policy(SessionAccessPolicy::ambient_harness(
                    swallowtail_core::ResourceAccess::Read,
                ))
                .with_session_provider_state_policy(
                    if role == DriverRole::ProviderSessionReconciliation
                        || role == DriverRole::ProviderSessionHistory
                        || active_turn_detachment
                    {
                        SessionProviderStatePolicy::DurableProviderSessionPreserved
                    } else {
                        SessionProviderStatePolicy::Prohibited
                    },
                )
        };
        let context =
            PreflightContext::new(&descriptor, &instance, &access, &status, host_services);
        if role == DriverRole::ModelCatalog || role == DriverRole::ProviderSessionCatalogue {
            preflight(&context, &requirements).expect("catalogue preflight succeeds")
        } else {
            preflight(
                &context.with_model_route(&route),
                &requirements.require_model_route(),
            )
            .expect("session preflight succeeds")
        }
    }
}
