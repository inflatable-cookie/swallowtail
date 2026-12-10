//! Owned open against host requests that never answer, or answer after a stop.
//!
//! The target skips artifact verification: every case stops before launch.

use super::{OpenCodeOwnedPreparedSession, OpenCodeOwnedTarget, admit_owned};
use crate::managed::launch::ArtifactPin;
use crate::{
    OpenCodeModelSelection, OpenCodePreparationInput, OpenCodePreparationProbe,
    OpenCodeSessionProfileInput,
};
use futures_executor::block_on;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use swallowtail_core::{
    AccessProfile, AccessProfileId, AccessStatus, ConfiguredInstanceId, CredentialMechanism,
    CredentialRef, CredentialState, EndpointAudience, EndpointAuthorization, EntitlementMetering,
    EntitlementState, ExecutionHostId, InstanceRevision, InstanceTargetRef, ModelId, ModelRouteId,
    ModelRouteRevision, ProviderId, ResourceAccess, ResourceRepresentation, RuntimeReadiness,
    SupportAuthority,
};
use swallowtail_runtime::{
    AuthorizedEndpoint, BoxFuture, CancellationControl, CleanupOutcome, CredentialLease,
    CredentialService, Deadline, DiscoveryCancellation, EndpointRef, HostServices,
    MaterializedResourceRef, MonotonicInstant, NetworkGrant, NetworkPolicyService,
    PreparedAccessEvidence, ProviderRecoveryPolicy, RequestId, ResourceLease, RuntimeFailure,
    ScopeId, WorkingResourceRef, WorkingResourceService,
};
use swallowtail_testkit::{
    FakeBlockingWorkService, FakeClock, FakeCredentialService, FakeNetworkService, FakeTaskService,
};

const CANCELLED: &str = "swallowtail.opencode.v2.cancelled";
const TIMED_OUT: &str = "swallowtail.opencode.v2.timed_out";
const NOW: u64 = 10;
const PROBE_DEADLINE: u64 = 100;

/// How a host request behaves when the owned open reaches it.
#[derive(Clone, Copy)]
enum Answer {
    Ready,
    Never,
    /// The caller cancels while the request stays pending.
    CancelledWhilePending,
    /// The caller cancels, then the host still yields the grant or lease.
    CancelledThenYields,
}

#[derive(Default)]
struct Counts {
    credential_released: AtomicUsize,
    resource_requests: AtomicUsize,
    resource_released: AtomicUsize,
}

struct Network {
    answer: Answer,
    cancellation: DiscoveryCancellation,
}

struct Credential {
    answer: Answer,
    cancellation: DiscoveryCancellation,
    inner: FakeCredentialService,
    counts: Arc<Counts>,
}

struct Resource {
    answer: Answer,
    cancellation: DiscoveryCancellation,
    counts: Arc<Counts>,
}

fn answer<T: Send + 'static>(
    answer: Answer,
    cancellation: &DiscoveryCancellation,
    value: BoxFuture<'static, Result<T, RuntimeFailure>>,
) -> BoxFuture<'static, Result<T, RuntimeFailure>> {
    let cancellation = cancellation.clone();
    Box::pin(async move {
        match answer {
            Answer::Ready => value.await,
            Answer::Never => std::future::pending().await,
            Answer::CancelledWhilePending => {
                cancellation.request().await.unwrap();
                std::future::pending().await
            }
            Answer::CancelledThenYields => {
                cancellation.request().await.unwrap();
                value.await
            }
        }
    })
}

impl NetworkPolicyService for Network {
    fn authorize(
        &self,
        scope: ScopeId,
        endpoint: EndpointRef,
        audience: EndpointAudience,
    ) -> BoxFuture<'static, Result<NetworkGrant, RuntimeFailure>> {
        let ready =
            FakeNetworkService::authorizing(AuthorizedEndpoint::new("http://127.0.0.1:9").unwrap())
                .authorize(scope, endpoint, audience);
        answer(self.answer, &self.cancellation, ready)
    }
}

