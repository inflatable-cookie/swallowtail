use super::{SyntheticContractCheck, SyntheticProfile, shared_profiles};

#[test]
fn profile_adds_network_affinity_version_and_no_recovery_boundaries() {
    let reports = shared_profiles();
    let remote = reports
        .iter()
        .find(|report| report.profile() == SyntheticProfile::RemoteAcpHarness)
        .expect("remote ACP profile report exists");

    for check in [
        SyntheticContractCheck::SessionAndCallbackContract,
        SyntheticContractCheck::RemoteAndAttachedTransport,
    ] {
        assert!(remote.covers(check), "missing {check:?}");
    }
}
