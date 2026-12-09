#[test]
fn gate_fixture_accepts_stable_session_without_experimental_fields() {
    let (process, state) = ScriptedAppServer::gate_enforcing(AppServerMode::CompleteTurn);
    let services = host_services(process);
    let result = block_on(driver().open_session(
        app_server_plan(DriverRole::InteractiveSession),
        read_only_open_request(
            RequestId::new("session-experimental-gate").expect("request id is valid"),
            working_resource(),
            None,
        ),
        services.clone(),
    ));

    let session = result.expect("stable session opens without experimental negotiation");
    let initialize = state
        .messages()
        .into_iter()
        .find(|message| message["method"] == "initialize")
        .expect("initialize was sent");
    assert!(
        initialize
            .pointer("/params/capabilities/experimentalApi")
            .is_none()
    );
    let thread_start = state
        .messages()
        .into_iter()
        .find(|message| message["method"] == "thread/start")
        .expect("thread/start was sent");
    assert!(
        thread_start["params"]
            .get("allowProviderModelFallback")
            .is_none()
    );
    assert_eq!(
        block_on(support::close_session(session, services)),
        CleanupOutcome::Clean
    );
    assert!(state.waited());
}

#[test]
fn undeclared_dynamic_tool_never_reaches_the_consumer() {
    let (process, state) = ScriptedAppServer::new(AppServerMode::DynamicToolCall);
    let services = host_services(process);
    let mut session = block_on(
        driver().open_session(
            app_server_plan_with(
                DriverRole::InteractiveSession,
                [reasoning_capability(), tool_capability()],
                [],
            ),
            read_only_open_request(
                RequestId::new("session-unknown-tool").expect("request id is valid"),
                working_resource(),
                None,
            )
            .with_options(session_options("different_tool")),
            services.clone(),
        ),
    )
    .expect("declared session opens");
    let mut turn = block_on(session.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new("turn-unknown-tool").expect("turn id is valid"),
            OperationContent::new("try a tool").expect("content is valid"),
        ),
        services.clone(),
    ))
    .expect("turn starts");
    let mut callbacks = turn.take_callbacks().expect("callback exchange exists");
    let mut requests = callbacks.take_requests().expect("request stream exists");
    let terminal = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome is available"),
    );

    assert!(matches!(
        terminal.status(),
        TerminalStatus::RuntimeFailed(_)
    ));
    assert!(block_on(requests.next()).is_none());
    assert!(state.forced());
    assert!(state.messages().iter().any(|message| {
        message.get("id").and_then(serde_json::Value::as_str) == Some("callback-900")
            && message.get("error").is_some()
    }));
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(support::close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn resumed_turn_uses_native_interruption_without_stopping_session() {
    let (process, state) = ScriptedAppServer::new(AppServerMode::HoldTurn);
    let services = host_services(process);
    let plan = app_server_plan_with(DriverRole::InteractiveSession, [reasoning_capability()], []);
    let binding = session_resume_binding(&plan, "thread-provider-existing");
    let mut session = block_on(
        driver().resume_session(
            plan,
            read_only_resume_request(
                RequestId::new("session-resume").expect("request id is valid"),
                binding,
                working_resource(),
                None,
            )
            .with_options(
                SessionOptions::default()
                    .with_developer_instructions(
                        OperationContent::new("resumed instructions")
                            .expect("instructions are valid"),
                    )
                    .with_reasoning_mode(
                        ReasoningMode::new("low").expect("reasoning mode is valid"),
                    ),
            ),
            services.clone(),
        ),
    )
    .expect("session resumes");
    assert_eq!(
        session
            .provider_session_ref()
            .expect("provider ref is present")
            .as_provider_value(),
        "thread-provider-existing"
    );
    assert_eq!(
        session.reasoning_effort(),
        Some(swallowtail_runtime::SessionReasoningEffort::Requested(
            ReasoningMode::new("low").expect("reasoning mode is valid"),
        ))
    );
    let rejected = block_on(
        session.set_reasoning_effort(ReasoningMode::new("high").expect("reasoning mode is valid")),
    )
    .expect_err("low-bound plan must reject un-admitted high effort");
    assert_eq!(
        rejected.diagnostic().code(),
        "swallowtail.codex.app_server.reasoning_effort_not_admitted"
    );
    assert_eq!(
        session.reasoning_effort(),
        Some(swallowtail_runtime::SessionReasoningEffort::Requested(
            ReasoningMode::new("low").expect("reasoning mode is valid"),
        ))
    );
    let resume = state
        .messages()
        .into_iter()
        .find(|message| {
            message.get("method").and_then(serde_json::Value::as_str) == Some("thread/resume")
        })
        .expect("thread/resume was sent");
    assert_eq!(
        resume["params"]["developerInstructions"],
        "resumed instructions"
    );
    let mut turn = block_on(session.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new("turn-runtime-cancel").expect("turn id is valid"),
            OperationContent::new("keep working").expect("content is valid"),
        ),
        services.clone(),
    ))
    .expect("turn starts");
    let resumed_turn = state
        .messages()
        .into_iter()
        .find(|message| {
            message.get("method").and_then(serde_json::Value::as_str) == Some("turn/start")
        })
        .expect("turn/start was sent");
    assert_eq!(resumed_turn["params"]["effort"], "low");
    assert_eq!(
        block_on(turn.cancellation().request()).expect("turn cancellation succeeds"),
        CancellationAcknowledgement::Requested
    );
    let terminal = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    assert_eq!(terminal.status(), &TerminalStatus::Cancelled);
    assert!(!state.forced());
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(support::close_session(session, services)),
        CleanupOutcome::Clean
    );
    assert!(state.methods().contains(&"turn/interrupt".to_owned()));
}

