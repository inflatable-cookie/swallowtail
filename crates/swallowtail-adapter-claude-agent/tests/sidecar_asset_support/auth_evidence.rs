//! Pre-prompt auth evidence through the public prepared route and the shipped
//! Node sidecar, over an owned SDK stand-in.

use crate::sidecar_asset_support::real_driver::Fixture;
use futures_executor::block_on;
use futures_util::StreamExt;
use serde_json::{Value, json};
use swallowtail_adapter_claude_agent::sdk::{
    CLAUDE_AGENT_SDK_SIDECAR_SOURCE, ClaudeAgentSdkApiKeySource as KeySource,
    ClaudeAgentSdkPackageNativePair, ClaudeAgentSdkPermissionMode, ClaudeAgentSdkPreparedSession,
    ClaudeAgentSdkSessionHandle, ClaudeAgentSdkSessionPreparation, ClaudeAgentSdkSessionProfile,
    prepare_claude_agent_sdk_session,
};
use swallowtail_core::{
    AccessProfileId, ConfiguredInstanceId, CredentialRef, EntitlementMetering, InstanceRevision,
    InstanceTargetRef, ModelId, ModelRouteId, ModelRouteRevision,
};
use swallowtail_runtime::{
    CallbackPayload, CallbackResponse, CallbackResult, EnvironmentRef, InteractiveSessionHandle,
    RequestId, SessionOptions, SessionResumeBinding, WorkingResourceRef,
};

const PAIRS: [&str; 2] = ["0.3.337", "0.3.356"];
const SENTINEL: &str = "sk-fixture-sentinel";

fn scenario(value: &Value) -> &'static str {
    Box::leak(format!("auth-evidence:{value}").into_boxed_str())
}

