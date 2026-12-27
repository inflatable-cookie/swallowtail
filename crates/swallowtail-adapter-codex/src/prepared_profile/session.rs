use super::plan::{CodexPreparedEvidence, failure};
use super::{
    CodexPreparedSessionFuture, CodexPreparedSessionKind, CodexPreparedSessionLoadFuture,
    CodexPreparedSignedInSessionFuture,
};
use crate::CodexAppServerDriver;
use crate::chatgpt_preflight::CodexAccountFingerprint;
use crate::registered_tools::CodexRegisteredToolBinding;
use swallowtail_core::{PreflightPlan, ProviderSessionBindingOrigin};
use swallowtail_runtime::{
    HostServices, InteractiveSessionDriver, LoadSessionRequest, OpenSessionRequest,
    PreparationFailure, ResolvedSkillBundle, SessionResumeBinding,
};

#[path = "session/management_handle.rs"]
mod management_handle;
use management_handle::{
    lifecycle_management_instance, validate_management_context, wrap_management_handle,
};
#[path = "session/preparation.rs"]
mod preparation;

#[derive(Clone, Debug, Eq, PartialEq)]
/// Prepared interactive Codex app-server session.
pub struct CodexPreparedSession {
    kind: CodexPreparedSessionKind,
    strict_turn_observation: bool,
    registered: Option<CodexRegisteredToolBinding>,
    selected_skill: Option<ResolvedSkillBundle>,
    evidence: CodexPreparedEvidence,
    request: OpenSessionRequest,
    management_instance: Option<swallowtail_core::ConfiguredInstance>,
}

impl CodexPreparedSession {
    /// Returns the admitted session access posture.
    #[must_use]
    pub const fn kind(&self) -> CodexPreparedSessionKind {
        self.kind
    }

    /// Reports whether strict `0.179.0` turn observation was opted into.
    #[must_use]
    pub const fn strict_turn_observation(&self) -> bool {
        self.strict_turn_observation
    }

    /// Returns portable evidence for the prepared session.
    #[must_use]
    pub const fn evidence(&self) -> &CodexPreparedEvidence {
        &self.evidence
    }

    /// Returns the validated preflight plan.
    #[must_use]
    pub const fn plan(&self) -> &PreflightPlan {
        self.evidence.plan()
    }

    /// Returns the bound session-open request.
    #[must_use]
    pub const fn request(&self) -> &OpenSessionRequest {
        &self.request
    }

    /// Creates the low-level app-server driver bound to this session.
    #[must_use]
    pub fn low_level_driver(&self) -> CodexAppServerDriver {
        let driver = CodexAppServerDriver::new(self.evidence.environment().clone());
        let driver = if self.strict_turn_observation {
            driver.with_strict_turn_observation()
        } else {
            driver
        };
        let driver = match self.registered.clone() {
            Some(binding) => driver.with_registered_tools(binding),
            None => driver,
        };
        match self.selected_skill.clone() {
            Some(bundle) => driver.with_selected_skill_bundle(bundle),
            None => driver,
        }
    }

    /// Returns the qualified registered-tool binding, when one was selected.
    #[must_use]
    pub const fn registered_tools(&self) -> Option<&CodexRegisteredToolBinding> {
        self.registered.as_ref()
    }

    /// Emits the Contract 063 registered-capability rows this session proves.
    ///
    /// The rows are descriptive: they open no lease and grant no support. A
    /// session without a registered-tool preparation has nothing to publish.
    pub fn registered_capability_projection_contribution(
        &self,
        source_id: swallowtail_runtime::ConsumerRouteProjectionSourceId,
        services: &HostServices,
    ) -> Option<
        Result<
            swallowtail_runtime::ConsumerRouteProjectionContribution,
            swallowtail_runtime::ConsumerRouteProjectionFailure,
        >,
    > {
        let binding = self.registered.as_ref()?;
        Some(crate::registered_tools::registered_capability_contribution(
            self.plan(),
            binding,
            self.selected_skill.as_ref(),
            services,
            source_id,
        ))
    }

