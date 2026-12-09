use std::sync::OnceLock;
use swallowtail_testkit::{
    SyntheticContractCheck, SyntheticProfile, SyntheticProfileReport,
    run_acp_single_turn_projection_assertions, run_all_synthetic_profiles,
    run_harness_rpc_contract_assertions, run_structured_harness_native_boundary_assertions,
};

fn shared_profiles() -> &'static [SyntheticProfileReport] {
    static REPORTS: OnceLock<Vec<SyntheticProfileReport>> = OnceLock::new();
    REPORTS.get_or_init(run_all_synthetic_profiles)
}

const COMMON_CHECKS: [SyntheticContractCheck; 4] = [
    SyntheticContractCheck::PreflightAndBinding,
    SyntheticContractCheck::EventAndTerminalChannels,
    SyntheticContractCheck::CancellationAndCleanup,
    SyntheticContractCheck::ScopedHostServices,
];

#[test]
fn all_retained_profiles_cover_every_common_contract_assertion() {
    let reports = shared_profiles();
    assert_eq!(reports.len(), 7);

    for report in reports {
        for check in COMMON_CHECKS {
            assert!(
                report.covers(check),
                "{:?} missed {check:?}",
                report.profile()
            );
        }
    }
}

#[test]
fn each_profile_proves_its_shape_specific_boundary() {
    let reports = shared_profiles();
    let expected = [
        (
            SyntheticProfile::OneShotStructuredCli,
            SyntheticContractCheck::ProcessServiceContract,
        ),
        (
            SyntheticProfile::LongLivedRpcHarness,
            SyntheticContractCheck::SessionAndCallbackContract,
        ),
        (
            SyntheticProfile::LongLivedAcpHarness,
            SyntheticContractCheck::SessionAndCallbackContract,
        ),
        (
            SyntheticProfile::PersistentAcpHarness,
            SyntheticContractCheck::PersistentSessionContract,
        ),
        (
            SyntheticProfile::RemoteAcpHarness,
            SyntheticContractCheck::RemoteAndAttachedTransport,
        ),
        (
            SyntheticProfile::HostedDirectApi,
            SyntheticContractCheck::RemoteAndAttachedTransport,
        ),
        (
            SyntheticProfile::AttachedNetworkHarness,
            SyntheticContractCheck::RemoteAndAttachedTransport,
        ),
    ];

    for (profile, check) in expected {
        let report = reports
            .iter()
            .find(|report| report.profile() == profile)
            .expect("profile report exists");
        assert!(report.covers(check));
    }
}

#[test]
fn rpc_assertion_pack_proves_scheduling_ui_policy_and_version_without_a_new_profile() {
    let report = run_harness_rpc_contract_assertions();
    assert_eq!(report.profile(), SyntheticProfile::LongLivedRpcHarness);
    assert!(report.covers(SyntheticContractCheck::HarnessPolicyAndVersion));
}

#[test]
fn acp_projection_pack_proves_one_turn_retention_callback_and_close_boundaries() {
    let report = run_acp_single_turn_projection_assertions();
    assert_eq!(report.profile(), SyntheticProfile::LongLivedAcpHarness);
    for check in [
        SyntheticContractCheck::SessionAndCallbackContract,
        SyntheticContractCheck::PersistentSessionContract,
    ] {
        assert!(report.covers(check), "missing {check:?}");
    }
}

#[test]
fn persistent_acp_profile_adds_lifecycle_write_auth_and_ambient_boundaries() {
    let reports = shared_profiles();
    let persistent = reports
        .iter()
        .find(|report| report.profile() == SyntheticProfile::PersistentAcpHarness)
        .expect("persistent ACP profile report exists");

    for check in [
        SyntheticContractCheck::SessionAndCallbackContract,
        SyntheticContractCheck::ProcessServiceContract,
        SyntheticContractCheck::PersistentSessionContract,
        SyntheticContractCheck::RemoteAndAttachedTransport,
    ] {
        assert!(persistent.covers(check));
    }
}

#[test]
fn hosted_profile_proves_contract_014_foundations() {
    let reports = shared_profiles();
    let hosted = reports
        .iter()
        .find(|report| report.profile() == SyntheticProfile::HostedDirectApi)
        .expect("hosted profile report exists");

    assert!(hosted.covers(SyntheticContractCheck::RemoteAndAttachedTransport));
}

#[test]
fn structured_harness_assertion_pack_proves_contract_023_without_a_new_profile() {
    let report = run_structured_harness_native_boundary_assertions();
    assert_eq!(report.profile(), SyntheticProfile::OneShotStructuredCli);
    for check in [
        SyntheticContractCheck::PersistentSessionContract,
        SyntheticContractCheck::HarnessPolicyAndVersion,
    ] {
        assert!(report.covers(check), "missing {check:?}");
    }
}

#[path = "conformance_profiles/continuation_and_acp.rs"]
mod continuation_and_acp;
#[path = "conformance_profiles/remote_acp.rs"]
mod remote_acp;
