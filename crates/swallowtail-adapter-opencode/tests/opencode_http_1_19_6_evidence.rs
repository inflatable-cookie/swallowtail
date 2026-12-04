use sha2::{Digest, Sha256};
use swallowtail_adapter_opencode::{opencode_http_claim, opencode_server_binding};
use swallowtail_core::{
    InterfaceCompatibilityAssessment, InterfaceNewerVersionPosture, InterfaceSupportStatus,
};

#[test]
fn frozen_hop_ledgers_retain_the_reviewed_artifact_and_path_sets() {
    let ledgers = [
        (
            "identity",
            include_bytes!("fixtures/opencode-http-1.19.6/identity.json").as_slice(),
            "fdd0bb24788e450cfd59ad4da8dcc80535d6d99cbe9de7442caaae18e7b730c1",
        ),
        (
            "native inventory",
            include_bytes!("fixtures/opencode-http-1.19.6/native-inventory.json").as_slice(),
            "61c1532ca4a8eab94a8e115921de8c1bf67aff741f13854300d1e4c0ec5422a1",
        ),
        (
            "source inventory",
            include_bytes!("fixtures/opencode-http-1.19.6/source-inventory.json").as_slice(),
            "2b249846dca35d14babf0e478daaa4fe7a2ba9dc903126b2a392861f25296750",
        ),
        (
            "1.19.6 source delta",
            include_bytes!("fixtures/opencode-http-1.19.6/source-delta-1.19.6.tsv").as_slice(),
            "e96ec3888034f4fe15705d4b19e2087cacf4d25b7eaebe1bf5b6df013174a2de",
        ),
        (
            "shipped observations",
            include_bytes!("fixtures/opencode-http-1.19-proof/shipped-observations.json")
                .as_slice(),
            "d86c0d23b44d1f87c295bc64379b01f22231f364ccf1e0a974f38009caaf13f4",
        ),
        (
            "shipped schema observations",
            include_bytes!("fixtures/opencode-http-1.19-proof/schema-observations.json").as_slice(),
            "fecc6a9c4c35392c50e215ecf7c4ac7c55f364309b2d4682c19a8a045de8cc10",
        ),
    ];
    for (name, contents, expected_sha256) in ledgers {
        assert_eq!(
            hex::encode(Sha256::digest(contents)),
            expected_sha256,
            "{name}"
        );
    }
}

#[test]
fn shipped_schema_does_not_validate_recover_or_replay_the_original_user_message() {
    use serde_json::{Value, json};

    let evidence: Value = serde_json::from_str(include_str!(
        "fixtures/opencode-http-1.19-proof/schema-observations.json"
    ))
    .expect("schema observations are valid JSON");
    let cases = &evidence["cases"];
    assert_eq!(
        evidence["schema"]["properties"]["answer"]["type"],
        "integer"
    );
    assert_eq!(evidence["prompt_async_submissions_per_case"], 1);
    assert_eq!(evidence["prompt_async_status"], 204);
    assert_eq!(evidence["session_delete_confirmed_per_case"], true);
    for (name, case) in cases.as_object().expect("case records") {
        assert_eq!(case["user_retry_counts"][0], 0, "{name}");
        assert_eq!(case["replay_format_encode_error"], true, "{name}");
        assert_eq!(
            case["replay_statuses"],
            json!({"limit_100": 400, "original_user": 400, "last_assistant": 200, "limit_1": 200}),
            "{name}"
        );
    }

    assert_eq!(
        cases["direct-denied"]["provider_tools_and_choices"],
        json!([[false, "required"]])
    );
    assert_eq!(
        cases["unstructured"]["last_assistant"]["error"],
        "StructuredOutputError"
    );
    assert_eq!(
        cases["direct"]["last_assistant"]["structured"],
        json!({"answer": 7})
    );
    assert_eq!(cases["direct-callbacks"], cases["direct"]);
    assert_eq!(
        cases["invalid"]["last_assistant"],
        json!({"summary": false, "finish": "tool-calls", "error": null, "structured": {"answer": "invalid"}})
    );
    assert_eq!(
        cases["recover"]["provider_tools_and_choices"],
        json!([[true, "required"], [false, null], [false, "auto"]])
    );
    assert_eq!(
        cases["recover"]["user_retry_counts"],
        json!([0, null, null])
    );
    assert_eq!(
        cases["recover"]["last_assistant"],
        json!({"summary": false, "finish": "stop", "error": null, "structured": null})
    );
    assert_eq!(
        cases["recover"]["ordered_events"],
        json!([
            ["session.error", "ContextOverflowError"],
            ["usage", 12, 2],
            ["session.compacted"],
            ["usage", 13, 3],
            ["session.idle"]
        ])
    );
    for (name, summary) in [("fatal", false), ("fatal-after-summary", true)] {
        assert_eq!(
            cases[name]["last_assistant"],
            json!({"summary": summary, "finish": "error", "error": "ContextOverflowError", "structured": null}),
            "{name}"
        );
    }
    assert_eq!(
        cases["fatal-after-summary"]["ordered_events"],
        json!([
            ["session.error", "ContextOverflowError"],
            ["usage", 12, 2],
            ["session.compacted"],
            ["session.error", "ContextOverflowError"],
            ["session.error", "ContextOverflowError"],
            ["session.idle"]
        ])
    );
}

#[test]
fn http_gitlab_hop_qualifies_under_a_new_revision_and_overflow_remains_unverified() {
    let claim = opencode_http_claim();
    assert_eq!(claim.axis().as_str(), "opencode.server");
    assert_eq!(claim.latest_qualified().as_str(), "1.19.5");
    assert_eq!(
        claim.newer_version_posture(),
        InterfaceNewerVersionPosture::AllowUnverified
    );

    for version in ["1.18.11", "1.18.35", "1.19.0", "1.19.4"] {
        let binding = opencode_server_binding(version).expect("valid server version");
        let InterfaceCompatibilityAssessment::Qualified(segment) = claim.assess(binding.version())
        else {
            panic!("{version} must retain its qualified behavior");
        };
        assert_eq!(
            segment.behavior_revision().as_str(),
            "opencode.http-sse.surface-19"
        );
        assert_eq!(segment.support_status(), InterfaceSupportStatus::Maintained);
    }

    let gap = opencode_server_binding("1.18.36").expect("valid gap version");
    assert!(matches!(
        claim.assess(gap.version()),
        InterfaceCompatibilityAssessment::Incompatible
    ));

    let gitlab = opencode_server_binding("1.19.5").expect("valid server version");
    let InterfaceCompatibilityAssessment::Qualified(segment) = claim.assess(gitlab.version())
    else {
        panic!("1.19.5 must be qualified");
    };
    assert_eq!(
        segment.behavior_revision().as_str(),
        "opencode.http-sse.surface-20"
    );
    let exact = claim.milestones().last().expect("latest segment exists");
    assert_eq!(exact.minimum(), gitlab.version());
    assert_eq!(exact.maximum(), gitlab.version());

    for version in ["1.19.6", "1.19.7"] {
        let binding = opencode_server_binding(version).expect("valid server version");
        assert!(
            matches!(
                claim.assess(binding.version()),
                InterfaceCompatibilityAssessment::UnverifiedNewer(_)
            ),
            "{version} must remain unverified"
        );
    }
}