    /// Opens a new provider thread with caller-supplied host services.
    pub fn open_session(&self, services: HostServices) -> CodexPreparedSessionFuture {
        let driver = self.low_level_driver();
        let plan = self.plan().clone();
        let request = self.request.clone();
        let management_instance = self.management_instance.clone();
        let access = self.evidence.access().clone();
        Box::pin(async move {
            validate_management_context(management_instance.as_ref(), &access)?;
            let handle = driver.open_session(plan, request.clone(), services).await?;
            wrap_management_handle(
                handle,
                management_instance,
                access,
                request.working_resource().cloned(),
                ProviderSessionBindingOrigin::Created,
            )
            .await
        })
    }

    /// Splits the prepared session into evidence, plan, and request.
    #[must_use]
    pub fn into_parts(self) -> (CodexPreparedEvidence, PreflightPlan, OpenSessionRequest) {
        let plan = self.evidence.plan().clone();
        (self.evidence, plan, self.request)
    }

    /// Builds an exact provider-thread resume request without replay.
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub fn resume_request(
        &self,
        request_id: swallowtail_runtime::RequestId,
        binding: SessionResumeBinding,
    ) -> Result<swallowtail_runtime::ResumeSessionRequest, PreparationFailure> {
        if self.selected_skill.is_some() {
            return Err(failure(
                "swallowtail.codex.preparation.resume_selected_skill_unsupported",
                "Codex resumed sessions cannot redeclare a selected skill bundle",
            ));
        }
        if self.request.options().tools().len() != 0 {
            return Err(failure(
                "swallowtail.codex.preparation.resume_tools_unsupported",
                "Codex resumed sessions cannot redeclare dynamic tools",
            ));
        }
        Ok(swallowtail_runtime::ResumeSessionRequest::from_plan(
            self.plan(),
            request_id,
            binding,
            self.request
                .working_resource()
                .expect("prepared Codex session binds a working resource")
                .clone(),
            self.request.deadline(),
        )?
        .with_options(self.request.options().clone()))
    }

    /// Builds an exact provider-thread load request with bounded replay.
    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub fn load_request(
        &self,
        request_id: swallowtail_runtime::RequestId,
        binding: SessionResumeBinding,
    ) -> Result<LoadSessionRequest, PreparationFailure> {
        if self.request.options().tools().len() != 0 {
            return Err(failure(
                "swallowtail.codex.preparation.load_tools_unsupported",
                "Codex loaded sessions cannot redeclare dynamic tools",
            ));
        }
        if self.selected_skill.is_some() {
            return Err(failure(
                "swallowtail.codex.preparation.load_selected_skill_unsupported",
                "Codex loaded sessions cannot redeclare a selected skill bundle",
            ));
        }
        Ok(LoadSessionRequest::from_plan(
            self.plan(),
            request_id,
            binding,
            self.request
                .working_resource()
                .expect("prepared Codex session binds a working resource")
                .clone(),
            self.request.deadline(),
        )?
        .with_options(self.request.options().clone()))
    }

    /// Loads a retained thread and returns replay plus an interactive handle.
    pub fn load_session(
        &self,
        request_id: swallowtail_runtime::RequestId,
        binding: SessionResumeBinding,
        services: HostServices,
    ) -> Result<CodexPreparedSessionLoadFuture, PreparationFailure> {
        let request = self.load_request(request_id, binding)?;
        Ok(self.clone().load_prepared_session(request, services))
    }

