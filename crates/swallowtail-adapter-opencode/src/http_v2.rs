//! Private client for the qualified OpenCode 2 HTTP/SSE wire.
mod callbacks;
mod deletion;
mod events;
pub(crate) mod models;
mod reconciliation;
mod replay;
mod sessions;
mod turn;

pub(crate) use reconciliation::observe_owned_reconciliation;
pub(crate) use replay::ReplayRequest;
pub(crate) use turn::{V2SessionConfig, V2SessionHandle, scope as operation_scope};

use crate::access::AccessLeases;
use crate::driver::{Interrupt, OnInterrupt, race_controls, race_with_wait};
use crate::failure::failure;
use crate::opencode_server_binding;
use crate::prepared::ApprovedEndpoint;
use crate::selection::{HTTP_DRIVER_ID, HTTP_FACADE_ID, classify_plan, qualified_plan_binding};
use crate::transport::transport_failure;
use serde::{Deserialize, de::DeserializeOwned};
use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::task::{Context, Poll};
use swallowtail_core::{
    CredentialMechanism, ExtensionNamespace, InstanceOwnership, InterfaceCompatibilityAssessment,
    InterfaceVersionBinding, PreflightPlan, ResourceAccess, SessionAccessPolicy,
};
use swallowtail_runtime::{
    BoxFuture, CleanupOutcome, Deadline, DiscoveryCancellation, HostServices,
    ImmediateCancellation, RuntimeFailure, ScopeId, WorkingResourceRef,
};
use swallowtail_transport_http::{
    HttpRequest, HttpResponse, HttpTransport, Method, SseDecodeError, SseDecoder, SseFrame,
    StreamError, StreamItem as SharedStreamItem, Subscription as SharedSubscription,
    TransportError,
};

const RESPONSE_LIMIT: usize = 4 * 1024 * 1024;
const CURSOR_LIMIT: usize = 4096;

pub(crate) struct Attachment {
    plan: PreflightPlan,
    endpoint: Option<ApprovedEndpoint>,
}

impl Attachment {
    pub(crate) fn for_plan(
        plan: PreflightPlan,
        endpoint: Option<ApprovedEndpoint>,
    ) -> Result<Self, RuntimeFailure> {
        classify_plan(&plan)?;
        Ok(Self { plan, endpoint })
    }

    fn matches_endpoint(&self, endpoint: &str) -> bool {
        self.endpoint
            .as_ref()
            .is_none_or(|expected| expected.matches(endpoint))
    }

    #[cfg(test)]
    /// Observes the reported version of the approved target. Artifact custody
    /// is established by the frozen evidence, outside this version probe.
    pub(crate) async fn probe(
        plan: PreflightPlan,
        scope: ScopeId,
        services: &HostServices,
        control: ReadControl<'_>,
    ) -> Result<Self, RuntimeFailure> {
        let version = check_plan(&plan, services)?;
        control.check(services)?;
        let mut access = AccessLeases::acquire(&plan, scope.clone(), services, None).await?;
        let read = Read {
            endpoint: &access.endpoint,
            auth: None,
            directory: access.directory.as_deref(),
            scope,
            services,
            control,
        };
        let result = read.verify_version(version).await;
        finish(result, access.release(services).await)?;
        Ok(Self {
            plan,
            endpoint: Some(ApprovedEndpoint::new(access.endpoint)),
        })
    }

