use crate::{EndpointDescriptor, failure};
use swallowtail_core::PreflightPlan;
use swallowtail_runtime::{
    CleanupOutcome, CredentialLease, EndpointRef, HostServices, RuntimeFailure, ScopeId,
};
use swallowtail_transport_http::{HttpRequest, SecretHeader};

pub(crate) struct Access<'a> {
    endpoint: &'a EndpointDescriptor,
    services: &'a HostServices,
    lease: Option<CredentialLease>,
}

pub(crate) struct AccessFailure {
    pub error: RuntimeFailure,
    pub cleanup: CleanupOutcome,
}

impl From<RuntimeFailure> for AccessFailure {
    fn from(error: RuntimeFailure) -> Self {
        Self {
            error,
            cleanup: CleanupOutcome::NotApplicable,
        }
    }
}

impl<'a> Access<'a> {
    pub async fn acquire(
        endpoint: &'a EndpointDescriptor,
        plan: &PreflightPlan,
        scope: &ScopeId,
        services: &'a HostServices,
    ) -> Result<Self, AccessFailure> {
        let network = services.network().ok_or_else(|| missing("network"))?;
        let target = EndpointRef::from_instance_target(plan.instance_target_ref());
        let audience = endpoint.audience();
        let grant = network
            .authorize(scope.clone(), target.clone(), audience.clone())
            .await?;
        if grant.scope() != scope || grant.endpoint() != &target || grant.audience() != audience {
            return Err(failure(
                "swallowtail.openai_compatible.network_grant_rejected",
                "The host network grant did not match preflight",
            )
            .into());
        }
        endpoint.verify_grant(grant.authorized().as_driver_value())?;
        let mut access = Self {
            endpoint,
            services,
            lease: None,
        };
        if let Some(reference) = plan.credential_reference() {
            let credentials = services.credential().ok_or_else(|| missing("credential"))?;
            let lease = credentials
                .acquire(scope.clone(), reference.clone(), audience.clone())
                .await?;
            if lease.scope() != scope
                || lease.reference() != reference
                || lease.audience() != audience
                || !matches!(lease, CredentialLease::Secret(_))
            {
                return Err(AccessFailure {
                    error: failure(
                        "swallowtail.openai_compatible.credential_rejected",
                        "The host credential lease did not match preflight",
                    ),
                    cleanup: credentials.release(lease).await,
                });
            }
            access.lease = Some(lease);
        }
        Ok(access)
    }

    pub fn request(&self, request: HttpRequest) -> Result<HttpRequest, RuntimeFailure> {
        if let Some(CredentialLease::Secret(key)) = &self.lease {
            let header = SecretHeader::bearer(key.expose_secret().to_vec()).map_err(|_| {
                failure(
                    "swallowtail.openai_compatible.credential_invalid",
                    "The bearer credential could not be encoded",
                )
            })?;
            return Ok(request.with_secret_header(header));
        }
        Ok(request)
    }

    pub fn base_url(&self) -> &str {
        self.endpoint.base_url()
    }

    pub async fn release(self) -> CleanupOutcome {
        match self.lease {
            Some(lease) => {
                self.services
                    .credential()
                    .expect("lease requires credential service")
                    .release(lease)
                    .await
            }
            None => CleanupOutcome::NotApplicable,
        }
    }
}

pub(crate) fn missing(service: &'static str) -> RuntimeFailure {
    RuntimeFailure::new(swallowtail_core::SafeDiagnostic::new(
        "swallowtail.openai_compatible.host_service_missing",
        format!("Chat Completions requires the {service} host service"),
    ))
}
