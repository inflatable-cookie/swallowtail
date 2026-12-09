//! Library-owned interactive sign-in loop for Contract 057.
//!
//! Swallowtail owns start, poll, complete, cancel, and timeout. Host ports open
//! a URL, bind a loopback callback, display a device code, or spawn an approved
//! login helper through process authority. [`swallowtail_core::SignInAction`]
//! remains an advertisement. ACP authenticate and Contract 017 delegated login
//! are not this loop.

use super::{ConnectionLifecycleStore, ConnectionLifecycleStoreFailure};
use crate::{
    ApprovedUrlRef, BoxFuture, CredentialRef, Deadline, DeviceCodePrompt, HostServices,
    ProcessHandle, ProcessRequest, RuntimeFailure, ScopeId,
};
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use swallowtail_core::{
    AccessProfile, AccessProfileId, AddableRouteId, AdmittedInstanceRecord, ConfiguredInstanceId,
    CredentialFieldDescriptor, CredentialFieldId, CredentialMechanism, EndpointAudience,
    EntitlementMetering, HostServiceKind, IntegrationFamilyId, SafeDiagnostic,
};

/// Kind of library-owned sign-in loop.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum SignInKind {
    /// Interactive OAuth through URL-open and loopback-callback ports.
    InteractiveOauth,
    /// Device OAuth through the device-code display port.
    DeviceOauth,
    /// Delegated CLI login through process authority.
    DelegatedCliLogin,
    /// API-key collection through credential-field descriptors.
    ApiKeyCollection,
}

/// Observed status of one sign-in session.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum SignInStatus {
    /// Ports or process work have started. No credential yet.
    Started,
    /// The loop is waiting for a host callback, device finish, process, or field.
    InProgress,
    /// Host proof is present and complete may run.
    ReadyToComplete,
    /// Complete materialized a credential reference.
    Completed,
    /// The caller cancelled the loop.
    Cancelled,
    /// The host monotonic clock passed the supplied deadline.
    TimedOut,
}

/// Stable reason a sign-in loop failed.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum SignInFailureKind {
    /// A required host port is missing.
    MissingHostPort,
    /// Kind and credential mechanism do not match.
    MechanismMismatch,
    /// Complete would change endpoint audience.
    AudienceMismatch,
    /// Complete would change billing authority.
    BillingMismatch,
    /// Complete would change the bound account.
    AccountMismatch,
    /// The session is not in a state that allows this step.
    InvalidState,
    /// An advertised credential field is missing or unknown.
    UnknownCredentialField,
    /// Required API-key fields have not been submitted.
    Incomplete,
    /// The admitted instance is absent from the store.
    InstanceAbsent,
    /// The store rejected the credential reference write.
    Store,
    /// A host port returned a runtime failure.
    HostPort,
}

/// Rejection raised by the library-owned sign-in loop.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignInFailure {
    kind: SignInFailureKind,
    diagnostic: SafeDiagnostic,
}

impl SignInFailure {
    fn new(kind: SignInFailureKind, code: &'static str, message: &'static str) -> Self {
        Self {
            kind,
            diagnostic: SafeDiagnostic::new(code, message),
        }
    }

    fn missing_port(kind: HostServiceKind) -> Self {
        let message = match kind {
            HostServiceKind::UrlOpen => "Sign-in loop requires a URL-open host port",
            HostServiceKind::LoopbackCallback => {
                "Sign-in loop requires a loopback-callback host port"
            }
            HostServiceKind::DeviceCodeDisplay => {
                "Sign-in loop requires a device-code display host port"
            }
            HostServiceKind::Process => "Delegated CLI login requires process host authority",
            HostServiceKind::Time => "Sign-in timeout requires a host time service",
            _ => "Sign-in loop requires a host port",
        };
        Self {
            kind: SignInFailureKind::MissingHostPort,
            diagnostic: SafeDiagnostic::new("swallowtail.sign_in.missing_host_port", message),
        }
    }

    fn from_port(failure: RuntimeFailure) -> Self {
        Self {
            kind: SignInFailureKind::HostPort,
            diagnostic: failure.diagnostic().clone(),
        }
    }

    fn from_store(failure: ConnectionLifecycleStoreFailure) -> Self {
        Self {
            kind: SignInFailureKind::Store,
            diagnostic: failure.diagnostic().clone(),
        }
    }

    #[must_use]
    /// Returns the stable failure classification.
    pub const fn kind(&self) -> SignInFailureKind {
        self.kind
    }

    #[must_use]
    /// Returns the redacted sign-in diagnostic.
    pub const fn diagnostic(&self) -> &SafeDiagnostic {
        &self.diagnostic
    }
}

impl fmt::Display for SignInFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.diagnostic.fmt(formatter)
    }
}

impl Error for SignInFailure {}

/// Method-specific host work for one sign-in start.
#[derive(Clone, Debug)]
pub enum SignInMethod {
    /// Open a host-approved authorize URL and wait for a loopback callback.
    InteractiveOauth {
        /// Host-approved authorize URL. Never a token.
        authorize_url: ApprovedUrlRef,
        /// Store field that receives the materialized credential reference.
        credential_field: CredentialFieldId,
    },
    /// Display a device code and wait for host authorization.
    DeviceOauth {
        /// User-visible device prompt displayed by the host.
        prompt: DeviceCodePrompt,
        /// Store field that receives the materialized credential reference.
        credential_field: CredentialFieldId,
    },
    /// Spawn an approved login helper. Process authority stays on Process.
    DelegatedCliLogin {
        /// Approved helper launch. The host still owns the executable.
        process: ProcessRequest,
        /// Credential reference the helper is expected to populate.
        credential: CredentialRef,
        /// Store field that receives the credential reference.
        credential_field: CredentialFieldId,
    },
    /// Collect API-key field descriptors into opaque credential references.
    ApiKeyCollection {
        /// Advertised fields. Descriptors never carry secret bytes.
        fields: Vec<CredentialFieldDescriptor>,
    },
}

/// Frozen authority for one sign-in loop.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignInAuthorityBinding {
    mechanism: CredentialMechanism,
    audience: EndpointAudience,
    billing: EntitlementMetering,
    account: Option<AccessProfileId>,
    existing_credential: Option<CredentialRef>,
}

impl SignInAuthorityBinding {
    #[must_use]
    /// Creates a binding that complete must not change.
    pub fn new(
        mechanism: CredentialMechanism,
        audience: EndpointAudience,
        billing: EntitlementMetering,
    ) -> Self {
        Self {
            mechanism,
            audience,
            billing,
            account: None,
            existing_credential: None,
        }
    }

    #[must_use]
    /// Binds an existing account identity. Complete cannot change it.
    pub fn with_account(mut self, account: AccessProfileId) -> Self {
        self.account = Some(account);
        self
    }

    #[must_use]
    /// Binds an existing credential reference. Complete cannot replace it.
    pub fn with_existing_credential(mut self, credential: CredentialRef) -> Self {
        self.existing_credential = Some(credential);
        self
    }

    #[must_use]
    /// Returns the frozen credential mechanism.
    pub const fn mechanism(&self) -> &CredentialMechanism {
        &self.mechanism
    }

    #[must_use]
    /// Returns the frozen endpoint audience.
    pub const fn audience(&self) -> &EndpointAudience {
        &self.audience
    }

    #[must_use]
    /// Returns the frozen billing authority.
    pub const fn billing(&self) -> &EntitlementMetering {
        &self.billing
    }

