use crate::{CURSOR, GROK, KIMI};
use serde_json::json;
use swallowtail_core::{
    AccessProfileId, CredentialMechanism, DriverRole, EntitlementMetering, HostServiceKind,
    InterfaceCompatibilityAssessment, InterfaceSupportStatus, InterfaceVersion, SupportAuthority,
};

#[test]
fn cursor_descriptor_binds_exact_calendar_builds_and_subscription_profile() {
    assert_eq!(CURSOR.route_id(), "cursor-agent.acp");
    assert_eq!(CURSOR.executable_name(), "cursor-agent");
    assert_eq!(CURSOR.release_axis(), "cursor-agent.release-date");
    assert_eq!(CURSOR.latest_qualified_release(), Some("2026-10-01"));
    assert_eq!(CURSOR.http_mcp_server_name(), None);
    assert_eq!(CURSOR.install_guidance(), None);

    let descriptor = CURSOR.driver_descriptor();
    assert_eq!(
        descriptor.identity().id().as_str(),
        "swallowtail.cursor-agent.acp"
    );
    assert_eq!(descriptor.integration_family().as_str(), "cursor");
    assert!(
        !descriptor
            .required_host_services(DriverRole::InteractiveSession)
            .any(|service| service == HostServiceKind::Credential)
    );

    let profile = CURSOR.access_profile(AccessProfileId::new("cursor.local").expect("id"));
    assert_eq!(
        profile.credential_mechanism(),
        &CredentialMechanism::LocalUnauthenticated
    );
    assert_eq!(
        profile.entitlement_metering(),
        &EntitlementMetering::SubscriptionAllowance
    );
    assert_eq!(
        profile.endpoint_audience().as_str(),
        "cursor-agent.subscription"
    );
    assert_eq!(
        profile.support_authority(),
        SupportAuthority::ProviderSupported
    );
    assert!(profile.credential_reference().is_none());

    let claim = CURSOR
        .compatibility_claim()
        .expect("cursor compatibility claim");
    assert_eq!(claim.id().as_str(), "cursor-agent.acp.release-window-3");
    for (raw, date) in [
        ("2026.07.01-41b2de7", "2026-07-01"),
        ("2026.07.23-e383d2b", "2026-07-23"),
        ("2026.08.04-aaa8809", "2026-08-04"),
        ("2026.08.11-e8db854", "2026-08-11"),
        ("2026.08.31-4057e58", "2026-08-31"),
        ("2026.09.02-c22c1a3", "2026-09-02"),
        ("2026.09.10-fd3934a", "2026-09-10"),
        ("2026.09.15-d2fe57e", "2026-09-15"),
        ("2026.09.18-9a7762b", "2026-09-18"),
        ("2026.09.26-dd393fe", "2026-09-26"),
        ("2026.09.28-64d2043", "2026-09-28"),
        ("2026.10.01-14929f9", "2026-10-01"),
    ] {
        let binding = (CURSOR.version.parse_stdout)(format!("{raw}\n").as_bytes())
            .unwrap_or_else(|| panic!("{raw} must parse"));
        assert_eq!(binding.version().as_str(), date);
        assert!(matches!(
            claim.assess(binding.version()),
            InterfaceCompatibilityAssessment::Qualified(matched)
                if matched.support_status() == InterfaceSupportStatus::Maintained
        ));
    }

    // Wrong build revision on a qualified date must fail binding.
    assert!(CURSOR.release_binding("2026.10.01-deadbee").is_none());
    assert!(CURSOR.release_binding("2026.07.01-0000000").is_none());
    // Newer calendar date is unverified-newer under AllowUnverified.
    let newer = CURSOR
        .release_binding("2026.10.22-27dcf5f")
        .expect("newer parses");
    assert!(matches!(
        claim.assess(newer.version()),
        InterfaceCompatibilityAssessment::UnverifiedNewer(_)
    ));
    // Malformed stdout rejected.
    for bad in [
        b"agent 2026.10.01-14929f9\n".as_slice(),
        b"2026.10.01-14929f9 extra\n".as_slice(),
        b"2026.02.29-14929f9\n".as_slice(),
    ] {
        assert!((CURSOR.version.parse_stdout)(bad).is_none());
    }
    // Cursor omits agentInfo on initialize.
    let bound = CURSOR.release_binding("2026.10.01-14929f9").expect("bound");
    assert!(CURSOR.validate_initialize(&json!({}), &bound).is_ok());
}

