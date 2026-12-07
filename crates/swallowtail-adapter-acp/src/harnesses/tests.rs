use super::{GOOSE, KIRO};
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
    let claim = GOOSE.compatibility_claim();
    assert_eq!(claim.baseline().as_str(), "1.50.1");
    assert_eq!(
        claim.latest_qualified().as_str(),
        GOOSE.latest_qualified_release()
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
        GOOSE
            .version
            .parse_stdout(b"1.57.0\n")
            .expect("exact version parses")
            .version()
            .as_str(),
        "1.57.0"
    );
    assert_eq!(
        GOOSE
            .version
            .parse_stdout(b"goose 1.53.1\n")
            .expect("named version parses")
            .version()
            .as_str(),
        "1.53.1"
    );
    assert!(GOOSE.version.parse_stdout(b"1.53.1-beta\n").is_none());
    assert!(GOOSE.version.parse_stdout(b"v1.50.1\n").is_none());
    assert!(GOOSE.version.parse_stdout(b"goose  1.50.1\n").is_none());
}

#[test]
fn only_the_exact_qualified_release_is_bound() {
    assert!(
        KIRO.release_binding(KIRO.latest_qualified_release())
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
    let permitted =
        InterfaceVersion::new(KIRO.latest_qualified_release()).expect("qualified version");
    let newer = InterfaceVersion::new("2.21.5").expect("newer version");
    let older = InterfaceVersion::new("2.18.1").expect("prior baseline");
    let claim = KIRO.compatibility_claim();
    assert!(claim.assess(&permitted).is_permitted());
    assert!(!claim.assess(&newer).is_permitted());
    assert!(!claim.assess(&older).is_permitted());
}

#[test]
fn kiro_version_stdout_parser_accepts_bare_or_named_exact_release() {
    assert_eq!(
        KIRO.version
            .parse_stdout(b"2.21.4\n")
            .expect("exact version parses")
            .version()
            .as_str(),
        "2.21.4"
    );
    assert_eq!(
        KIRO.version
            .parse_stdout(b"kiro-cli 2.21.4\n")
            .expect("named version parses")
            .version()
            .as_str(),
        "2.21.4"
    );
    assert!(KIRO.version.parse_stdout(b"2.21.5\n").is_none());
    assert!(KIRO.version.parse_stdout(b"v2.21.4\n").is_none());
    assert!(KIRO.version.parse_stdout(b"kiro-cli  2.21.4\n").is_none());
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
    fn classify(harness: &AcpHarness, text: &str) -> swallowtail_runtime::RuntimeFailure {
        let error = swallowtail_protocol_acp::RpcError::new(-32603, text);
        (harness.diagnostics.classify_rpc_error)(&error)
    }
    for (harness, message, code) in [
        (
            &GOOSE,
            "auth_required",
            "swallowtail.goose.acp.auth_required",
        ),
        (
            &GOOSE,
            "Failed to resolve provider: placement-canary",
            "swallowtail.goose.acp.host_provider_unconfigured",
        ),
        (
            &GOOSE,
            "Failed to resolve model: placement-canary",
            "swallowtail.goose.acp.host_provider_unconfigured",
        ),
        (
            &KIRO,
            "not authenticated: placement-canary",
            "swallowtail.kiro.acp.host_auth_required",
        ),
        (
            &KIRO,
            "sign in: placement-canary",
            "swallowtail.kiro.acp.host_auth_required",
        ),
        (
            &KIRO,
            "API key: placement-canary",
            "swallowtail.kiro.acp.host_auth_required",
        ),
        (
            &GOOSE,
            "placement-canary",
            "swallowtail.goose.acp.request_rejected",
        ),
        (
            &KIRO,
            "placement-canary",
            "swallowtail.kiro.acp.request_rejected",
        ),
    ] {
        let error = classify(harness, message);
        assert_eq!(error.diagnostic().code(), code);
        assert_redacted(&error);
    }
}
