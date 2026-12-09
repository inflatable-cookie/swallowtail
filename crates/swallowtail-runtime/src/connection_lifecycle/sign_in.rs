//! Library-owned interactive sign-in loop for Contract 057.
//!
//! Swallowtail owns start, poll, complete, cancel, and timeout. Host ports open
//! a URL, bind a loopback callback, display a device code, or spawn an approved
//! login helper through process authority. [`swallowtail_core::SignInAction`]
//! remains an advertisement. ACP authenticate and Contract 017 delegated login
//! are not this loop.

mod wait;

use self::wait::{DeadlineRace, WaitMode, pending_failure, run_immediately};
use super::{ConnectionLifecycleStore, ConnectionLifecycleStoreFailure};
use crate::{
    ApprovedUrlRef, BoxFuture, CleanupOutcome, CredentialRef, Deadline, DeviceAuthorizationReceipt,
    DeviceCodePrompt, HostServices, LoopbackCallbackLease, LoopbackCallbackReceipt,
    LoopbackCallbackService, ProcessExit, ProcessHandle, ProcessRequest, RuntimeFailure, ScopeId,
};
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::sync::{Arc, Mutex};
use swallowtail_core::sync::MutexExt as _;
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

fn validate_authority(session: &SignInContext) -> Result<(), SignInFailure> {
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

fn timed_out(session: &SignInContext, services: &HostServices) -> Result<bool, SignInFailure> {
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
        session.status(),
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

type PortFuture<T> = BoxFuture<'static, Result<T, RuntimeFailure>>;

struct SignInContext {
    scope: ScopeId,
    instance_id: ConfiguredInstanceId,
    family: IntegrationFamilyId,
    route_id: AddableRouteId,
    binding: SignInAuthorityBinding,
    credential_authority: Option<CredentialAuthority>,
    deadline: Option<Deadline>,
    status: SignInStatus,
    credential_refs: BTreeMap<CredentialFieldId, CredentialRef>,
}

/// In-flight library-owned sign-in session.
#[non_exhaustive]
pub enum SignInSession {
    /// OAuth through browser and loopback ports.
    InteractiveOauth(Box<InteractiveSignInSession>),
    /// OAuth through the device authorization port.
    DeviceOauth(Box<DeviceSignInSession>),
    /// Login through an approved helper process.
    DelegatedCliLogin(Box<DelegatedSignInSession>),
    /// Collection of opaque references for advertised API-key fields.
    ApiKeyCollection(Box<ApiKeySignInSession>),
}

/// State of an interactive OAuth sign-in.
pub struct InteractiveSignInSession {
    context: SignInContext,
    credential_field: CredentialFieldId,
    loopback: LoopbackSignIn,
    receipt: Option<LoopbackCallbackReceipt>,
    pending_poll: Mutex<Option<PortFuture<Option<LoopbackCallbackReceipt>>>>,
}

/// State of a device OAuth sign-in.
pub struct DeviceSignInSession {
    context: SignInContext,
    credential_field: CredentialFieldId,
    receipt: Option<DeviceAuthorizationReceipt>,
    pending_poll: Mutex<Option<PortFuture<Option<DeviceAuthorizationReceipt>>>>,
}

/// State of an approved CLI helper sign-in.
pub struct DelegatedSignInSession {
    context: SignInContext,
    credential_field: CredentialFieldId,
    credential: CredentialRef,
    process: Option<Arc<dyn ProcessHandle>>,
    pending_poll: Mutex<Option<PortFuture<ProcessExit>>>,
    pending_cleanup: Mutex<Option<ProcessCleanup>>,
    cleanup_failure: Option<SignInFailure>,
}

/// State of an API-key collection.
pub struct ApiKeySignInSession {
    context: SignInContext,
    fields: BTreeMap<CredentialFieldId, CredentialFieldDescriptor>,
}

impl fmt::Debug for SignInSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SignInSession")
            .field("kind", &self.kind())
            .field("status", &self.status())
            .field("route_id", &self.context().route_id)
            .finish_non_exhaustive()
    }
}