#[test]
fn grok_descriptor_binds_exact_runtime_builds_claims_and_cached_token_auth() {
    assert_eq!(GROK.route_id(), "grok-build.acp");
    assert_eq!(GROK.executable_name(), "grok");
    assert_eq!(GROK.release_axis(), "grok-build.executable");
    assert_eq!(GROK.latest_qualified_release(), Some("1.0.46"));
    assert_eq!(GROK.http_mcp_server_name(), None);

    let guidance = GROK.install_guidance().expect("grok install guidance");
    assert_eq!(guidance.display_name(), "Grok Build");
    assert_eq!(guidance.frozen_on(), "2026-09-06");

    let descriptor = GROK.driver_descriptor();
    assert_eq!(
        descriptor.identity().id().as_str(),
        "swallowtail.grok-build.acp"
    );
    assert!(
        descriptor
            .required_host_services(DriverRole::InteractiveSession)
            .any(|service| service == HostServiceKind::Credential)
    );

    let profile = GROK.access_profile(AccessProfileId::new("ignored").expect("id"));
    assert_eq!(
        profile.id().as_str(),
        "grok-build.subscription.delegated-oauth"
    );
    assert_eq!(
        profile.credential_mechanism(),
        &CredentialMechanism::InteractiveOauth
    );
    assert_eq!(
        profile.entitlement_metering(),
        &EntitlementMetering::SubscriptionAllowance
    );
    assert_eq!(
        profile.endpoint_audience().as_str(),
        "grok-build.subscription"
    );
    assert_eq!(
        profile.support_authority(),
        SupportAuthority::ProviderSupported
    );

    let claim = GROK
        .compatibility_claim()
        .expect("grok compatibility claim");
    assert_eq!(claim.id().as_str(), "grok-build.acp.executable-window-2");
    for (output, expected_version, expected_status) in [
        (
            "grok 0.2.114 (0c785038798) [stable]\n",
            "0.2.114",
            InterfaceSupportStatus::Deprecated,
        ),
        (
            "grok 0.2.116 (99b387d2cc0e) [stable]\n",
            "0.2.116",
            InterfaceSupportStatus::Deprecated,
        ),
        (
            "grok 0.2.117 (f1c06093089f) [stable]\n",
            "0.2.117",
            InterfaceSupportStatus::Deprecated,
        ),
        (
            "grok 1.0.4 (d846eb93d94d) [stable]\n",
            "1.0.4",
            InterfaceSupportStatus::Maintained,
        ),
        (
            "grok 1.0.46 (2765805b9442) [stable]\n",
            "1.0.46",
            InterfaceSupportStatus::Maintained,
        ),
    ] {
        let binding = (GROK.version.parse_stdout)(output.as_bytes()).expect("grok version parses");
        assert_eq!(binding.version().as_str(), expected_version);
        assert!(matches!(
            claim.assess(binding.version()),
            InterfaceCompatibilityAssessment::Qualified(matched)
                if matched.support_status() == expected_status
        ));
    }

    // Wrong build ID or non-stable channel or prerelease rejected.
    for bad in [
        b"grok 1.0.46 (04b7ffed98c6) [stable]\n".as_slice(),
        b"grok 0.2.114 (0c785038798) [alpha]\n".as_slice(),
        b"grok 1.0.46-alpha.1 (2765805b9442) [stable]\n".as_slice(),
        b"1.0.46\n".as_slice(),
    ] {
        assert!((GROK.version.parse_stdout)(bad).is_none());
    }
    // Gap between 0.2.117 and 1.0.4 is incompatible; newer above 1.0.46 is unverified-newer.
    assert!(matches!(
        claim.assess(&InterfaceVersion::new("0.2.118").expect("ver")),
        InterfaceCompatibilityAssessment::Incompatible
    ));
    assert!(matches!(
        claim.assess(&InterfaceVersion::new("1.0.70").expect("ver")),
        InterfaceCompatibilityAssessment::UnverifiedNewer(_)
    ));

    // Initialize requires _meta.agentVersion and cached_token authMethod.
    let bound = GROK.release_binding("1.0.46").expect("bound");
    assert!(
        GROK.validate_initialize(
            &json!({"_meta": {"agentVersion": "1.0.46"}, "authMethods": [{"id": "cached_token"}]}),
            &bound
        )
        .is_ok()
    );
    assert!(
        GROK.validate_initialize(
            &json!({"_meta": {"agentVersion": "1.0.45"}, "authMethods": [{"id": "cached_token"}]}),
            &bound
        )
        .is_err()
    );
    let missing_auth = GROK
        .validate_initialize(
            &json!({"_meta": {"agentVersion": "1.0.46"}, "authMethods": []}),
            &bound,
        )
        .expect_err("missing cached_token must fail");
    assert_eq!(
        missing_auth.diagnostic().code(),
        "swallowtail.grok-build.acp.auth_method_unavailable"
    );
}

