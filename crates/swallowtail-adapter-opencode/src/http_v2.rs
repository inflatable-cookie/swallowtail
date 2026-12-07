//! Private read-side client for the pinned OpenCode 2.4.5 wire.
mod models;
mod replay;
mod sessions;

use crate::access::AccessLeases;
use crate::driver::{Interrupt, OnInterrupt, race_controls};
use crate::failure::failure;
use crate::opencode_server_binding;
use crate::transport::transport_failure;
use serde::{Deserialize, de::DeserializeOwned};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use swallowtail_core::{
    CredentialMechanism, ExtensionNamespace, InstanceOwnership, PreflightPlan, ResourceAccess,
    SessionAccessPolicy,
};
use swallowtail_runtime::{
    CleanupOutcome, Deadline, HostServices, ImmediateCancellation, RuntimeFailure, ScopeId,
    WorkingResourceRef,
};
use swallowtail_transport_http::{HttpRequest, HttpTransport, Method};

const VERSION: &str = "2.4.5";
const RESPONSE_LIMIT: usize = 4 * 1024 * 1024;
const CURSOR_LIMIT: usize = 4096;

pub(crate) struct Attachment {
    plan: PreflightPlan,
    endpoint: String,
}

impl Attachment {
    /// Observes the reported version of the approved target. Artifact custody
    /// is established by the frozen evidence, outside this version probe.
    pub(crate) async fn probe(
        plan: PreflightPlan,
        scope: ScopeId,
        services: &HostServices,
        control: ReadControl<'_>,
    ) -> Result<Self, RuntimeFailure> {
        check_plan(&plan, services)?;
        control.check(services)?;
        let mut access = AccessLeases::acquire(&plan, scope.clone(), services, None).await?;
        let read = Read {
            access: &access,
            scope,
            services,
            control,
        };
        let result = read.verify_version().await;
        finish(result, access.release(services).await)?;
        Ok(Self {
            plan,
            endpoint: access.endpoint,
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
        self.check_binding(plan, services)?;
        control.check(services)?;
        let policy = SessionAccessPolicy::ambient_harness(ResourceAccess::Read);
        let mut access =
            AccessLeases::acquire(plan, scope.clone(), services, Some((resource, &policy))).await?;
        let read = Read {
            access: &access,
            scope,
            services,
            control,
        };
        let result = async {
            if self.endpoint != access.endpoint
                || access
                    .resource
                    .as_ref()
                    .is_none_or(|lease| lease.scope() != &read.scope)
            {
                return Err(binding_mismatch());
            }
            read.verify_version().await?;
            operation(&read).await
        }
        .await;
        let cleanup = access.release(services).await;
        Ok((finish(result, cleanup.clone())?, cleanup))
    }

    fn check_binding(
        &self,
        plan: &PreflightPlan,
        services: &HostServices,
    ) -> Result<(), RuntimeFailure> {
        check_plan(plan, services)?;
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
        {
            return Err(binding_mismatch());
        }
        Ok(())
    }
}

fn check_plan(plan: &PreflightPlan, services: &HostServices) -> Result<(), RuntimeFailure> {
    let version = opencode_server_binding(VERSION).expect("static version is valid");
    let delegated = CredentialMechanism::ProviderSpecific(
        ExtensionNamespace::new("opencode/delegated-auth").expect("static namespace is valid"),
    );
    if plan.credential_mechanism() != &delegated
        || plan.execution_host_id() != services.execution_host_id()
        || plan.ownership() != InstanceOwnership::ExternalAttached
        || !plan.interface_versions().any(|binding| binding == &version)
        || plan
            .interface_versions()
            .filter(|binding| binding.axis() == version.axis())
            .count()
            != 1
        || plan.credential_reference().is_none()
    {
        return Err(binding_mismatch());
    }
    Ok(())
}

struct Read<'a> {
    access: &'a AccessLeases,
    scope: ScopeId,
    services: &'a HostServices,
    control: ReadControl<'a>,
}

impl Read<'_> {
    fn directory(&self) -> Result<&str, RuntimeFailure> {
        self.access
            .directory
            .as_deref()
            .filter(|directory| directory.starts_with('/'))
            .ok_or_else(binding_mismatch)
    }

    async fn verify_version(&self) -> Result<(), RuntimeFailure> {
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

        let (info, _) = self.get::<Info>(get("/api/info")).await?;
        if info.version != VERSION {
            return Err(failure(
                "swallowtail.opencode.v2.version_mismatch",
                "OpenCode server did not report the exact pinned v2 version",
            ));
        }
        Ok(())
    }

    async fn get<T: DeserializeOwned>(
        &self,
        request: HttpRequest,
    ) -> Result<(T, usize), RuntimeFailure> {
        let time = self.control.check(self.services)?;
        let cancellation = self.control.cancellation;
        let deadline = time.map(|(service, deadline)| service.wait_until(deadline));
        let abort = Arc::new(AtomicBool::new(false));
        let transport = HttpTransport::new();
        let work = transport.execute(
            self.scope.clone(),
            &self.access.endpoint,
            request,
            self.services,
            Arc::clone(&abort),
        );
        let race = race_controls(work, cancellation, deadline, &abort, OnInterrupt::Drain).await;
        if let Some(interrupt) = race.interrupt {
            return Err(interrupted(interrupt));
        }
        let response = race
            .value
            .expect("drained HTTP request")
            .map_err(transport_failure)?;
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

#[derive(Clone, Copy, Default)]
pub(crate) struct ReadControl<'a> {
    pub(crate) cancellation: Option<&'a ImmediateCancellation>,
    pub(crate) deadline: Option<Deadline>,
}

impl ReadControl<'_> {
    fn check<'a>(
        &self,
        services: &'a HostServices,
    ) -> Result<Option<(&'a dyn swallowtail_runtime::TimeService, Deadline)>, RuntimeFailure> {
        if self
            .cancellation
            .is_some_and(ImmediateCancellation::is_requested)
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

fn get(path: impl Into<String>) -> HttpRequest {
    HttpRequest::new(Method::Get, path)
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

fn finish<T>(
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

fn interrupted(interrupt: Interrupt) -> RuntimeFailure {
    match interrupt {
        Interrupt::Cancelled => failure(
            "swallowtail.opencode.v2.cancelled",
            "OpenCode v2 read was cancelled",
        ),
        Interrupt::Deadline => failure(
            "swallowtail.opencode.v2.timed_out",
            "OpenCode v2 read exceeded its deadline",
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
mod tests;
