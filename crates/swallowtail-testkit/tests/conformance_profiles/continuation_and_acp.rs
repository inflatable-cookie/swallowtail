use super::*;

#[test]
fn long_lived_rpc_profile_proves_callback_exchange() {
    let reports = shared_profiles();
    let rpc = reports
        .iter()
        .find(|report| report.profile() == SyntheticProfile::LongLivedRpcHarness)
        .expect("RPC profile report exists");

    assert!(rpc.covers(SyntheticContractCheck::SessionAndCallbackContract));
}

#[test]
fn long_lived_acp_profile_proves_process_callback_and_topology_boundaries() {
    let reports = shared_profiles();
    let acp = reports
        .iter()
        .find(|report| report.profile() == SyntheticProfile::LongLivedAcpHarness)
        .expect("ACP profile report exists");

    for check in [
        SyntheticContractCheck::SessionAndCallbackContract,
        SyntheticContractCheck::ProcessServiceContract,
        SyntheticContractCheck::RemoteAndAttachedTransport,
    ] {
        assert!(acp.covers(check));
    }
}
