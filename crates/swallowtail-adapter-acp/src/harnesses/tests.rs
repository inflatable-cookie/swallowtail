use super::{CLAUDE_AGENT, GOOSE, KIRO, OH_MY_PI, OPENCODE};
use crate::{AcpHarness, AcpHttpAdvertisement, AcpMcpGate, AcpMcpPlacement};
use serde_json::json;
use swallowtail_core::{
    AccessProfileId, CredentialMechanism, EntitlementMetering, InterfaceNewerVersionPosture,
    InterfaceSupportStatus, InterfaceVersion, SupportAuthority,
};

#[test]
fn stable_releases_are_bound_for_claim_classification() {
    for accepted in [
        "1.50.1", "1.51.0", "1.52.0", "1.53.0", "1.54.0", "1.55.0", "1.56.0", "1.56.1", "1.57.0",
        "1.57.1", "1.58.0", "1.58.1", "1.58.2", "1.59.0", "1.59.1",
    ] {
        assert!(GOOSE.release_binding(accepted).is_some(), "{accepted}");
    }
    for rejected in [
        "",
        "1.46.1",
        "1.50",
        "1.50.1.0",
        "v1.50.1",
        "1.50.1-beta",
        "1.50.1+build.1",
        "1.50.1\n",
        " 1.50.1",
        "1.50.1 ",
        "goose 1.50.1",
        "1.50.1\u{7f}",
    ] {
        assert!(
            GOOSE.release_binding(rejected).is_none(),
            "{rejected:?} must not bind"
        );
    }
}

#[test]
fn published_points_gaps_and_later_stable_keep_their_classification() {
    let claim = GOOSE.compatibility_claim().expect("goose has claim");
    assert_eq!(claim.baseline().as_str(), "1.50.1");
    assert_eq!(
        claim.latest_qualified().as_str(),
        GOOSE.latest_qualified_release().expect("goose qualified")
    );
    assert_eq!(claim.milestones().len(), 11);
    assert_eq!(
        claim.newer_version_posture(),
        InterfaceNewerVersionPosture::AllowUnverified
    );
    for qualified in [
        "1.50.1", "1.51.0", "1.52.0", "1.53.0", "1.54.0", "1.55.0", "1.56.0", "1.57.0", "1.58.0",
        "1.58.1", "1.59.0",
    ] {
        let assessment = claim.assess(&InterfaceVersion::new(qualified).expect("version"));
        let swallowtail_core::InterfaceCompatibilityAssessment::Qualified(matched) = assessment
        else {
            panic!("{qualified} must remain qualified");
        };
        assert_eq!(
            matched.behavior_revision().as_str(),
            "goose.acp.stdio-v2.auth-required"
        );
        assert_eq!(matched.support_status(), InterfaceSupportStatus::Maintained);
    }
    for gap in [
        "1.50.2", "1.51.1", "1.52.1", "1.53.1", "1.54.1", "1.55.1", "1.56.1", "1.57.1", "1.58.2",
    ] {
        assert!(
            matches!(
                claim.assess(&InterfaceVersion::new(gap).expect("version")),
                swallowtail_core::InterfaceCompatibilityAssessment::Incompatible
            ),
            "{gap} must stay outside the exact published points"
        );
    }
    assert!(matches!(
        claim.assess(&InterfaceVersion::new("1.59.1").expect("version")),
        swallowtail_core::InterfaceCompatibilityAssessment::UnverifiedNewer(_)
    ));
    assert!(matches!(
        claim.assess(&InterfaceVersion::new("1.49.9").expect("version")),
        swallowtail_core::InterfaceCompatibilityAssessment::Incompatible
    ));
}

#[test]
fn goose_version_stdout_parser_accepts_bare_or_named_exact_release() {
    assert_eq!(
        (GOOSE.version.parse_stdout)(b"1.57.0\n")
            .expect("exact version parses")
            .version()
            .as_str(),
        "1.57.0"
    );
    assert_eq!(
        (GOOSE.version.parse_stdout)(b"goose 1.53.1\n")
            .expect("named version parses")
            .version()
            .as_str(),
        "1.53.1"
    );
    assert!((GOOSE.version.parse_stdout)(b"1.53.1-beta\n").is_none());
    assert!((GOOSE.version.parse_stdout)(b"v1.50.1\n").is_none());
    assert!((GOOSE.version.parse_stdout)(b"goose  1.50.1\n").is_none());
}