fn observed(fixture: &Fixture) -> Value {
    let path = fixture.root().join("observations.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn prepare(input: ClaudeAgentSdkSessionPreparation) -> ClaudeAgentSdkPreparedSession {
    prepare_claude_agent_sdk_session(input, SessionOptions::default()).unwrap()
}

fn open(
    fixture: &Fixture,
    prepared: &ClaudeAgentSdkPreparedSession,
) -> ClaudeAgentSdkSessionHandle {
    block_on(prepared.open_route_session(fixture.services.clone())).expect("session opens")
}

fn assert_evidence(session: &ClaudeAgentSdkSessionHandle, expected: KeySource, case: &str) {
    let evidence = session.auth_evidence();
    assert_eq!(evidence.api_key_source(), expected, "{case}");
    assert_eq!(
        evidence.effective_metering(),
        EntitlementMetering::Unknown,
        "{case}"
    );
}

fn assert_no_prompt(fixture: &Fixture, case: &str) {
    let observed = observed(fixture);
    assert_eq!(observed["firstInputConsumed"], false, "{case}");
    assert_eq!(observed["queryInputCalls"], 0, "{case}");
}

/// Runs one denied-tool turn and returns the session's resume binding.
fn run_turn(
    fixture: &Fixture,
    session: &mut ClaudeAgentSdkSessionHandle,
) -> Option<SessionResumeBinding> {
    let mut turn = fixture.start(session, "seed-turn", "seed");
    let mut exchange = turn.take_callbacks().unwrap();
    let responder = exchange.responder();
    let mut requests = exchange.take_requests().unwrap();
    while let Some(Ok(request)) = block_on(requests.next()) {
        block_on(responder.respond(CallbackResponse::for_request(
            &request,
            CallbackResult::Success(CallbackPayload::new(br#"{"decision":"deny"}"#, 4096).unwrap()),
        )))
        .unwrap();
    }
    let _ = block_on(turn.take_terminal_outcome().unwrap());
    let _ = block_on(turn.close());
    session.resume_binding().cloned()
}

#[test]
fn a_consumer_reads_bounded_evidence_and_unknown_billing_before_any_prompt() {
    let cases = [
        ("missing", json!({}), KeySource::NotReported),
        (
            "plan label only",
            json!({"subscriptionType": "max"}),
            KeySource::NotReported,
        ),
        (
            "keyless plan look-alike",
            json!({"subscriptionType": "max", "tokenSource": "oauth", "apiKeySource": "none"}),
            KeySource::NoneReported,
        ),
        (
            "environment key",
            json!({"apiKeySource": "ANTHROPIC_API_KEY"}),
            KeySource::Named,
        ),
        (
            "helper key",
            json!({"apiKeySource": "apiKeyHelper"}),
            KeySource::Named,
        ),
        (
            "managed key",
            json!({"apiKeySource": "/login managed key"}),
            KeySource::Named,
        ),
        (
            "conflicting labels",
            json!({"subscriptionType": "max", "tokenSource": "oauth", "apiKeySource": "ANTHROPIC_API_KEY"}),
            KeySource::Named,
        ),
        ("legacy", json!({"apiKeySource": "oauth"}), KeySource::Named),
        (
            "unrecognized",
            json!({"apiKeySource": SENTINEL}),
            KeySource::Named,
        ),
        (
            "empty",
            json!({"apiKeySource": ""}),
            KeySource::Inconclusive,
        ),
        (
            "null",
            json!({"apiKeySource": null}),
            KeySource::Inconclusive,
        ),
        (
            "malformed",
            json!({"apiKeySource": {"value": SENTINEL}}),
            KeySource::Inconclusive,
        ),
    ];
    for sdk in PAIRS {
        for (name, account, expected) in &cases {
            let case = format!("{sdk} {name}");
            let mut account = account.clone();
            account["apiProvider"] = json!("firstParty");
            account["email"] = json!(format!("{SENTINEL}@example.test"));
            account["organization"] = json!(SENTINEL);
            let fixture = Fixture::new(scenario(&json!({"open": account})), sdk);
            let session = open(&fixture, &prepare(fixture.preparation(sdk)));

            assert_evidence(&session, *expected, &case);
            let evidence = session.auth_evidence();
            assert_eq!(evidence.instance_id().as_str(), "claude-agent-sdk.fixture");
            assert_eq!(
                evidence.access_profile_id().as_str(),
                "claude-agent-sdk.fixture.subscription"
            );
            let debug = format!("{evidence:?}");
            for private in [SENTINEL, "delegated-subscription", "max", "oauth"] {
                assert!(!debug.contains(private), "{case} leaked {private}: {debug}");
            }
            assert_no_prompt(&fixture, &case);
            fixture.close(Box::new(session));
            assert_no_prompt(&fixture, &case);
        }
    }
}

#[test]
fn explicitly_selected_profiles_expose_the_same_evidence() {
    let account = json!({"open": {"apiProvider": "firstParty", "apiKeySource": "none"}});
    let edits = ClaudeAgentSdkSessionProfile::read_write(ClaudeAgentSdkPermissionMode::AcceptEdits);
    for sdk in PAIRS {
        for (name, trusted) in [("edits", false), ("trusted project", true)] {
            // Trusted-project selection is qualified on 0.3.337 only.
            if trusted && sdk != "0.3.337" {
                continue;
            }
            let fixture = Fixture::new(scenario(&account), sdk);
            let mut input = fixture.preparation(sdk).with_session_profile(edits);
            if trusted {
                input = input.with_trusted_project();
            }
            let session = open(&fixture, &prepare(input));
            assert_evidence(&session, KeySource::NoneReported, name);
            assert_no_prompt(&fixture, name);
            fixture.close(Box::new(session));
        }
    }
}

#[test]
fn non_first_party_auth_still_refuses_without_a_prompt() {
    for sdk in PAIRS {
        for provider in [json!("bedrock"), json!("gateway"), json!(7), Value::Null] {
            let account = json!({"apiProvider": provider, "apiKeySource": "none"});
            let fixture = Fixture::new(scenario(&json!({"open": account})), sdk);
            let result = block_on(
                prepare(fixture.preparation(sdk)).open_route_session(fixture.services.clone()),
            );
            let error = result.err().expect("backend must refuse");
            assert!(
                error
                    .diagnostic()
                    .message()
                    .ends_with("account_not_first_party")
            );
            assert_no_prompt(&fixture, sdk);
        }
    }
}

#[test]
fn evidence_stays_a_launch_snapshot_when_first_turn_init_disagrees() {
    for sdk in PAIRS {
        let fixture = Fixture::new(
            scenario(&json!({
                "open": {"apiProvider": "firstParty", "apiKeySource": "none"},
                "init": "ANTHROPIC_API_KEY",
            })),
            sdk,
        );
        let mut session = open(&fixture, &prepare(fixture.preparation(sdk)));
        let before = session.auth_evidence();
        run_turn(&fixture, &mut session);
        assert_eq!(session.auth_evidence(), before, "{sdk}");
        assert_evidence(&session, KeySource::NoneReported, sdk);
        let reads = observed(&fixture)["controlCalls"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|call| *call == "accountInfo")
            .count();
        assert_eq!(reads, 1, "{sdk}: the snapshot is never re-read");
        fixture.close(Box::new(session));
    }
}

#[test]
fn resume_reports_its_own_launch_and_never_the_original_evidence() {
    for sdk in PAIRS {
        let fixture = Fixture::new(
            scenario(&json!({
                "open": {"apiProvider": "firstParty", "apiKeySource": "none"},
                "resume": {"apiProvider": "firstParty", "apiKeySource": "ANTHROPIC_API_KEY"},
            })),
            sdk,
        );
        let prepared = prepare(fixture.preparation(sdk).with_session_profile(
            ClaudeAgentSdkSessionProfile::read_only().with_persist_session(true),
        ));
        let mut seed = open(&fixture, &prepared);
        assert_evidence(&seed, KeySource::NoneReported, sdk);
        let binding = run_turn(&fixture, &mut seed).expect("persistent session has a binding");
        fixture.close(Box::new(seed));

        let resumed = block_on(
            prepared
                .resume_session(
                    RequestId::new("resume").unwrap(),
                    binding,
                    fixture.services.clone(),
                )
                .unwrap(),
        )
        .expect("resume opens before a prompt");
        assert_evidence(&resumed, KeySource::Named, sdk);
        assert_no_prompt(&fixture, sdk);
        fixture.close(Box::new(resumed));
    }
}

#[test]
fn evidence_and_resume_bindings_stay_with_their_own_instance() {
    for sdk in PAIRS {
        let first = Fixture::new(
            scenario(&json!({"open": {"apiProvider": "firstParty", "apiKeySource": "none"}})),
            sdk,
        );
        let second = Fixture::new(
            scenario(&json!({
                "open": {"apiProvider": "firstParty", "apiKeySource": "ANTHROPIC_API_KEY"}
            })),
            sdk,
        );
        let persistent = ClaudeAgentSdkSessionProfile::read_only().with_persist_session(true);
        let first_prepared = prepare(first.preparation(sdk).with_session_profile(persistent));
        let second_prepared =
            prepare(other_instance(&second, sdk).with_session_profile(persistent));
        let mut first_session = open(&first, &first_prepared);
        let second_session = open(&second, &second_prepared);

        assert_evidence(&first_session, KeySource::NoneReported, sdk);
        assert_evidence(&second_session, KeySource::Named, sdk);
        let (a, b) = (
            first_session.auth_evidence(),
            second_session.auth_evidence(),
        );
        assert_ne!(a.instance_id(), b.instance_id());
        assert_ne!(a.access_profile_id(), b.access_profile_id());

        let binding = run_turn(&first, &mut first_session).unwrap();
        first.close(Box::new(first_session));
        second.close(Box::new(second_session));
        let error = block_on(
            second_prepared
                .resume_session(
                    RequestId::new("wrong-instance").unwrap(),
                    binding,
                    second.services.clone(),
                )
                .unwrap(),
        )
        .err()
        .expect("another instance's binding must refuse");
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.claude-agent.sdk.resume_binding_mismatch"
        );
        assert_no_prompt(&second, sdk);
    }
}

#[test]
fn absent_or_unbounded_sidecar_evidence_is_inconclusive_and_discarded() {
    let field = "    apiKeySourceEvidence: apiKeySourceEvidence(account),\n";
    assert!(CLAUDE_AGENT_SDK_SIDECAR_SOURCE.contains(field));
    for replacement in [
        String::new(),
        format!("    apiKeySourceEvidence: {SENTINEL:?},\n"),
        "    apiKeySourceEvidence: true,\n".to_owned(),
    ] {
        let source = CLAUDE_AGENT_SDK_SIDECAR_SOURCE.replacen(field, &replacement, 1);
        let fixture = Fixture::with_sidecar(
            scenario(&json!({"open": {"apiProvider": "firstParty", "apiKeySource": "none"}})),
            PAIRS[1],
            &source,
        );
        let session = open(&fixture, &prepare(fixture.preparation(PAIRS[1])));
        assert_evidence(&session, KeySource::Inconclusive, &replacement);
        assert!(!format!("{:?}", session.auth_evidence()).contains(SENTINEL));
        fixture.close(Box::new(session));
    }
}

fn other_instance(fixture: &Fixture, sdk: &str) -> ClaudeAgentSdkSessionPreparation {
    ClaudeAgentSdkSessionPreparation::new(
        ConfiguredInstanceId::new("claude-agent-sdk.other").unwrap(),
        InstanceRevision::new("fixture-revision").unwrap(),
        fixture.services.execution_host_id().clone(),
        InstanceTargetRef::new("claude-agent-sdk.fixture.launch-recipe").unwrap(),
        EnvironmentRef::new("claude-agent-sdk.fixture.environment").unwrap(),
        CredentialRef::new("claude-agent-sdk.other.credential").unwrap(),
        AccessProfileId::new("claude-agent-sdk.other.subscription").unwrap(),
        ModelRouteId::new("claude-agent-sdk.fixture.route").unwrap(),
        ModelRouteRevision::new("fixture-route-revision").unwrap(),
        ModelId::new("claude-sonnet-5").unwrap(),
        WorkingResourceRef::new("claude-agent-sdk.fixture.workspace").unwrap(),
        RequestId::new("request-1").unwrap(),
        fixture.deadline(),
    )
    .with_package_native_pair(ClaudeAgentSdkPackageNativePair::from_package_version(sdk).unwrap())
}
