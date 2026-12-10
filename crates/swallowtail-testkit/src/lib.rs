//! Deterministic conformance support for Swallowtail adapters.
//!
//! Fixtures and assertions operate on Swallowtail public contracts. Library
//! proofs start no provider process. Provider-specific probes belong to the
//! adapter that owns them, never to this provider-neutral crate.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test-support helpers fail the calling test by panicking"
)]

mod acp_projection_assertions;
mod assertions;
mod callback_fixture;
mod consumer_route_projection_assertions;
mod consumer_route_projection_fixture;
mod durable_store;
mod durable_store_assertions;
mod fake_host;
mod fixture;
mod idiom_assertions;
mod installed_executable_assertions;
mod interface_compatibility_assertions;
mod observable_activity_assertions;
mod observable_activity_fixture;
mod preflight_assertions;
mod preflight_fixture;
mod prepared_integration_assertions;
mod profile_acp;
mod profile_common;
mod profile_fixture;
mod profile_harness_configuration;
mod profile_harness_native;
mod profile_harness_rpc_contract;
mod profile_hosted;
mod profile_network_harness;
mod profile_one_shot;
mod profile_persistent_acp;
mod profile_persistent_acp_shape;
mod profile_remote_acp;
mod profile_rpc;
mod profile_session_access;
mod profile_shape;
mod profiles;
mod provider_session_import_assertions;
mod provider_session_import_fixture;
mod provider_session_management_assertions;
mod provider_session_management_fixture;
mod recording_host;
mod registered_tool_assertions;
mod registered_tool_fixture;
mod remote_acp_fixture;
mod runtime_assertions;
mod scratch_dir;
mod scripted_process;
mod session_access_assertions;
mod session_access_fixture;
mod sse_assertions;
mod topology_fixture;

pub use assertions::{
    assert_capability_rejection, assert_contract_kernel, assert_diagnostic_redaction,
    assert_extension_isolation, assert_extension_policies, assert_reference_opacity,
};
pub use callback_fixture::{CallbackExchangeFixture, successful_callback_response};
pub use consumer_route_projection_assertions::{
    ConsumerRouteLedgerClaim, assert_compound_acknowledgement_associates_each_half_state,
    assert_compound_acknowledgement_preserves_exact_provider_values,
    assert_compound_acknowledgement_preserves_reasoning_first_order,
    assert_compound_acknowledgement_rejects_impossible_half_combinations,
    assert_compound_acknowledgement_requires_observation_source,
    assert_compound_acknowledgement_terminal_not_dispatched_is_distinct,
    assert_consumer_route_ledger_emitted_by_facade, assert_consumer_route_projection_contract,
    assert_consumer_route_provider_operation_observation_contract,
};
pub use consumer_route_projection_fixture::{
    CONSUMER_ROUTE_PRIVATE_CREDENTIAL, CONSUMER_ROUTE_PRIVATE_TARGET,
    ConsumerRouteProjectionFixture, consumer_route_projection_source,
};
pub use durable_store::FakeDurableStore;
pub use durable_store_assertions::assert_durable_store_lifecycle;
pub use fake_host::{
    FakeBlockingWorkService, FakeCredentialService, FakeHost, FakeNetworkService, FakeTaskService,
    block_on_fixture,
};
pub use fixture::ContractKernelFixture;
pub use idiom_assertions::assert_idioms_route_opt_in_contract;
pub use installed_executable_assertions::assert_installed_executable_observation_contract;
pub use interface_compatibility_assertions::{
    ClosedSemanticWindowCase, assert_closed_semantic_compatibility_window,
};
pub use observable_activity_assertions::{
    assert_observable_activity_contract, assert_observable_activity_trace,
};
pub use observable_activity_fixture::{
    ObservableActivityFixtureCase, ObservableActivityTraceFixture,
};
pub use preflight_assertions::{
    assert_changed_revision_invalidates_plan, assert_preflight_rejection_without_side_effects,
    assert_successful_preflight_binding,
};
pub use preflight_fixture::{PreflightFixtureCase, RuntimePreflightFixture};
pub use prepared_integration_assertions::{
    assert_prepared_failure_before_effects, assert_prepared_integration_primitives,
    assert_prepared_operation_evidence_matches_plan,
};
pub(crate) use profile_common::{CommonContract, assert_common_contract};
pub(crate) use profile_fixture::ProfilePreflightFixture;
pub use profiles::{
    SyntheticContractCheck, SyntheticProfile, SyntheticProfileReport,
    run_acp_single_turn_projection_assertions, run_all_synthetic_profiles,
    run_attached_network_harness_profile, run_harness_configuration_boundary_assertions,
    run_harness_rpc_contract_assertions, run_hosted_direct_api_profile, run_long_lived_acp_profile,
    run_long_lived_rpc_profile, run_one_shot_structured_cli_profile, run_persistent_acp_profile,
    run_remote_acp_harness_profile, run_structured_harness_native_boundary_assertions,
};
pub use provider_session_import_assertions::assert_provider_session_import_contract;
pub use provider_session_import_fixture::{
    ProviderSessionImportFixture, provider_session_catalogue_bounds,
};
pub use provider_session_management_assertions::assert_provider_session_management_contract;
pub use provider_session_management_fixture::{
    ProviderSessionManagementBindingDrift, ProviderSessionManagementFixture,
    ProviderSessionManagementFixtureCase,
};
pub use recording_host::{
    RecordedHostCall, RecordingHostServices, RecordingOutcome, poll_immediate,
};
pub use registered_tool_assertions::{
    ComposeRegisteredToolHost, RegisteredToolHarness, RegisteredToolHostSpec,
    assert_registered_tool_conformance, conformance_deadline, conformance_host_id,
    conformance_instance, conformance_scope, conformance_turn,
};
pub use registered_tool_fixture::{
    FIXTURE_CLEANUP_BUDGET, FIXTURE_MCP_TOOL, FIXTURE_MEDIA_TYPE, FIXTURE_NATIVE_TOOL,
    FIXTURE_PROVIDER_TOOL, FIXTURE_TOOL_NAMESPACE, FakeClock, ScriptedAdmissionPort,
    ScriptedRegisteredToolDispatcher, UncooperativeRegisteredToolDispatcher, drive_fixture,
    fixture_admission, fixture_declaration, fixture_media_type, fixture_payload,
    fixture_protocol_version, fixture_schema, fixture_selection, fixture_snapshot,
    fixture_snapshot_input, fixture_tool_id, poll_fixture_once,
};
pub use remote_acp_fixture::{
    REMOTE_ACP_CORE_SDK_VERSION, REMOTE_ACP_RFD_REVISION, REMOTE_ACP_TRANSPORT_SDK_VERSION,
    RemoteAcpPreflightFixture, remote_acp_requirements,
};
pub use runtime_assertions::{
    SemanticOverflowObservation, assert_cleanup_states_remain_distinct,
    assert_dynamic_role_registration_and_calls, assert_missing_roles_are_explicit,
    assert_semantic_event_overflow_conformance,
};
pub use scratch_dir::ScratchDir;
pub use scripted_process::{ScriptedOutcome, ScriptedProcess, ScriptedProcessService};
pub use session_access_assertions::assert_consumer_tool_exclusion_keys_on_boundary_claim;
pub use session_access_fixture::{SessionAccessFixtureCase, SessionAccessPreflightFixture};
pub use sse_assertions::assert_sse_prefix_across_chunks;
pub use topology_fixture::ExecutionTopologyFixture;