#[test]
fn only_the_exact_qualified_release_is_bound() {
    assert!(
        KIRO.release_binding(KIRO.latest_qualified_release().expect("kiro qualified"))
            .is_some()
    );
    for rejected in [
        "",
        "2.18.1",
        "2.21.3",
        "2.21.5",
        "2.21",
        "2.21.4.0",
        "v2.21.4",
        "2.21.4-beta",
        "2.21.4\n",
        " 2.21.4",
        "2.21.4 ",
        "kiro-cli 2.21.4",
    ] {
        assert!(
            KIRO.release_binding(rejected).is_none(),
            "{rejected:?} must not bind"
        );
    }
}

#[test]
fn exact_release_is_permitted_and_newer_is_not() {
    let permitted = InterfaceVersion::new(KIRO.latest_qualified_release().expect("kiro qualified"))
        .expect("qualified version");
    let newer = InterfaceVersion::new("2.21.5").expect("newer version");
    let older = InterfaceVersion::new("2.18.1").expect("prior baseline");
    let claim = KIRO.compatibility_claim().expect("kiro has claim");
    assert!(claim.assess(&permitted).is_permitted());
    assert!(!claim.assess(&newer).is_permitted());
    assert!(!claim.assess(&older).is_permitted());
}

#[test]
fn kiro_version_stdout_parser_accepts_bare_or_named_exact_release() {
    assert_eq!(
        (KIRO.version.parse_stdout)(b"2.21.4\n")
            .expect("exact version parses")
            .version()
            .as_str(),
        "2.21.4"
    );
    assert_eq!(
        (KIRO.version.parse_stdout)(b"kiro-cli 2.21.4\n")
            .expect("named version parses")
            .version()
            .as_str(),
        "2.21.4"
    );
    assert!((KIRO.version.parse_stdout)(b"2.21.5\n").is_none());
    assert!((KIRO.version.parse_stdout)(b"v2.21.4\n").is_none());
    assert!((KIRO.version.parse_stdout)(b"kiro-cli  2.21.4\n").is_none());
}

#[test]
fn pilots_use_only_exact_acp_arguments_and_host_owned_local_access() {
    for (harness, route, executable, audience) in [
        (&GOOSE, "goose.acp", "goose", "goose.local-config"),
        (&KIRO, "kiro.acp", "kiro-cli", "kiro.local-account"),
    ] {
        assert_eq!(harness.route_id(), route);
        assert_eq!(harness.executable_name(), executable);
        assert_eq!(harness.arguments, &["acp"]);
        let profile =
            harness.access_profile(AccessProfileId::new("descriptor.access").expect("id"));
        assert_eq!(
            profile.credential_mechanism(),
            &CredentialMechanism::LocalUnauthenticated
        );
        assert!(profile.credential_reference().is_none());
        assert_eq!(
            profile.entitlement_metering(),
            &EntitlementMetering::Unknown
        );
        assert_eq!(profile.endpoint_audience().as_str(), audience);
        assert_eq!(
            profile.support_authority(),
            SupportAuthority::ProviderSupported
        );
        assert!(harness.access.admits_profile(&profile));
        let other = if harness == &GOOSE { &KIRO } else { &GOOSE };
        assert!(!other.access.admits_profile(&profile));
    }
}

const CANARY_URL: &str = "https://example.invalid/mcp/placement-canary";
const CANARY_HEADER: &str = "Bearer placement-canary";

fn http_declaration(name: &str) -> AcpMcpPlacement {
    AcpMcpPlacement::new(
        name,
        CANARY_URL,
        vec![("Authorization".to_owned(), CANARY_HEADER.to_owned())],
    )
}

fn assert_redacted(value: &impl std::fmt::Debug) {
    assert!(!format!("{value:?}").contains("placement-canary"));
}