    #[must_use]
    /// Returns the frozen account identity, when one was bound.
    pub const fn account(&self) -> Option<&AccessProfileId> {
        self.account.as_ref()
    }

    #[must_use]
    /// Returns the existing credential that complete must not replace.
    pub const fn existing_credential(&self) -> Option<&CredentialRef> {
        self.existing_credential.as_ref()
    }
}

type CredentialAuthorityLookup =
    dyn Fn(&ScopeId, &CredentialRef) -> Result<AccessProfile, RuntimeFailure> + Send + Sync;

#[derive(Clone)]
struct CredentialAuthority(Arc<CredentialAuthorityLookup>);

impl fmt::Debug for CredentialAuthority {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("<host credential authority>")
    }
}

/// Host-owned input for starting one sign-in loop.
#[derive(Clone, Debug)]
pub struct SignInStartRequest {
    scope: ScopeId,
    instance_id: ConfiguredInstanceId,
    family: IntegrationFamilyId,
    route_id: AddableRouteId,
    binding: SignInAuthorityBinding,
    method: SignInMethod,
    deadline: Option<Deadline>,
    credential_authority: Option<CredentialAuthority>,
}

impl SignInStartRequest {
    /// Creates a sign-in start for one admitted instance, route, and method.
    #[must_use]
    pub fn new(
        scope: ScopeId,
        instance_id: ConfiguredInstanceId,
        family: IntegrationFamilyId,
        route_id: AddableRouteId,
        binding: SignInAuthorityBinding,
        method: SignInMethod,
    ) -> Self {
        Self {
            scope,
            instance_id,
            family,
            route_id,
            binding,
            method,
            deadline: None,
            credential_authority: None,
        }
    }

    #[must_use]
    /// Sets an explicit monotonic deadline. Timeout is observed through Time.
    pub const fn with_deadline(mut self, deadline: Deadline) -> Self {
        self.deadline = Some(deadline);
        self
    }

    /// Supplies the host's authority lookup for completion.
    ///
    /// After host cleanup, the lookup runs for each materialized credential
    /// reference, including on retries. Report the actual access profile for
    /// that scope and reference, with the same reference attached to the
    /// profile. The profile ID identifies the account. The lookup is read-only
    /// and must resolve immediately. Completion requires this evidence even
    /// without a store.
    #[must_use]
    pub fn with_credential_authority(
        mut self,
        lookup: impl Fn(&ScopeId, &CredentialRef) -> Result<AccessProfile, RuntimeFailure>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        self.credential_authority = Some(CredentialAuthority(Arc::new(lookup)));
        self
    }
}

/// Materialized result of a successful sign-in complete.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SignInOutcome {
    instance_id: ConfiguredInstanceId,
    route_id: AddableRouteId,
    audience: EndpointAudience,
    mechanism: CredentialMechanism,
    billing: EntitlementMetering,
    credential_refs: BTreeMap<CredentialFieldId, CredentialRef>,
}

impl SignInOutcome {
    #[must_use]
    /// Returns the instance the loop started for.
    pub const fn instance_id(&self) -> &ConfiguredInstanceId {
        &self.instance_id
    }

    #[must_use]
    /// Returns the route the loop started for.
    pub const fn route_id(&self) -> &AddableRouteId {
        &self.route_id
    }

    #[must_use]
    /// Returns the frozen endpoint audience.
    pub const fn audience(&self) -> &EndpointAudience {
        &self.audience
    }

    #[must_use]
    /// Returns the frozen credential mechanism.
    pub const fn mechanism(&self) -> &CredentialMechanism {
        &self.mechanism
    }

    #[must_use]
    /// Returns the frozen billing authority.
    pub const fn billing(&self) -> &EntitlementMetering {
        &self.billing
    }

    /// Iterates materialized credential references in stable field-id order.
    pub fn credential_refs(
        &self,
    ) -> impl ExactSizeIterator<Item = (&CredentialFieldId, &CredentialRef)> {
        self.credential_refs.iter()
    }
}

enum PendingSignInPoll {
    Loopback(BoxFuture<'static, Result<Option<crate::LoopbackCallbackReceipt>, RuntimeFailure>>),
    Device(BoxFuture<'static, Result<Option<crate::DeviceAuthorizationReceipt>, RuntimeFailure>>),
    Delegated(BoxFuture<'static, Result<crate::ProcessExit, RuntimeFailure>>),
}

/// In-flight library-owned sign-in session.
pub struct SignInSession {
    scope: ScopeId,
    instance_id: ConfiguredInstanceId,
    family: IntegrationFamilyId,
    route_id: AddableRouteId,
    binding: SignInAuthorityBinding,
    credential_authority: Option<CredentialAuthority>,
    kind: SignInKind,
    deadline: Option<Deadline>,
    status: SignInStatus,
    loopback: Option<crate::LoopbackCallbackLease>,
    loopback_service: Option<Arc<dyn crate::LoopbackCallbackService>>,
    loopback_receipt: Option<crate::LoopbackCallbackReceipt>,
    device_receipt: Option<crate::DeviceAuthorizationReceipt>,
    process: Option<Arc<dyn ProcessHandle>>,
    delegated_credential: Option<CredentialRef>,
    credential_field: Option<CredentialFieldId>,
    api_key_fields: BTreeMap<CredentialFieldId, CredentialFieldDescriptor>,
    credential_refs: BTreeMap<CredentialFieldId, CredentialRef>,
    pending_poll: Mutex<Option<PendingSignInPoll>>,
    pending_loopback_release: Mutex<Option<BoxFuture<'static, crate::CleanupOutcome>>>,
    pending_process_cleanup: Mutex<Option<PendingProcessCleanup>>,
    cleanup_failure: Option<SignInFailure>,
}

impl fmt::Debug for SignInSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SignInSession")
            .field("kind", &self.kind)
            .field("status", &self.status)
            .field("route_id", &self.route_id)
            .finish_non_exhaustive()
    }
}

impl SignInSession {
    #[must_use]
    /// Returns the current loop status.
    pub const fn status(&self) -> SignInStatus {
        self.status
    }

    #[must_use]
    /// Returns the loop kind.
    pub const fn kind(&self) -> SignInKind {
        self.kind
    }