impl SignInSession {
    const fn context(&self) -> &SignInContext {
        match self {
            Self::InteractiveOauth(state) => &state.context,
            Self::DeviceOauth(state) => &state.context,
            Self::DelegatedCliLogin(state) => &state.context,
            Self::ApiKeyCollection(state) => &state.context,
        }
    }

    fn into_context(self) -> SignInContext {
        match self {
            Self::InteractiveOauth(state) => state.context,
            Self::DeviceOauth(state) => state.context,
            Self::DelegatedCliLogin(state) => state.context,
            Self::ApiKeyCollection(state) => state.context,
        }
    }

    /// Returns the current loop status.
    #[must_use]
    pub const fn status(&self) -> SignInStatus {
        self.context().status
    }

    /// Returns the loop kind.
    #[must_use]
    pub const fn kind(&self) -> SignInKind {
        match self {
            Self::InteractiveOauth(_) => SignInKind::InteractiveOauth,
            Self::DeviceOauth(_) => SignInKind::DeviceOauth,
            Self::DelegatedCliLogin(_) => SignInKind::DelegatedCliLogin,
            Self::ApiKeyCollection(_) => SignInKind::ApiKeyCollection,
        }
    }

    /// Returns the frozen authority binding.
    #[must_use]
    pub const fn binding(&self) -> &SignInAuthorityBinding {
        &self.context().binding
    }

    fn timeout(&mut self) -> SignInStatus {
        let context = match self {
            Self::InteractiveOauth(state) => &mut state.context,
            Self::DeviceOauth(state) => &mut state.context,
            Self::DelegatedCliLogin(state) => &mut state.context,
            Self::ApiKeyCollection(state) => &mut state.context,
        };
        context.status = SignInStatus::TimedOut;
        context.status
    }

    async fn cleanup(
        &mut self,
        services: &HostServices,
        mode: WaitMode,
    ) -> Result<(), SignInFailure> {
        match self {
            Self::InteractiveOauth(state) => {
                state.pending_poll.lock_unpoisoned().take();
                state.loopback.release(services, mode).await
            }
            Self::DeviceOauth(state) => {
                state.pending_poll.lock_unpoisoned().take();
                Ok(())
            }
            Self::DelegatedCliLogin(state) => state.cleanup(services, mode).await,
            Self::ApiKeyCollection(_) => Ok(()),
        }
    }
}

/// Starts one sign-in loop through the required host ports.
///
/// Host start futures that yield `Poll::Pending` fail closed with
/// [`SignInFailureKind::HostPort`] after attempting cleanup of any partial lease.
/// Use [`start_sign_in_async`] when host ports are asynchronous.
pub fn start_sign_in(
    services: &HostServices,
    request: SignInStartRequest,
) -> Result<SignInSession, SignInFailure> {
    run_immediately(start_sign_in_core(services, request, WaitMode::Immediate))
}

/// Starts one sign-in loop asynchronously through the required host ports.
///
/// This awaits host work for the selected method and releases any acquired
/// loopback lease if opening the authorize URL fails.
pub async fn start_sign_in_async(
    services: &HostServices,
    request: SignInStartRequest,
) -> Result<SignInSession, SignInFailure> {
    start_sign_in_core(services, request, WaitMode::Async).await
}

