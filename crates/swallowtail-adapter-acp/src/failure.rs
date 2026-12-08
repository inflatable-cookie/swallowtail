macro_rules! route_failures {
    ($($variant:ident => $suffix:literal),+ $(,)?) => {
        #[derive(Clone, Copy)]
        pub(crate) enum RouteFailure { $($variant),+ }

        // SafeDiagnostic takes a static code. Share the table while retaining
        // the exact codes already emitted by each route.
        macro_rules! route_code {
            ($prefix:literal, $failure:expr) => {
                match $failure {
                    $(crate::failure::RouteFailure::$variant => concat!($prefix, ".", $suffix)),+
                }
            };
        }
    };
}

route_failures! {
    AccessPolicyRejected => "access_policy_rejected",
    AccessProfileRejected => "access_profile_rejected",
    AgentVersionRejected => "agent_version_rejected",
    ApiKeyUnavailable => "api_key_unavailable",
    AuthMethodUnavailable => "auth_method_unavailable",
    ConfigurationPostureRejected => "configuration_posture_rejected",
    CredentialLeaseRejected => "credential_lease_rejected",
    CredentialServiceMissing => "credential_service_missing",
    DiscoveryTargetRequired => "discovery_target_required",
    HarnessModeConfirmationMissing => "harness_mode_confirmation_missing",
    HarnessModeMismatch => "harness_mode_mismatch",
    HarnessModeOptionAmbiguous => "harness_mode_option_ambiguous",
    HarnessModeOptionMalformed => "harness_mode_option_malformed",
    HarnessModeOptionMissing => "harness_mode_option_missing",
    IsolationRejected => "isolation_rejected",
    McpSseUnsupported => "mcp_sse_unsupported",
    McpPlacementUnsupported => "mcp_placement_unsupported",
    ModeWidened => "mode_widened",
    PlanDriverMismatch => "plan_driver_mismatch",
    PreparationAccessEvidenceMismatch => "preparation.access_evidence_mismatch",
    PreparationAccessProfileRejected => "preparation.access_profile_rejected",
    PreparationActivityProfileInvalid => "preparation.activity_profile_invalid",
    PreparationActivityVersionIncompatible => "preparation.activity_version_incompatible",
    PreparationDiscoveryRejected => "preparation.discovery_rejected",
    PreparationHarnessModeUnsupported => "preparation.harness_mode_unsupported",
    PreparationObservationMismatch => "preparation.observation_mismatch",
    PreparationTargetAxisMismatch => "preparation.target_axis_mismatch",
    PreparationTargetDrift => "preparation.target_drift",
    PreparationTargetInvalid => "preparation.target_invalid",
    ProcessServiceMissing => "process_service_missing",
    RecoveryProhibited => "recovery_prohibited",
    ResourceAccessMissing => "resource_access_missing",
    ResourceServiceMissing => "resource_service_missing",
    TaskServiceMissing => "task_service_missing",
    VersionAmbiguous => "version_ambiguous",
    VersionIncompatible => "version_incompatible",
    VersionMissing => "version_missing",
}