    #[must_use]
    /// Returns the frozen authority binding.
    pub const fn binding(&self) -> &SignInAuthorityBinding {
        &self.binding
    }
}

/// Starts one sign-in loop through the required host ports.
///
/// Registration of a port is not enough. This call performs host work for the
/// selected method. [`swallowtail_core::SignInAction`] is not consulted.
///
/// Host start futures that yield `Poll::Pending` fail closed with
/// [`SignInFailureKind::HostPort`] after cleaning up any partial lease; use
/// [`start_sign_in_async`] when host ports are asynchronous.
pub fn start_sign_in(
    services: &HostServices,
    request: SignInStartRequest,
) -> Result<SignInSession, SignInFailure> {
    let (mut session, method) = prepare_session(services, request)?;
    match method {
        SignInMethod::InteractiveOauth {
            authorize_url,
            credential_field,
        } => {
            session.credential_field = Some(credential_field);
            start_interactive(services, &mut session, authorize_url)?;
        }
        SignInMethod::DeviceOauth {
            prompt,
            credential_field,
        } => {
            session.credential_field = Some(credential_field);
            start_device(services, &mut session, prompt)?;
        }
        SignInMethod::DelegatedCliLogin {
            process,
            credential,
            credential_field,
        } => {
            session.credential_field = Some(credential_field);
            session.delegated_credential = Some(credential);
            start_delegated(services, &mut session, process)?;
        }
        SignInMethod::ApiKeyCollection { fields } => {
            start_api_key(&mut session, fields)?;
        }
    }
    Ok(session)
}

/// Starts one sign-in loop asynchronously through the required host ports.
///
/// Registration of a port is not enough. This call awaits host work for the
/// selected method and releases any acquired loopback lease if opening the
/// authorize URL fails. [`swallowtail_core::SignInAction`] is not consulted.
pub async fn start_sign_in_async(
    services: &HostServices,
    request: SignInStartRequest,
) -> Result<SignInSession, SignInFailure> {
    let (mut session, method) = prepare_session(services, request)?;
    match method {
        SignInMethod::InteractiveOauth {
            authorize_url,
            credential_field,
        } => {
            session.credential_field = Some(credential_field);
            start_interactive_async(services, &mut session, authorize_url).await?;
        }
        SignInMethod::DeviceOauth {
            prompt,
            credential_field,
        } => {
            session.credential_field = Some(credential_field);
            start_device_async(services, &mut session, prompt).await?;
        }
        SignInMethod::DelegatedCliLogin {
            process,
            credential,
            credential_field,
        } => {
            session.credential_field = Some(credential_field);
            session.delegated_credential = Some(credential);
            start_delegated_async(services, &mut session, process).await?;
        }
        SignInMethod::ApiKeyCollection { fields } => {
            start_api_key(&mut session, fields)?;
        }
    }
    Ok(session)
}

fn prepare_session(
    services: &HostServices,
    request: SignInStartRequest,
) -> Result<(SignInSession, SignInMethod), SignInFailure> {
    let kind = match (&request.method, &request.binding.mechanism) {
        (SignInMethod::InteractiveOauth { .. }, CredentialMechanism::InteractiveOauth) => {
            SignInKind::InteractiveOauth
        }
        (SignInMethod::DeviceOauth { .. }, CredentialMechanism::DeviceOauth) => {
            SignInKind::DeviceOauth
        }
        (SignInMethod::DelegatedCliLogin { .. }, CredentialMechanism::GatewayHelper) => {
            SignInKind::DelegatedCliLogin
        }
        (SignInMethod::ApiKeyCollection { .. }, CredentialMechanism::ApiKey) => {
            SignInKind::ApiKeyCollection
        }
        _ => {
            return Err(SignInFailure::new(
                SignInFailureKind::MechanismMismatch,
                "swallowtail.sign_in.mechanism_mismatch",
                "Sign-in method does not match the frozen credential mechanism",
            ));
        }
    };
    if request.deadline.is_some() && services.time().is_none() {
        return Err(SignInFailure::missing_port(HostServiceKind::Time));
    }

    let session = SignInSession {
        scope: request.scope,
        instance_id: request.instance_id,
        family: request.family,
        route_id: request.route_id,
        binding: request.binding,
        credential_authority: request.credential_authority,
        kind,
        deadline: request.deadline,
        status: SignInStatus::Started,
        loopback: None,
        loopback_service: None,
        loopback_receipt: None,
        device_receipt: None,
        process: None,
        delegated_credential: None,
        credential_field: None,
        api_key_fields: BTreeMap::new(),
        credential_refs: BTreeMap::new(),
        pending_poll: Mutex::new(None),
        pending_loopback_release: Mutex::new(None),
        pending_process_cleanup: Mutex::new(None),
        cleanup_failure: None,
    };
    Ok((session, request.method))
}

fn start_api_key(
    session: &mut SignInSession,
    fields: Vec<CredentialFieldDescriptor>,
) -> Result<(), SignInFailure> {
    if fields.is_empty() {
        return Err(SignInFailure::new(
            SignInFailureKind::UnknownCredentialField,
            "swallowtail.sign_in.unknown_credential_field",
            "API-key collection requires advertised credential-field descriptors",
        ));
    }
    session.api_key_fields = fields
        .into_iter()
        .map(|field| (field.id().clone(), field))
        .collect();
    session.status = SignInStatus::InProgress;
    Ok(())
}

/// Observes timeout, host callback, device finish, or helper exit.
///
/// Pending host port futures advance one poll without panicking and leave the
/// session in [`SignInStatus::InProgress`]. Timeout releases host leases and
/// stops/reaps any child process; if cleanup returns `Poll::Pending`, this
/// call fails closed with [`SignInFailureKind::HostPort`] without transitioning
/// to [`SignInStatus::TimedOut`] so callers can finish cleanup with
/// [`poll_sign_in_async`] or [`cancel_sign_in_async`].
pub fn poll_sign_in(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<SignInStatus, SignInFailure> {
    reject_terminal(session)?;
    if timed_out(session, services)? {
        cleanup_session_now(session, services)?;
        session.status = SignInStatus::TimedOut;
        return Ok(session.status);
    }
    match session.kind {
        SignInKind::InteractiveOauth => poll_interactive(session, services)?,
        SignInKind::DeviceOauth => poll_device(session, services)?,
        SignInKind::DelegatedCliLogin => poll_delegated(session)?,
        SignInKind::ApiKeyCollection => poll_api_key(session),
    }
    Ok(session.status)
}

/// Asynchronously observes timeout, host callback, device finish, or helper exit.
///
/// When a deadline is set on the session, awaiting a host callback, device
/// authorization, or delegated login helper races against
/// [`crate::TimeService::wait_until`] and cleans up host leases and child
/// processes if the deadline elapses while waiting.
pub async fn poll_sign_in_async(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<SignInStatus, SignInFailure> {
    reject_terminal(session)?;
    if timed_out(session, services)? {
        cleanup_session_async(session, services).await?;
        session.status = SignInStatus::TimedOut;
        return Ok(session.status);
    }
    match session.kind {
        SignInKind::InteractiveOauth => poll_interactive_async(session, services).await?,
        SignInKind::DeviceOauth => poll_device_async(session, services).await?,
        SignInKind::DelegatedCliLogin => poll_delegated_async(session, services).await?,
        SignInKind::ApiKeyCollection => poll_api_key(session),
    }
    Ok(session.status)
}

fn poll_api_key(session: &mut SignInSession) {
    if session.credential_refs.len() == session.api_key_fields.len() {
        session.status = SignInStatus::ReadyToComplete;
    } else {
        session.status = SignInStatus::InProgress;
    }
}

/// Submits one host-stored API-key field as an opaque credential reference.
///
/// The host already holds the secret bytes. This call never accepts secret
/// bytes and does not acquire a Contract 014 lease.
pub fn submit_sign_in_credential_field(
    session: &mut SignInSession,
    field: CredentialFieldId,
    reference: CredentialRef,
) -> Result<SignInStatus, SignInFailure> {
    reject_terminal(session)?;
    if session.kind != SignInKind::ApiKeyCollection {
        return Err(SignInFailure::new(
            SignInFailureKind::InvalidState,
            "swallowtail.sign_in.invalid_state",
            "Credential-field submit is only valid for API-key collection",
        ));
    }
    if !session.api_key_fields.contains_key(&field) {
        return Err(SignInFailure::new(
            SignInFailureKind::UnknownCredentialField,
            "swallowtail.sign_in.unknown_credential_field",
            "Submitted credential field is not advertised on this sign-in loop",
        ));
    }
    session.credential_refs.insert(field, reference);
    if session.credential_refs.len() == session.api_key_fields.len() {
        session.status = SignInStatus::ReadyToComplete;
    } else {
        session.status = SignInStatus::InProgress;
    }
    Ok(session.status)
}

/// Failure from sign-in completion or synchronous cancellation, with the session
/// retained for retry or cleanup.
///
/// Finish the retained cleanup with [`complete_sign_in_async`] or
/// [`cancel_sign_in_async`], or drop the session once its host ports are gone.
pub type SignInFinishFailure = (SignInFailure, SignInSession);

/// Completes a ready sign-in loop and materializes opaque credential references.
///
/// Checks the frozen authority against the host's
/// [credential authority lookup](SignInStartRequest::with_credential_authority).
/// When `store` is present, verified references are written onto the admitted instance.
/// Contract 014 still owns acquire, audience binding, redaction, and release.
/// Releases any held host leases and stops/reaps any child process on both
/// success and error paths. If cleanup returns `Poll::Pending`, fails closed
/// with [`SignInFailureKind::HostPort`] without mutating the store, and returns
/// the session with its in-flight cleanup retained. Use
/// [`complete_sign_in_async`] when host cleanup ports are asynchronous.
#[allow(clippy::result_large_err)] // The session must travel with the failure so pending cleanup is not abandoned.
pub fn complete_sign_in(
    mut session: SignInSession,
    services: &HostServices,
    store: Option<&dyn ConnectionLifecycleStore>,
) -> Result<SignInOutcome, SignInFinishFailure> {
    let materialization = materialize_refs(&mut session, services);
    if let Err(failure) = cleanup_session_now(&mut session, services) {
        return Err((failure, session));
    }
    finish_complete(session, materialization, store)
}

/// Asynchronously completes a ready sign-in loop and materializes opaque credential references.
///
/// As in [`complete_sign_in`], completion validates the frozen authority before
/// writing credentials and returns the session with any failure. Host cleanup
/// runs on both success and error paths.
#[allow(clippy::result_large_err)] // The caller needs the session on failure, as in synchronous completion.
pub async fn complete_sign_in_async(
    mut session: SignInSession,
    services: &HostServices,
    store: Option<&dyn ConnectionLifecycleStore>,
) -> Result<SignInOutcome, SignInFinishFailure> {
    let materialization = materialize_refs(&mut session, services);
    if let Err(failure) = cleanup_session_async(&mut session, services).await {
        return Err((failure, session));
    }
    finish_complete(session, materialization, store)
}

#[allow(clippy::result_large_err)] // Keep ownership of the session with the caller on failure.
fn finish_complete(
    mut session: SignInSession,
    materialization: Result<(), SignInFailure>,
    store: Option<&dyn ConnectionLifecycleStore>,
) -> Result<SignInOutcome, SignInFinishFailure> {
    if let Err(failure) = materialization.and_then(|()| validate_authority(&session)) {
        return Err((failure, session));
    }
    if let Some(store) = store
        && let Err(failure) = persist_refs(
            store,
            &session.instance_id,
            &session.family,
            &session.route_id,
            &session.credential_refs,
        )
    {
        return Err((failure, session));
    }
    session.status = SignInStatus::Completed;
    Ok(SignInOutcome {
        instance_id: session.instance_id,
        route_id: session.route_id,
        audience: session.binding.audience,
        mechanism: session.binding.mechanism,
        billing: session.binding.billing,
        credential_refs: session.credential_refs,
    })
}

fn materialize_refs(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<(), SignInFailure> {
    if session.status == SignInStatus::TimedOut {
        return Err(SignInFailure::new(
            SignInFailureKind::InvalidState,
            "swallowtail.sign_in.timed_out",
            "Sign-in loop timed out",
        ));
    }
    if session.status == SignInStatus::Cancelled {
        return Err(SignInFailure::new(
            SignInFailureKind::InvalidState,
            "swallowtail.sign_in.cancelled",
            "Sign-in loop was cancelled",
        ));
    }
    if session.status != SignInStatus::ReadyToComplete {
        return Err(SignInFailure::new(
            SignInFailureKind::Incomplete,
            "swallowtail.sign_in.incomplete",
            "Sign-in loop is not ready to complete",
        ));
    }

    // A retry can follow release of the lease that produced these references.
    if session.credential_refs.is_empty() {
        session.credential_refs = match session.kind {
            SignInKind::InteractiveOauth => materialize_interactive(session, services)?,
            SignInKind::DeviceOauth => materialize_device(session, services)?,
            SignInKind::DelegatedCliLogin => materialize_delegated(session)?,
            SignInKind::ApiKeyCollection => {
                return Err(SignInFailure::new(
                    SignInFailureKind::Incomplete,
                    "swallowtail.sign_in.incomplete",
                    "Sign-in has no submitted credential references",
                ));
            }
        };
    }
    Ok(())
}

/// Cancels an in-flight sign-in loop and releases host port leases.
///
/// Fails closed with [`SignInFailureKind::HostPort`] if cleanup futures return
/// `Poll::Pending`, and returns the session with that cleanup retained. Use
/// [`cancel_sign_in_async`] when host ports are asynchronous.
#[allow(clippy::result_large_err)] // The session must travel with the failure so pending cleanup is not abandoned.
pub fn cancel_sign_in(
    mut session: SignInSession,
    services: &HostServices,
) -> Result<SignInStatus, SignInFinishFailure> {
    if let Err(failure) = reject_terminal(&session) {
        return Err((failure, session));
    }
    if let Err(failure) = cleanup_session_now(&mut session, services) {
        return Err((failure, session));
    }
    Ok(SignInStatus::Cancelled)
}

/// Asynchronously cancels an in-flight sign-in loop, releases host port leases,
/// and stops and reaps any child process.
pub async fn cancel_sign_in_async(
    mut session: SignInSession,
    services: &HostServices,
) -> Result<SignInStatus, SignInFailure> {
    reject_terminal(&session)?;
    cleanup_session_async(&mut session, services).await?;
    Ok(SignInStatus::Cancelled)
}

fn start_interactive(
    services: &HostServices,
    session: &mut SignInSession,
    url: ApprovedUrlRef,
) -> Result<(), SignInFailure> {
    let (loopback, url_open) = interactive_ports(services)?;
    let lease = poll_ready_or_pending_error(
        loopback.bind(session.scope.clone()),
        "Sign-in loopback bind did not resolve immediately; use start_sign_in_async",
    )?;
    let opened = poll_ready_or_pending_error(
        url_open.open(session.scope.clone(), url),
        "Sign-in URL open did not resolve immediately; use start_sign_in_async",
    );
    if let Err(failure) = opened {
        if poll_now_or_pending(loopback.release(lease)).is_none() {
            return Err(SignInFailure::new(
                SignInFailureKind::HostPort,
                "swallowtail.sign_in.host_port_pending",
                "Sign-in loopback release did not resolve immediately; use start_sign_in_async",
            ));
        }
        return Err(failure);
    }
    session.loopback = Some(lease);
    session.loopback_service = services.loopback_callback().cloned();
    session.status = SignInStatus::Started;
    Ok(())
}

async fn start_interactive_async(
    services: &HostServices,
    session: &mut SignInSession,
    url: ApprovedUrlRef,
) -> Result<(), SignInFailure> {
    let (loopback, url_open) = interactive_ports(services)?;
    let lease = loopback
        .bind(session.scope.clone())
        .await
        .map_err(SignInFailure::from_port)?;
    if let Err(failure) = url_open.open(session.scope.clone(), url).await {
        let _ = await_cleanup_budget(loopback.release(lease), services).await;
        return Err(SignInFailure::from_port(failure));
    }
    session.loopback = Some(lease);
    session.loopback_service = services.loopback_callback().cloned();
    session.status = SignInStatus::Started;
    Ok(())
}

fn interactive_ports(
    services: &HostServices,
) -> Result<
    (
        &dyn crate::LoopbackCallbackService,
        &dyn crate::UrlOpenService,
    ),
    SignInFailure,
> {
    let loopback = services
        .loopback_callback()
        .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::LoopbackCallback))?;
    let url_open = services
        .url_open()
        .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::UrlOpen))?;
    Ok((loopback.as_ref(), url_open.as_ref()))
}