#[test]
fn kimi_descriptor_preserves_authority_cap_exclusions_and_agent_identity() {
    assert_eq!(KIMI.route_id(), "kimi-code.acp");
    assert_eq!(KIMI.executable_name(), "kimi");
    assert_eq!(KIMI.release_axis(), "kimi-code.executable");
    assert_eq!(KIMI.latest_qualified_release(), Some("0.38.0"));
    assert_eq!(KIMI.http_mcp_server_name(), None);

    let descriptor = KIMI.driver_descriptor();
    assert_eq!(descriptor.identity().id().as_str(), "swallowtail.kimi.acp");
    assert!(
        descriptor
            .required_host_services(DriverRole::InteractiveSession)
            .any(|service| service == HostServiceKind::Credential)
    );

    let profile = KIMI.access_profile(AccessProfileId::new("kimi.membership").expect("id"));
    assert_eq!(profile.id().as_str(), "kimi.membership");
    assert_eq!(
        profile.credential_mechanism(),
        &CredentialMechanism::InteractiveOauth
    );
    assert_eq!(
        profile.entitlement_metering(),
        &EntitlementMetering::SubscriptionAllowance
    );
    assert_eq!(profile.endpoint_audience().as_str(), "kimi-code-membership");
    assert_eq!(
        profile.support_authority(),
        SupportAuthority::IntegrationMaintainerSupported
    );

    let claim = KIMI
        .compatibility_claim()
        .expect("kimi compatibility claim");
    assert_eq!(claim.id().as_str(), "kimi.acp.executable-window-5");
    assert!(matches!(
        claim.assess(&InterfaceVersion::new("0.28.1").expect("ver")),
        InterfaceCompatibilityAssessment::Qualified(matched)
            if matched.support_status() == InterfaceSupportStatus::Deprecated
    ));
    assert!(matches!(
        claim.assess(&InterfaceVersion::new("0.29.0").expect("ver")),
        InterfaceCompatibilityAssessment::Qualified(matched)
            if matched.support_status() == InterfaceSupportStatus::Maintained
    ));
    assert!(matches!(
        claim.assess(&InterfaceVersion::new("0.38.0").expect("ver")),
        InterfaceCompatibilityAssessment::Qualified(matched)
            if matched.support_status() == InterfaceSupportStatus::Maintained
    ));
    // 0.39.0, 0.39.1 (excluded) and every point above 0.38.0 through 2.1.1 fail closed.
    for rejected in [
        "0.28.0", "0.28.2", "0.39.0", "0.39.1", "0.43.0", "2.0.0", "2.1.1",
    ] {
        assert!(
            matches!(
                claim.assess(&InterfaceVersion::new(rejected).expect("ver")),
                InterfaceCompatibilityAssessment::Incompatible
            ),
            "{rejected} must be incompatible"
        );
    }

    assert_eq!(
        (KIMI.version.parse_stdout)(b"0.38.0\n")
            .expect("kimi version parses")
            .version()
            .as_str(),
        "0.38.0"
    );
    for bad in [
        b"kimi 0.38.0\n".as_slice(),
        b"0.38.0 extra\n".as_slice(),
        b" 0.38.0\n".as_slice(),
    ] {
        assert!((KIMI.version.parse_stdout)(bad).is_none());
    }

    let bound = KIMI.release_binding("0.38.0").expect("bound");
    assert!(
        KIMI.validate_initialize(
            &json!({"agentInfo": {"name": "Kimi Code CLI", "version": "0.38.0"}}),
            &bound
        )
        .is_ok()
    );
    assert!(
        KIMI.validate_initialize(
            &json!({"agentInfo": {"name": "kimi-code", "version": "0.38.0"}}),
            &bound
        )
        .is_err()
    );
}
