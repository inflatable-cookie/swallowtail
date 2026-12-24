use crate::sidecar_asset_support::{SidecarProcess, real_driver::Fixture};
use futures_executor::block_on;
use futures_util::StreamExt;
use serde_json::{Value, json};
use swallowtail_adapter_claude_agent::sdk::{
    CLAUDE_AGENT_SDK_SIDECAR_SOURCE, ClaudeAgentSdkPermissionMode, ClaudeAgentSdkPreparedSession,
    ClaudeAgentSdkSessionPreparation, ClaudeAgentSdkSessionProfile, ClaudeAgentSdkTool,
    prepare_claude_agent_sdk_session,
};
use swallowtail_core::{
    HarnessConfigurationPosture, HarnessConfigurationSource, HarnessIsolation, ResourceAccess,
    SessionAccessPolicy,
};
use swallowtail_runtime::{
    CallbackPayload, CallbackRequestKind, CallbackResponse, CallbackResult,
    InteractiveSessionDriver, InteractiveSessionHandle, RequestId, SessionOptions, TerminalStatus,
};

const SDK: &str = "0.3.337";
const TRUSTED_PROJECT_AXIS: &str = "claude-agent.sdk.trusted-project-extension";
const TRUSTED_PROJECT_VERSION: &str = "claude-agent.sdk.trusted-project-v1";
const INCREMENTAL_TEXT_AXIS: &str = "claude-agent.sdk.sidecar-extension";