fn start_device(
    services: &HostServices,
    session: &mut SignInSession,
    prompt: DeviceCodePrompt,
) -> Result<(), SignInFailure> {
    let display = services
        .device_code_display()
        .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::DeviceCodeDisplay))?;
    poll_ready_or_pending_error(
        display.display(session.scope.clone(), prompt),
        "Sign-in device display did not resolve immediately; use start_sign_in_async",
    )?;
    session.status = SignInStatus::Started;
    Ok(())
}

async fn start_device_async(
    services: &HostServices,
    session: &mut SignInSession,
    prompt: DeviceCodePrompt,
) -> Result<(), SignInFailure> {
    let display = services
        .device_code_display()
        .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::DeviceCodeDisplay))?;
    display
        .display(session.scope.clone(), prompt)
        .await
        .map_err(SignInFailure::from_port)?;
    session.status = SignInStatus::Started;
    Ok(())
}

fn start_delegated(
    services: &HostServices,
    session: &mut SignInSession,
    request: ProcessRequest,
) -> Result<(), SignInFailure> {
    let process = services
        .process()
        .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::Process))?;
    let handle = poll_ready_or_pending_error(
        process.start(session.scope.clone(), request),
        "Sign-in process start did not resolve immediately; use start_sign_in_async",
    )?;
    session.process = Some(Arc::from(handle));
    session.status = SignInStatus::Started;
    Ok(())
}