async fn start_sign_in_core(
    services: &HostServices,
    request: SignInStartRequest,
    mode: WaitMode,
) -> Result<SignInSession, SignInFailure> {
    if !matches!(
        (&request.method, &request.binding.mechanism),
        (
            SignInMethod::InteractiveOauth { .. },
            CredentialMechanism::InteractiveOauth
        ) | (
            SignInMethod::DeviceOauth { .. },
            CredentialMechanism::DeviceOauth
        ) | (
            SignInMethod::DelegatedCliLogin { .. },
            CredentialMechanism::GatewayHelper
        ) | (
            SignInMethod::ApiKeyCollection { .. },
            CredentialMechanism::ApiKey
        )
    ) {
        return Err(SignInFailure::new(
            SignInFailureKind::MechanismMismatch,
            "swallowtail.sign_in.mechanism_mismatch",
            "Sign-in method does not match the frozen credential mechanism",
        ));
    }
    if request.deadline.is_some() && services.time().is_none() {
        return Err(SignInFailure::missing_port(HostServiceKind::Time));
    }
    let mut context = SignInContext {
        scope: request.scope,
        instance_id: request.instance_id,
        family: request.family,
        route_id: request.route_id,
        binding: request.binding,
        credential_authority: request.credential_authority,
        deadline: request.deadline,
        status: SignInStatus::Started,
        credential_refs: BTreeMap::new(),
    };
    let session = match request.method {
        SignInMethod::InteractiveOauth {
            authorize_url,
            credential_field,
        } => {
            let loopback = start_interactive(services, &context.scope, authorize_url, mode).await?;
            SignInSession::InteractiveOauth(Box::new(InteractiveSignInSession {
                context,
                credential_field,
                loopback,
                receipt: None,
                pending_poll: Mutex::new(None),
            }))
        }
        SignInMethod::DeviceOauth {
            prompt,
            credential_field,
        } => {
            let display = services
                .device_code_display()
                .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::DeviceCodeDisplay))?;
            mode.start(
                display.display(context.scope.clone(), prompt),
                "Sign-in device display did not resolve immediately; use start_sign_in_async",
            )
            .await?;
            SignInSession::DeviceOauth(Box::new(DeviceSignInSession {
                context,
                credential_field,
                receipt: None,
                pending_poll: Mutex::new(None),
            }))
        }
        SignInMethod::DelegatedCliLogin {
            process,
            credential,
            credential_field,
        } => {
            let service = services
                .process()
                .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::Process))?;
            let handle = mode
                .start(
                    service.start(context.scope.clone(), process),
                    "Sign-in process start did not resolve immediately; use start_sign_in_async",
                )
                .await?;
            SignInSession::DelegatedCliLogin(Box::new(DelegatedSignInSession {
                context,
                credential_field,
                credential,
                process: Some(Arc::from(handle)),
                pending_poll: Mutex::new(None),
                pending_cleanup: Mutex::new(None),
                cleanup_failure: None,
            }))
        }
        SignInMethod::ApiKeyCollection { fields } => {
            if fields.is_empty() {
                return Err(SignInFailure::new(
                    SignInFailureKind::UnknownCredentialField,
                    "swallowtail.sign_in.unknown_credential_field",
                    "API-key collection requires advertised credential-field descriptors",
                ));
            }
            context.status = SignInStatus::InProgress;
            SignInSession::ApiKeyCollection(Box::new(ApiKeySignInSession {
                context,
                fields: fields
                    .into_iter()
                    .map(|field| (field.id().clone(), field))
                    .collect(),
            }))
        }
    };
    Ok(session)
}

async fn start_interactive(
    services: &HostServices,
    scope: &ScopeId,
    url: ApprovedUrlRef,
    mode: WaitMode,
) -> Result<LoopbackSignIn, SignInFailure> {
    let service = services
        .loopback_callback()
        .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::LoopbackCallback))?;
    let url_open = services
        .url_open()
        .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::UrlOpen))?;
    let lease = mode
        .start(
            service.bind(scope.clone()),
            "Sign-in loopback bind did not resolve immediately; use start_sign_in_async",
        )
        .await?;
    if let Err(failure) = mode
        .start(
            url_open.open(scope.clone(), url),
            "Sign-in URL open did not resolve immediately; use start_sign_in_async",
        )
        .await
    {
        if matches!(
            mode.cleanup(service.release(lease), services).await,
            DeadlineRace::Pending
        ) {
            return Err(pending_failure(
                "Sign-in loopback release did not resolve immediately; use start_sign_in_async",
            ));
        }
        return Err(failure);
    }
    Ok(LoopbackSignIn::Listening {
        lease,
        service: Arc::clone(service),
    })
}