impl CredentialService for Credential {
    fn acquire(
        &self,
        scope: ScopeId,
        reference: CredentialRef,
        audience: EndpointAudience,
    ) -> BoxFuture<'static, Result<CredentialLease, RuntimeFailure>> {
        let ready = self.inner.acquire(scope, reference, audience);
        answer(self.answer, &self.cancellation, ready)
    }

    fn release(&self, lease: CredentialLease) -> BoxFuture<'static, CleanupOutcome> {
        self.counts
            .credential_released
            .fetch_add(1, Ordering::SeqCst);
        self.inner.release(lease)
    }
}

impl WorkingResourceService for Resource {
    fn resolve(
        &self,
        scope: ScopeId,
        reference: WorkingResourceRef,
        access: ResourceAccess,
        representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        self.counts.resource_requests.fetch_add(1, Ordering::SeqCst);
        let lease = ResourceLease::consumer_owned(scope, reference, access, representation)
            .with_filesystem(MaterializedResourceRef::new("/unread/workspace").unwrap());
        answer(
            self.answer,
            &self.cancellation,
            Box::pin(async move { Ok(lease) }),
        )
    }

    fn create_temporary(
        &self,
        _scope: ScopeId,
        _access: ResourceAccess,
        _representation: ResourceRepresentation,
    ) -> BoxFuture<'static, Result<ResourceLease, RuntimeFailure>> {
        unreachable!("owned open resolves the caller's resource")
    }

    fn release(&self, _lease: ResourceLease) -> BoxFuture<'static, CleanupOutcome> {
        self.counts.resource_released.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { CleanupOutcome::Clean })
    }
}

struct Case {
    network: Answer,
    credential: Answer,
    resource: Answer,
    session_deadline: Option<u64>,
}

impl Default for Case {
    fn default() -> Self {
        Self {
            network: Answer::Ready,
            credential: Answer::Ready,
            resource: Answer::Ready,
            session_deadline: None,
        }
    }
}

impl Case {
    /// Prepares and opens one owned session, returning the refusal and the
    /// leases the open gave back.
    fn open(self) -> (&'static str, Arc<Counts>) {
        let cancellation = DiscoveryCancellation::new();
        let counts = Arc::new(Counts::default());
        let services = HostServices::new(ExecutionHostId::new("owned-startup-host").unwrap())
            // Deadline waits resolve at once, so only an unanswered request meets them.
            .with_time(Arc::new(FakeClock::immediate_at(NOW)))
            .with_task(Arc::new(FakeTaskService::threaded()))
            .with_blocking_work(Arc::new(FakeBlockingWorkService::threaded()))
            .with_network(Arc::new(Network {
                answer: self.network,
                cancellation: cancellation.clone(),
            }))
            .with_credential(Arc::new(Credential {
                answer: self.credential,
                cancellation: cancellation.clone(),
                inner: FakeCredentialService::secret(b"provider-key".to_vec()),
                counts: Arc::clone(&counts),
            }))
            .with_working_resource(Arc::new(Resource {
                answer: self.resource,
                cancellation: cancellation.clone(),
                counts: Arc::clone(&counts),
            }));
        let prepared = prepared(&services, cancellation, self.session_deadline);
        let error = block_on(prepared.open_session(services))
            .err()
            .expect("no case reaches a launched server");
        let code = match error.diagnostic().code() {
            CANCELLED => CANCELLED,
            TIMED_OUT => TIMED_OUT,
            other => panic!("unexpected owned startup failure: {other}"),
        };
        (code, counts)
    }
}