async fn start_delegated_async(
    services: &HostServices,
    session: &mut SignInSession,
    request: ProcessRequest,
) -> Result<(), SignInFailure> {
    let process = services
        .process()
        .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::Process))?;
    let handle = process
        .start(session.scope.clone(), request)
        .await
        .map_err(SignInFailure::from_port)?;
    session.process = Some(Arc::from(handle));
    session.status = SignInStatus::Started;
    Ok(())
}

fn poll_interactive(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<(), SignInFailure> {
    let mut future = match take_pending_poll(session) {
        Some(PendingSignInPoll::Loopback(future)) => future,
        _ => {
            let lease = session.loopback.as_ref().ok_or_else(|| {
                SignInFailure::new(
                    SignInFailureKind::InvalidState,
                    "swallowtail.sign_in.invalid_state",
                    "Interactive sign-in is missing its loopback lease",
                )
            })?;
            let loopback = services
                .loopback_callback()
                .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::LoopbackCallback))?;
            loopback.poll(lease)
        }
    };
    match poll_box_future_once(&mut future) {
        Poll::Pending => {
            set_pending_poll(session, PendingSignInPoll::Loopback(future));
            session.status = SignInStatus::InProgress;
        }
        Poll::Ready(Ok(Some(receipt))) => {
            session.loopback_receipt = Some(receipt);
            session.status = SignInStatus::ReadyToComplete;
        }
        Poll::Ready(Ok(None)) => {
            session.status = SignInStatus::InProgress;
        }
        Poll::Ready(Err(failure)) => return Err(SignInFailure::from_port(failure)),
    }
    Ok(())
}

async fn poll_interactive_async(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<(), SignInFailure> {
    let future = match take_pending_poll(session) {
        Some(PendingSignInPoll::Loopback(future)) => future,
        _ => {
            let lease = session.loopback.as_ref().ok_or_else(|| {
                SignInFailure::new(
                    SignInFailureKind::InvalidState,
                    "swallowtail.sign_in.invalid_state",
                    "Interactive sign-in is missing its loopback lease",
                )
            })?;
            let loopback = services
                .loopback_callback()
                .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::LoopbackCallback))?;
            loopback.poll(lease)
        }
    };
    match await_with_deadline(future, session.deadline, services).await? {
        DeadlineRace::TimedOut => {
            cleanup_session_async(session, services).await?;
            session.status = SignInStatus::TimedOut;
        }
        DeadlineRace::Completed(result) => match result.map_err(SignInFailure::from_port)? {
            Some(receipt) => {
                session.loopback_receipt = Some(receipt);
                session.status = SignInStatus::ReadyToComplete;
            }
            None => {
                session.status = SignInStatus::InProgress;
            }
        },
    }
    Ok(())
}

fn poll_device(session: &mut SignInSession, services: &HostServices) -> Result<(), SignInFailure> {
    let mut future = match take_pending_poll(session) {
        Some(PendingSignInPoll::Device(future)) => future,
        _ => {
            let display = services
                .device_code_display()
                .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::DeviceCodeDisplay))?;
            display.poll_authorization(&session.scope)
        }
    };
    match poll_box_future_once(&mut future) {
        Poll::Pending => {
            set_pending_poll(session, PendingSignInPoll::Device(future));
            session.status = SignInStatus::InProgress;
        }
        Poll::Ready(Ok(Some(receipt))) => {
            session.device_receipt = Some(receipt);
            session.status = SignInStatus::ReadyToComplete;
        }
        Poll::Ready(Ok(None)) => {
            session.status = SignInStatus::InProgress;
        }
        Poll::Ready(Err(failure)) => return Err(SignInFailure::from_port(failure)),
    }
    Ok(())
}

async fn poll_device_async(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<(), SignInFailure> {
    let future = match take_pending_poll(session) {
        Some(PendingSignInPoll::Device(future)) => future,
        _ => {
            let display = services
                .device_code_display()
                .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::DeviceCodeDisplay))?;
            display.poll_authorization(&session.scope)
        }
    };
    match await_with_deadline(future, session.deadline, services).await? {
        DeadlineRace::TimedOut => {
            cleanup_session_async(session, services).await?;
            session.status = SignInStatus::TimedOut;
        }
        DeadlineRace::Completed(result) => match result.map_err(SignInFailure::from_port)? {
            Some(receipt) => {
                session.device_receipt = Some(receipt);
                session.status = SignInStatus::ReadyToComplete;
            }
            None => {
                session.status = SignInStatus::InProgress;
            }
        },
    }
    Ok(())
}

fn poll_delegated(session: &mut SignInSession) -> Result<(), SignInFailure> {
    let mut wait = match take_pending_poll(session) {
        Some(PendingSignInPoll::Delegated(wait)) => wait,
        _ => {
            let handle = session.process.as_ref().ok_or_else(|| {
                SignInFailure::new(
                    SignInFailureKind::InvalidState,
                    "swallowtail.sign_in.invalid_state",
                    "Delegated CLI login is missing its process handle",
                )
            })?;
            // Own the handle inside the retained future so the pending wait
            // survives across polls instead of being dropped after one poll.
            let handle = Arc::clone(handle);
            Box::pin(async move { handle.wait().await })
        }
    };
    match poll_box_future_once(&mut wait) {
        Poll::Pending => {
            set_pending_poll(session, PendingSignInPoll::Delegated(wait));
            session.status = SignInStatus::InProgress;
            Ok(())
        }
        Poll::Ready(result) => finish_delegated_wait(session, result),
    }
}