/// Observes timeout, host callback, device finish, or helper exit.
///
/// Pending host port futures advance one poll and leave the session in
/// [`SignInStatus::InProgress`]. On timeout, pending cleanup returns
/// [`SignInFailureKind::HostPort`] and stays available to [`poll_sign_in_async`]
/// or [`cancel_sign_in_async`].
pub fn poll_sign_in(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<SignInStatus, SignInFailure> {
    run_immediately(poll_sign_in_core(session, services, WaitMode::Immediate))
}

/// Asynchronously observes timeout, host callback, device finish, or helper exit.
///
/// Awaiting a host callback, device authorization, or helper exit races the
/// session deadline and cleans up host resources when the deadline elapses.
pub async fn poll_sign_in_async(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<SignInStatus, SignInFailure> {
    poll_sign_in_core(session, services, WaitMode::Async).await
}

async fn poll_sign_in_core(
    session: &mut SignInSession,
    services: &HostServices,
    mode: WaitMode,
) -> Result<SignInStatus, SignInFailure> {
    reject_terminal(session)?;
    let timed_out = if timed_out(session.context(), services)? {
        true
    } else {
        match session {
            SignInSession::InteractiveOauth(state) => {
                let future = take_or_start(&state.pending_poll, || {
                    let LoopbackSignIn::Listening { lease, .. } = &state.loopback else {
                        return Err(invalid_state(
                            "Interactive sign-in is missing its loopback lease",
                        ));
                    };
                    let loopback = services.loopback_callback().ok_or_else(|| {
                        SignInFailure::missing_port(HostServiceKind::LoopbackCallback)
                    })?;
                    Ok(loopback.poll(lease))
                })?;
                observe_receipt(
                    &state.pending_poll,
                    future,
                    &mut state.context,
                    &mut state.receipt,
                    services,
                    mode,
                )
                .await?
            }
            SignInSession::DeviceOauth(state) => {
                let scope = &state.context.scope;
                let future = take_or_start(&state.pending_poll, || {
                    let display = services.device_code_display().ok_or_else(|| {
                        SignInFailure::missing_port(HostServiceKind::DeviceCodeDisplay)
                    })?;
                    Ok(display.poll_authorization(scope))
                })?;
                observe_receipt(
                    &state.pending_poll,
                    future,
                    &mut state.context,
                    &mut state.receipt,
                    services,
                    mode,
                )
                .await?
            }
            SignInSession::DelegatedCliLogin(state) => state.poll(services, mode).await?,
            SignInSession::ApiKeyCollection(state) => {
                state.update_status();
                false
            }
        }
    };
    if timed_out {
        session.cleanup(services, mode).await?;
        return Ok(session.timeout());
    }
    Ok(session.status())
}

fn invalid_state(message: &'static str) -> SignInFailure {
    SignInFailure::new(
        SignInFailureKind::InvalidState,
        "swallowtail.sign_in.invalid_state",
        message,
    )
}

fn take_or_start<T>(
    slot: &Mutex<Option<PortFuture<T>>>,
    start: impl FnOnce() -> Result<PortFuture<T>, SignInFailure>,
) -> Result<PortFuture<T>, SignInFailure> {
    let pending = slot.lock_unpoisoned().take();
    match pending {
        Some(future) => Ok(future),
        None => start(),
    }
}

async fn observe_receipt<T>(
    slot: &Mutex<Option<PortFuture<Option<T>>>>,
    mut future: PortFuture<Option<T>>,
    context: &mut SignInContext,
    receipt: &mut Option<T>,
    services: &HostServices,
    mode: WaitMode,
) -> Result<bool, SignInFailure> {
    match mode.poll(&mut future, context.deadline, services).await? {
        DeadlineRace::Pending => {
            *slot.lock_unpoisoned() = Some(future);
            context.status = SignInStatus::InProgress;
        }
        DeadlineRace::Completed(result) => {
            context.status = if let Some(value) = result.map_err(SignInFailure::from_port)? {
                *receipt = Some(value);
                SignInStatus::ReadyToComplete
            } else {
                SignInStatus::InProgress
            };
        }
        DeadlineRace::TimedOut => return Ok(true),
    }
    Ok(false)
}

impl ApiKeySignInSession {
    fn update_status(&mut self) {
        self.context.status = if self.context.credential_refs.len() == self.fields.len() {
            SignInStatus::ReadyToComplete
        } else {
            SignInStatus::InProgress
        };
    }
}

/// Submits one host-stored API-key field as an opaque credential reference.
///
/// The host already holds the secret bytes. This call does not acquire a
/// Contract 014 lease.
pub fn submit_sign_in_credential_field(
    session: &mut SignInSession,
    field: CredentialFieldId,
    reference: CredentialRef,
) -> Result<SignInStatus, SignInFailure> {
    reject_terminal(session)?;
    let SignInSession::ApiKeyCollection(state) = session else {
        return Err(invalid_state(
            "Credential-field submit is only valid for API-key collection",
        ));
    };
    if !state.fields.contains_key(&field) {
        return Err(SignInFailure::new(
            SignInFailureKind::UnknownCredentialField,
            "swallowtail.sign_in.unknown_credential_field",
            "Submitted credential field is not advertised on this sign-in loop",
        ));
    }
    state.context.credential_refs.insert(field, reference);
    state.update_status();
    Ok(state.context.status)
}

/// Failure from sign-in completion or synchronous cancellation, with the session
/// retained for retry or cleanup.
pub(super) type SignInFinishFailure = (SignInFailure, SignInSession);

/// Completes a ready sign-in loop and materializes opaque credential references.
///
/// Verifies the frozen authority before persisting references. If cleanup is
/// pending, returns the session with that work retained so callers can retry
/// with [`complete_sign_in_async`].
pub fn complete_sign_in(
    session: SignInSession,
    services: &HostServices,
    store: Option<&dyn ConnectionLifecycleStore>,
) -> Result<SignInOutcome, SignInFinishFailure> {
    run_immediately(complete_sign_in_core(
        session,
        services,
        store,
        WaitMode::Immediate,
    ))
}

/// Asynchronously completes a ready sign-in loop and materializes opaque credential references.
///
/// As in [`complete_sign_in`], completion validates the frozen authority before
/// writing credentials and returns the session with any failure. Host cleanup
/// runs on both success and error paths.
pub async fn complete_sign_in_async(
    session: SignInSession,
    services: &HostServices,
    store: Option<&dyn ConnectionLifecycleStore>,
) -> Result<SignInOutcome, SignInFinishFailure> {
    complete_sign_in_core(session, services, store, WaitMode::Async).await
}

async fn complete_sign_in_core(
    mut session: SignInSession,
    services: &HostServices,
    store: Option<&dyn ConnectionLifecycleStore>,
    mode: WaitMode,
) -> Result<SignInOutcome, SignInFinishFailure> {
    let materialization = materialize_refs(&mut session, services);
    if let Err(failure) = session.cleanup(services, mode).await {
        return Err((failure, session));
    }
    let context = session.context();
    if let Err(failure) = materialization.and_then(|()| validate_authority(context)) {
        return Err((failure, session));
    }
    if let Some(store) = store
        && let Err(failure) = persist_refs(
            store,
            &context.instance_id,
            &context.family,
            &context.route_id,
            &context.credential_refs,
        )
    {
        return Err((failure, session));
    }
    let context = session.into_context();
    Ok(SignInOutcome {
        instance_id: context.instance_id,
        route_id: context.route_id,
        audience: context.binding.audience,
        mechanism: context.binding.mechanism,
        billing: context.binding.billing,
        credential_refs: context.credential_refs,
    })
}

fn materialize_refs(
    session: &mut SignInSession,
    services: &HostServices,
) -> Result<(), SignInFailure> {
    match session.status() {
        SignInStatus::TimedOut => {
            return Err(SignInFailure::new(
                SignInFailureKind::InvalidState,
                "swallowtail.sign_in.timed_out",
                "Sign-in loop timed out",
            ));
        }
        SignInStatus::Cancelled => {
            return Err(SignInFailure::new(
                SignInFailureKind::InvalidState,
                "swallowtail.sign_in.cancelled",
                "Sign-in loop was cancelled",
            ));
        }
        SignInStatus::ReadyToComplete => {}
        _ => return Err(incomplete("Sign-in loop is not ready to complete")),
    }

    // A retry can follow release of the lease that produced these references.
    if !session.context().credential_refs.is_empty() {
        return Ok(());
    }
    let (context, field, reference) = match session {
        SignInSession::InteractiveOauth(state) => {
            let receipt = state
                .receipt
                .as_ref()
                .ok_or_else(|| incomplete("Interactive sign-in has no loopback receipt"))?;
            let service = services
                .loopback_callback()
                .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::LoopbackCallback))?;
            let reference = service
                .materialize_credential(receipt, state.context.binding.audience())
                .map_err(SignInFailure::from_port)?;
            (&mut state.context, &state.credential_field, reference)
        }
        SignInSession::DeviceOauth(state) => {
            let receipt = state
                .receipt
                .as_ref()
                .ok_or_else(|| incomplete("Device sign-in has no authorization receipt"))?;
            let display = services
                .device_code_display()
                .ok_or_else(|| SignInFailure::missing_port(HostServiceKind::DeviceCodeDisplay))?;
            let reference = display
                .materialize_credential(receipt, state.context.binding.audience())
                .map_err(SignInFailure::from_port)?;
            (&mut state.context, &state.credential_field, reference)
        }
        SignInSession::DelegatedCliLogin(state) => (
            &mut state.context,
            &state.credential_field,
            state.credential.clone(),
        ),
        SignInSession::ApiKeyCollection(_) => {
            return Err(incomplete("Sign-in has no submitted credential references"));
        }
    };
    context.credential_refs.insert(field.clone(), reference);
    Ok(())
}