    #[expect(
        clippy::expect_used,
        reason = "invariant established by validation earlier on this path"
    )]
    pub(crate) fn load_prepared_session(
        self,
        request: LoadSessionRequest,
        services: HostServices,
    ) -> CodexPreparedSessionLoadFuture {
        let driver = self.low_level_driver();
        let plan = self.plan().clone();
        let management_instance = self.management_instance.clone();
        let access = self.evidence.access().clone();
        Box::pin(async move {
            validate_management_context(management_instance.as_ref(), &access)?;
            let loaded = driver.load_session(plan, request.clone(), services).await?;
            let (replay, handle) = loaded.into_parts();
            let handle = wrap_management_handle(
                handle,
                management_instance,
                access,
                Some(
                    request
                        .working_resource()
                        .expect("prepared Codex load binds a working resource")
                        .clone(),
                ),
                ProviderSessionBindingOrigin::Loaded,
            )
            .await?;
            Ok(swallowtail_runtime::LoadedSession::new(replay, handle))
        })
    }

    /// Resumes a retained thread without replaying prior transcript content.
    pub fn resume_session(
        &self,
        request_id: swallowtail_runtime::RequestId,
        binding: SessionResumeBinding,
        services: HostServices,
    ) -> Result<CodexPreparedSessionFuture, PreparationFailure> {
        let driver = self.low_level_driver();
        let plan = self.plan().clone();
        let request = self.resume_request(request_id, binding)?;
        let management_instance = self.management_instance.clone();
        let access = self.evidence.access().clone();
        Ok(Box::pin(async move {
            validate_management_context(management_instance.as_ref(), &access)?;
            let handle = driver
                .resume_session(plan, request.clone(), services)
                .await?;
            wrap_management_handle(
                handle,
                management_instance,
                access,
                Some(request.working_resource().clone()),
                ProviderSessionBindingOrigin::Resumed,
            )
            .await
        }))
    }
}

impl crate::CodexPreparedIntegration {
    /// Prepares a read-only app-server session.
    pub fn prepare_read_only_session(
        &self,
        input: super::input::CodexSessionProfileInput,
    ) -> Result<CodexPreparedSession, PreparationFailure> {
        preparation::prepare_standard_session(self, CodexPreparedSessionKind::ReadOnly, input)
    }

    /// Prepares an app-server session admitted to one bounded writable workspace.
    pub fn prepare_bounded_workspace_session(
        &self,
        input: super::input::CodexSessionProfileInput,
    ) -> Result<CodexPreparedSession, PreparationFailure> {
        preparation::prepare_standard_session(
            self,
            CodexPreparedSessionKind::BoundedWorkspace,
            input,
        )
    }
}

/// Prepared native Codex session with an explicitly trusted checkout and ambient host authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodexPreparedTrustedProjectSession {
    evidence: CodexPreparedEvidence,
    request: OpenSessionRequest,
}

impl CodexPreparedTrustedProjectSession {
    /// Returns the exact plan, including the expanded ambient access and callback policies.
    #[must_use]
    pub const fn plan(&self) -> &PreflightPlan {
        self.evidence.plan()
    }

    /// Returns the prepared open request and its bound resource reference.
    #[must_use]
    pub const fn request(&self) -> &OpenSessionRequest {
        &self.request
    }

    /// Opens a new thread in the host's approved canonical checkout.
    pub fn open_session(&self, services: HostServices) -> CodexPreparedSessionFuture {
        let driver = CodexAppServerDriver::new(self.evidence.environment().clone());
        let plan = self.plan().clone();
        let request = self.request.clone();
        Box::pin(async move { driver.open_session(plan, request, services).await })
    }

    /// Resumes a thread issued under this exact plan and stable working-resource reference.
    #[expect(
        clippy::expect_used,
        reason = "native preparation always binds a working resource"
    )]
    pub fn resume_session(
        &self,
        request_id: swallowtail_runtime::RequestId,
        binding: SessionResumeBinding,
        services: HostServices,
    ) -> Result<CodexPreparedSessionFuture, PreparationFailure> {
        let request = swallowtail_runtime::ResumeSessionRequest::from_plan(
            self.plan(),
            request_id,
            binding,
            self.request
                .working_resource()
                .expect("trusted project resource")
                .clone(),
            self.request.deadline(),
        )?
        .with_options(self.request.options().clone());
        let driver = CodexAppServerDriver::new(self.evidence.environment().clone());
        let plan = self.plan().clone();
        Ok(Box::pin(async move {
            driver.resume_session(plan, request, services).await
        }))
    }
}

impl crate::CodexPreparedIntegration {
    /// Prepares native project context on qualified app-server 0.179.0.
    ///
    /// The caller approves the checkout and inherited launch configuration. The plan
    /// claims ambient host authority. Select `Never` for ordinary native work or
    /// `ConsumerMediated` for initial local command decisions.
    pub fn prepare_trusted_project_session(
        &self,
        input: super::input::CodexSessionProfileInput,
        approval: swallowtail_core::ProviderApprovalPolicy,
    ) -> Result<CodexPreparedTrustedProjectSession, PreparationFailure> {
        preparation::prepare_native_session(self, input, approval)
    }