#[test]
fn cancellation_abandons_pending_callback_and_rejects_late_response() {
    let (process, state) = ScriptedAppServer::new(AppServerMode::HoldDynamicToolCall);
    let services = host_services(process);
    let mut session = block_on(
        driver().open_session(
            app_server_plan_with(
                DriverRole::InteractiveSession,
                [reasoning_capability(), tool_capability()],
                [],
            ),
            read_only_open_request(
                RequestId::new("session-cancel-tool").expect("request id is valid"),
                working_resource(),
                None,
            )
            .with_options(session_options("task_ledger")),
            services.clone(),
        ),
    )
    .expect("tool-enabled session opens");
    let mut turn = block_on(session.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new("turn-cancel-tool").expect("turn id is valid"),
            OperationContent::new("wait for tool").expect("content is valid"),
        ),
        services.clone(),
    ))
    .expect("turn starts");
    let mut callbacks = turn.take_callbacks().expect("callback exchange exists");
    let mut requests = callbacks.take_requests().expect("request stream exists");
    let request = block_on(requests.next())
        .expect("callback request arrives")
        .expect("callback request is valid");

    assert_eq!(
        block_on(turn.cancellation().request()).expect("turn cancellation succeeds"),
        CancellationAcknowledgement::Requested
    );
    let terminal = block_on(
        turn.take_terminal_outcome()
            .expect("terminal outcome is available"),
    );
    assert_eq!(terminal.status(), &TerminalStatus::Cancelled);
    let late = CallbackResponse::new(
        request.callback_id().clone(),
        request
            .turn_id()
            .expect("callback belongs to a turn")
            .clone(),
        CallbackResult::Success(
            CallbackPayload::new(b"late".to_vec(), 16).expect("payload is bounded"),
        ),
    );
    assert!(block_on(callbacks.responder().respond(late)).is_err());
    assert!(state.messages().iter().any(|message| {
        message.get("id").and_then(serde_json::Value::as_str) == Some("callback-900")
            && message.get("error").is_some()
    }));
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(support::close_session(session, services)),
        CleanupOutcome::Clean
    );
}