fn incomplete(message: &'static str) -> SignInFailure {
    SignInFailure::new(
        SignInFailureKind::Incomplete,
        "swallowtail.sign_in.incomplete",
        message,
    )
}

/// Cancels an in-flight sign-in loop and releases host port leases.
///
/// If cleanup is pending, returns the session with that work retained so
/// callers can retry with [`cancel_sign_in_async`].
pub fn cancel_sign_in(
    mut session: SignInSession,
    services: &HostServices,
) -> Result<SignInStatus, SignInFinishFailure> {
    run_immediately(cancel_sign_in_core(
        &mut session,
        services,
        WaitMode::Immediate,
    ))
    .map_err(|failure| (failure, session))
}

/// Asynchronously cancels an in-flight sign-in loop, releases host port leases,
/// and stops and reaps any child process.
pub async fn cancel_sign_in_async(
    mut session: SignInSession,
    services: &HostServices,
) -> Result<SignInStatus, SignInFailure> {
    cancel_sign_in_core(&mut session, services, WaitMode::Async).await
}

async fn cancel_sign_in_core(
    session: &mut SignInSession,
    services: &HostServices,
    mode: WaitMode,
) -> Result<SignInStatus, SignInFailure> {
    reject_terminal(session)?;
    session.cleanup(services, mode).await?;
    Ok(SignInStatus::Cancelled)
}

