use crate::{AcpHarness, AcpMcpPlacement, CLINE, COPILOT_CLI, DEEPAGENTS, GEMINI_CLI};
use swallowtail_core::{
    AccessProfileId, CredentialMechanism, CredentialRef, EntitlementMetering,
    InterfaceCompatibilityAssessment, InterfaceNewerVersionPosture, InterfaceSupportStatus,
    InterfaceVersion, SupportAuthority,
};

const CANARY_URL: &str = "https://mcp.example.invalid/m2a-redaction-canary";
const CANARY_HEADER: &str = "Bearer m2a-redaction-canary";

fn assert_redacted(value: &impl std::fmt::Debug) {
    let rendered = format!("{value:?}");
    assert!(!rendered.contains("m2a-redaction-canary"));
}

#[test]
fn cline_descriptor_preserves_window_gap_stdout_and_access() {
    let claim = CLINE
        .compatibility_claim()
        .expect("cline compatibility claim");
    assert_eq!(claim.id().as_str(), "cline.acp.package-window-1");
    assert_eq!(claim.axis().as_str(), "cline.package");
    assert_eq!(claim.baseline().as_str(), "3.0.55");
    assert_eq!(claim.latest_qualified().as_str(), "3.0.74");
    assert_eq!(CLINE.latest_qualified_release(), Some("3.0.74"));
    assert_eq!(
        claim.newer_version_posture(),
        InterfaceNewerVersionPosture::AllowUnverified
    );
    assert_eq!(
        claim
            .exclusions()
            .map(InterfaceVersion::as_str)
            .collect::<Vec<_>>(),
        ["3.0.59"]
    );
    for qualified in ["3.0.55", "3.0.56", "3.0.58", "3.0.60", "3.0.70", "3.0.74"] {
        let version = InterfaceVersion::new(qualified).expect("version");
        assert!(claim.assess(&version).is_permitted(), "{qualified}");
        assert!(claim.classify(&version).is_some(), "{qualified}");
    }
    assert!(
        !claim
            .assess(&InterfaceVersion::new("3.0.59").expect("version"))
            .is_permitted()
    );
    assert!(
        !claim
            .assess(&InterfaceVersion::new("3.0.54").expect("version"))
            .is_permitted()
    );
    assert!(matches!(
        claim.assess(&InterfaceVersion::new("3.0.75").expect("version")),
        InterfaceCompatibilityAssessment::UnverifiedNewer(_)
    ));

    assert_eq!(
        (CLINE.version.parse_stdout)(b"3.0.74\n")
            .expect("bare version parses")
            .version()
            .as_str(),
        "3.0.74"
    );
    assert!((CLINE.version.parse_stdout)(b"cline 3.0.55\n").is_none());
    assert!((CLINE.version.parse_stdout)(b"3.0.55-beta\n").is_none());
    assert_eq!(CLINE.arguments, ["--acp"]);

    let profile = CLINE.access_profile(AccessProfileId::new("cline.local").expect("id"));
    assert_eq!(
        profile.credential_mechanism(),
        &CredentialMechanism::LocalUnauthenticated
    );
    assert_eq!(
        profile.entitlement_metering(),
        &EntitlementMetering::SubscriptionAllowance
    );
    assert_eq!(profile.endpoint_audience().as_str(), "cline.local-account");
    assert_eq!(
        profile.support_authority(),
        SupportAuthority::ProviderSupported
    );
    assert!(profile.credential_reference().is_none());
    assert!(CLINE.http_mcp_server_name().is_none());
    let err = CLINE
        .encode_http_mcp(&AcpMcpPlacement::new("any", CANARY_URL, vec![]))
        .expect_err("cline does not offer HTTP MCP");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.cline.acp.mcp_placement_unsupported"
    );
    assert_redacted(&err);
}

