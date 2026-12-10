use super::*;

mod lifecycle;

#[cfg(unix)]
#[test]
fn prepared_launch_rejects_replaced_artifact_with_same_reported_version() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use swallowtail_host_local::{LocalProcessHost, LocalProcessLimits};
    use swallowtail_testkit::ScratchDir;

    let scratch = ScratchDir::new("codex-artifact-binding");
    let program = scratch.as_ref().join("codex");
    let replacement = scratch.as_ref().join("replacement");
    let fixture = fixture(CodexPreparedDriver::AppServer, "host.local", "codex");
    let write_script = |path: &std::path::Path, other: &str| {
        fs::write(path, format!("#!/bin/sh\nif [ \"$1\" = --version ]; then\n  printf '%s\\n' 'codex-cli 0.145.0'\nelse\n  {other}\nfi\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    };
    write_script(&program, "exit 1");
    let host = LocalProcessHost::builder(LocalProcessLimits::default())
        .approve_executable(fixture.target.executable().clone(), &program)
        .approve_environment(
            EnvironmentRef::new("saved-login").unwrap(),
            [(
                "MARKER".into(),
                scratch.as_ref().join("replacement-ran").into_os_string(),
            )],
        )
        .build_services(fixture.host);
    let services = host.services().clone();
    let prepared = block_on(prepare_codex(
        fixture.input,
        CodexPreparationProbe::new(
            RequestId::new("artifact-probe").unwrap(),
            ScopeId::new("artifact-probe").unwrap(),
            Deadline::at(
                services
                    .time()
                    .unwrap()
                    .now()
                    .saturating_add_duration(std::time::Duration::from_secs(5)),
            ),
            DiscoveryCancellation::new(),
        ),
        services.clone(),
    ))
    .expect("original executable prepares");
    let catalogue = prepared
        .prepare_catalogue(RequestId::new("artifact-drift").unwrap(), None)
        .unwrap();

    write_script(&replacement, ": > \"$MARKER\"");
    fs::rename(replacement, program).unwrap();

    let error = block_on(catalogue.list_models(services)).expect_err("replaced executable fails");
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.local_process.executable_binding_mismatch"
    );
    assert!(!scratch.as_ref().join("replacement-ran").exists());
}

#[test]
fn prepared_driver_binds_exact_target_version_access_and_fixed_instance_facts() {
    for driver in [
        CodexPreparedDriver::StructuredExec,
        CodexPreparedDriver::AppServer,
    ] {
        let fixture = fixture(driver, "host.remote", "codex.remote");
        let (process, state) = FakeProcessService::completed("codex-cli 0.145.0\n");
        let prepared = block_on(prepare_codex(
            fixture.input,
            fixture.probe,
            services(fixture.host.clone(), process),
        ))
        .expect("qualified executable prepares");

        assert_eq!(prepared.driver(), driver);
        assert_eq!(
            prepared.observation().version().version().as_str(),
            "0.145.0"
        );
        assert_eq!(prepared.observation().execution_host_id(), &fixture.host);
        assert_eq!(prepared.instance().execution_host_id(), &fixture.host);
        assert_eq!(
            prepared.instance().target_reference().as_host_value(),
            "codex.remote"
        );
        assert_eq!(
            prepared.instance().interface_versions().next(),
            Some(prepared.observation().version())
        );
        assert_eq!(
            prepared.access_evidence().provenance(),
            &AccessEvidenceProvenance::Observed(
                AccessEvidenceSourceId::new("host-access-observer").unwrap()
            )
        );
        assert_eq!(state.request().executable, "codex.remote");
        assert_eq!(state.request().arguments, ["--version"]);
        assert!(state.request().environments.is_empty());
        assert!(state.waited());

        match driver {
            CodexPreparedDriver::StructuredExec => {
                assert_eq!(
                    prepared.instance().ownership(),
                    InstanceOwnership::HostOwnedEphemeral
                );
                assert_eq!(
                    prepared.instance().harness_configuration_posture(),
                    Some(HarnessConfigurationPosture::ProviderSuppressed)
                );
                assert_eq!(
                    prepared.instance().protocol_facade_id().as_str(),
                    "codex-exec-jsonl"
                );
            }
            CodexPreparedDriver::AppServer => {
                assert_eq!(
                    prepared.instance().ownership(),
                    InstanceOwnership::HostOwnedPersistent
                );
                assert_eq!(
                    prepared.instance().harness_configuration_posture(),
                    Some(HarnessConfigurationPosture::Ambient)
                );
                assert_eq!(
                    prepared.instance().protocol_facade_id().as_str(),
                    "codex-app-server-v2"
                );
            }
        }
    }
}

#[test]
fn prepared_compatibility_keeps_deprecated_and_unverified_newer_visible() {
    for (version, expected_status) in [
        ("0.100.0", Some(InterfaceSupportStatus::Deprecated)),
        ("0.145.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.146.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.147.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.148.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.149.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.149.1", Some(InterfaceSupportStatus::Maintained)),
        ("0.150.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.150.1", Some(InterfaceSupportStatus::Maintained)),
        ("0.151.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.152.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.152.1", Some(InterfaceSupportStatus::Maintained)),
        ("0.153.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.153.1", Some(InterfaceSupportStatus::Maintained)),
        ("0.153.2", Some(InterfaceSupportStatus::Maintained)),
        ("0.153.3", Some(InterfaceSupportStatus::Maintained)),
        ("0.153.4", Some(InterfaceSupportStatus::Maintained)),
        ("0.154.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.155.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.155.1", Some(InterfaceSupportStatus::Maintained)),
        ("0.156.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.156.1", Some(InterfaceSupportStatus::Maintained)),
        ("0.157.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.157.1", Some(InterfaceSupportStatus::Maintained)),
        ("0.158.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.159.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.159.1", Some(InterfaceSupportStatus::Maintained)),
        ("0.159.2", Some(InterfaceSupportStatus::Maintained)),
        ("0.159.3", Some(InterfaceSupportStatus::Maintained)),
        ("0.160.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.160.1", Some(InterfaceSupportStatus::Maintained)),
        ("0.161.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.162.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.162.1", Some(InterfaceSupportStatus::Maintained)),
        ("0.163.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.164.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.165.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.166.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.167.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.167.1", Some(InterfaceSupportStatus::Maintained)),
        ("0.167.2", Some(InterfaceSupportStatus::Maintained)),
        ("0.168.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.169.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.169.1", Some(InterfaceSupportStatus::Maintained)),
        ("0.170.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.171.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.172.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.173.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.174.0", Some(InterfaceSupportStatus::Maintained)),
        ("0.174.1", None),
    ] {
        let fixture = fixture(CodexPreparedDriver::StructuredExec, "host.local", "codex");
        let (process, _) = FakeProcessService::completed(&format!("codex-cli {version}\n"));
        let prepared = block_on(prepare_codex(
            fixture.input,
            fixture.probe,
            services(fixture.host, process),
        ))
        .expect("permitted version prepares");

        match (prepared.observation().compatibility(), expected_status) {
            (InstalledExecutableCompatibility::Qualified(matched), Some(expected)) => {
                assert_eq!(matched.support_status(), expected);
            }
            (InstalledExecutableCompatibility::UnverifiedNewer(newer), None) => {
                assert_eq!(newer.version().as_str(), version);
                assert_eq!(newer.latest_qualified().as_str(), "0.174.0");
            }
            (actual, expected) => {
                panic!("unexpected compatibility {actual:?} for expected {expected:?}")
            }
        }
    }
}

#[test]
fn incompatible_malformed_and_bounded_output_fail_at_distinct_stages() {
    for (output, expected_stage, expected_code) in [
        (
            "codex-cli 0.108.0\n".to_owned(),
            PreparationStage::CompatibilityClassification,
            "swallowtail.codex.preparation.discovery_rejected",
        ),
        (
            "codex-cli 0.152.2\n".to_owned(),
            PreparationStage::CompatibilityClassification,
            "swallowtail.codex.preparation.discovery_rejected",
        ),
        (
            "not-a-version\n".to_owned(),
            PreparationStage::VersionParse,
            "swallowtail.codex.discovery_malformed",
        ),
        (
            format!("codex-cli {}\n", "1".repeat(140)),
            PreparationStage::BoundedOutput,
            "swallowtail.codex.discovery_output_limit",
        ),
    ] {
        let fixture = fixture(CodexPreparedDriver::StructuredExec, "host.local", "codex");
        let (process, _) = FakeProcessService::completed(&output);
        let failure = block_on(prepare_codex(
            fixture.input,
            fixture.probe,
            services(fixture.host, process),
        ))
        .expect_err("observation must not promote");

        assert_eq!(failure.stage(), expected_stage);
        assert_eq!(failure.diagnostic().safe().code(), expected_code);
        assert!(!format!("{failure:?}").contains(&output));
    }
}
