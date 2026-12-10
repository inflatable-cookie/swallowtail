use crate::{EndpointDescriptor, failure};
use std::future::{Future, poll_fn};
use std::task::Poll;
use std::time::Duration;
use swallowtail_core::PreflightPlan;
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, CredentialLease, Deadline, DeadlineObservation, EndpointRef,
    HostServices, ImmediateCancellation, NetworkGrant, RuntimeFailure, ScopeId, TimeService,
};
use swallowtail_transport_http::{HttpRequest, SecretHeader};

pub(crate) struct Access<'a> {
    grant: NetworkGrant,
    services: &'a HostServices,
    lease: Option<CredentialLease>,
}

const ACCESS_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
pub(crate) enum AccessStop {
    Cancelled,
    TimedOut,
}

pub(crate) enum AccessFailure {
    Host(RuntimeFailure, CleanupOutcome),
    Stopped(AccessStop, CleanupOutcome),
}

impl From<RuntimeFailure> for AccessFailure {
    fn from(error: RuntimeFailure) -> Self {
        Self::Host(error, CleanupOutcome::NotApplicable)
    }
}

impl From<AccessStop> for AccessFailure {
    fn from(stop: AccessStop) -> Self {
        Self::Stopped(stop, CleanupOutcome::NotApplicable)
    }
}

struct Acquisition<'a> {
    clock: &'a dyn TimeService,
    deadline: Deadline,
    timer: BoxFuture<'static, DeadlineObservation>,
    cancellation: Option<&'a ImmediateCancellation>,
    cancelled: Option<BoxFuture<'a, ()>>,
}

impl<'a> Acquisition<'a> {
    fn new(
        clock: &'a dyn TimeService,
        deadline: Option<Deadline>,
        cancellation: Option<&'a ImmediateCancellation>,
    ) -> Self {
        let access_limit = Deadline::at(clock.now().saturating_add_duration(ACCESS_TIMEOUT));
        let deadline = deadline.map_or(access_limit, |deadline| deadline.min(access_limit));
        Self {
            clock,
            deadline,
            timer: clock.wait_until(deadline),
            cancellation,
            cancelled: cancellation.map(ImmediateCancellation::wait_requested),
        }
    }

    fn check(&self) -> Result<(), AccessStop> {
        if self
            .cancellation
            .is_some_and(ImmediateCancellation::is_requested)
        {
            return Err(AccessStop::Cancelled);
        }
        if self.clock.now() >= self.deadline.instant() {
            return Err(AccessStop::TimedOut);
        }
        Ok(())
    }

    async fn wait<F: Future>(&mut self, work: F) -> Result<F::Output, AccessStop> {
        self.check()?;
        let mut work = std::pin::pin!(work);
        poll_fn(|context| {
            // Keep custody of a lease that becomes ready with the stop signal.
            // The caller checks the signal again before using that lease.
            if let Poll::Ready(result) = work.as_mut().poll(context) {
                return Poll::Ready(Ok(result));
            }
            if self
                .cancelled
                .as_mut()
                .is_some_and(|wait| wait.as_mut().poll(context).is_ready())
            {
                return Poll::Ready(Err(AccessStop::Cancelled));
            }
            if self.timer.as_mut().poll(context).is_ready() {
                return Poll::Ready(Err(AccessStop::TimedOut));
            }
            Poll::Pending
        })
        .await
    }
}

impl<'a> Access<'a> {
    pub(crate) async fn acquire(
        endpoint: &EndpointDescriptor,
        plan: &PreflightPlan,
        scope: &ScopeId,
        services: &'a HostServices,
        deadline: Option<Deadline>,
        cancellation: Option<&ImmediateCancellation>,
    ) -> Result<Self, AccessFailure> {
        let time = services.time().ok_or_else(|| missing("time"))?;
        let mut acquisition = Acquisition::new(time.as_ref(), deadline, cancellation);
        let network = services.network().ok_or_else(|| missing("network"))?;
        let target = EndpointRef::from_instance_target(plan.instance_target_ref());
        let audience = endpoint.audience();
        let grant = acquisition
            .wait(async {
                network
                    .authorize(scope.clone(), target.clone(), audience.clone())
                    .await
            })
            .await??;
        acquisition.check()?;
        if grant.scope() != scope || grant.endpoint() != &target || grant.audience() != audience {
            return Err(failure(
                "swallowtail.openai_compatible.network_grant_rejected",
                "The host network grant did not match preflight",
            )
            .into());
        }
        endpoint.verify_grant(grant.authorized().as_driver_value())?;
        let mut access = Self {
            grant,
            services,
            lease: None,
        };
        if let Some(reference) = plan.credential_reference() {
            let credentials = services.credential().ok_or_else(|| missing("credential"))?;
            let lease = acquisition
                .wait(async {
                    credentials
                        .acquire(
                            scope.clone(),
                            reference.clone(),
                            access.grant.audience().clone(),
                        )
                        .await
                })
                .await??;
            let valid = lease.scope() == scope
                && lease.reference() == reference
                && lease.audience() == access.grant.audience()
                && matches!(lease, CredentialLease::Secret(_));
            access.lease = Some(lease);
            if let Err(stop) = acquisition.check() {
                return Err(AccessFailure::Stopped(stop, access.release().await));
            }
            if !valid {
                return Err(AccessFailure::Host(
                    failure(
                        "swallowtail.openai_compatible.credential_rejected",
                        "The host credential lease did not match preflight",
                    ),
                    access.release().await,
                ));
            }
        }
        Ok(access)
    }

    pub(crate) fn request(
        &self,
        request: HttpRequest,
    ) -> Result<(&str, HttpRequest), RuntimeFailure> {
        let request = if let Some(CredentialLease::Secret(key)) = &self.lease {
            let header = SecretHeader::bearer(key.expose_secret().to_vec()).map_err(|_| {
                failure(
                    "swallowtail.openai_compatible.credential_invalid",
                    "The bearer credential could not be encoded",
                )
            })?;
            request.with_secret_header(header)
        } else {
            request
        };
        Ok((self.grant.authorized().as_driver_value(), request))
    }

    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub(crate) async fn release(self) -> CleanupOutcome {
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