enum LoopbackSignIn {
    Listening {
        lease: LoopbackCallbackLease,
        service: Arc<dyn LoopbackCallbackService>,
    },
    Releasing {
        future: Mutex<BoxFuture<'static, CleanupOutcome>>,
        service: Arc<dyn LoopbackCallbackService>,
    },
    Released,
    Failed(SignInFailure),
}

impl LoopbackSignIn {
    async fn release(
        &mut self,
        services: &HostServices,
        mode: WaitMode,
    ) -> Result<(), SignInFailure> {
        let (mut future, service) = match std::mem::replace(self, Self::Released) {
            Self::Listening { lease, service } => (service.release(lease), service),
            Self::Releasing { future, service } => (
                future
                    .into_inner()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
                service,
            ),
            Self::Released => return Ok(()),
            Self::Failed(failure) => {
                *self = Self::Failed(failure.clone());
                return Err(failure);
            }
        };
        let result = match mode.cleanup(&mut future, services).await {
            DeadlineRace::Pending => {
                *self = Self::Releasing {
                    future: Mutex::new(future),
                    service,
                };
                return Err(cleanup_pending_failure());
            }
            DeadlineRace::TimedOut => Err(cleanup_timed_out_failure()),
            DeadlineRace::Completed(CleanupOutcome::Clean | CleanupOutcome::NotApplicable) => {
                Ok(())
            }
            DeadlineRace::Completed(
                CleanupOutcome::Degraded(diagnostic) | CleanupOutcome::Failed(diagnostic),
            ) => Err(SignInFailure {
                kind: SignInFailureKind::HostPort,
                diagnostic,
            }),
        };
        if let Err(failure) = &result {
            *self = Self::Failed(failure.clone());
        }
        result
    }
}

