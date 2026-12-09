use crate::{
    CommonContract, ProfilePreflightFixture, RecordedHostCall, RecordingHostServices,
    SyntheticContractCheck, SyntheticProfile, SyntheticProfileReport, poll_fixture_once,
    poll_immediate,
};
use std::task::Poll;
use swallowtail_runtime::{Deadline, ExecutableRef, MonotonicInstant, ProcessRequest, ScopeId};

pub(crate) fn run() -> SyntheticProfileReport {
    run_with_common_contract(&CommonContract::prove())
}

/// Runs this profile, recording an already-proved shared contract.
pub(crate) fn run_with_common_contract(common: &CommonContract) -> SyntheticProfileReport {
    let profile = SyntheticProfile::OneShotStructuredCli;
    let mut report = SyntheticProfileReport::new(profile);
    common.record_on(&mut report);

    let fixture = ProfilePreflightFixture::new(profile);
    fixture.preflight().expect("one-shot preflight succeeds");
    let recording = RecordingHostServices::default();
    let services = recording.services();
    let deadline = Deadline::at(MonotonicInstant::from_ticks(25));
    let mut wait = services
        .time()
        .expect("time service is available")
        .wait_until(deadline);
    assert!(matches!(poll_fixture_once(&mut wait), Poll::Pending));
    recording.advance_time(8);
    let observation = poll_immediate(wait);
    assert_eq!(observation.observed_at(), deadline.instant());
    let request = ProcessRequest::new(
        ExecutableRef::new("fixture-one-shot-executable").expect("reference is valid"),
    );
    let process = poll_immediate(
        services
            .process()
            .expect("process service is available")
            .start(
                ScopeId::new("one-shot-scope").expect("scope is valid"),
                request,
            ),
    )
    .expect("process start succeeds");
    poll_immediate(process.request_stop()).expect("graceful stop succeeds");
    poll_immediate(process.force_stop()).expect("authorized force stop succeeds");
    poll_immediate(process.wait()).expect("process wait succeeds");

    for call in [
        RecordedHostCall::ProcessStart,
        RecordedHostCall::ProcessGracefulStop,
        RecordedHostCall::ProcessForceStop,
        RecordedHostCall::ProcessWait,
    ] {
        assert_eq!(recording.count(call), 1, "missing {call:?}");
    }
    report.record(SyntheticContractCheck::ProcessServiceContract);
    report
}