async fn poll_delegated_async(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<(), SignInFailure> {
    let wait = match take_pending_poll(session) {
        Some(PendingSignInPoll::Delegated(wait)) => wait,
        _ => {
            let handle = session.process.as_ref().ok_or_else(|| {
                SignInFailure::new(
                    SignInFailureKind::InvalidState,
                    "swallowtail.sign_in.invalid_state",
                    "Delegated CLI login is missing its process handle",
                )
            })?;
            let handle = Arc::clone(handle);
            Box::pin(async move { handle.wait().await })
        }
    };
    match await_with_deadline(wait, session.deadline, services).await? {
        DeadlineRace::Completed(result) => finish_delegated_wait(session, result),
        DeadlineRace::TimedOut => {
            cleanup_session_async(session, services).await?;
            session.status = SignInStatus::TimedOut;
            Ok(())
        }
    }
}

fn finish_delegated_wait(
    session: &mut SignInSession,
    result: Result<crate::ProcessExit, RuntimeFailure>,
) -> Result<(), SignInFailure> {
    session.process = None;
    match result {
        Ok(exit) if exit.success() => {
            session.status = SignInStatus::ReadyToComplete;
            Ok(())
        }
        Ok(_) => Err(SignInFailure::new(
            SignInFailureKind::HostPort,
            "swallowtail.sign_in.login_helper_failed",
            "Approved login helper exited unsuccessfully",
        )),
        Err(failure) => Err(SignInFailure::from_port(failure)),
    }
}

fn materialize_interactive(
    session: &SignInSession,
    services: &HostServices,
) -> Result<BTreeMap<CredentialFieldId, CredentialRef>, SignInFailure> {
    let receipt = session.loopback_receipt.as_ref().ok_or_else(|| {
        SignInFailure::new(
            SignInFailureKind::Incomplete,
            "swallowtail.sign_in.incomplete",
            "Interactive sign-in has no loopback receipt",
        )
    })?;
    let field = session.credential_field.clone().ok_or_else(|| {
        SignInFailure::new(
            SignInFailureKind::UnknownCredentialField,
            "swallowtail.sign_in.unknown_credential_field",
            "Interactive sign-in is missing its credential field",
        )
    })?;
    let loopback = services
        .loopback_callback()
        .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::LoopbackCallback))?;
    let reference = loopback
        .materialize_credential(receipt, session.binding.audience())
        .map_err(SignInFailure::from_port)?;
    Ok(BTreeMap::from([(field, reference)]))
}

fn materialize_device(
    session: &SignInSession,
    services: &HostServices,
) -> Result<BTreeMap<CredentialFieldId, CredentialRef>, SignInFailure> {
    let receipt = session.device_receipt.as_ref().ok_or_else(|| {
        SignInFailure::new(
            SignInFailureKind::Incomplete,
            "swallowtail.sign_in.incomplete",
            "Device sign-in has no authorization receipt",
        )
    })?;
    let field = session.credential_field.clone().ok_or_else(|| {
        SignInFailure::new(
            SignInFailureKind::UnknownCredentialField,
            "swallowtail.sign_in.unknown_credential_field",
            "Device sign-in is missing its credential field",
        )
    })?;
    let display = services
        .device_code_display()
        .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::DeviceCodeDisplay))?;
    let reference = display
        .materialize_credential(receipt, session.binding.audience())
        .map_err(SignInFailure::from_port)?;
    Ok(BTreeMap::from([(field, reference)]))
}

fn materialize_delegated(
    session: &SignInSession,
) -> Result<BTreeMap<CredentialFieldId, CredentialRef>, SignInFailure> {
    let field = session.credential_field.clone().ok_or_else(|| {
        SignInFailure::new(
            SignInFailureKind::UnknownCredentialField,
            "swallowtail.sign_in.unknown_credential_field",
            "Delegated CLI login is missing its credential field",
        )
    })?;
    let reference = session.delegated_credential.clone().ok_or_else(|| {
        SignInFailure::new(
            SignInFailureKind::Incomplete,
            "swallowtail.sign_in.incomplete",
            "Delegated CLI login is missing its credential reference",
        )
    })?;
    Ok(BTreeMap::from([(field, reference)]))
}

fn validate_authority(session: &SignInSession) -> Result<(), SignInFailure> {
    let binding = &session.binding;
    if let Some(existing) = binding.existing_credential()
        && session
            .credential_refs
            .values()
            .any(|reference| reference != existing)
    {
        return Err(account_mismatch());
    }
    let lookup = session
        .credential_authority
        .as_ref()
        .ok_or_else(authority_unverified)?;
    for reference in session.credential_refs.values() {
        let profile = (lookup.0)(&session.scope, reference).map_err(SignInFailure::from_port)?;
        if profile.credential_reference() != Some(reference) {
            return Err(authority_unverified());
        }
        if binding
            .account()
            .is_some_and(|account| account != profile.id())
        {
            return Err(account_mismatch());
        }
        if profile.endpoint_audience() != binding.audience() {
            return Err(SignInFailure::new(
                SignInFailureKind::AudienceMismatch,
                "swallowtail.sign_in.audience_mismatch",
                "Sign-in credential has a different endpoint audience",
            ));
        }
        if profile.entitlement_metering() != binding.billing()
            || *profile.entitlement_metering() == EntitlementMetering::Unknown
        {
            return Err(SignInFailure::new(
                SignInFailureKind::BillingMismatch,
                "swallowtail.sign_in.billing_mismatch",
                "Sign-in credential does not establish the bound billing authority",
            ));
        }
        if profile.credential_mechanism() != binding.mechanism() {
            return Err(SignInFailure::new(
                SignInFailureKind::MechanismMismatch,
                "swallowtail.sign_in.mechanism_mismatch",
                "Sign-in credential has a different credential mechanism",
            ));
        }
    }
    Ok(())
}

fn account_mismatch() -> SignInFailure {
    SignInFailure::new(
        SignInFailureKind::AccountMismatch,
        "swallowtail.sign_in.account_mismatch",
        "Sign-in complete would change the bound account",
    )
}

fn authority_unverified() -> SignInFailure {
    SignInFailure::new(
        SignInFailureKind::Incomplete,
        "swallowtail.sign_in.authority_unverified",
        "Sign-in requires host authority evidence for the credential reference",
    )
}

fn persist_refs(
    store: &dyn ConnectionLifecycleStore,
    instance_id: &ConfiguredInstanceId,
    family: &IntegrationFamilyId,
    route_id: &AddableRouteId,
    refs: &BTreeMap<CredentialFieldId, CredentialRef>,
) -> Result<AdmittedInstanceRecord, SignInFailure> {
    let mut record = store
        .get_instance(instance_id)
        .map_err(SignInFailure::from_store)?
        .ok_or_else(|| {
            SignInFailure::new(
                SignInFailureKind::InstanceAbsent,
                "swallowtail.sign_in.instance_absent",
                "Sign-in complete requires an admitted instance in the store",
            )
        })?;
    if record.family() != family || record.route_id() != route_id {
        return Err(SignInFailure::new(
            SignInFailureKind::InvalidState,
            "swallowtail.sign_in.route_mismatch",
            "Sign-in complete must use the same route that started the loop",
        ));
    }
    let mut merged: BTreeMap<_, _> = record
        .credential_refs()
        .map(|(id, reference)| (id.clone(), reference.clone()))
        .collect();
    merged.extend(
        refs.iter()
            .map(|(id, reference)| (id.clone(), reference.clone())),
    );
    record = record.with_credential_refs(merged);
    store
        .put_instance(record.clone())
        .map_err(SignInFailure::from_store)?;
    Ok(record)
}