    async fn read<T>(
        &self,
        plan: &PreflightPlan,
        resource: &WorkingResourceRef,
        scope: ScopeId,
        services: &HostServices,
        control: ReadControl<'_>,
        operation: impl AsyncFnOnce(&Read<'_>) -> Result<T, RuntimeFailure>,
    ) -> Result<(T, CleanupOutcome), RuntimeFailure> {
        let version = self.check_binding(plan, services)?;
        control.check(services)?;
        let policy = SessionAccessPolicy::ambient_harness(ResourceAccess::Read);
        let mut access =
            AccessLeases::acquire(plan, scope.clone(), services, Some((resource, &policy))).await?;
        let read = Read {
            endpoint: &access.endpoint,
            auth: None,
            directory: access.directory.as_deref(),
            scope,
            services,
            control,
        };
        let matched = self.matches_endpoint(&access.endpoint)
            && access
                .resource
                .as_ref()
                .is_some_and(|lease| lease.scope() == &read.scope);
        let result = async {
            if !matched {
                return Err(binding_mismatch());
            }
            read.verify_version(version).await?;
            operation(&read).await
        }
        .await;
        let cleanup = access.release(services).await;
        Ok((finish(result, cleanup.clone())?, cleanup))
    }

    fn check_binding<'a>(
        &self,
        plan: &'a PreflightPlan,
        services: &HostServices,
    ) -> Result<&'a InterfaceVersionBinding, RuntimeFailure> {
        let version = check_plan(plan, services)?;
        if self.plan.instance_id() != plan.instance_id()
            || self.plan.instance_revision() != plan.instance_revision()
            || self.plan.instance_target_ref() != plan.instance_target_ref()
            || self.plan.execution_host_id() != plan.execution_host_id()
            || self.plan.endpoint_audience() != plan.endpoint_audience()
            || self.plan.credential_reference() != plan.credential_reference()
            || self.plan.access_profile_id() != plan.access_profile_id()
            || self.plan.credential_mechanism() != plan.credential_mechanism()
            || self.plan.driver_identity() != plan.driver_identity()
            || self.plan.protocol_facade_id() != plan.protocol_facade_id()
            || self.plan.instance_policy_id() != plan.instance_policy_id()
            || !self
                .plan
                .interface_versions()
                .any(|binding| binding == version)
        {
            return Err(binding_mismatch());
        }
        Ok(version)
    }
}

#[expect(
    clippy::expect_used,
    reason = "constructor input is a static literal that always satisfies its checks"
)]
fn check_plan<'a>(
    plan: &'a PreflightPlan,
    services: &HostServices,
) -> Result<&'a InterfaceVersionBinding, RuntimeFailure> {
    let delegated = CredentialMechanism::ProviderSpecific(
        ExtensionNamespace::new("opencode/delegated-auth").expect("static namespace is valid"),
    );
    if plan.credential_mechanism() != &delegated
        || plan.execution_host_id() != services.execution_host_id()
        || plan.driver_identity().id().as_str() != HTTP_DRIVER_ID
        || plan.protocol_facade_id().as_str() != HTTP_FACADE_ID
        || plan.ownership() != InstanceOwnership::ExternalAttached
        || plan.credential_reference().is_none()
    {
        return Err(binding_mismatch());
    }
    qualified_plan_binding(plan)
        .map(|(binding, _)| binding)
        .map_err(|_| binding_mismatch())
}

struct Read<'a> {
    endpoint: &'a str,
    auth: Option<&'a swallowtail_transport_http::SecretHeader>,
    directory: Option<&'a str>,
    scope: ScopeId,
    services: &'a HostServices,
    control: ReadControl<'a>,
}