#[test]
fn set_reasoning_effort_enforces_plan_constraints_for_admitted_and_unplanned_sessions() {
    // 1. Session with no ReasoningSelection in its plan rejects set_reasoning_effort without mutating turns.
    let (process, state) = ScriptedAppServer::new(AppServerMode::CompleteTurn);
    let services = host_services(process);
    let mut unplanned_session = block_on(driver().open_session(
        app_server_plan_with(DriverRole::InteractiveSession, [], []),
        read_only_open_request(
            RequestId::new("session-unplanned-effort").expect("request id valid"),
            working_resource(),
            None,
        ),
        services.clone(),
    ))
    .expect("unplanned session opens");
    assert_eq!(unplanned_session.reasoning_effort(), None);
    let err = block_on(
        unplanned_session
            .set_reasoning_effort(ReasoningMode::new("low").expect("reasoning mode valid")),
    )
    .expect_err("unplanned session must reject effort selection");
    assert_eq!(
        err.diagnostic().code(),
        "swallowtail.codex.app_server.reasoning_selection_unplanned"
    );
    assert_eq!(unplanned_session.reasoning_effort(), None);
    let mut turn = block_on(unplanned_session.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new("turn-unplanned-effort").expect("turn id valid"),
            OperationContent::new("hello").expect("content valid"),
        ),
        services.clone(),
    ))
    .expect("turn starts");
    let turn_start = state
        .messages()
        .into_iter()
        .find(|message| {
            message.get("method").and_then(serde_json::Value::as_str) == Some("turn/start")
        })
        .expect("turn/start sent");
    assert!(turn_start["params"].get("effort").is_none());
    let _ = block_on(turn.take_terminal_outcome().expect("terminal exists"));
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(support::close_session(unplanned_session, services)),
        CleanupOutcome::Clean
    );

    // 2. Multi-mode ReasoningSelection in a plan is rejected at open before provider work.
    let (process, state) = ScriptedAppServer::new(AppServerMode::CompleteTurn);
    let services = host_services(process);
    let multi_effort = CapabilityRequirement::new(
        Capability::ReasoningSelection,
        [
            CapabilityConstraint::reasoning_mode(
                ReasoningMode::new("low").expect("reasoning mode valid"),
            ),
            CapabilityConstraint::reasoning_mode(
                ReasoningMode::new("high").expect("reasoning mode valid"),
            ),
        ],
    );
    let multi_err = block_on(driver().open_session(
        app_server_plan_with(DriverRole::InteractiveSession, [multi_effort], []),
        read_only_open_request(
            RequestId::new("session-multi-effort").expect("request id valid"),
            working_resource(),
            None,
        )
        .with_options(
            SessionOptions::default()
                .with_reasoning_mode(ReasoningMode::new("low").expect("reasoning mode valid")),
        ),
        services,
    ))
    .err()
    .expect("multi-mode ReasoningSelection plan must be rejected");
    assert_eq!(
        multi_err.diagnostic().code(),
        "swallowtail.codex.app_server.preflight_mismatch"
    );
    assert!(
        state.messages().is_empty(),
        "no RPC message may be sent when multi-mode reasoning preflight fails"
    );

    // 3. Single-mode bound session accepts its exact planned mode and rejects switching to another.
    let (process, state) = ScriptedAppServer::new(AppServerMode::CompleteTurn);
    let services = host_services(process);
    let mut bound_session = block_on(driver().open_session(
        app_server_plan_with(DriverRole::InteractiveSession, [reasoning_capability()], []),
        read_only_open_request(
            RequestId::new("session-single-effort").expect("request id valid"),
            working_resource(),
            None,
        )
        .with_options(
            SessionOptions::default()
                .with_reasoning_mode(ReasoningMode::new("low").expect("reasoning mode valid")),
        ),
        services.clone(),
    ))
    .expect("single-mode bound session opens");
    let confirmed = block_on(
        bound_session
            .set_reasoning_effort(ReasoningMode::new("low").expect("reasoning mode valid")),
    )
    .expect("re-selecting the exact planned mode succeeds");
    assert_eq!(
        confirmed,
        swallowtail_runtime::SessionReasoningEffort::Requested(
            ReasoningMode::new("low").expect("reasoning mode valid"),
        )
    );
    let rejected = block_on(
        bound_session
            .set_reasoning_effort(ReasoningMode::new("high").expect("reasoning mode valid")),
    )
    .expect_err("switching to an un-planned mode must be rejected");
    assert_eq!(
        rejected.diagnostic().code(),
        "swallowtail.codex.app_server.reasoning_effort_not_admitted"
    );
    let mut turn = block_on(bound_session.start_turn(
        TurnRequest::new(
            RuntimeTurnId::new("turn-bound-effort").expect("turn id valid"),
            OperationContent::new("hello").expect("content valid"),
        ),
        services.clone(),
    ))
    .expect("turn starts");
    let turn_start = state
        .messages()
        .into_iter()
        .find(|message| {
            message.get("method").and_then(serde_json::Value::as_str) == Some("turn/start")
        })
        .expect("turn/start sent");
    assert_eq!(turn_start["params"]["effort"], "low");
    let _ = block_on(turn.take_terminal_outcome().expect("terminal exists"));
    assert_eq!(block_on(turn.close()), CleanupOutcome::NotApplicable);
    assert_eq!(
        block_on(support::close_session(bound_session, services)),
        CleanupOutcome::Clean
    );
}