fn timed_out(session: &SignInSession, services: &HostServices) -> Result<bool, SignInFailure> {
    let Some(deadline) = session.deadline else {
        return Ok(false);
    };
    let time = services
        .time()
        .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::Time))?;
    Ok(time.now() >= deadline.instant())
}

fn reject_terminal(session: &SignInSession) -> Result<(), SignInFailure> {
    if matches!(
        session.status,
        SignInStatus::Completed | SignInStatus::Cancelled | SignInStatus::TimedOut
    ) {
        return Err(SignInFailure::new(
            SignInFailureKind::InvalidState,
            "swallowtail.sign_in.invalid_state",
            "Sign-in loop is already terminal",
        ));
    }
    Ok(())
}

fn take_pending_poll(session: &SignInSession) -> Option<PendingSignInPoll> {
    session
        .pending_poll
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
}

fn set_pending_poll(session: &SignInSession, pending: PendingSignInPoll) {
    *session
        .pending_poll
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(pending);
}

fn take_pending_loopback_release(
    session: &SignInSession,
) -> Option<BoxFuture<'static, crate::CleanupOutcome>> {
    session
        .pending_loopback_release
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
}

fn set_pending_loopback_release(
    session: &SignInSession,
    pending: BoxFuture<'static, crate::CleanupOutcome>,
) {
    *session
        .pending_loopback_release
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(pending);
}

/// Upper bound on each async sign-in teardown step so a wedged helper or lease
/// release cannot hang cancellation, completion, or timeout forever.
const CLEANUP_TEARDOWN_BUDGET: std::time::Duration = std::time::Duration::from_secs(5);

enum PendingProcessCleanup {
    RequestStop {
        process: Arc<dyn ProcessHandle>,
        future: BoxFuture<'static, Result<(), RuntimeFailure>>,
    },
    ForceStop {
        process: Arc<dyn ProcessHandle>,
        future: BoxFuture<'static, Result<(), RuntimeFailure>>,
    },
    Wait(BoxFuture<'static, Result<crate::ProcessExit, RuntimeFailure>>),
}

impl PendingProcessCleanup {
    fn start(process: Arc<dyn ProcessHandle>) -> Self {
        let handle = Arc::clone(&process);
        Self::RequestStop {
            process,
            future: Box::pin(async move { handle.request_stop().await }),
        }
    }

    fn force_stop(process: Arc<dyn ProcessHandle>) -> Self {
        let handle = Arc::clone(&process);
        Self::ForceStop {
            process,
            future: Box::pin(async move { handle.force_stop().await }),
        }
    }