#[test]
fn deepagents_descriptor_preserves_window_stdout_and_access() {
    let claim = DEEPAGENTS
        .compatibility_claim()
        .expect("deepagents compatibility claim");
    assert_eq!(claim.id().as_str(), "deepagents.acp.package-window-1");
    assert_eq!(claim.axis().as_str(), "deepagents-acp.package");
    assert_eq!(claim.baseline().as_str(), "0.1.30");
    assert_eq!(claim.latest_qualified().as_str(), "0.1.34");
    assert_eq!(DEEPAGENTS.latest_qualified_release(), Some("0.1.34"));
    assert_eq!(
        claim.newer_version_posture(),
        InterfaceNewerVersionPosture::QualifiedOnly
    );
    for qualified in ["0.1.30", "0.1.31", "0.1.32", "0.1.33", "0.1.34"] {
        let version = InterfaceVersion::new(qualified).expect("version");
        assert!(claim.assess(&version).is_permitted(), "{qualified}");
    }
    for incompatible in ["0.1.29", "0.1.35"] {
        let version = InterfaceVersion::new(incompatible).expect("version");
        assert!(!claim.assess(&version).is_permitted(), "{incompatible}");
    }
    assert_eq!(
        (DEEPAGENTS.version.parse_stdout)(b"0.1.34\n")
            .expect("bare version parses")
            .version()
            .as_str(),
        "0.1.34"
    );
    assert_eq!(
        (DEEPAGENTS.version.parse_stdout)(b"deepagents-acp 0.1.31\n")
            .expect("named version parses")
            .version()
            .as_str(),
        "0.1.31"
    );
    assert!((DEEPAGENTS.version.parse_stdout)(b"0.1.30-beta\n").is_none());
    assert!((DEEPAGENTS.version.parse_stdout)(b"v0.1.30\n").is_none());
    assert!(DEEPAGENTS.arguments.is_empty());

    let profile = DEEPAGENTS.access_profile(AccessProfileId::new("deepagents.api").expect("id"));
    assert_eq!(
        profile.credential_mechanism(),
        &CredentialMechanism::LocalUnauthenticated
    );
    assert_eq!(
        profile.endpoint_audience().as_str(),
        "deepagents.provider-api-key"
    );
    assert_eq!(
        profile.support_authority(),
        SupportAuthority::ProviderSupported
    );
    assert!(DEEPAGENTS.http_mcp_server_name().is_none());
}

#[test]
fn copilot_cli_descriptor_preserves_exact_release_preview_authority_and_mcp() {
    let claim = COPILOT_CLI
        .compatibility_claim()
        .expect("copilot-cli compatibility claim");
    assert_eq!(claim.id().as_str(), "copilot-cli.acp.package-window-1");
    assert_eq!(claim.axis().as_str(), "copilot-cli.package");
    assert_eq!(claim.latest_qualified().as_str(), "1.0.80");
    assert_eq!(
        claim.newer_version_posture(),
        InterfaceNewerVersionPosture::QualifiedOnly
    );
    assert!(
        claim
            .assess(&InterfaceVersion::new("1.0.80").expect("version"))
            .is_permitted()
    );
    assert!(
        !claim
            .assess(&InterfaceVersion::new("1.0.81").expect("version"))
            .is_permitted()
    );
    assert!(COPILOT_CLI.release_binding("1.0.80").is_some());
    assert!(COPILOT_CLI.release_binding("1.0.81").is_none());
    assert_eq!(
        (COPILOT_CLI.version.parse_stdout)(b"copilot 1.0.80\n")
            .expect("named version parses")
            .version()
            .as_str(),
        "1.0.80"
    );
    assert_eq!(COPILOT_CLI.arguments, ["--acp", "--stdio"]);

    let profile = COPILOT_CLI.access_profile(AccessProfileId::new("copilot.host").expect("id"));
    assert_eq!(
        profile.endpoint_audience().as_str(),
        "copilot-cli.host-account"
    );
    assert_eq!(
        profile.support_authority(),
        SupportAuthority::ExperimentalObserved
    );

    assert_eq!(
        COPILOT_CLI.http_mcp_server_name(),
        Some("swallowtail-copilot-cli-acp")
    );
    let encoded = COPILOT_CLI
        .encode_http_mcp(&AcpMcpPlacement::new(
            "swallowtail-copilot-cli-acp",
            CANARY_URL,
            vec![("Authorization".to_owned(), CANARY_HEADER.to_owned())],
        ))
        .expect("http admitted");
    assert!(!encoded.is_honoured());
    assert_redacted(&encoded);

    let sse_err = COPILOT_CLI
        .encode_http_mcp(&AcpMcpPlacement::sse(
            "swallowtail-copilot-cli-acp",
            CANARY_URL,
            vec![],
        ))
        .expect_err("sse refused");
    assert_eq!(
        sse_err.diagnostic().code(),
        "swallowtail.copilot-cli.acp.mcp_sse_unsupported"
    );
    assert_redacted(&sse_err);
}