#[test]
fn http_mcp_encoding_preserves_values_and_refuses_invalid_entries() {
    for (harness, name) in [
        (&GOOSE, "swallowtail-goose-acp"),
        (&KIRO, "swallowtail-kiro-acp"),
    ] {
        let placement = http_declaration(name);
        assert_eq!(harness.http_mcp_server_name(), Some(name));
        assert_eq!(
            harness.production_mcp_servers(None).expect("empty list"),
            json!([])
        );
        let encoded = harness.encode_http_mcp(&placement).expect("admitted");
        assert_redacted(&placement);
        assert_redacted(&encoded);
        assert!(!encoded.is_honoured());
        assert_eq!(
            harness
                .production_mcp_servers(Some(&placement))
                .expect("wire list"),
            json!([{
                "type": "http",
                "name": name,
                "url": CANARY_URL,
                "headers": [{"name": "Authorization", "value": CANARY_HEADER}],
            }])
        );

        for (invalid, suffix) in [
            (http_declaration("unrelated"), "mcp_name_collision"),
            (
                AcpMcpPlacement::new(name, "relative/path", vec![]),
                "mcp_http_invalid",
            ),
            (
                AcpMcpPlacement::new(
                    name,
                    CANARY_URL,
                    vec![("Bad Header:".to_owned(), CANARY_HEADER.to_owned())],
                ),
                "mcp_http_invalid",
            ),
        ] {
            let error = harness
                .encode_http_mcp(&invalid)
                .expect_err("invalid placement");
            assert_eq!(
                error.diagnostic().code(),
                format!("swallowtail.{}.{}", harness.route_id(), suffix)
            );
            assert_redacted(&error);
        }
    }
}

#[test]
fn kiro_emission_preserves_every_frozen_gate_and_no_acceptance() {
    let encoded = KIRO
        .encode_http_mcp(&http_declaration("swallowtail-kiro-acp"))
        .expect("admitted");
    assert_eq!(
        encoded.gates(),
        [
            AcpMcpGate::InitializeAdvertisementUnproven,
            AcpMcpGate::GovernanceDisabled,
            AcpMcpGate::AgentConfigurationOverride,
        ]
    );
    assert!(!encoded.is_honoured());
    for (value, advertisement) in [
        (
            json!({"agentCapabilities": {"loadSession": true}}),
            AcpHttpAdvertisement::Unproven,
        ),
        (
            json!({"agentCapabilities": {"mcpCapabilities": {"http": false}}}),
            AcpHttpAdvertisement::NotAdvertised,
        ),
        (
            json!({"agentCapabilities": {"mcpCapabilities": {"http": true}}}),
            AcpHttpAdvertisement::Advertised,
        ),
    ] {
        assert_eq!(AcpHttpAdvertisement::from_initialize(&value), advertisement);
    }
}