    /// Prepares an ordinary signed-in native project session on qualified
    /// app-server 0.179.0 using an existing first-party Codex-managed ChatGPT
    /// login.
    ///
    /// Requires the explicit ChatGPT subscription access profile and approves
    /// the canonical checkout and inherited launch configuration under ambient
    /// host authority. Account continuity (MP-06), model entitlement, and
    /// effective metering remain explicitly unknown and are disclosed on the
    /// attached session handle before any prompt is dispatched.
    pub fn prepare_signed_in_trusted_project_session(
        &self,
        input: super::input::CodexSessionProfileInput,
        approval: swallowtail_core::ProviderApprovalPolicy,
    ) -> Result<CodexPreparedSignedInTrustedProjectSession, PreparationFailure> {
        preparation::prepare_native_signed_in_session(
            self,
            input,
            swallowtail_core::ResourceAccess::ReadWrite,
            approval,
        )
    }

    /// Prepares a read-only native project posture with an existing first-party
    /// Codex-managed ChatGPT login on qualified app-server 0.179.0.
    ///
    /// Requires a read-only filesystem lease for the canonical checkout and
    /// rejects provider approval and consumer tool callbacks. The host must
    /// approve a launch whose ambient settings and execution rules cannot
    /// widen the native sandbox. The lease and the observed Codex policy
    /// describe the selection, without attesting executor containment.
    pub fn prepare_signed_in_read_only_trusted_project_session(
        &self,
        input: super::input::CodexSessionProfileInput,
    ) -> Result<CodexPreparedSignedInTrustedProjectSession, PreparationFailure> {
        preparation::prepare_native_signed_in_session(
            self,
            input,
            swallowtail_core::ResourceAccess::Read,
            swallowtail_core::ProviderApprovalPolicy::Never,
        )
    }
}

/// Prepared ordinary signed-in native Codex session with an explicitly trusted
/// checkout, existing Codex-managed ChatGPT login, and ambient host authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CodexPreparedSignedInTrustedProjectSession {
    evidence: CodexPreparedEvidence,
    request: OpenSessionRequest,
}

impl CodexPreparedSignedInTrustedProjectSession {
    /// Returns the exact plan, including the expanded ambient access and callback policies.
    #[must_use]
    pub const fn plan(&self) -> &PreflightPlan {
        self.evidence.plan()
    }

    /// Returns the prepared open request and its bound resource reference.
    #[must_use]
    pub const fn request(&self) -> &OpenSessionRequest {
        &self.request
    }

    /// Opens a new signed-in thread in the host's approved canonical checkout
    /// after verifying first-party config and coherent unmasked managed auth.
    pub fn open_session(&self, services: HostServices) -> CodexPreparedSignedInSessionFuture {
        let driver = CodexAppServerDriver::new(self.evidence.environment().clone());
        let plan = self.plan().clone();
        let request = self.request.clone();
        Box::pin(async move {
            driver
                .open_signed_in_trusted_project_session(plan, request, services)
                .await
        })
    }

    /// Resumes a signed-in thread issued under this exact plan, stable working
    /// resource, and observed account/workspace fingerprint.
    #[expect(
        clippy::expect_used,
        reason = "native preparation always binds a working resource"
    )]
    pub fn resume_session(
        &self,
        request_id: swallowtail_runtime::RequestId,
        binding: SessionResumeBinding,
        expected_account: CodexAccountFingerprint,
        services: HostServices,
    ) -> Result<CodexPreparedSignedInSessionFuture, PreparationFailure> {
        let request = swallowtail_runtime::ResumeSessionRequest::from_plan(
            self.plan(),
            request_id,
            binding,
            self.request
                .working_resource()
                .expect("trusted project resource")
                .clone(),
            self.request.deadline(),
        )?
        .with_options(self.request.options().clone());
        let driver = CodexAppServerDriver::new(self.evidence.environment().clone());
        let plan = self.plan().clone();
        Ok(Box::pin(async move {
            driver
                .resume_signed_in_trusted_project_session(plan, request, expected_account, services)
                .await
        }))
    }
}