impl Read<'_> {
    fn directory(&self) -> Result<&str, RuntimeFailure> {
        self.directory
            .filter(|directory| directory.starts_with('/'))
            .ok_or_else(binding_mismatch)
    }

    async fn verify_version(
        &self,
        expected: &InterfaceVersionBinding,
    ) -> Result<(), RuntimeFailure> {
        let response = self.execute_raw(info_request()).await?;
        let (binding, _) = observe_info(&response)?;
        if &binding != expected {
            return Err(binding_mismatch());
        }
        Ok(())
    }

    pub(super) async fn execute_raw(
        &self,
        request: HttpRequest,
    ) -> Result<HttpResponse, RuntimeFailure> {
        self.execute_observed(request, |_| {}).await
    }

    /// Records the response to a mutation even when a stop wins while it is in flight.
    #[expect(clippy::expect_used, reason = "the drain race always returns a result")]
    async fn execute_observed(
        &self,
        request: HttpRequest,
        observe: impl FnOnce(&HttpResponse) + Send,
    ) -> Result<HttpResponse, RuntimeFailure> {
        let time = self.control.check(self.services)?;
        let cancellation = self
            .control
            .cancellation
            .map(ReadCancellation::wait_requested);
        let deadline = time.map(|(service, deadline)| service.wait_until(deadline));
        let abort = Arc::new(AtomicBool::new(false));
        let transport = HttpTransport::new();
        let request = match self.auth {
            Some(auth) => request.with_secret_header(auth.clone()),
            None => request,
        };
        let work = transport.execute(
            self.scope.clone(),
            self.endpoint,
            request,
            self.services,
            Arc::clone(&abort),
        );
        let race = race_with_wait(work, cancellation, deadline, &abort, OnInterrupt::Drain).await;
        let result = race.value.expect("drained HTTP request");
        if let Ok(response) = &result {
            observe(response);
        }
        if let Some(interrupt) = race.interrupt {
            return Err(interrupted(interrupt));
        }
        result.map_err(transport_failure)
    }

    async fn get<T: DeserializeOwned>(
        &self,
        request: HttpRequest,
    ) -> Result<(T, usize), RuntimeFailure> {
        let response = self.execute_raw(request).await?;
        match response.status {
            200 => {}
            401 | 403 => {
                return Err(failure(
                    "swallowtail.opencode.v2.delegated_access_denied",
                    "OpenCode refused the host-delegated access",
                ));
            }
            _ => {
                return Err(failure(
                    "swallowtail.opencode.v2.read_failed",
                    "OpenCode v2 read did not return success",
                ));
            }
        }
        let data = serde_json::from_slice(&response.body).map_err(|_| malformed())?;
        Ok((data, response.body.len()))
    }
}

pub(super) struct EventSubscription(SharedSubscription<SseFrame, SseDecodeError>);

impl EventSubscription {
    pub(super) async fn close(self) -> Result<(), RuntimeFailure> {
        self.0.close().await.map_err(stream_failure)
    }