    fn wait(process: Arc<dyn ProcessHandle>) -> Self {
        Self::Wait(Box::pin(async move { process.wait().await }))
    }
}

fn take_pending_process_cleanup(session: &SignInSession) -> Option<PendingProcessCleanup> {
    session
        .pending_process_cleanup
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
}

fn set_pending_process_cleanup(session: &SignInSession, pending: PendingProcessCleanup) {
    *session
        .pending_process_cleanup
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(pending);
}

fn cleanup_session_now(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<(), SignInFailure> {
    let _ = take_pending_poll(session);
    let loopback_result = release_loopback_now(session, services);
    let mut pending_cleanup = matches!(loopback_result, Ok(true));
    let mut process_failure = session.cleanup_failure.clone();
    let mut cleanup = take_pending_process_cleanup(session)
        .or_else(|| session.process.take().map(PendingProcessCleanup::start));
    while let Some(stage) = cleanup.take() {
        match stage {
            PendingProcessCleanup::RequestStop {
                process,
                mut future,
            } => match poll_box_future_once(&mut future) {
                Poll::Pending => {
                    set_pending_process_cleanup(
                        session,
                        PendingProcessCleanup::RequestStop { process, future },
                    );
                    pending_cleanup = true;
                }
                Poll::Ready(Ok(())) => {
                    cleanup = Some(PendingProcessCleanup::force_stop(process));
                }
                Poll::Ready(Err(failure)) => {
                    process_failure.get_or_insert_with(|| SignInFailure::from_port(failure));
                    cleanup = Some(PendingProcessCleanup::force_stop(process));
                }
            },
            PendingProcessCleanup::ForceStop {
                process,
                mut future,
            } => match poll_box_future_once(&mut future) {
                Poll::Pending => {
                    set_pending_process_cleanup(
                        session,
                        PendingProcessCleanup::ForceStop { process, future },
                    );
                    pending_cleanup = true;
                }
                Poll::Ready(Ok(())) => {
                    cleanup = Some(PendingProcessCleanup::wait(process));
                }
                Poll::Ready(Err(failure)) => {
                    process_failure.get_or_insert_with(|| SignInFailure::from_port(failure));
                    cleanup = Some(PendingProcessCleanup::wait(process));
                }
            },
            PendingProcessCleanup::Wait(mut future) => match poll_box_future_once(&mut future) {
                Poll::Pending => {
                    set_pending_process_cleanup(session, PendingProcessCleanup::Wait(future));
                    pending_cleanup = true;
                }
                Poll::Ready(Ok(_)) => {}
                Poll::Ready(Err(failure)) => {
                    process_failure.get_or_insert_with(|| SignInFailure::from_port(failure));
                }
            },
        }
    }
    if let Some(failure) = process_failure {
        session.cleanup_failure = Some(failure.clone());
        if !pending_cleanup {
            return Err(failure);
        }
    }
    if let Err(failure) = loopback_result
        && !pending_cleanup
    {
        return Err(failure);
    }
    if pending_cleanup {
        return Err(SignInFailure::new(
            SignInFailureKind::HostPort,
            "swallowtail.sign_in.host_port_pending",
            "Sign-in cleanup did not resolve immediately; use *_sign_in_async",
        ));
    }
    Ok(())
}

fn cleanup_timed_out_failure() -> SignInFailure {
    SignInFailure::new(
        SignInFailureKind::HostPort,
        "swallowtail.sign_in.cleanup_timed_out",
        "Sign-in cleanup did not complete within its teardown budget",
    )
}

fn cleanup_outcome_failure(outcome: crate::CleanupOutcome) -> Result<(), SignInFailure> {
    match outcome {
        crate::CleanupOutcome::Clean | crate::CleanupOutcome::NotApplicable => Ok(()),
        crate::CleanupOutcome::Degraded(diagnostic) | crate::CleanupOutcome::Failed(diagnostic) => {
            Err(SignInFailure {
                kind: SignInFailureKind::HostPort,
                diagnostic,
            })
        }
    }
}

async fn cleanup_session_async(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<(), SignInFailure> {
    let _ = take_pending_poll(session);
    let loopback_result = release_loopback_async(session, services).await;
    let mut process_failure: Option<SignInFailure> = None;
    let mut cleanup = take_pending_process_cleanup(session)
        .or_else(|| session.process.take().map(PendingProcessCleanup::start));
    while let Some(stage) = cleanup.take() {
        match stage {
            PendingProcessCleanup::RequestStop { process, future } => {
                match await_cleanup_budget(future, services).await {
                    None => {
                        process_failure.get_or_insert_with(cleanup_timed_out_failure);
                    }
                    Some(Err(failure)) => {
                        process_failure.get_or_insert_with(|| SignInFailure::from_port(failure));
                    }
                    Some(Ok(())) => {}
                }
                cleanup = Some(PendingProcessCleanup::force_stop(process));
            }
            PendingProcessCleanup::ForceStop { process, future } => {
                match await_cleanup_budget(future, services).await {
                    None => {
                        process_failure.get_or_insert_with(cleanup_timed_out_failure);
                    }
                    Some(Err(failure)) => {
                        process_failure.get_or_insert_with(|| SignInFailure::from_port(failure));
                    }
                    Some(Ok(())) => {}
                }
                cleanup = Some(PendingProcessCleanup::wait(process));
            }
            PendingProcessCleanup::Wait(future) => {
                match await_cleanup_budget(future, services).await {
                    None => {
                        process_failure.get_or_insert_with(cleanup_timed_out_failure);
                    }
                    Some(Err(failure)) => {
                        process_failure.get_or_insert_with(|| SignInFailure::from_port(failure));
                    }
                    Some(Ok(_)) => {}
                }
            }
        }
    }
    loopback_result?;
    if let Some(failure) = process_failure {
        session.cleanup_failure = Some(failure.clone());
        return Err(failure);
    }
    Ok(())
}

fn release_loopback_now(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<bool, SignInFailure> {
    if let Some(failure) = session.cleanup_failure.clone() {
        return Err(failure);
    }
    let mut future = if let Some(future) = take_pending_loopback_release(session) {
        future
    } else if session.loopback.is_some() {
        let loopback = session
            .loopback_service
            .as_ref()
            .or_else(|| services.loopback_callback())
            .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::LoopbackCallback))?;
        let lease = session
            .loopback
            .take()
            .expect("loopback lease checked present");
        loopback.release(lease)
    } else {
        return Ok(false);
    };
    match poll_box_future_once(&mut future) {
        Poll::Ready(outcome) => {
            session.loopback_service = None;
            if let Err(failure) = cleanup_outcome_failure(outcome) {
                session.cleanup_failure = Some(failure.clone());
                return Err(failure);
            }
            Ok(false)
        }
        Poll::Pending => {
            set_pending_loopback_release(session, future);
            Ok(true)
        }
    }
}

async fn release_loopback_async(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<(), SignInFailure> {
    if let Some(failure) = session.cleanup_failure.clone() {
        return Err(failure);
    }
    let future = if let Some(future) = take_pending_loopback_release(session) {
        Some(future)
    } else if session.loopback.is_some() {
        let loopback = session
            .loopback_service
            .as_ref()
            .or_else(|| services.loopback_callback())
            .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::LoopbackCallback))?;
        let lease = session
            .loopback
            .take()
            .expect("loopback lease checked present");
        Some(loopback.release(lease))
    } else {
        None
    };
    if let Some(future) = future {
        let Some(outcome) = await_cleanup_budget(future, services).await else {
            let failure = cleanup_timed_out_failure();
            session.cleanup_failure = Some(failure.clone());
            return Err(failure);
        };
        session.loopback_service = None;
        if let Err(failure) = cleanup_outcome_failure(outcome) {
            session.cleanup_failure = Some(failure.clone());
            return Err(failure);
        }
    }
    Ok(())
}

/// Bounds consecutive synchronous early timer completions within a single poll
/// so a non-advancing mock clock cannot spin forever while real clocks stay armed
/// across repeated early wakes.
const MAX_SYNCHRONOUS_EARLY_TIMER_REARMS: usize = 8;

async fn await_cleanup_budget<T>(
    future: impl Future<Output = T>,
    services: &HostServices,
) -> Option<T> {
    let Some(time) = services.time() else {
        return Some(future.await);
    };
    let deadline = Deadline::at(time.now().saturating_add_duration(CLEANUP_TEARDOWN_BUDGET));
    let mut budget: Option<BoxFuture<'static, crate::DeadlineObservation>> = None;
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(|context| {
        if let Poll::Ready(value) = future.as_mut().poll(context) {
            return Poll::Ready(Some(value));
        }
        if time.now() >= deadline.instant() {
            return Poll::Ready(None);
        }
        let mut synchronous_rearms = 0;
        loop {
            let active_budget = budget.get_or_insert_with(|| time.wait_until(deadline));
            if active_budget.as_mut().poll(context).is_pending() {
                return Poll::Pending;
            }
            // Drop the completed timer immediately so it is never polled again.
            budget = None;
            if time.now() >= deadline.instant() {
                return Poll::Ready(None);
            }
            synchronous_rearms += 1;
            if synchronous_rearms >= MAX_SYNCHRONOUS_EARLY_TIMER_REARMS {
                // Yield to the executor with a live wake so a non-waking cleanup
                // future still re-arms on the next poll without spinning in one poll.
                context.waker().wake_by_ref();
                return Poll::Pending;
            }
        }
    })
    .await
}

enum DeadlineRace<T> {
    Completed(T),
    TimedOut,
}

async fn await_with_deadline<T>(
    future: impl Future<Output = T>,
    deadline: Option<Deadline>,
    services: &HostServices,
) -> Result<DeadlineRace<T>, SignInFailure> {
    let Some(deadline) = deadline else {
        return Ok(DeadlineRace::Completed(future.await));
    };
    let time = services
        .time()
        .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::Time))?;
    if time.now() >= deadline.instant() {
        return Ok(DeadlineRace::TimedOut);
    }
    let mut future = std::pin::pin!(future);
    let mut timer = None;
    let outcome = std::future::poll_fn(|context| {
        if let Poll::Ready(value) = future.as_mut().poll(context) {
            return Poll::Ready(DeadlineRace::Completed(value));
        }
        if time.now() >= deadline.instant() {
            return Poll::Ready(DeadlineRace::TimedOut);
        }
        let timer = timer.get_or_insert_with(|| time.wait_until(deadline));
        if timer.as_mut().poll(context).is_ready() {
            Poll::Ready(DeadlineRace::TimedOut)
        } else {
            Poll::Pending
        }
    })
    .await;
    Ok(outcome)
}

fn poll_ready_or_pending_error<T>(
    future: impl Future<Output = Result<T, RuntimeFailure>>,
    pending_message: &'static str,
) -> Result<T, SignInFailure> {
    match poll_now_or_pending(future) {
        Some(Ok(value)) => Ok(value),
        Some(Err(failure)) => Err(SignInFailure::from_port(failure)),
        None => Err(SignInFailure::new(
            SignInFailureKind::HostPort,
            "swallowtail.sign_in.host_port_pending",
            pending_message,
        )),
    }
}

fn poll_box_future_once<T>(future: &mut BoxFuture<'static, T>) -> Poll<T> {
    let mut context = Context::from_waker(Waker::noop());
    future.as_mut().poll(&mut context)
}

fn poll_now_or_pending<T>(future: impl Future<Output = T>) -> Option<T> {
    let mut future = std::pin::pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    match Pin::as_mut(&mut future).poll(&mut context) {
        Poll::Ready(value) => Some(value),
        Poll::Pending => None,
    }
}