fn observed(fixture: &Fixture) -> Value {
    let path = fixture.root().join("observations.json");
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn prepare_trusted(
    fixture: &Fixture,
    profile: ClaudeAgentSdkSessionProfile,
) -> ClaudeAgentSdkPreparedSession {
    prepare_claude_agent_sdk_session(
        fixture
            .preparation(SDK)
            .with_session_profile(profile)
            .with_trusted_project(),
        SessionOptions::default(),
    )
    .unwrap()
}

#[test]
fn independently_selected_extensions_survive_profile_replacement_in_either_order() {
    for (incremental, trusted) in [(false, false), (true, false), (false, true), (true, true)] {
        let fixture = Fixture::new("trusted-project", SDK);
        let profile = ClaudeAgentSdkSessionProfile::read_only()
            .with_permission_mode(ClaudeAgentSdkPermissionMode::Plan);
        let replacement = prepare_claude_agent_sdk_session(
            fixture
                .preparation(SDK)
                .with_session_profile(profile)
                .with_incremental_text()
                .with_trusted_project(),
            SessionOptions::default(),
        )
        .unwrap()
        .session_profile();
        let select = |mut input: ClaudeAgentSdkSessionPreparation| {
            if incremental {
                input = input.with_incremental_text();
            }
            if trusted {
                input = input.with_trusted_project();
            }
            input
        };
        let before = select(fixture.preparation(SDK).with_session_profile(replacement));
        let after = select(fixture.preparation(SDK)).with_session_profile(replacement);
        for input in [before, after] {
            let prepared =
                prepare_claude_agent_sdk_session(input, SessionOptions::default()).unwrap();
            for (axis, expected) in [
                (
                    INCREMENTAL_TEXT_AXIS,
                    incremental.then_some("claude-agent.sdk.incremental-text-v1"),
                ),
                (
                    TRUSTED_PROJECT_AXIS,
                    trusted.then_some(TRUSTED_PROJECT_VERSION),
                ),
            ] {
                let binding = prepared
                    .plan()
                    .interface_versions()
                    .find(|binding| binding.axis().as_str() == axis);
                assert_eq!(binding.map(|binding| binding.version().as_str()), expected);
            }
            let session = block_on(prepared.open_session(fixture.services.clone())).unwrap();
            let options = &observed(&fixture)["options"];
            assert_eq!(options["permissionMode"], "plan");
            assert_eq!(options["includePartialMessages"], incremental);
            assert_eq!(
                options["settingSources"],
                if trusted {
                    json!(["project"])
                } else {
                    json!([])
                }
            );
            fixture.close(session);
        }
    }
}

#[test]
fn trusted_project_binds_ambient_posture_exact_options_and_keeps_default_unchanged() {
    let fixture = Fixture::new("trusted-project", SDK);
    let restricted =
        prepare_claude_agent_sdk_session(fixture.preparation(SDK), SessionOptions::default())
            .unwrap();
    let trusted_read_write = prepare_trusted(
        &fixture,
        ClaudeAgentSdkSessionProfile::read_write(ClaudeAgentSdkPermissionMode::AcceptEdits),
    );

    // Default restricted preparation remains ProviderSuppressed with all
    // configuration sources disabled and no trusted-project extension.
    assert_eq!(
        restricted.plan().harness_configuration_posture(),
        Some(HarnessConfigurationPosture::ProviderSuppressed)
    );
    assert_eq!(
        restricted
            .request()
            .plan_agreement()
            .harness_configuration_posture(),
        Some(HarnessConfigurationPosture::ProviderSuppressed)
    );
    let restricted_rpc = restricted.plan().harness_rpc_policy().unwrap();
    for source in [
        HarnessConfigurationSource::Extensions,
        HarnessConfigurationSource::Skills,
        HarnessConfigurationSource::PromptTemplates,
        HarnessConfigurationSource::ContextFiles,
    ] {
        assert!(!restricted_rpc.permits_configuration_source(source));
    }
    assert!(
        restricted
            .plan()
            .interface_versions()
            .all(|binding| binding.axis().as_str() != TRUSTED_PROJECT_AXIS)
    );

    // Trusted project explicitly binds Ambient configuration posture, admits
    // only Skills and ContextFiles in HarnessRpcPolicy, keeps AmbientHost
    // filesystem isolation distinct, and binds the exact sidecar extension.
    assert_eq!(
        trusted_read_write.plan().harness_configuration_posture(),
        Some(HarnessConfigurationPosture::Ambient)
    );
    assert_eq!(
        trusted_read_write
            .request()
            .plan_agreement()
            .harness_configuration_posture(),
        Some(HarnessConfigurationPosture::Ambient)
    );
    assert_eq!(
        trusted_read_write.plan().requirements().harness_isolation(),
        Some(HarnessIsolation::AmbientHost)
    );
    assert_eq!(
        trusted_read_write.request().access_policy(),
        &SessionAccessPolicy::ambient_harness(ResourceAccess::ReadWrite)
    );
    let trusted_rpc = trusted_read_write.plan().harness_rpc_policy().unwrap();
    assert!(trusted_rpc.permits_configuration_source(HarnessConfigurationSource::Skills));
    assert!(trusted_rpc.permits_configuration_source(HarnessConfigurationSource::ContextFiles));
    assert!(!trusted_rpc.permits_configuration_source(HarnessConfigurationSource::Extensions));
    assert!(!trusted_rpc.permits_configuration_source(HarnessConfigurationSource::PromptTemplates));
    assert!(
        trusted_read_write
            .plan()
            .interface_versions()
            .any(|binding| binding.axis().as_str() == TRUSTED_PROJECT_AXIS
                && binding.version().as_str() == TRUSTED_PROJECT_VERSION)
    );
    assert_ne!(
        trusted_read_write.session_profile(),
        ClaudeAgentSdkSessionProfile::read_write(ClaudeAgentSdkPermissionMode::AcceptEdits)
    );

    // Open read_write(AcceptEdits) + with_trusted_project() through the
    // shipped Node sidecar and owned fake SDK: Bash stays excluded.
    let session = block_on(trusted_read_write.open_session(fixture.services.clone())).unwrap();
    let options = observed(&fixture)["options"].clone();
    assert_eq!(options["settingSources"], json!(["project"]));
    assert!(
        options.get("skills").is_none(),
        "trusted project omits explicit empty skills list so native discovery works: {options}"
    );
    assert!(
        options.get("systemPrompt").is_none(),
        "trusted project leaves systemPrompt unset (no preset): {options}"
    );
    assert!(
        options.get("allowedTools").is_none(),
        "trusted project never sets allowedTools: {options}"
    );
    assert_eq!(options["plugins"], json!([]));
    assert_eq!(options["agents"], json!({}));
    assert_eq!(options["hooks"], json!({}));
    assert_eq!(options["strictMcpConfig"], json!(true));
    assert_eq!(options["permissionMode"], json!("acceptEdits"));
    assert_eq!(
        options["tools"],
        json!([
            "Read",
            "Glob",
            "Grep",
            "Edit",
            "Write",
            "MultiEdit",
            "Skill"
        ])
    );
    let disallowed = options["disallowedTools"].as_array().unwrap();
    for forbidden in ["Bash", "BashOutput", "KillShell", "NotebookEdit", "Task"] {
        assert!(
            disallowed.iter().any(|tool| tool == forbidden),
            "{forbidden} must stay disallowed under read_write(AcceptEdits): {options}"
        );
    }
    fixture.close(session);
}

#[test]
fn trusted_project_explicit_bash_and_skill_forward_allow_and_deny_callbacks() {
    let fixture = Fixture::new("trusted-project", SDK);
    let profile = ClaudeAgentSdkSessionProfile::new(
        [
            ClaudeAgentSdkTool::Read,
            ClaudeAgentSdkTool::Glob,
            ClaudeAgentSdkTool::Grep,
            ClaudeAgentSdkTool::Edit,
            ClaudeAgentSdkTool::Write,
            ClaudeAgentSdkTool::MultiEdit,
            ClaudeAgentSdkTool::Bash,
        ],
        ClaudeAgentSdkPermissionMode::AcceptEdits,
    )
    .unwrap();
    let prepared = prepare_claude_agent_sdk_session(
        fixture
            .preparation(SDK)
            .with_session_profile(profile)
            .with_incremental_text()
            .with_trusted_project(),
        SessionOptions::default(),
    )
    .unwrap();

    // Composing with_incremental_text() and with_trusted_project() binds both
    // sidecar extension axes independently.
    assert!(
        prepared
            .plan()
            .interface_versions()
            .any(|binding| binding.axis().as_str() == INCREMENTAL_TEXT_AXIS)
    );
    assert!(
        prepared
            .plan()
            .interface_versions()
            .any(|binding| binding.axis().as_str() == TRUSTED_PROJECT_AXIS)
    );

    let mut session = block_on(prepared.open_session(fixture.services.clone())).unwrap();
    let options = observed(&fixture)["options"].clone();
    assert_eq!(options["settingSources"], json!(["project"]));
    assert!(options.get("skills").is_none());
    assert!(options.get("systemPrompt").is_none());
    assert!(options.get("allowedTools").is_none());
    assert_eq!(options["includePartialMessages"], json!(true));
    assert_eq!(
        options["tools"],
        json!([
            "Read",
            "Glob",
            "Grep",
            "Edit",
            "Write",
            "MultiEdit",
            "Bash",
            "Skill"
        ])
    );
    assert!(
        options["disallowedTools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool == "Task")
    );

    let mut turn = fixture.start(&mut *session, "turn-1", "trusted-project-turn");
    let mut exchange = turn.take_callbacks().unwrap();
    let responder = exchange.responder();
    let mut requests = exchange.take_requests().unwrap();

    // 1. Skill callback -> allow
    let skill_req = block_on(requests.next()).unwrap().unwrap();
    let CallbackRequestKind::Extension(ext) = skill_req.kind() else {
        panic!("expected tool admission extension");
    };
    let payload: Value = serde_json::from_slice(ext.payload()).unwrap();
    assert_eq!(payload["toolName"], "Skill");
    block_on(responder.respond(CallbackResponse::for_request(
        &skill_req,
        CallbackResult::Success(CallbackPayload::new(br#"{"decision":"allow"}"#, 4096).unwrap()),
    )))
    .unwrap();

    // 2. First Bash callback -> allow
    let bash_allow_req = block_on(requests.next()).unwrap().unwrap();
    let CallbackRequestKind::Extension(ext) = bash_allow_req.kind() else {
        panic!("expected tool admission extension");
    };
    let payload: Value = serde_json::from_slice(ext.payload()).unwrap();
    assert_eq!(payload["toolName"], "Bash");
    assert_eq!(payload["command"], "echo verify");
    block_on(responder.respond(CallbackResponse::for_request(
        &bash_allow_req,
        CallbackResult::Success(CallbackPayload::new(br#"{"decision":"allow"}"#, 4096).unwrap()),
    )))
    .unwrap();

    // 3. Second Bash callback -> deny
    let bash_deny_req = block_on(requests.next()).unwrap().unwrap();
    let CallbackRequestKind::Extension(ext) = bash_deny_req.kind() else {
        panic!("expected tool admission extension");
    };
    let payload: Value = serde_json::from_slice(ext.payload()).unwrap();
    assert_eq!(payload["toolName"], "Bash");
    assert_eq!(payload["command"], "echo denied");
    block_on(responder.respond(CallbackResponse::for_request(
        &bash_deny_req,
        CallbackResult::Success(CallbackPayload::new(br#"{"decision":"deny"}"#, 4096).unwrap()),
    )))
    .unwrap();

    // 4. Unadmitted Task is denied inside the sidecar without reaching the host.
    assert!(block_on(requests.next()).is_none());

    let outcome = block_on(turn.take_terminal_outcome().unwrap());
    assert_eq!(outcome.status(), &TerminalStatus::Completed);
    let _ = block_on(turn.close());

    let admissions = observed(&fixture)["admissions"].clone();
    assert_eq!(
        admissions["skill"],
        json!({"behavior": "allow", "inputUnchanged": true})
    );
    assert_eq!(
        admissions["bashAllow"],
        json!({"behavior": "allow", "inputUnchanged": true})
    );
    assert_eq!(
        admissions["bashDeny"],
        json!({"behavior": "deny", "inputUnchanged": false})
    );
    assert_eq!(
        admissions["taskUnadmitted"],
        json!({"behavior": "deny", "inputUnchanged": false})
    );

    fixture.close(session);
}

#[test]
fn trusted_project_mismatches_and_sidecar_drift_refuse_before_prompt() {
    // 1. Raw sidecar refuses invalid trustedProject version, wrong pair,
    // Skill without trustedProject, and trustedProject without Skill before
    // constructing the SDK.
    for (sdk, native, params) in [
        (
            SDK,
            "2.1.337",
            json!({
                "cwd": "/tmp",
                "model": "m-1",
                "expectedSdkVersion": SDK,
                "expectedNativeVersion": "2.1.337",
                "tools": ["Read", "Skill"],
                "trustedProject": "claude-agent.sdk.trusted-project-v2",
            }),
        ),
        (
            "0.3.293",
            "2.1.293",
            json!({
                "cwd": "/tmp",
                "model": "m-1",
                "expectedSdkVersion": "0.3.293",
                "expectedNativeVersion": "2.1.293",
                "tools": ["Read", "Skill"],
                "trustedProject": TRUSTED_PROJECT_VERSION,
            }),
        ),
        (
            SDK,
            "2.1.337",
            json!({
                "cwd": "/tmp",
                "model": "m-1",
                "expectedSdkVersion": SDK,
                "expectedNativeVersion": "2.1.337",
                "tools": ["Read", "Skill"],
            }),
        ),
        (
            SDK,
            "2.1.337",
            json!({
                "cwd": "/tmp",
                "model": "m-1",
                "expectedSdkVersion": SDK,
                "expectedNativeVersion": "2.1.337",
                "tools": ["Read", "Glob", "Grep"],
                "trustedProject": TRUSTED_PROJECT_VERSION,
            }),
        ),
    ] {
        let mut raw = SidecarProcess::start_package_native_pair(sdk, native);
        let mut params = params;
        params["cwd"] = json!(raw.cwd());
        let response = raw.command("open", "open", params);
        assert_eq!(response["success"], false, "expected refusal: {response}");
        assert!(!raw.sdk_was_constructed());
    }

    // 2. Non-0.3.337 pairs fail at preparation before any host effect.
    let fixture = Fixture::new("trusted-project", SDK);
    for sdk in ["0.3.293", "0.3.356"] {
        let failure = prepare_claude_agent_sdk_session(
            fixture.preparation(sdk).with_trusted_project(),
            SessionOptions::default(),
        )
        .err()
        .unwrap();
        assert_eq!(
            failure.diagnostic().safe().code(),
            "swallowtail.claude-agent.sdk.preparation.trusted_project_unsupported"
        );
    }
    assert!(!fixture.root().join("observations.json").exists());

    // 3. Plan/driver mismatch refuses before any sidecar launch.
    let restricted =
        prepare_claude_agent_sdk_session(fixture.preparation(SDK), SessionOptions::default())
            .unwrap();
    let trusted = prepare_trusted(&fixture, ClaudeAgentSdkSessionProfile::read_only());

    let mismatch_a = block_on(trusted.low_level_driver().open_session(
        restricted.plan().clone(),
        restricted.request().clone(),
        fixture.services.clone(),
    ))
    .err()
    .unwrap();
    assert_eq!(
        mismatch_a.diagnostic().code(),
        "swallowtail.claude-agent.sdk.version_incompatible"
    );

    let mismatch_b = block_on(restricted.low_level_driver().open_session(
        trusted.plan().clone(),
        trusted.request().clone(),
        fixture.services.clone(),
    ))
    .err()
    .unwrap();
    assert_eq!(
        mismatch_b.diagnostic().code(),
        "swallowtail.claude-agent.sdk.version_incompatible"
    );
    assert!(!fixture.root().join("observations.json").exists());

    // 4. Sidecar dropping or altering the trustedProject echo fails open
    // closed before any prompt is sent.
    for echo in ["{ trustedProject: \"mismatch\" }", "{}"] {
        let source = CLAUDE_AGENT_SDK_SIDECAR_SOURCE.replace(
            "...extensions,",
            &format!(
                "...Object.fromEntries(Object.entries(extensions).filter(([k]) => k !== \"trustedProject\")), ...{echo},"
            ),
        );
        assert_ne!(source, CLAUDE_AGENT_SDK_SIDECAR_SOURCE);
        let fixture = Fixture::with_sidecar("trusted-project", SDK, &source);
        let prepared = prepare_trusted(&fixture, ClaudeAgentSdkSessionProfile::read_only());
        let error = block_on(prepared.open_session(fixture.services.clone()))
            .err()
            .unwrap();
        assert_eq!(
            error.diagnostic().code(),
            "swallowtail.claude-agent.sdk.open_mismatch"
        );
        assert_eq!(observed(&fixture)["queryInputCalls"], 0);
    }
}

#[test]
fn trusted_project_resume_binding_refuses_cross_posture_resume_before_sidecar() {
    let fixture = Fixture::new("trusted-project", SDK);
    let persistent_trusted = prepare_trusted(
        &fixture,
        ClaudeAgentSdkSessionProfile::read_only().with_persist_session(true),
    );
    let persistent_restricted = prepare_claude_agent_sdk_session(
        fixture.preparation(SDK).with_session_profile(
            ClaudeAgentSdkSessionProfile::read_only().with_persist_session(true),
        ),
        SessionOptions::default(),
    )
    .unwrap();

    let mut session =
        block_on(persistent_trusted.open_route_session(fixture.services.clone())).unwrap();
    let mut turn = fixture.start(&mut session, "seed-turn", "seed");
    let mut exchange = turn.take_callbacks().unwrap();
    let responder = exchange.responder();
    let mut requests = exchange.take_requests().unwrap();
    while let Some(Ok(req)) = block_on(requests.next()) {
        block_on(responder.respond(CallbackResponse::for_request(
            &req,
            CallbackResult::Success(CallbackPayload::new(br#"{"decision":"deny"}"#, 4096).unwrap()),
        )))
        .unwrap();
    }
    assert_eq!(
        block_on(turn.take_terminal_outcome().unwrap()).status(),
        &TerminalStatus::Completed
    );
    let _ = block_on(turn.close());
    let binding = session
        .resume_binding()
        .expect("persistent session issues a resume binding")
        .clone();
    fixture.close(Box::new(session));

    // Attempting to resume a trusted-project binding against a restricted
    // preparation must fail closed before launching the sidecar.
    let resume_future = persistent_restricted
        .resume_session(
            RequestId::new("cross-posture-resume").unwrap(),
            binding,
            fixture.services.clone(),
        )
        .unwrap();
    let error = block_on(resume_future).err().unwrap();
    assert_eq!(
        error.diagnostic().code(),
        "swallowtail.claude-agent.sdk.resume_binding_mismatch"
    );
}