fn prepared(
    services: &HostServices,
    cancellation: DiscoveryCancellation,
    session_deadline: Option<u64>,
) -> OpenCodeOwnedPreparedSession {
    let profile_id = AccessProfileId::new("owned-startup-profile").unwrap();
    let authority = SupportAuthority::IntegrationMaintainerSupported;
    let profile = AccessProfile::new(
        profile_id.clone(),
        CredentialMechanism::ApiKey,
        EntitlementMetering::Unknown,
        EndpointAudience::new("owned-startup-audience").unwrap(),
        authority,
    )
    .with_credential_reference(CredentialRef::new("owned-startup-key").unwrap());
    let status = AccessStatus::new(
        profile_id,
        CredentialState::Ready,
        EntitlementState::Available,
        EndpointAuthorization::Allowed,
        RuntimeReadiness::Ready,
        authority,
    );
    let input = OpenCodePreparationInput::new(
        ConfiguredInstanceId::new("owned-startup").unwrap(),
        InstanceRevision::new("one").unwrap(),
        services.execution_host_id().clone(),
        InstanceTargetRef::new("owned-startup-target").unwrap(),
        profile,
        PreparedAccessEvidence::caller_asserted(status),
    );
    let mut session = OpenCodeSessionProfileInput::new(
        RequestId::new("owned-startup-request").unwrap(),
        OpenCodeModelSelection::new(
            ModelRouteId::new("owned-startup-route").unwrap(),
            ModelRouteRevision::new("one").unwrap(),
            ProviderId::new("fixture").unwrap(),
            ModelId::new("fixture-model").unwrap(),
        ),
        WorkingResourceRef::new("owned-startup-resource").unwrap(),
    );
    if let Some(ticks) = session_deadline {
        session = session.with_deadline(Deadline::at(MonotonicInstant::from_ticks(ticks)));
    }
    admit_owned(
        input,
        OpenCodeOwnedTarget {
            artifact: PathBuf::from("/unread/opencode"),
            artifact_pin: ArtifactPin::baseline(),
            scratch_root: PathBuf::from("/unread/scratch"),
            durable: None,
        },
        OpenCodePreparationProbe::new(
            ScopeId::new("owned-startup-probe").unwrap(),
            Deadline::at(MonotonicInstant::from_ticks(PROBE_DEADLINE)),
            cancellation,
        ),
        session,
        ProviderRecoveryPolicy::ManagedAllowed,
        None,
        services,
    )
    .expect("owned admission succeeds")
}

fn released(counts: &Counts) -> (usize, usize) {
    (
        counts.credential_released.load(Ordering::SeqCst),
        counts.resource_released.load(Ordering::SeqCst),
    )
}

#[test]
fn unanswered_host_requests_end_owned_open_at_the_deadline() {
    for (case, leases) in [
        (
            Case {
                network: Answer::Never,
                ..Case::default()
            },
            (0, 0),
        ),
        (
            Case {
                credential: Answer::Never,
                ..Case::default()
            },
            (0, 0),
        ),
        (
            Case {
                resource: Answer::Never,
                ..Case::default()
            },
            (1, 0),
        ),
    ] {
        let (code, counts) = case.open();
        assert_eq!(code, TIMED_OUT);
        assert_eq!(released(&counts), leases);
    }
}

#[test]
fn cancellation_ends_a_pending_owned_open() {
    for (case, leases) in [
        (
            Case {
                network: Answer::CancelledWhilePending,
                ..Case::default()
            },
            (0, 0),
        ),
        (
            Case {
                credential: Answer::CancelledWhilePending,
                ..Case::default()
            },
            (0, 0),
        ),
        (
            Case {
                resource: Answer::CancelledWhilePending,
                ..Case::default()
            },
            (1, 0),
        ),
    ] {
        let (code, counts) = case.open();
        assert_eq!(code, CANCELLED);
        assert_eq!(released(&counts), leases);
    }
}

#[test]
fn a_lease_that_arrives_after_the_stop_is_released() {
    for (case, leases) in [
        (
            Case {
                network: Answer::CancelledThenYields,
                ..Case::default()
            },
            (0, 0),
        ),
        (
            Case {
                credential: Answer::CancelledThenYields,
                ..Case::default()
            },
            (1, 0),
        ),
        (
            Case {
                resource: Answer::CancelledThenYields,
                ..Case::default()
            },
            (1, 1),
        ),
    ] {
        let (code, counts) = case.open();
        assert_eq!(code, CANCELLED);
        assert_eq!(released(&counts), leases);
    }
}

#[test]
fn an_earlier_session_deadline_bounds_owned_open() {
    let (code, counts) = Case {
        session_deadline: Some(NOW),
        ..Case::default()
    }
    .open();
    assert_eq!(code, TIMED_OUT);
    assert_eq!(counts.resource_requests.load(Ordering::SeqCst), 0);
    assert_eq!(released(&counts), (0, 0));
}