#[test]
fn auth_classifiers_redact_provider_errors_and_preserve_route_codes() {
    fn classify(
        harness: &AcpHarness,
        rpc_code: i64,
        text: &str,
    ) -> swallowtail_runtime::RuntimeFailure {
        let error = swallowtail_protocol_acp::RpcError::new(rpc_code, text);
        (harness.diagnostics.classify_rpc_error)(&error)
    }
    for (harness, rpc_code, message, code) in [
        (
            &GOOSE,
            swallowtail_protocol_acp::ACP_AUTH_REQUIRED,
            "unrelated provider text: placement-canary",
            "swallowtail.goose.acp.auth_required",
        ),
        (
            &GOOSE,
            -32603,
            "Failed to resolve provider: placement-canary",
            "swallowtail.goose.acp.host_provider_unconfigured",
        ),
        (
            &GOOSE,
            -32603,
            "Failed to resolve model: placement-canary",
            "swallowtail.goose.acp.host_provider_unconfigured",
        ),
        (
            &KIRO,
            swallowtail_protocol_acp::ACP_AUTH_REQUIRED,
            "unrelated provider text: placement-canary",
            "swallowtail.kiro.acp.host_auth_required",
        ),
        (
            &KIRO,
            -32603,
            "not authenticated: placement-canary",
            "swallowtail.kiro.acp.request_rejected",
        ),
        (
            &GOOSE,
            -32603,
            "placement-canary",
            "swallowtail.goose.acp.request_rejected",
        ),
        (
            &KIRO,
            -32603,
            "placement-canary",
            "swallowtail.kiro.acp.request_rejected",
        ),
        (
            &CLAUDE_AGENT,
            swallowtail_protocol_acp::ACP_AUTH_REQUIRED,
            "unrelated provider text: placement-canary",
            "swallowtail.claude-agent.acp.auth_required",
        ),
        (
            &CLAUDE_AGENT,
            -32603,
            "placement-canary",
            "swallowtail.claude-agent.acp.request_rejected",
        ),
        (
            &OPENCODE,
            swallowtail_protocol_acp::ACP_AUTH_REQUIRED,
            "unrelated provider text: placement-canary",
            "swallowtail.opencode.acp.auth_required",
        ),
        (
            &OPENCODE,
            -32603,
            "placement-canary",
            "swallowtail.opencode.acp.request_rejected",
        ),
        (
            &OH_MY_PI,
            swallowtail_protocol_acp::ACP_AUTH_REQUIRED,
            "unrelated provider text: placement-canary",
            "swallowtail.oh-my-pi.acp.auth_required",
        ),
        (
            &OH_MY_PI,
            -32603,
            "placement-canary",
            "swallowtail.oh-my-pi.acp.request_rejected",
        ),
    ] {
        let error = classify(harness, rpc_code, message);
        assert_eq!(error.diagnostic().code(), code);
        assert_redacted(&error);
    }
}

#[test]
fn claude_agent_opencode_and_oh_my_pi_descriptors_bind_and_classify_versions() {
    let claude_claim = CLAUDE_AGENT
        .compatibility_claim()
        .expect("claude has claim");
    for qualified in [
        "0.53.0", "0.57.0", "0.59.0", "0.65.0", "0.66.0", "0.81.2", "0.100.0",
    ] {
        let binding = (CLAUDE_AGENT.version.parse_stdout)(format!("{qualified}\n").as_bytes())
            .expect("bare claude-agent-acp version parses");
        assert_eq!(binding.version().as_str(), qualified);
        assert!(
            matches!(
                claude_claim.assess(binding.version()),
                swallowtail_core::InterfaceCompatibilityAssessment::Qualified(_)
            ),
            "preserved unguarded release {qualified} must remain qualified"
        );
    }
    // Excluded 0.58.0, older <0.53.0, guarded 0.101.0..=0.113.0 (Research 493 rulings),
    // and newer 0.114.0+ must bind as well-formed semver and fail closed as Incompatible.
    for incompatible in [
        "0.52.0", "0.58.0", "0.101.0", "0.106.0", "0.111.0", "0.113.0", "0.114.0",
    ] {
        let binding = (CLAUDE_AGENT.version.parse_stdout)(format!("{incompatible}\n").as_bytes())
            .expect("well-formed semver parses so claim can classify it");
        assert!(
            !claude_claim.assess(binding.version()).is_permitted(),
            "release {incompatible} must fail closed"
        );
    }
    for malformed in [
        b"claude-agent-acp 0.100.0\n".as_slice(),
        b"0.100.0 extra\n".as_slice(),
        b"0.100.0-beta.1\n".as_slice(),
    ] {
        assert!((CLAUDE_AGENT.version.parse_stdout)(malformed).is_none());
    }

    assert!(OPENCODE.latest_qualified_release().is_none());
    assert!(OPENCODE.compatibility_claim().is_none());
    assert!(
        OPENCODE
            .driver_descriptor()
            .interface_compatibility(
                &swallowtail_core::InterfaceVersionAxis::new(OPENCODE.release_axis())
                    .expect("axis")
            )
            .is_none()
    );
    for parsed_245 in [
        b"2.4.5\n".as_slice(),
        b"opencode 2.4.5\n".as_slice(),
        b"opencode v2.4.5\n".as_slice(),
    ] {
        let binding = (OPENCODE.version.parse_stdout)(parsed_245).expect("opencode 2.4.5 parses");
        assert_eq!(binding.version().as_str(), "2.4.5");
    }
    for parsed_other in [
        b"1.19.4\n".as_slice(),
        b"2.4.4\n".as_slice(),
        b"2.4.6\n".as_slice(),
    ] {
        assert!((OPENCODE.version.parse_stdout)(parsed_other).is_some());
    }
    for malformed in [b"v2.4.5\n".as_slice(), b"opencode  2.4.5\n".as_slice()] {
        assert!((OPENCODE.version.parse_stdout)(malformed).is_none());
    }

    let omp_claim = OH_MY_PI.compatibility_claim().expect("omp has claim");
    for accepted in [b"omp/18.3.4\n".as_slice(), b"18.3.4\n".as_slice()] {
        let binding = (OH_MY_PI.version.parse_stdout)(accepted).expect("omp 18.3.4 parses");
        assert_eq!(binding.version().as_str(), "18.3.4");
        assert!(matches!(
            omp_claim.assess(binding.version()),
            swallowtail_core::InterfaceCompatibilityAssessment::Qualified(_)
        ));
    }
    for incompatible in [b"omp/18.3.3\n".as_slice(), b"omp/18.3.5\n".as_slice()] {
        let binding = (OH_MY_PI.version.parse_stdout)(incompatible).expect("semver parses");
        assert!(!omp_claim.assess(binding.version()).is_permitted());
    }
    for malformed in [b"omp 18.3.4\n".as_slice(), b"18.3.4-rc.1\n".as_slice()] {
        assert!((OH_MY_PI.version.parse_stdout)(malformed).is_none());
    }
}