enum ProcessCleanup {
    RequestStop {
        process: Arc<dyn ProcessHandle>,
        future: PortFuture<()>,
    },
    ForceStop {
        process: Arc<dyn ProcessHandle>,
        future: PortFuture<()>,
    },
    Wait(PortFuture<()>),
}

impl ProcessCleanup {
    fn start(process: Arc<dyn ProcessHandle>) -> Self {
        let handle = Arc::clone(&process);
        Self::RequestStop {
            process,
            future: Box::pin(async move { handle.request_stop().await }),
        }
    }

    fn future(&mut self) -> &mut PortFuture<()> {
        match self {
            Self::RequestStop { future, .. }
            | Self::ForceStop { future, .. }
            | Self::Wait(future) => future,
        }
    }

    fn next(self) -> Option<Self> {
        match self {
            Self::RequestStop { process, .. } => {
                let handle = Arc::clone(&process);
                Some(Self::ForceStop {
                    process,
                    future: Box::pin(async move { handle.force_stop().await }),
                })
            }
            Self::ForceStop { process, .. } => Some(Self::Wait(Box::pin(async move {
                process.wait().await.map(|_| ())
            }))),
            Self::Wait(_) => None,
        }
    }
}

impl DelegatedSignInSession {
    async fn poll(
        &mut self,
        services: &HostServices,
        mode: WaitMode,
    ) -> Result<bool, SignInFailure> {
        let mut future = take_or_start(&self.pending_poll, || {
            let process = self.process.clone().ok_or_else(|| {
                invalid_state("Delegated CLI login is missing its process handle")
            })?;
            Ok(Box::pin(async move { process.wait().await }))
        })?;
        match mode
            .poll(&mut future, self.context.deadline, services)
            .await?
        {
            DeadlineRace::Pending => {
                *self.pending_poll.lock_unpoisoned() = Some(future);
                self.context.status = SignInStatus::InProgress;
            }
            DeadlineRace::Completed(result) => {
                self.process = None;
                if !result.map_err(SignInFailure::from_port)?.success() {
                    return Err(SignInFailure::new(
                        SignInFailureKind::HostPort,
                        "swallowtail.sign_in.login_helper_failed",
                        "Approved login helper exited unsuccessfully",
                    ));
                }
                self.context.status = SignInStatus::ReadyToComplete;
            }
            DeadlineRace::TimedOut => return Ok(true),
        }
        Ok(false)
    }

    async fn cleanup(
        &mut self,
        services: &HostServices,
        mode: WaitMode,
    ) -> Result<(), SignInFailure> {
        self.pending_poll.lock_unpoisoned().take();
        // Synchronous retries surface the first error recorded by their earlier
        // stages. Async cleanup reports errors from stages it awaits.
        let mut failure = match mode {
            WaitMode::Immediate => self.cleanup_failure.clone(),
            WaitMode::Async => None,
        };
        let mut next = self
            .pending_cleanup
            .lock_unpoisoned()
            .take()
            .or_else(|| self.process.take().map(ProcessCleanup::start));
        while let Some(mut stage) = next {
            match mode.cleanup(stage.future(), services).await {
                DeadlineRace::Pending => {
                    *self.pending_cleanup.lock_unpoisoned() = Some(stage);
                    self.cleanup_failure = failure;
                    return Err(cleanup_pending_failure());
                }
                DeadlineRace::TimedOut => {
                    failure.get_or_insert_with(cleanup_timed_out_failure);
                }
                DeadlineRace::Completed(Err(error)) => {
                    failure.get_or_insert_with(|| SignInFailure::from_port(error));
                }
                DeadlineRace::Completed(Ok(())) => {}
            }
            next = stage.next();
        }
        if let Some(failure) = failure {
            self.cleanup_failure = Some(failure.clone());
            return Err(failure);
        }
        Ok(())
    }
}

fn cleanup_pending_failure() -> SignInFailure {
    pending_failure("Sign-in cleanup did not resolve immediately; use *_sign_in_async")
}

fn cleanup_timed_out_failure() -> SignInFailure {
    SignInFailure::new(
        SignInFailureKind::HostPort,
        "swallowtail.sign_in.cleanup_timed_out",
        "Sign-in cleanup did not complete within its teardown budget",
    )
}