#[test]
fn gemini_cli_descriptor_preserves_segments_gaps_api_key_and_mcp() {
    let claim = GEMINI_CLI
        .compatibility_claim()
        .expect("gemini-cli compatibility claim");
    assert_eq!(claim.id().as_str(), "gemini-cli.acp.window-1");
    assert_eq!(claim.axis().as_str(), "gemini-cli.acp-agent");
    assert_eq!(claim.baseline().as_str(), "0.51.0");
    assert_eq!(claim.latest_qualified().as_str(), "0.63.0");
    assert_eq!(
        claim.newer_version_posture(),
        InterfaceNewerVersionPosture::AllowUnverified
    );
    for (release, behavior) in [
        ("0.51.0", "gemini-cli.acp.v0.51.0"),
        ("0.61.0", "gemini-cli.acp.v0.51.0"),
        ("0.62.0", "gemini-cli.acp.v0.62.0-tool-updates"),
        ("0.63.0", "gemini-cli.acp.v0.63.0-restricted-files"),
    ] {
        let assessment = claim.assess(&InterfaceVersion::new(release).expect("version"));
        let InterfaceCompatibilityAssessment::Qualified(matched) = assessment else {
            panic!("{release} must be qualified");
        };
        assert_eq!(matched.behavior_revision().as_str(), behavior);
        assert_eq!(matched.support_status(), InterfaceSupportStatus::Maintained);
    }
    for rejected in ["0.50.0", "0.51.0-rc.1", "0.56.1", "0.59.1"] {
        assert!(
            !claim
                .assess(&InterfaceVersion::new(rejected).expect("version"))
                .is_permitted(),
            "{rejected} must not be permitted"
        );
    }
    assert!(matches!(
        claim.assess(&InterfaceVersion::new("0.63.1").expect("version")),
        InterfaceCompatibilityAssessment::UnverifiedNewer(_)
    ));
    assert_eq!(
        (GEMINI_CLI.version.parse_stdout)(b"0.63.0\n")
            .expect("bare version parses")
            .version()
            .as_str(),
        "0.63.0"
    );
    assert!((GEMINI_CLI.version.parse_stdout)(b"gemini 0.63.0\n").is_none());
    assert_eq!(GEMINI_CLI.arguments, ["--acp"]);

    let profile = GEMINI_CLI.access_profile(AccessProfileId::new("gemini.api-key").expect("id"));
    assert_eq!(profile.credential_mechanism(), &CredentialMechanism::ApiKey);
    assert_eq!(
        profile.entitlement_metering(),
        &EntitlementMetering::PayAsYouGo
    );
    assert_eq!(profile.endpoint_audience().as_str(), "gemini-developer-api");
    assert!(!GEMINI_CLI.access.admits_profile(&profile));
    let with_cred =
        profile.with_credential_reference(CredentialRef::new("gemini.fixture.key").expect("cred"));
    assert!(GEMINI_CLI.access.admits_profile(&with_cred));

    assert_eq!(
        GEMINI_CLI.http_mcp_server_name(),
        Some("swallowtail-gemini-acp")
    );
    let encoded = GEMINI_CLI
        .encode_http_mcp(&AcpMcpPlacement::new(
            "swallowtail-gemini-acp",
            CANARY_URL,
            vec![("Authorization".to_owned(), CANARY_HEADER.to_owned())],
        ))
        .expect("http admitted");
    assert!(!encoded.is_honoured());
    assert_redacted(&encoded);
}

#[test]
fn m2a_auth_classifiers_redact_and_preserve_route_codes() {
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
            &CLINE,
            swallowtail_protocol_acp::ACP_AUTH_REQUIRED,
            "unrelated provider text: m2a-redaction-canary",
            "swallowtail.cline.acp.auth_required",
        ),
        (
            &CLINE,
            -32603,
            "m2a-redaction-canary",
            "swallowtail.cline.acp.request_rejected",
        ),
        (
            &DEEPAGENTS,
            swallowtail_protocol_acp::ACP_AUTH_REQUIRED,
            "unrelated provider text: m2a-redaction-canary",
            "swallowtail.deepagents.acp.host_auth_required",
        ),
        (
            &DEEPAGENTS,
            -32603,
            "m2a-redaction-canary",
            "swallowtail.deepagents.acp.request_rejected",
        ),
        (
            &COPILOT_CLI,
            swallowtail_protocol_acp::ACP_AUTH_REQUIRED,
            "unrelated provider text: m2a-redaction-canary",
            "swallowtail.copilot-cli.acp.host_auth_required",
        ),
        (
            &COPILOT_CLI,
            -32603,
            "m2a-redaction-canary",
            "swallowtail.copilot-cli.acp.request_rejected",
        ),
        (
            &GEMINI_CLI,
            swallowtail_protocol_acp::ACP_AUTH_REQUIRED,
            "unrelated provider text: m2a-redaction-canary",
            "swallowtail.gemini.acp.auth_required",
        ),
        (
            &GEMINI_CLI,
            -32603,
            "m2a-redaction-canary",
            "swallowtail.gemini.acp.request_rejected",
        ),
    ] {
        let error = classify(harness, rpc_code, message);
        assert_eq!(error.diagnostic().code(), code);
        assert_redacted(&error);
    }
}