#[test]
fn qualified_release_reporting_agrees_with_compatibility_admission() {
    for harness in [&GOOSE, &KIRO, &CLAUDE_AGENT, &OPENCODE, &OH_MY_PI] {
        let latest = harness.latest_qualified_release();
        let claim = harness.compatibility_claim();
        assert_eq!(latest.is_some(), claim.is_some(), "{}", harness.route_id());
        if let (Some(release), Some(claim)) = (latest, claim) {
            let version = InterfaceVersion::new(release).expect("valid version");
            assert!(
                matches!(
                    claim.assess(&version),
                    swallowtail_core::InterfaceCompatibilityAssessment::Qualified(_)
                ),
                "{} latest_qualified_release {release} must be admitted by its claim",
                harness.route_id()
            );
        }
    }
}

#[test]
fn claude_agent_opencode_and_oh_my_pi_access_and_mcp_boundaries() {
    let claude_profile =
        CLAUDE_AGENT.access_profile(AccessProfileId::new("fixture.claude-agent").expect("id"));
    assert_eq!(
        claude_profile.support_authority(),
        SupportAuthority::IntegrationMaintainerSupported
    );
    assert_eq!(
        claude_profile.entitlement_metering(),
        &EntitlementMetering::SubscriptionAllowance
    );
    assert_eq!(
        claude_profile.endpoint_audience().as_str(),
        "api.anthropic.com"
    );
    assert!(claude_profile.credential_reference().is_none());

    for (harness, server_name) in [
        (&CLAUDE_AGENT, "swallowtail-claude-agent-acp"),
        (&OPENCODE, "swallowtail-opencode-acp"),
        (&OH_MY_PI, "swallowtail-oh-my-pi-acp"),
    ] {
        assert_eq!(harness.http_mcp_server_name(), Some(server_name));
        let encoded = harness
            .encode_http_mcp(&AcpMcpPlacement::new(
                server_name,
                "https://mcp.example.invalid/stream",
                vec![("Authorization".to_owned(), "Bearer secret".to_owned())],
            ))
            .expect("http mcp encodes");
        assert!(!encoded.is_honoured());
        assert!(!format!("{encoded:?}").contains("secret"));
        let sse_err = harness
            .encode_http_mcp(&AcpMcpPlacement::sse(
                server_name,
                "https://mcp.example.invalid/sse",
                vec![],
            ))
            .expect_err("sse rejected");
        assert!(
            sse_err
                .diagnostic()
                .code()
                .ends_with(".mcp_sse_unsupported")
        );
    }
}

mod dated;
mod m2a;
mod m2b;