    pub(super) fn poll_next(
        &mut self,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Vec<u8>, RuntimeFailure>>> {
        loop {
            match self.0.poll_next(context) {
                Poll::Ready(Some(Ok(SharedStreamItem::Body(event)))) => {
                    return Poll::Ready(Some(Ok(event.into_parts().1)));
                }
                Poll::Ready(Some(Ok(SharedStreamItem::Headers(_)))) => {}
                Poll::Ready(Some(Err(error))) => {
                    return Poll::Ready(Some(Err(stream_failure(error))));
                }
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

pub(super) fn subscribe_events(
    scope: ScopeId,
    endpoint: &crate::managed::ControlEndpoint,
    services: &HostServices,
    cancelled: Arc<AtomicBool>,
) -> Result<EventSubscription, RuntimeFailure> {
    let request = HttpRequest::new(Method::Get, "/api/event")
        .with_header("accept", "text/event-stream")
        .with_response_limit(RESPONSE_LIMIT);
    let subscription = HttpTransport::new()
        .subscribe(
            scope,
            &endpoint.url,
            endpoint.request(request),
            SseDecoder::default(),
            services,
            cancelled,
        )
        .map_err(transport_failure)?;
    Ok(EventSubscription(subscription))
}

pub(super) async fn execute_tracked<G: Send + 'static>(
    scope: ScopeId,
    endpoint: String,
    request: HttpRequest,
    services: &HostServices,
    cancelled: Arc<AtomicBool>,
    worker_guard: G,
) -> Result<HttpResponse, RuntimeFailure> {
    let blocking = services
        .blocking_work()
        .cloned()
        .ok_or_else(|| transport_failure(TransportError::BlockingServiceMissing))?;
    let (sender, receiver) = futures_channel::oneshot::channel();
    blocking
        .run(
            scope,
            Box::new(move || {
                let _guard = worker_guard;
                let result = HttpTransport::new().execute_blocking(&endpoint, request, &cancelled);
                let _ = sender.send(result);
                Ok(())
            }),
        )
        .await
        .map_err(|_| transport_failure(TransportError::Transport))?;
    receiver
        .await
        .map_err(|_| transport_failure(TransportError::BlockingResultMissing))?
        .map_err(transport_failure)
}

pub(super) async fn complete_before_deadline<T>(
    work: impl Future<Output = Result<T, RuntimeFailure>>,
    deadline: Option<Deadline>,
    services: &HostServices,
    cancelled: Arc<AtomicBool>,
    timeout_code: &'static str,
    timeout_message: &'static str,
) -> Result<T, RuntimeFailure> {
    let Some(deadline) = deadline else {
        return work.await;
    };
    let time = services.time().ok_or_else(|| {
        failure(
            "swallowtail.opencode.v2.time_service_missing",
            "Deadline-bound OpenCode v2 operation requires a time service",
        )
    })?;
    if time.now() >= deadline.instant() {
        cancelled.store(true, std::sync::atomic::Ordering::SeqCst);
        return Err(failure(timeout_code, timeout_message));
    }
    let race = race_controls(
        work,
        None,
        Some(time.wait_until(deadline)),
        &cancelled,
        OnInterrupt::Abandon,
    )
    .await;
    match (race.value, race.interrupt) {
        (Some(result), _) => result,
        (None, _) => Err(failure(timeout_code, timeout_message)),
    }
}

fn stream_failure(error: StreamError<SseDecodeError>) -> RuntimeFailure {
    match error {
        StreamError::Transport(error) => transport_failure(error),
        StreamError::Decode(_) => malformed(),
        StreamError::Status { .. } => failure(
            "swallowtail.opencode.v2.sse_http_failed",
            "OpenCode v2 SSE subscription failed",
        ),
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ReadControl<'a> {
    pub(crate) cancellation: Option<&'a dyn ReadCancellation>,
    pub(crate) deadline: Option<Deadline>,
}

impl ReadControl<'_> {
    fn check<'a>(
        &self,
        services: &'a HostServices,
    ) -> Result<Option<(&'a dyn swallowtail_runtime::TimeService, Deadline)>, RuntimeFailure> {
        if self
            .cancellation
            .is_some_and(ReadCancellation::is_requested)
        {
            return Err(interrupted(Interrupt::Cancelled));
        }
        self.deadline
            .map(|deadline| {
                let time = services.time().ok_or_else(|| {
                    failure(
                        "swallowtail.opencode.v2.time_service_missing",
                        "OpenCode read deadline requires a time service",
                    )
                })?;
                if time.now() >= deadline.instant() {
                    return Err(interrupted(Interrupt::Deadline));
                }
                Ok((time.as_ref(), deadline))
            })
            .transpose()
    }
}

pub(crate) trait ReadCancellation: Sync {
    fn is_requested(&self) -> bool;
    fn wait_requested(&self) -> BoxFuture<'_, ()>;
}

impl ReadCancellation for Arc<ImmediateCancellation> {
    fn is_requested(&self) -> bool {
        self.as_ref().is_requested()
    }

    fn wait_requested(&self) -> BoxFuture<'_, ()> {
        self.as_ref().wait_requested()
    }
}

impl ReadCancellation for DiscoveryCancellation {
    fn is_requested(&self) -> bool {
        self.is_requested()
    }

    fn wait_requested(&self) -> BoxFuture<'_, ()> {
        self.wait_requested()
    }
}

#[derive(Deserialize)]
struct Data<T> {
    data: T,
}

#[derive(Deserialize)]
struct Page<T> {
    data: Vec<T>,
    cursor: Cursors,
}

#[derive(Deserialize)]
struct Cursors {
    next: Option<String>,
}

#[derive(Deserialize, PartialEq, Eq)]
struct Location {
    directory: String,
}

impl Location {
    fn check(&self, directory: &str) -> Result<(), RuntimeFailure> {
        if self.directory == directory {
            Ok(())
        } else {
            Err(binding_mismatch())
        }
    }
}

pub(crate) fn info_request() -> HttpRequest {
    get("/api/info")
}

pub(crate) fn observe_info(
    response: &HttpResponse,
) -> Result<(InterfaceVersionBinding, InterfaceCompatibilityAssessment), RuntimeFailure> {
    if matches!(response.status, 401 | 403) {
        return Err(failure(
            "swallowtail.opencode.v2.delegated_access_denied",
            "OpenCode refused the host-delegated access",
        ));
    }
    if response.status != 200 {
        return Err(malformed());
    }
    #[derive(Deserialize)]
    struct Info {
        version: String,
        #[serde(rename = "pid")]
        _pid: u64,
        #[serde(rename = "urls")]
        _urls: Vec<String>,
        #[serde(rename = "paths")]
        _paths: Paths,
    }

    #[derive(Deserialize)]
    struct Paths {
        #[serde(rename = "tmp")]
        _tmp: String,
    }

    let info: Info = serde_json::from_slice(&response.body).map_err(|_| malformed())?;
    let binding = opencode_server_binding(&info.version).ok_or_else(|| {
        failure(
            "swallowtail.opencode.version_invalid",
            "OpenCode returned an invalid server version",
        )
    })?;
    let compatibility = crate::opencode_http_claim().assess(binding.version());
    if !compatibility.is_permitted() {
        return Err(failure(
            "swallowtail.opencode.version_unsupported",
            "OpenCode server did not report the exact qualified v2 version",
        ));
    }
    Ok((binding, compatibility))
}

fn get(path: impl Into<String>) -> HttpRequest {
    HttpRequest::new(Method::Get, path)
        .with_header("accept", "application/json")
        .with_response_limit(RESPONSE_LIMIT)
}

fn post(path: impl Into<String>, body: Option<Vec<u8>>) -> HttpRequest {
    let mut request = HttpRequest::new(Method::Post, path)
        .with_header("accept", "application/json")
        .with_response_limit(RESPONSE_LIMIT);
    if let Some(body) = body {
        request = request
            .with_header("content-type", "application/json")
            .with_body(body);
    }
    request
}

fn delete(path: impl Into<String>) -> HttpRequest {
    HttpRequest::new(Method::Delete, path)
        .with_header("accept", "application/json")
        .with_response_limit(RESPONSE_LIMIT)
}

fn validate_cursor(cursor: &str, limit: usize) -> Result<(), RuntimeFailure> {
    if cursor.is_empty()
        || cursor.len() > limit
        || !cursor.bytes().all(|byte| byte.is_ascii_graphic())
    {
        return Err(failure(
            "swallowtail.opencode.v2.cursor_invalid",
            "OpenCode returned an invalid or oversized body cursor",
        ));
    }
    Ok(())
}

pub(crate) fn finish<T>(
    result: Result<T, RuntimeFailure>,
    cleanup: CleanupOutcome,
) -> Result<T, RuntimeFailure> {
    let value = result?;
    match cleanup {
        CleanupOutcome::Clean | CleanupOutcome::NotApplicable => Ok(value),
        _ => Err(failure(
            "swallowtail.opencode.v2.cleanup_failed",
            "OpenCode v2 read could not release its local leases",
        )),
    }
}

pub(crate) fn interrupted(interrupt: Interrupt) -> RuntimeFailure {
    match interrupt {
        Interrupt::Cancelled => failure(
            "swallowtail.opencode.v2.cancelled",
            "OpenCode v2 operation was cancelled",
        ),
        Interrupt::Deadline => failure(
            "swallowtail.opencode.v2.timed_out",
            "OpenCode v2 operation exceeded its deadline",
        ),
    }
}

fn binding_mismatch() -> RuntimeFailure {
    failure(
        "swallowtail.opencode.v2.binding_mismatch",
        "OpenCode v2 read did not match its approved server or resource binding",
    )
}

fn malformed() -> RuntimeFailure {
    failure(
        "swallowtail.opencode.v2.malformed",
        "OpenCode returned malformed v2 read evidence",
    )
}

#[cfg(test)]
mod slice2_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod shipped_test;

#[cfg(test)]
mod test_services;
